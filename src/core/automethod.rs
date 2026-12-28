//! "Auto" compression: looks at what is being archived (one walk, a few sampled blocks) and
//! picks level, dictionary, solid mode and "store media" for a goal. The walk stops after
//! `BUDGET`, and the sampling reads about 1 MB, so the whole thing is near-instant.

use super::util;
use serde::Serialize;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::{Duration, Instant};

const BUDGET: Duration = Duration::from_millis(120);
const MAX_FILES: usize = 400_000;
const SAMPLES_PER_CLASS: usize = 8;
const SAMPLE_BYTES: usize = 64 * 1024;
/// Below this many bytes nothing is worth tuning
const TINY: u64 = 4 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goal {
    Fastest,
    Balanced,
    Smallest,
}

impl Goal {
    pub fn parse(s: &str) -> Option<Goal> {
        match s.to_ascii_lowercase().as_str() {
            "fastest" | "fast" => Some(Goal::Fastest),
            "balanced" => Some(Goal::Balanced),
            "smallest" | "small" => Some(Goal::Smallest),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// media, archives, packages: not worth recompressing
    Stored,
    Text,
    Other,
}

const TEXT_EXT: &[&str] = &[
    "txt", "md", "rst", "rs", "c", "h", "cc", "cpp", "hpp", "py", "js", "ts", "jsx", "tsx", "json", "xml", "html", "htm",
    "css", "csv", "tsv", "log", "yml", "yaml", "toml", "ini", "cfg", "conf", "sh", "java", "go", "rb", "php", "sql", "tex",
    "svg", "qml", "ui", "po", "pot", "srt", "diff", "patch", "lua", "pl", "kt", "swift", "cs", "lock", "desktop",
];

/// Class from the name alone (no file reads).
pub fn classify(name: &str) -> Class {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    if TEXT_EXT.contains(&ext.as_str()) {
        Class::Text
    } else if util::is_precompressed(name, &[]) {
        Class::Stored
    } else {
        Class::Other
    }
}

#[derive(Clone, Debug, Default)]
pub struct Scan {
    pub files: u64,
    pub bytes: u64,
    pub stored_bytes: u64,
    pub text_bytes: u64,
    pub other_bytes: u64,
    /// sampled zstd-1 output/input, 1.0 = incompressible; None when nothing was sampled
    pub text_ratio: Option<f64>,
    pub other_ratio: Option<f64>,
    /// the walk hit its time or file limit
    pub partial: bool,
}

impl Scan {
    fn compressible(&self) -> u64 {
        self.text_bytes + self.other_bytes
    }
    /// Expected output of the compressible part relative to its input (zstd-1 sample based).
    fn ratio(&self) -> f64 {
        let (t, o) = (self.text_bytes as f64, self.other_bytes as f64);
        if t + o == 0.0 {
            return 1.0;
        }
        (t * self.text_ratio.unwrap_or(0.4) + o * self.other_ratio.unwrap_or(0.7)) / (t + o)
    }
}

/// One sampled block: its zstd level 1 ratio (output/input), capped at 1.
fn sample_ratio(path: &Path, size: u64) -> Option<(f64, u64)> {
    let mut f = File::open(path).ok()?;
    let n = (size as usize).min(SAMPLE_BYTES);
    if n == 0 {
        return None;
    }
    // the middle of big files: headers and trailers are not typical
    if size > (4 * SAMPLE_BYTES) as u64 {
        f.seek(SeekFrom::Start(size / 2 - n as u64 / 2)).ok()?;
    }
    let mut buf = vec![0u8; n];
    f.read_exact(&mut buf).ok()?;
    let out = zstd::bulk::compress(&buf, 1).ok()?;
    Some(((out.len() as f64 / n as f64).min(1.0), n as u64))
}

/// Picks up to `SAMPLES_PER_CLASS` files spread over the list (by size order the biggest matter
/// most, so every other pick is one of the largest).
fn pick(files: &[(std::path::PathBuf, u64)]) -> Vec<&(std::path::PathBuf, u64)> {
    let mut big: Vec<&(std::path::PathBuf, u64)> = files.iter().filter(|f| f.1 >= 1024).collect();
    if big.len() <= SAMPLES_PER_CLASS {
        return big;
    }
    let half = SAMPLES_PER_CLASS / 2;
    big.sort_by_key(|f| std::cmp::Reverse(f.1));
    let mut out: Vec<_> = big[..half].to_vec();
    let rest = &big[half..];
    let step = rest.len() / half;
    out.extend((0..half).map(|i| rest[i * step]));
    out
}

fn ratio_of(files: &[(std::path::PathBuf, u64)]) -> Option<f64> {
    let (mut inp, mut outp) = (0f64, 0f64);
    for (p, size) in pick(files) {
        if let Some((r, n)) = sample_ratio(p, *size) {
            inp += n as f64;
            outp += r * n as f64;
        }
    }
    (inp > 0.0).then_some(outp / inp)
}

/// A file picked for sampling: path and size.
type Sample = (std::path::PathBuf, u64);

pub fn scan(base: &Path, items: &[String], excludes: &[String]) -> Scan {
    let started = Instant::now();
    let mut s = Scan::default();
    let (mut text, mut other): (Vec<Sample>, Vec<Sample>) = (vec![], vec![]);
    let mut stack: Vec<std::path::PathBuf> = items.iter().map(|i| base.join(i.trim_end_matches('/'))).collect();
    while let Some(p) = stack.pop() {
        if s.files as usize >= MAX_FILES || started.elapsed() > BUDGET {
            s.partial = true;
            break;
        }
        let Ok(m) = std::fs::symlink_metadata(&p) else { continue };
        let name = util::file_name_of(&p);
        if !excludes.is_empty() && util::any_wildcard(excludes, &name) {
            continue;
        }
        if m.is_dir() {
            if let Ok(rd) = std::fs::read_dir(&p) {
                stack.extend(rd.flatten().map(|e| e.path()));
            }
        } else if m.is_file() {
            let len = m.len();
            s.files += 1;
            s.bytes += len;
            match classify(&name) {
                Class::Stored => s.stored_bytes += len,
                Class::Text => {
                    s.text_bytes += len;
                    text.push((p, len));
                }
                Class::Other => {
                    s.other_bytes += len;
                    other.push((p, len));
                }
            }
        }
    }
    s.text_ratio = ratio_of(&text);
    s.other_ratio = ratio_of(&other);
    s
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Plan {
    /// 0 store .. 5 best
    pub level: usize,
    /// "" = the format's default
    pub dict: String,
    pub solid: bool,
    #[serde(rename = "storeCompressed")]
    pub store_compressed: bool,
    pub reason: String,
}

const DICTS: [(u64, &str); 6] = [(1 << 20, "1 MB"), (4 << 20, "4 MB"), (16 << 20, "16 MB"), (64 << 20, "64 MB"), (128 << 20, "128 MB"), (256 << 20, "256 MB")];

fn dict_for(bytes: u64, cap: u64) -> &'static str {
    DICTS.iter().find(|(d, _)| *d >= bytes && *d <= cap).or_else(|| DICTS.iter().rev().find(|(d, _)| *d <= cap)).map(|d| d.1).unwrap_or("")
}

/// The rules. `format` is the archive format id (kept as the user chose it); `avail_mem` caps
/// the dictionary (LZMA2 needs about 11x of it per thread).
pub fn plan(sc: &Scan, goal: Goal, format: &str, avail_mem: Option<u64>) -> Plan {
    let has_dict = format == "7z";
    let has_solid = format == "7z" || format == "rar";
    let can_skip = format == "7z" || format == "zip";
    let tar = format.starts_with("tar");
    let comp = sc.compressible();
    let ratio = sc.ratio();
    let avg = sc.bytes.checked_div(sc.files).unwrap_or(0);
    let name = match goal {
        Goal::Fastest => "Fastest",
        Goal::Balanced => "Balanced",
        Goal::Smallest => "Smallest",
    };
    let mut p = Plan { level: 3, dict: String::new(), solid: false, store_compressed: can_skip, reason: String::new() };
    let mut why: Vec<String> = Vec::new();
    if sc.bytes < TINY {
        p.level = match goal {
            Goal::Fastest => 1,
            Goal::Balanced => 3,
            Goal::Smallest => 5,
        };
        p.solid = has_solid && goal != Goal::Fastest;
        p.reason = format!("Auto · {name}: small job, level {}{}.", p.level, if p.solid { ", solid" } else { "" });
        return p;
    }
    // almost nothing to gain: do not burn CPU
    let hopeless = comp == 0 || (comp * 20 < sc.bytes && sc.stored_bytes * 20 >= sc.bytes * 19) || (ratio > 0.95 && goal != Goal::Smallest);
    if hopeless {
        p.level = if tar || !can_skip { 1 } else { 0 };
        p.store_compressed = false;
        p.reason = format!(
            "Auto · {name}: {} of your data is already compressed, so it is {}.",
            util::human(sc.stored_bytes.max(sc.bytes - comp)),
            if p.level == 0 { "stored as it is" } else { "compressed fast" }
        );
        return p;
    }
    p.level = match goal {
        Goal::Fastest => 1,
        // strong gain from compression: Normal; weak gain: stay cheap
        Goal::Balanced => {
            if ratio > 0.8 {
                2
            } else {
                3
            }
        }
        Goal::Smallest => 5,
    };
    p.solid = has_solid
        && match goal {
            Goal::Fastest => false,
            Goal::Balanced => avg < (256 << 10) && sc.files > 20,
            Goal::Smallest => true,
        };
    if has_dict && p.level >= 3 {
        let cap = match goal {
            Goal::Smallest => 256 << 20,
            _ => 64 << 20,
        }
        .min(avail_mem.map(|m| m / 24).unwrap_or(64 << 20)); // 11x dict per thread, with room to spare
        let want = if goal == Goal::Smallest { comp } else { comp.min(16 << 20) };
        p.dict = dict_for(want, cap).to_string();
    }
    if sc.stored_bytes > 0 && can_skip {
        why.push(format!("{} of media and archives stored as they are", util::human(sc.stored_bytes)));
    }
    if sc.text_bytes * 2 > comp {
        why.push(format!("text compresses about {:.1}x", 1.0 / sc.text_ratio.unwrap_or(0.4).max(0.05)));
    } else {
        why.push(format!("data compresses about {:.1}x", 1.0 / ratio.max(0.05)));
    }
    let mut parts = vec![format!("level {}", p.level)];
    if !p.dict.is_empty() {
        parts.push(format!("{} dictionary", p.dict));
    }
    if p.solid {
        parts.push("solid".into());
    }
    p.reason = format!("Auto · {name}: {}; {}{}.", parts.join(", "), why.join(", "), if sc.partial { " (sampled)" } else { "" });
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sc(stored: u64, text: u64, other: u64, files: u64) -> Scan {
        Scan { files, bytes: stored + text + other, stored_bytes: stored, text_bytes: text, other_bytes: other, text_ratio: Some(0.25), other_ratio: Some(0.6), partial: false }
    }

    #[test]
    fn classes_by_name() {
        assert_eq!(classify("a.rs"), Class::Text);
        assert_eq!(classify("A.JPG"), Class::Stored);
        assert_eq!(classify("x.bin"), Class::Other);
        assert_eq!(classify("noext"), Class::Other);
    }

    #[test]
    fn goals_order_levels() {
        let s = sc(0, 200 << 20, 100 << 20, 5000);
        let f = plan(&s, Goal::Fastest, "7z", Some(16 << 30));
        let b = plan(&s, Goal::Balanced, "7z", Some(16 << 30));
        let m = plan(&s, Goal::Smallest, "7z", Some(16 << 30));
        assert!(f.level < b.level && b.level < m.level);
        assert!(!f.solid && b.solid && m.solid);
        assert_eq!(m.dict, "256 MB");
        assert_eq!(b.dict, "16 MB");
    }

    #[test]
    fn media_is_stored_and_said() {
        let p = plan(&sc(900 << 20, 50 << 20, 0, 400), Goal::Balanced, "7z", None);
        assert!(p.store_compressed && p.level >= 2);
        assert!(p.reason.contains("stored as they are"), "{}", p.reason);
        assert!(!plan(&sc(900 << 20, 50 << 20, 0, 400), Goal::Balanced, "tar.gz", None).store_compressed);
    }

    #[test]
    fn all_media_means_store() {
        let p = plan(&sc(2 << 30, 1 << 20, 0, 300), Goal::Smallest, "zip", None);
        assert_eq!(p.level, 0);
        let t = plan(&sc(2 << 30, 0, 0, 300), Goal::Fastest, "tar.zst", None);
        assert_eq!(t.level, 1);
    }

    #[test]
    fn incompressible_other_is_cheap_unless_smallest() {
        let mut s = sc(0, 0, 500 << 20, 10);
        s.other_ratio = Some(0.99);
        assert_eq!(plan(&s, Goal::Balanced, "7z", None).level, 0);
        assert_eq!(plan(&s, Goal::Smallest, "7z", None).level, 5);
    }

    #[test]
    fn dictionary_follows_memory_and_format() {
        let s = sc(0, 1 << 30, 0, 100);
        assert_eq!(plan(&s, Goal::Smallest, "7z", Some(2 << 30)).dict, "64 MB"); // 2 GB / 24
        assert_eq!(plan(&s, Goal::Smallest, "zip", None).dict, "");
        assert!(!plan(&s, Goal::Smallest, "zip", None).solid);
        assert!(plan(&s, Goal::Smallest, "rar", None).solid);
    }

    #[test]
    fn small_jobs_skip_the_probe_logic() {
        let p = plan(&sc(0, 1 << 20, 0, 3), Goal::Balanced, "7z", None);
        assert_eq!(p.level, 3);
    }

    #[test]
    fn scan_measures_real_files() {
        let d = std::env::temp_dir().join(format!("koffer-auto-{}", std::process::id()));
        std::fs::create_dir_all(d.join("sub")).unwrap();
        std::fs::write(d.join("a.txt"), "hello world\n".repeat(20000)).unwrap();
        let mut noise = vec![0u8; 100_000];
        let mut x = 12345u32;
        for b in noise.iter_mut() {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            *b = (x >> 24) as u8;
        }
        std::fs::write(d.join("sub/blob.dat"), &noise).unwrap();
        std::fs::write(d.join("pic.jpg"), [1u8; 5000]).unwrap();
        let s = scan(&d, &[".".into()], &[]);
        assert_eq!(s.files, 3);
        assert_eq!(s.stored_bytes, 5000);
        assert!(s.text_ratio.unwrap() < 0.05, "{:?}", s.text_ratio);
        assert!(s.other_ratio.unwrap() > 0.95, "{:?}", s.other_ratio);
        std::fs::remove_dir_all(&d).ok();
    }
}

#[cfg(test)]
mod manual {
    /// `AUTO_DIR=/some/folder cargo test --release auto_report -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn auto_report() {
        let Ok(dir) = std::env::var("AUTO_DIR") else { return };
        for g in [super::Goal::Fastest, super::Goal::Balanced, super::Goal::Smallest] {
            let t = std::time::Instant::now();
            let sc = super::scan(std::path::Path::new(&dir), &[".".into()], &[]);
            let p = super::plan(&sc, g, "7z", super::util::available_memory());
            println!("{:?} {:?} {} ms -> level {} dict '{}' solid {} store {} | {}", g, sc.files, t.elapsed().as_millis(), p.level, p.dict, p.solid, p.store_compressed, p.reason);
        }
    }
}
