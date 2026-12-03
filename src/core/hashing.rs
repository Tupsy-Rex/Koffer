//! Checksums: CRC32, SHA-256 and BLAKE3 in one streaming pass, plus sha256sum/b3sum-style
//! manifests that can be written and verified.

use super::job::{Ctx, OpError, OpResult};
use serde::{Deserialize, Serialize};
use sha2::Digest;
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Sums {
    pub name: String,
    pub size: u64,
    pub crc32: String,
    pub sha256: String,
    pub blake3: String,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Hashes one file. `done`/`total` drive the overall progress bar.
pub fn hash_file(ctx: &Ctx, path: &Path, name: &str, done: &mut u64, total: u64) -> OpResult<Sums> {
    let mut f = std::fs::File::open(path).map_err(|e| OpError::Failed(format!("{}: {e}", path.display())))?;
    let mut crc = crc32fast::Hasher::new();
    let mut sha = sha2::Sha256::new();
    let mut b3 = blake3::Hasher::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut size = 0u64;
    loop {
        ctx.checkpoint()?;
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        crc.update(&buf[..n]);
        sha.update(&buf[..n]);
        b3.update(&buf[..n]);
        size += n as u64;
        *done += n as u64;
        ctx.progress((*done * 100 / total.max(1)) as u32, name);
    }
    Ok(Sums {
        name: name.to_string(),
        size,
        crc32: format!("{:08X}", crc.finalize()),
        sha256: hex(&sha.finalize()),
        blake3: b3.finalize().to_hex().to_string(),
    })
}

/// Every regular file under `items` (relative to `root`), sorted by path. Symlinks are skipped.
pub fn collect_files(root: &Path, items: &[String]) -> Vec<(String, PathBuf, u64)> {
    fn walk(p: &Path, rel: &str, out: &mut Vec<(String, PathBuf, u64)>) {
        let Ok(md) = std::fs::symlink_metadata(p) else { return };
        if md.is_dir() {
            if let Ok(rd) = std::fs::read_dir(p) {
                for e in rd.flatten() {
                    let n = e.file_name().to_string_lossy().to_string();
                    walk(&e.path(), &format!("{rel}/{n}"), out);
                }
            }
        } else if md.is_file() {
            out.push((rel.to_string(), p.to_path_buf(), md.len()));
        }
    }
    let mut out = Vec::new();
    for it in items {
        walk(&root.join(it), it.trim_matches('/'), &mut out);
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

pub fn hash_tree(ctx: &Ctx, root: &Path, items: &[String]) -> OpResult<Vec<Sums>> {
    let files = collect_files(root, items);
    let total: u64 = files.iter().map(|f| f.2).sum();
    let mut done = 0u64;
    files.iter().map(|(rel, path, _)| hash_file(ctx, path, rel, &mut done, total)).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Algo {
    Sha256,
    Blake3,
}

impl Algo {
    /// From a manifest file name: *.b3 / *.blake3 / B3SUMS -> BLAKE3, otherwise SHA-256.
    pub fn for_manifest(path: &Path) -> Algo {
        let n = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        if n.ends_with(".b3") || n.ends_with(".blake3") || n.starts_with("b3sums") {
            Algo::Blake3
        } else {
            Algo::Sha256
        }
    }
}

/// `<hash>  <path>` lines, the format of sha256sum and b3sum.
pub fn manifest(sums: &[Sums], algo: Algo) -> String {
    sums.iter()
        .map(|s| format!("{}  {}\n", if algo == Algo::Sha256 { &s.sha256 } else { &s.blake3 }, s.name))
        .collect()
}

/// Parses `<hash>  <path>` and `<hash> *<path>` lines; ignores blanks and comments.
pub fn parse_manifest(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#') && !l.starts_with(';'))
        .filter_map(|l| {
            let (h, rest) = l.split_once(' ')?;
            let path = rest.strip_prefix(' ').or_else(|| rest.strip_prefix('*')).unwrap_or(rest);
            Some((h.trim().to_lowercase(), path.to_string()))
        })
        .collect()
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Check {
    pub name: String,
    pub status: &'static str, // "ok" | "mismatch" | "missing"
}

/// Verifies files listed in a manifest, relative to the manifest's folder.
pub fn verify(ctx: &Ctx, manifest_path: &Path) -> OpResult<Vec<Check>> {
    let text = std::fs::read_to_string(manifest_path)?;
    let algo = Algo::for_manifest(manifest_path);
    let base = manifest_path.parent().unwrap_or(Path::new("."));
    let lines = parse_manifest(&text);
    if lines.is_empty() {
        return Err(OpError::Failed("No checksums found in this file.".into()));
    }
    let total: u64 = lines.iter().filter_map(|(_, p)| std::fs::metadata(base.join(p)).ok()).map(|m| m.len()).sum();
    let mut done = 0;
    let mut out = Vec::new();
    for (want, rel) in lines {
        let p = base.join(&rel);
        if !p.is_file() {
            out.push(Check { name: rel, status: "missing" });
            continue;
        }
        let s = hash_file(ctx, &p, &rel, &mut done, total)?;
        let got = if algo == Algo::Sha256 { s.sha256 } else { s.blake3 };
        out.push(Check { name: rel, status: if got == want { "ok" } else { "mismatch" } });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::job::Choice;
    use crate::core::util;

    #[test]
    fn known_vectors_and_manifest_roundtrip() {
        let d = util::new_temp_dir("hash");
        std::fs::create_dir_all(d.join("sub")).unwrap();
        std::fs::write(d.join("abc.txt"), "abc").unwrap();
        std::fs::write(d.join("sub/empty"), "").unwrap();
        let ctx = Ctx::silent(Choice::No);
        let sums = hash_tree(&ctx, &d, &["abc.txt".into(), "sub".into()]).unwrap();
        assert_eq!(sums.len(), 2);
        let abc = &sums[0];
        assert_eq!(abc.name, "abc.txt");
        assert_eq!(abc.crc32, "352441C2");
        assert_eq!(abc.sha256, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(abc.blake3, "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85");
        assert_eq!(sums[1].name, "sub/empty");
        // write + verify both manifest kinds, then tamper
        for (file, algo) in [("SHA256SUMS", Algo::Sha256), ("files.b3", Algo::Blake3)] {
            std::fs::write(d.join(file), manifest(&sums, algo)).unwrap();
            assert_eq!(Algo::for_manifest(&d.join(file)), algo);
            let res = verify(&ctx, &d.join(file)).unwrap();
            assert!(res.iter().all(|c| c.status == "ok"), "{file}: {res:?}");
        }
        std::fs::write(d.join("abc.txt"), "abd").unwrap();
        std::fs::remove_file(d.join("sub/empty")).unwrap();
        let res = verify(&ctx, &d.join("SHA256SUMS")).unwrap();
        assert_eq!(res[0].status, "mismatch");
        assert_eq!(res[1].status, "missing");
        // sha256sum's binary-mode marker
        assert_eq!(parse_manifest("ab *x y.bin\n# c\n"), vec![("ab".into(), "x y.bin".into())]);
    }
}
