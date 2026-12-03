//! Mutation fuzzing on stable Rust (not coverage-guided): real archives and tool output are used
//! as seeds, corrupted many times, and fed to every parser. Properties checked:
//!
//! - nothing panics, whatever the input
//! - extracting a corrupted archive never writes outside the destination folder
//! - path normalization keeps its invariants
//!
//! Iterations per target: KOFFER_FUZZ_ITERS (default 300; CI uses the default).

use super::entry::{is_unsafe_raw, normalize, Index};
use super::job::{Choice, Ctx};
use super::ops::{self, AddSpec};
use super::{hashing, sevenzip, tarfmt, util, zipfmt};
use std::collections::BTreeSet;
use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { (self.next() % n as u64) as usize }
    }
}

fn iters() -> usize {
    std::env::var("KOFFER_FUZZ_ITERS").ok().and_then(|v| v.parse().ok()).unwrap_or(300)
}

const INTERESTING: [u8; 8] = [0x00, 0xFF, 0x7F, 0x80, 0x01, b'/', b'.', b'\\'];

/// Applies 1..8 random edits: bit flips, interesting bytes, inserts, deletes, duplicates, truncation.
fn mutate(rng: &mut Rng, data: &mut Vec<u8>) {
    for _ in 0..1 + rng.below(8) {
        let len = data.len();
        match rng.below(7) {
            0 if len > 0 => {
                let i = rng.below(len);
                data[i] ^= 1 << rng.below(8);
            }
            1 if len > 0 => {
                let i = rng.below(len);
                data[i] = INTERESTING[rng.below(INTERESTING.len())];
            }
            2 => {
                let at = rng.below(len + 1);
                let n = 1 + rng.below(16);
                let bytes: Vec<u8> = (0..n).map(|_| rng.next() as u8).collect();
                data.splice(at..at, bytes);
            }
            3 if len > 1 => {
                let at = rng.below(len);
                let n = 1 + rng.below((len - at).min(64));
                data.drain(at..at + n);
            }
            4 if len > 1 => {
                let at = rng.below(len);
                let n = 1 + rng.below((len - at).min(64));
                let chunk = data[at..at + n].to_vec();
                let to = rng.below(data.len() + 1);
                data.splice(to..to, chunk);
            }
            5 if len > 0 => data.truncate(rng.below(len)),
            _ => {
                // overwrite a little-endian 32-bit field with a large or tiny value (sizes, offsets)
                if len >= 4 {
                    let i = rng.below(len - 3);
                    let v: u32 = [0, 1, 0xFFFF_FFFF, 0x7FFF_FFFF, 0x10000][rng.below(5)];
                    data[i..i + 4].copy_from_slice(&v.to_le_bytes());
                }
            }
        }
    }
}

fn files_under(root: &Path) -> BTreeSet<PathBuf> {
    fn walk(p: &Path, out: &mut BTreeSet<PathBuf>) {
        if let Ok(rd) = fs::read_dir(p) {
            for e in rd.flatten() {
                let path = e.path();
                out.insert(path.clone());
                if fs::symlink_metadata(&path).map(|m| m.is_dir()).unwrap_or(false) {
                    walk(&path, out);
                }
            }
        }
    }
    let mut out = BTreeSet::new();
    walk(root, &mut out);
    out
}

/// Runs `f` and fails the test if it panics, reporting the input that caused it.
fn no_panic(what: &str, input: &[u8], f: impl FnOnce()) {
    if catch_unwind(AssertUnwindSafe(f)).is_err() {
        let saved = util::new_temp_dir("fuzz-crash").join("input.bin");
        let _ = fs::write(&saved, input);
        panic!("{what} panicked; input saved to {}", saved.display());
    }
}

fn seed_dir() -> PathBuf {
    let d = util::new_temp_dir("fuzz-seed");
    fs::create_dir_all(d.join("src/docs/sub")).unwrap();
    fs::write(d.join("src/docs/a.txt"), "alpha alpha alpha").unwrap();
    fs::write(d.join("src/docs/sub/b.md"), "bravo\n".repeat(20)).unwrap();
    fs::write(d.join("src/docs/c.bin"), (0..600u32).map(|i| (i * 7) as u8).collect::<Vec<u8>>()).unwrap();
    d
}

fn make(d: &Path, name: &str, fmt: &str) -> Vec<u8> {
    let ctx = Ctx::silent(Choice::No);
    ops::add(&ctx, &AddSpec { archive: d.join(name).to_string_lossy().into(), format: fmt.into(), level: 3, base_dir: d.join("src").to_string_lossy().into(), items: vec!["docs".into()], ..Default::default() }).unwrap();
    fs::read(d.join(name)).unwrap()
}

/// Corrupts `seed` repeatedly; lists, tests and extracts each variant with `reader`, and checks
/// that extraction stays inside the destination.
fn fuzz_archive(name: &str, seed: &[u8], rng_seed: u64, reader: &dyn Fn(&Ctx, &Path, &Path)) {
    let mut rng = Rng(rng_seed);
    let work = util::new_temp_dir(&format!("fuzz-{name}"));
    for i in 0..iters() {
        let mut data = seed.to_vec();
        mutate(&mut rng, &mut data);
        let case = work.join(format!("case{i}"));
        fs::create_dir_all(&case).unwrap();
        let file = case.join(name);
        fs::write(&file, &data).unwrap();
        let dest = case.join("dest");
        let before = files_under(&case);
        no_panic(name, &data, || reader(&Ctx::silent(Choice::No), &file, &dest));
        for p in files_under(&case).difference(&before) {
            assert!(p.starts_with(&dest), "{name}: case {i} wrote outside the destination: {}", p.display());
        }
        let _ = fs::remove_dir_all(&case);
    }
}

