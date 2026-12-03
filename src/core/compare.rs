//! Compare an archive (or a folder inside it) with a folder or another archive.
//! Matches files by relative path; decides "changed" by size, then CRC32, then modification time.

use super::entry::{is_under, normalize};
use super::job::{Ctx, OpResult};
use super::ops::Opened;
use super::util;
use serde::Serialize;
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

pub enum Side {
    Archive(Box<Opened>, String), // archive + folder inside it ("" = root)
    Folder(PathBuf),
}

impl Side {
    pub fn label(&self) -> String {
        match self {
            Side::Archive(a, dir) if dir.is_empty() => a.path.display().to_string(),
            Side::Archive(a, dir) => format!("{}/{dir}", a.path.display()),
            Side::Folder(p) => p.display().to_string(),
        }
    }
}

struct Item {
    size: u64,
    crc: Option<u32>,
    mtime: Option<i64>,
    disk: Option<PathBuf>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Diff {
    pub name: String,
    /// "onlyLeft" | "onlyRight" | "changed" | "same"
    pub status: &'static str,
    pub left: String,
    pub right: String,
    pub reason: String,
}

fn items(side: &Side) -> BTreeMap<String, Item> {
    let mut out = BTreeMap::new();
    match side {
        Side::Archive(a, dir) => {
            let dir = normalize(dir);
            for e in a.index.entries.iter().filter(|e| !e.is_dir && is_under(&e.path, &dir) && e.path != dir) {
                let rel = if dir.is_empty() { e.path.clone() } else { e.path[dir.len() + 1..].to_string() };
                out.insert(rel, Item { size: e.size, crc: u32::from_str_radix(&e.crc, 16).ok(), mtime: e.mtime, disk: None });
            }
        }
        Side::Folder(root) => {
            fn walk(p: &Path, rel: &str, out: &mut BTreeMap<String, Item>) {
                let Ok(rd) = std::fs::read_dir(p) else { return };
                for e in rd.flatten() {
                    let n = e.file_name().to_string_lossy().to_string();
                    let r = if rel.is_empty() { n.clone() } else { format!("{rel}/{n}") };
                    let Ok(md) = std::fs::symlink_metadata(e.path()) else { continue };
                    if md.is_dir() {
                        walk(&e.path(), &r, out);
                    } else if md.is_file() {
                        out.insert(r, Item { size: md.len(), crc: None, mtime: util::mtime_of(&md), disk: Some(e.path()) });
                    }
                }
            }
            walk(root, "", &mut out);
        }
    }
    out
}

fn crc_of(ctx: &Ctx, p: &Path) -> OpResult<u32> {
    let mut f = std::fs::File::open(p)?;
    let mut h = crc32fast::Hasher::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        ctx.checkpoint()?;
        let n = f.read(&mut buf)?;
        if n == 0 {
            return Ok(h.finalize());
        }
        h.update(&buf[..n]);
    }
}

fn describe(i: &Item) -> String {
    format!("{} bytes", util::group(i.size))
}

pub fn compare(ctx: &Ctx, left: &Side, right: &Side) -> OpResult<Vec<Diff>> {
    let (l, r) = (items(left), items(right));
    let mut keys: Vec<&String> = l.keys().chain(r.keys()).collect();
    keys.sort();
    keys.dedup();
    let total = keys.len().max(1);
    let mut out = Vec::new();
    for (i, k) in keys.into_iter().enumerate() {
        ctx.checkpoint()?;
        ctx.progress((i * 100 / total) as u32, k);
        let d = match (l.get(k), r.get(k)) {
            (Some(a), None) => Diff { name: k.clone(), status: "onlyLeft", left: describe(a), right: String::new(), reason: String::new() },
            (None, Some(b)) => Diff { name: k.clone(), status: "onlyRight", left: String::new(), right: describe(b), reason: String::new() },
            (Some(a), Some(b)) => {
                let (status, reason) = if a.size != b.size {
                    ("changed", "size differs".to_string())
                } else {
                    // equal size: compare CRC32, computing it for folder files when the other side has one
                    let ca = match (a.crc, &a.disk, b.crc) {
                        (Some(c), _, _) => Some(c),
                        (None, Some(p), Some(_)) => Some(crc_of(ctx, p)?),
                        _ => None,
                    };
                    let cb = match (b.crc, &b.disk, ca) {
                        (Some(c), _, _) => Some(c),
                        (None, Some(p), Some(_)) => Some(crc_of(ctx, p)?),
                        _ => None,
                    };
                    match (ca, cb) {
                        (Some(x), Some(y)) if x != y => ("changed", "contents differ (CRC32)".to_string()),
                        (Some(_), Some(_)) => ("same", String::new()),
                        _ if a.mtime == b.mtime => ("same", "same size and date".to_string()),
                        _ => ("changed", "same size, date differs".to_string()),
                    }
                };
                Diff { name: k.clone(), status, left: describe(a), right: describe(b), reason }
            }
            (None, None) => unreachable!(),
        };
        out.push(d);
    }
    ctx.progress(100, "");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::job::Choice;
    use crate::core::ops::{self, AddSpec};
    use std::fs;

    #[test]
    fn archive_vs_folder_and_archive() {
        let d = util::new_temp_dir("compare");
        fs::create_dir_all(d.join("src/docs/sub")).unwrap();
        fs::write(d.join("src/docs/a.txt"), "alpha").unwrap();
        fs::write(d.join("src/docs/sub/b.txt"), "bravo").unwrap();
        fs::write(d.join("src/docs/c.txt"), "charlie").unwrap();
        let ctx = Ctx::silent(Choice::No);
        for (name, fmt) in [("x.7z", "7z"), ("x.tar.gz", "tar.gz")] {
            ops::add(&ctx, &AddSpec { archive: d.join(name).to_string_lossy().into(), format: fmt.into(), level: 3, base_dir: d.join("src").to_string_lossy().into(), items: vec!["docs".into()], ..Default::default() }).unwrap();
        }
        let arc = ops::open(&ctx, &d.join("x.7z")).unwrap();
        // identical copy on disk
        let same = compare(&ctx, &Side::Archive(Box::new(arc.clone()), "docs".into()), &Side::Folder(d.join("src/docs"))).unwrap();
        assert!(same.iter().all(|x| x.status == "same"), "{same:?}");
        // edit with the same size, edit size, remove one, add one
        fs::write(d.join("src/docs/a.txt"), "ALPHA").unwrap();
        fs::write(d.join("src/docs/sub/b.txt"), "bravo!").unwrap();
        fs::remove_file(d.join("src/docs/c.txt")).unwrap();
        fs::write(d.join("src/docs/new.txt"), "n").unwrap();
        let diff = compare(&ctx, &Side::Archive(Box::new(arc.clone()), "docs".into()), &Side::Folder(d.join("src/docs"))).unwrap();
        let st = |n: &str| diff.iter().find(|x| x.name == n).map(|x| x.status).unwrap_or("absent");
        assert_eq!(st("a.txt"), "changed", "same size but different CRC");
        assert_eq!(st("sub/b.txt"), "changed");
        assert_eq!(st("c.txt"), "onlyLeft");
        assert_eq!(st("new.txt"), "onlyRight");
        // 7z vs tar.gz of the same data: tar has no CRC, so size+date decide
        let tgz = ops::open(&ctx, &d.join("x.tar.gz")).unwrap();
        let both = compare(&ctx, &Side::Archive(Box::new(arc), String::new()), &Side::Archive(Box::new(tgz), String::new())).unwrap();
        assert!(both.iter().all(|x| x.status == "same"), "{both:?}");
    }
}
