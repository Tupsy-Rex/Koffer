//! Archives that live in memory: an archive inside an archive (`backup.zip/photos.tar.zst`) is
//! read from the outer one into memory and opened under a made-up path that does not exist on
//! disk. The built-in ZIP and tar readers open such paths from memory; anything that needs a real
//! file (7-Zip, changing the archive) first writes it out with `materialize`.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufReader, Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Inner archives up to this size are held in memory; larger ones are extracted to a temporary file.
pub const MAX_BYTES: u64 = 256 * 1024 * 1024;

/// An archive just registered is still being opened and not yet shown anywhere: `retain` keeps it
/// this long even when nothing refers to it.
const GRACE: Duration = Duration::from_secs(30);

type Registry = HashMap<PathBuf, (Arc<Vec<u8>>, Instant)>;

fn registry() -> &'static Mutex<Registry> {
    static R: OnceLock<Mutex<Registry>> = OnceLock::new();
    R.get_or_init(Mutex::default)
}

/// A new path for an in-memory archive called `name`. Nothing is created on disk.
pub fn virtual_path(name: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    super::util::temp_root().join(format!("mem-{}", N.fetch_add(1, Ordering::Relaxed))).join(name)
}

pub fn register(path: &Path, data: Vec<u8>) {
    super::headcache::forget(path);
    registry().lock().unwrap().insert(path.to_path_buf(), (Arc::new(data), Instant::now()));
}

/// The bytes of an in-memory archive, unless it was written to disk meanwhile.
fn bytes(path: &Path) -> Option<Arc<Vec<u8>>> {
    let data = registry().lock().unwrap().get(path).map(|(d, _)| d.clone())?;
    (!path.exists()).then_some(data)
}

/// Size of an archive file, on disk or in memory.
pub fn len(path: &Path) -> Option<u64> {
    match bytes(path) {
        Some(b) => Some(b.len() as u64),
        None => std::fs::metadata(path).ok().map(|m| m.len()),
    }
}

/// Writes an in-memory archive to its path, for tools that need a real file. No-op otherwise.
pub fn materialize(path: &Path) -> io::Result<()> {
    if let Some(b) = bytes(path) {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, b.as_slice())?;
    }
    Ok(())
}

/// Drops every in-memory archive not in `keep` (except ones still being opened), with the copies
/// written to disk for them.
pub fn retain(keep: &[&Path]) {
    retain_older_than(keep, GRACE);
}

fn retain_older_than(keep: &[&Path], grace: Duration) {
    let mut r = registry().lock().unwrap();
    let gone: Vec<PathBuf> = r.iter().filter(|(p, (_, at))| !keep.contains(&p.as_path()) && at.elapsed() >= grace).map(|(p, _)| p.clone()).collect();
    for p in gone {
        r.remove(&p);
        if let Some(dir) = p.parent() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

/// A readable, seekable archive file: on disk or in memory.
pub enum Source {
    File(BufReader<File>),
    Memory(Cursor<SharedBytes>),
}

/// Bytes shared with the registry (not copied per reader).
pub struct SharedBytes(Arc<Vec<u8>>);

impl AsRef<[u8]> for SharedBytes {
    fn as_ref(&self) -> &[u8] {
        self.0.as_slice()
    }
}

pub fn open(path: &Path) -> io::Result<Source> {
    match bytes(path) {
        Some(b) => Ok(Source::Memory(Cursor::new(SharedBytes(b)))),
        None => Ok(Source::File(BufReader::with_capacity(1 << 16, File::open(path)?))),
    }
}

impl Read for Source {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Source::File(f) => f.read(buf),
            Source::Memory(c) => c.read(buf),
        }
    }
}

impl Seek for Source {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        match self {
            Source::File(f) => f.seek(pos),
            Source::Memory(c) => c.seek(pos),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refs(v: &[PathBuf]) -> Vec<&Path> {
        v.iter().map(PathBuf::as_path).collect()
    }

    #[test]
    fn memory_archives_read_like_files_and_go_away() {
        let p = virtual_path("x.bin");
        register(&p, b"hello world".to_vec());
        assert!(bytes(&p).is_some() && !p.exists());
        assert_eq!(len(&p), Some(11));
        let mut s = open(&p).unwrap();
        s.seek(SeekFrom::Start(6)).unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        assert_eq!(out, "world");
        materialize(&p).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"hello world");
        assert!(bytes(&p).is_none(), "once on disk, the file is used");
        // other tests run at the same time: never drop their archives
        let others = || -> Vec<PathBuf> { registry().lock().unwrap().keys().filter(|k| **k != p).cloned().collect() };
        let keep = |with_p: bool| -> Vec<PathBuf> { others().into_iter().chain(with_p.then(|| p.clone())).collect() };
        let k = keep(false);
        retain(&refs(&k));
        assert!(p.exists(), "just opened: kept for a while even when nothing shows it yet");
        std::thread::sleep(Duration::from_millis(60));
        let k = keep(true);
        retain_older_than(&refs(&k), Duration::from_millis(50));
        assert!(p.exists(), "still shown somewhere: kept");
        let k = keep(false);
        retain_older_than(&refs(&k), Duration::from_millis(50));
        assert!(!p.exists() && len(&p).is_none(), "dropping it removes the written copy too");
    }
}
