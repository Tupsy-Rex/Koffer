//! Small shared helpers: formatting, executable lookup, names, wildcards, temp dirs.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;

/// 3000000 -> "3,000,000"
pub fn group(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Human readable size, e.g. "2.86 MB".
pub fn human(n: u64) -> String {
    const UNITS: [&str; 5] = ["bytes", "KB", "MB", "GB", "TB"];
    if n < 1024 {
        return format!("{} bytes", group(n));
    }
    let mut v = n as f64;
    let mut u = 0;
    while v >= 1024.0 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if v < 10.0 {
        format!("{:.2} {}", v, UNITS[u])
    } else {
        format!("{:.1} {}", v, UNITS[u])
    }
}

/// Unix seconds -> local "YYYY-MM-DD HH:MM".
pub fn fmt_time(secs: Option<i64>) -> String {
    use chrono::{Local, TimeZone};
    match secs.and_then(|s| Local.timestamp_opt(s, 0).single()) {
        Some(dt) => dt.format("%Y-%m-%d %H:%M").to_string(),
        None => String::new(),
    }
}

pub fn fmt_time_long(secs: Option<i64>) -> String {
    use chrono::{Local, TimeZone};
    match secs.and_then(|s| Local.timestamp_opt(s, 0).single()) {
        Some(dt) => dt.format("%Y-%m-%d %H:%M:%S").to_string(),
        None => String::new(),
    }
}

pub fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let p = dir.join(name);
        if let Ok(md) = std::fs::metadata(&p) {
            use std::os::unix::fs::PermissionsExt;
            if md.is_file() && md.permissions().mode() & 0o111 != 0 {
                return Some(p);
            }
        }
    }
    None
}

pub fn seven_zip() -> Option<&'static Path> {
    static P: OnceLock<Option<PathBuf>> = OnceLock::new();
    P.get_or_init(|| ["7z", "7zz", "7za"].iter().find_map(|n| which(n))).as_deref()
}

pub fn rar() -> Option<&'static Path> {
    static P: OnceLock<Option<PathBuf>> = OnceLock::new();
    P.get_or_init(|| which("rar")).as_deref()
}

const COMPOUND: &[&str] = &[
    ".tar.gz", ".tar.bz2", ".tar.xz", ".tar.zst", ".tar.lz4", ".tar.lzma", ".tar.lz", ".tar.z",
];
const SIMPLE: &[&str] = &[
    ".tgz", ".tbz2", ".tbz", ".txz", ".tzst", ".7z", ".zip", ".rar", ".tar", ".gz", ".bz2", ".xz", ".zst",
    ".cab", ".iso", ".jar", ".wim", ".cpio", ".arj", ".lzh", ".lha", ".z", ".lzma", ".001", ".apk", ".war",
    ".xpi", ".deb", ".rpm", ".dmg", ".vhd", ".squashfs",
];

/// "photos.tar.gz" -> "photos", "a.part1.rar" -> "a", "b.7z.001" -> "b".
pub fn strip_archive_ext(name: &str) -> String {
    let lower = name.to_lowercase();
    // multi-volume RAR: name.partN.rar
    if lower.ends_with(".rar") {
        if let Some(pos) = lower[..lower.len() - 4].rfind(".part") {
            let num = &lower[pos + 5..lower.len() - 4];
            if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()) && pos > 0 {
                return name[..pos].to_string();
            }
        }
    }
    // name.7z.001 / name.zip.001
    if lower.len() > 4 && lower.as_bytes()[lower.len() - 4] == b'.' && lower[lower.len() - 3..].chars().all(|c| c.is_ascii_digit()) {
        let rest = &name[..name.len() - 4];
        let rl = rest.to_lowercase();
        for e in [".7z", ".zip", ".tar"] {
            if rl.ends_with(e) && rest.len() > e.len() {
                return rest[..rest.len() - e.len()].to_string();
            }
        }
    }
    for e in COMPOUND.iter().chain(SIMPLE.iter()) {
        if lower.ends_with(e) && name.len() > e.len() {
            return name[..name.len() - e.len()].to_string();
        }
    }
    name.to_string()
}

/// True if the file name has an extension we open as an archive on double-click.
pub fn looks_like_archive(name: &str) -> bool {
    let lower = name.to_lowercase();
    if COMPOUND.iter().any(|e| lower.ends_with(e)) {
        return true;
    }
    if lower.ends_with(".rar") || lower.ends_with(".r00") {
        return true;
    }
    if lower.len() > 4 && lower.ends_with(".001") {
        return true;
    }
    const OPEN: &[&str] = &[
        ".tgz", ".tbz2", ".tbz", ".txz", ".tzst", ".7z", ".zip", ".tar", ".gz", ".bz2", ".xz", ".zst", ".cab",
        ".iso", ".jar", ".wim", ".cpio", ".arj", ".lzh", ".lha", ".z", ".lzma", ".apk", ".war", ".xpi", ".deb",
        ".rpm", ".squashfs",
    ];
    OPEN.iter().any(|e| lower.ends_with(e))
}