#[test]
fn fuzz_zip_reader() {
    let d = seed_dir();
    let seed = make(&d, "s.zip", "zip");
    fuzz_archive("x.zip", &seed, 0x5EED_0001, &|ctx, file, dest| {
        let _ = zipfmt::list(file);
        let _ = zipfmt::test(ctx, file, &[]);
        let _ = zipfmt::extract(ctx, file, dest, &[]);
        if let Ok((entries, _)) = zipfmt::list(file) {
            let _ = Index::new(entries);
        }
    });
}

#[test]
fn fuzz_tar_reader() {
    let d = seed_dir();
    for (name, fmt, s) in [("x.tar", "tar", 0x5EED_0002u64), ("x.tar.gz", "tar.gz", 0x5EED_0003)] {
        let seed = make(&d, &format!("s.{fmt}"), fmt);
        fuzz_archive(name, &seed, s, &|ctx, file, dest| {
            if let Ok(entries) = tarfmt::list(file) {
                let _ = Index::new(entries);
            }
            let _ = tarfmt::test(ctx, file, &[]);
            let _ = tarfmt::extract(ctx, file, dest, &[]);
        });
    }
}

#[test]
fn fuzz_zip_comment_writer() {
    let d = seed_dir();
    let seed = make(&d, "s.zip", "zip");
    let mut rng = Rng(0x5EED_0004);
    let work = util::new_temp_dir("fuzz-comment");
    for i in 0..iters() {
        let mut data = seed.clone();
        mutate(&mut rng, &mut data);
        let file = work.join(format!("c{i}.zip"));
        fs::write(&file, &data).unwrap();
        let comment: String = (0..rng.below(40)).map(|_| (b' ' + rng.below(95) as u8) as char).collect();
        no_panic("set_comment", &data, || {
            let _ = ops::set_comment(&Ctx::silent(Choice::No), &file, &comment);
        });
        let _ = fs::remove_file(&file);
    }
}

#[test]
fn fuzz_7z_listing_parser() {
    // real `7z l -slt` output as the seed
    let d = seed_dir();
    make(&d, "s.7z", "7z");
    let r = sevenzip::run(&Ctx::silent(Choice::No), util::seven_zip().unwrap(), &["l".into(), "-slt".into(), d.join("s.7z").to_string_lossy().to_string()], None).unwrap();
    let seed = r.text.into_bytes();
    let mut rng = Rng(0x5EED_0005);
    for _ in 0..iters() * 4 {
        let mut data = seed.clone();
        mutate(&mut rng, &mut data);
        no_panic("parse_listing", &data, || {
            let text = String::from_utf8_lossy(&data);
            let (entries, _) = sevenzip::parse_listing(&text);
            let idx = Index::new(entries);
            for e in &idx.entries {
                assert!(!e.path.is_empty() && !e.path.starts_with('/') && !e.path.ends_with('/') && !e.path.contains("//"), "bad index path {:?}", e.path);
            }
        });
    }
}

#[test]
fn fuzz_text_parsers_and_paths() {
    let mut rng = Rng(0x5EED_0006);
    let seed_manifest = b"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  dir/a b.txt\n# comment\nab *c.bin\n".to_vec();
    let seed_progress = b"  45% 12 - dir/sub/file.txt\x08\x08\x08Processing: 12.3%\r{\nline\n}".to_vec();
    let seed_path = b"../a/./b//c\\d/../e/".to_vec();
    for _ in 0..iters() * 10 {
        let mut m = seed_manifest.clone();
        mutate(&mut rng, &mut m);
        no_panic("parse_manifest", &m, || {
            let _ = hashing::parse_manifest(&String::from_utf8_lossy(&m));
        });
        let mut p = seed_progress.clone();
        mutate(&mut rng, &mut p);
        no_panic("progress/comment parsers", &p, || {
            let s = String::from_utf8_lossy(&p);
            for tok in s.split(['\x08', '\r', '\n']) {
                let _ = sevenzip::parse_progress_for_fuzz(tok);
            }
            let _ = sevenzip::unwrap_comment_for_fuzz(&s);
        });
        let mut raw = seed_path.clone();
        mutate(&mut rng, &mut raw);
        let raw = String::from_utf8_lossy(&raw).to_string();
        no_panic("normalize", raw.as_bytes(), || {
            let n = normalize(&raw);
            assert_eq!(normalize(&n), n, "normalize is idempotent for {raw:?}");
            assert!(!n.starts_with('/') && !n.ends_with('/') && !n.contains("//"), "{raw:?} -> {n:?}");
            if n.split('/').any(|c| c == "..") {
                assert!(is_unsafe_raw(&raw), "{raw:?} keeps '..' but is not flagged unsafe");
            }
        });
    }
}
