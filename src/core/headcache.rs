//! Heads of the files in tar archives, kept in memory so previews of compressed tars do not
//! decode the archive from byte 0 on every click.
//!
//! Listing a tar.* already decodes the whole archive once; `tarfmt::list_with` hands each entry's
//! first bytes to a `Collector` on the way (no extra decoding). Previews then ask `get` first.
//! Text heads are `TEXT_HEAD` bytes, small images are kept whole; the memory is capped per archive
//! and in total, and the least recently used archives go first.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

/// How much of a file a text preview needs.
pub const TEXT_HEAD: u64 = 64 * 1024;
/// Images up to this size are kept whole (the preview shows them whole).
const IMAGE_MAX: u64 = 1024 * 1024;
/// Memory per archive, and for all archives together.
const PER_ARCHIVE: usize = 48 * 1024 * 1024;
const TOTAL: usize = 96 * 1024 * 1024;
/// Most files remembered per archive.
const MAX_FILES: usize = 20_000;

/// The kept bytes of a file and its full size.
type Head = (Arc<Vec<u8>>, u64);

#[derive(Default)]
pub struct Heads {
    map: HashMap<String, Head>,
    bytes: usize,
}

type Key = (std::path::PathBuf, u64, i64);
type Store = Mutex<Vec<(Key, Arc<Heads>)>>;

fn store() -> &'static Store {
    static S: OnceLock<Store> = OnceLock::new();
    S.get_or_init(Mutex::default)
}

fn key(path: &Path) -> Key {
    use std::os::unix::fs::MetadataExt;
    // nanosecond time: an archive rewritten within the same second must not match old heads
    let (len, mtime) = std::fs::metadata(path).map(|m| (m.len(), m.mtime() * 1_000_000_000 + m.mtime_nsec())).unwrap_or_else(|_| (super::memarc::len(path).unwrap_or(0), 0));
    (path.to_path_buf(), len, mtime)
}

fn is_image(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, e)| ["png", "jpg", "jpeg", "gif", "bmp", "webp", "svg", "ico"].contains(&e.to_ascii_lowercase().as_str()))
}

/// How many bytes of a file `name` of `size` bytes are worth keeping (0: none).
pub fn wanted(name: &str, size: u64) -> u64 {
    if size == 0 {
        0
    } else if is_image(name) {
        if size <= IMAGE_MAX { size } else { 0 }
    } else {
        size.min(TEXT_HEAD)
    }
}

/// Forgets the heads of an archive that is being replaced.
pub fn forget(path: &Path) {
    store().lock().unwrap().retain(|((p, _, _), _)| p != path);
}

/// Gathers heads while an archive is listed; `finish` publishes them.
pub struct Collector {
    heads: Heads,
}

impl Collector {
    pub fn new() -> Collector {
        Collector { heads: Heads::default() }
    }

    /// Bytes of the file `name` still to be handed over with `add`, or 0 when it is not wanted.
    pub fn want(&self, name: &str, size: u64) -> u64 {
        let n = wanted(name, size);
        if n == 0 || self.heads.map.len() >= MAX_FILES || self.heads.bytes + n as usize > PER_ARCHIVE { 0 } else { n }
    }

    pub fn add(&mut self, name: &str, data: Vec<u8>, size: u64) {
        self.heads.bytes += data.len();
        self.heads.map.insert(super::entry::normalize(name), (Arc::new(data), size));
    }

    pub fn finish(self, path: &Path) {
        let k = key(path);
        let mut s = store().lock().unwrap();
        s.retain(|(o, _)| *o != k);
        s.push((k, Arc::new(self.heads)));
        // least recently used first in the list: drop from the front while over budget
        while s.len() > 1 && s.iter().map(|(_, h)| h.bytes).sum::<usize>() > TOTAL {
            s.remove(0);
        }
    }
}

/// The first `limit` bytes of the file `name` (or all of it when smaller) and its whole size, if
/// they were kept. Only a complete answer is given.
pub fn get(path: &Path, name: &str, limit: u64) -> Option<(Vec<u8>, u64)> {
    let k = key(path);
    let mut s = store().lock().unwrap();
    let i = s.iter().position(|(o, _)| *o == k)?;
    let item = s.remove(i);
    let found = item.1.map.get(name).and_then(|(d, size)| {
        let need = (*size).min(limit) as usize;
        (d.len() >= need).then(|| (d[..need].to_vec(), *size))
    });
    s.push(item);
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_small_heads_and_answers_only_when_complete() {
        let p = std::env::temp_dir().join("koffer-headcache-test-nonexistent.tar");
        let mut c = Collector::new();
        assert_eq!(c.want("a.txt", 10), 10);
        assert_eq!(c.want("big.txt", 1 << 30), TEXT_HEAD);
        assert_eq!(c.want("huge.png", 1 << 30), 0, "big images are not kept");
        assert_eq!(c.want("empty", 0), 0);
        c.add("a.txt", b"hello".to_vec(), 5);
        c.add("img.png", vec![1; 100], 100);
        c.add("big.txt", vec![b'x'; TEXT_HEAD as usize], 1 << 30);
        c.finish(&p);
        assert_eq!(get(&p, "a.txt", 100), Some((b"hello".to_vec(), 5)));
        assert_eq!(get(&p, "big.txt", TEXT_HEAD).unwrap().0.len(), TEXT_HEAD as usize);
        assert!(get(&p, "big.txt", 1 << 30).is_none(), "whole file asked for: not complete");
        assert!(get(&p, "img.png", 100).is_some() && get(&p, "nope", 1).is_none());
    }
}