/// "dir/name.ext" -> "dir/name(1).ext" when the path already exists.
pub fn unique_path(p: &Path) -> PathBuf {
    if std::fs::symlink_metadata(p).is_err() {
        return p.to_path_buf();
    }
    let dir = p.parent().unwrap_or(Path::new("."));
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let is_dir = p.is_dir();
    let (stem, ext) = match name.rfind('.') {
        Some(d) if d > 0 && !is_dir => (name[..d].to_string(), name[d..].to_string()),
        _ => (name.clone(), String::new()),
    };
    for i in 1.. {
        let cand = dir.join(format!("{stem}({i}){ext}"));
        if std::fs::symlink_metadata(&cand).is_err() {
            return cand;
        }
    }
    unreachable!()
}

/// Case-insensitive wildcard match with `*` and `?`. "*.*" matches everything.
pub fn wildcard(mask: &str, name: &str) -> bool {
    let mask = if mask == "*.*" { "*" } else { mask };
    let m: Vec<char> = mask.to_lowercase().chars().collect();
    let n: Vec<char> = name.to_lowercase().chars().collect();
    let (mut mi, mut ni) = (0usize, 0usize);
    let (mut star, mut mark) = (None::<usize>, 0usize);
    while ni < n.len() {
        if mi < m.len() && (m[mi] == '?' || m[mi] == n[ni]) {
            mi += 1;
            ni += 1;
        } else if mi < m.len() && m[mi] == '*' {
            star = Some(mi);
            mi += 1;
            mark = ni;
        } else if let Some(s) = star {
            mi = s + 1;
            mark += 1;
            ni = mark;
        } else {
            return false;
        }
    }
    while mi < m.len() && m[mi] == '*' {
        mi += 1;
    }
    mi == m.len()
}

pub fn any_wildcard(masks: &[String], name: &str) -> bool {
    masks.iter().any(|m| wildcard(m, name))
}

/// "*.txt; *.log\n*.tmp" -> ["*.txt", "*.log", "*.tmp"]
pub fn split_masks(s: &str) -> Vec<String> {
    s.split(|c| c == ';' || c == '\n' || c == ',')
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect()
}

/// "700M", "4092M - FAT32", "1,457,664", "100k" -> bytes (decimal units, like WinRAR presets).
pub fn parse_volume(s: &str) -> u64 {
    let s = s.trim();
    let num: String = s.chars().take_while(|c| c.is_ascii_digit() || *c == ',' || *c == '.').filter(|c| *c != ',').collect();
    let rest = s[s.chars().take_while(|c| c.is_ascii_digit() || *c == ',' || *c == '.').map(|c| c.len_utf8()).sum::<usize>()..].trim_start();
    let v: f64 = num.parse().unwrap_or(0.0);
    let mul = match rest.chars().next().map(|c| c.to_ascii_lowercase()) {
        Some('k') => 1000.0,
        Some('m') => 1_000_000.0,
        Some('g') => 1_000_000_000.0,
        _ => 1.0,
    };
    (v * mul) as u64
}

pub fn temp_root() -> &'static Path {
    static P: OnceLock<PathBuf> = OnceLock::new();
    P.get_or_init(|| {
        let base = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let p = base.join(format!("qrar-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&p);
        p
    })
}

pub fn new_temp_dir(tag: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let p = temp_root().join(format!("{tag}-{}", N.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::create_dir_all(&p);
    p
}

pub fn cleanup_temp() {
    if let Some(p) = Some(temp_root()) {
        let _ = std::fs::remove_dir_all(p);
    }
}

pub fn file_name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.to_string_lossy().to_string())
}

pub fn mtime_of(md: &std::fs::Metadata) -> Option<i64> {
    use std::os::unix::fs::MetadataExt;
    Some(md.mtime())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grouping() {
        assert_eq!(group(0), "0");
        assert_eq!(group(999), "999");
        assert_eq!(group(1000), "1,000");
        assert_eq!(group(3000000), "3,000,000");
    }
    #[test]
    fn strip() {
        assert_eq!(strip_archive_ext("a.tar.gz"), "a");
        assert_eq!(strip_archive_ext("a.part01.rar"), "a");
        assert_eq!(strip_archive_ext("b.7z.001"), "b");
        assert_eq!(strip_archive_ext("c.zip"), "c");
        assert_eq!(strip_archive_ext("noext"), "noext");
    }
    #[test]
    fn wild() {
        assert!(wildcard("*.txt", "A.TXT"));
        assert!(wildcard("*.*", "noext"));
        assert!(wildcard("a?c*", "abcdef"));
        assert!(!wildcard("*.txt", "a.txt.bak"));
    }
    #[test]
    fn volume() {
        assert_eq!(parse_volume("700M - CD"), 700_000_000);
        assert_eq!(parse_volume("1,457,664"), 1_457_664);
        assert_eq!(parse_volume("100k"), 100_000);
    }
}
