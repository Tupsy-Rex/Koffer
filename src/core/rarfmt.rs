//! Creates new RAR5 archives with the built-in Rawr writer, so the proprietary `rar` tool is not
//! needed. Only new archives: adding to, deleting from or renaming inside an existing RAR still
//! needs `rar`.

use super::entry::normalize;
use super::job::{Ctx, OpError, OpResult};
use super::tarfmt::{walk, DiskItem};
use super::util;
use rawr::{Entry, Method, Options, Writer};
use std::fs::File;
use std::io::BufWriter;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub struct WriteSpec {
    pub archive: PathBuf,
    /// 0 store .. 5 best
    pub level: usize,
    pub solid: bool,
    pub password: Option<String>,
    pub encrypt_names: bool,
    pub base_dir: PathBuf,
    pub items: Vec<String>,
    pub prefix: String,
    pub excludes: Vec<String>,
}

fn err(path: &Path, e: impl std::fmt::Display) -> OpError {
    OpError::Failed(format!("{}: {e}", path.display()))
}

fn fail(path: &Path, e: rawr::Error) -> OpError {
    match e {
        rawr::Error::Cancelled => OpError::Cancelled,
        e => err(path, e),
    }
}

/// Watches the writer's counters while it works: feeds the speed meter and passes pause / cancel
/// on, so a single big file no longer looks frozen and Cancel is quick. Stops when dropped.
struct Ticker<'a> {
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::ScopedJoinHandle<'a, ()>>,
}

impl<'a> Ticker<'a> {
    fn start<'s>(scope: &'a std::thread::Scope<'a, 's>, ctx: &'s Ctx, p: Arc<rawr::Progress>, total: u64) -> Ticker<'a>
    where
        's: 'a,
    {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let handle = scope.spawn(move || {
            let mut was_paused = false;
            while !flag.load(Ordering::Relaxed) {
                if ctx.cancelled() {
                    p.request_cancel();
                }
                let paused = ctx.paused.load(Ordering::Relaxed);
                if paused != was_paused {
                    if paused {
                        p.request_pause();
                    } else {
                        p.resume();
                        ctx.meter.reset(); // the pause does not count as slow progress
                    }
                    was_paused = paused;
                }
                if !paused {
                    let done = p.done.load(Ordering::Relaxed).min(total);
                    ctx.progress_bytes(done, total, &p.current_file());
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        });
        Ticker { stop, handle: Some(handle) }
    }
}

impl Drop for Ticker<'_> {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn method_for(level: usize) -> Method {
    match level {
        0 => Method::Store,
        1 => Method::Fast,
        2 | 3 => Method::Normal,
        _ => Method::Best,
    }
}

pub fn write(ctx: &Ctx, spec: &WriteSpec) -> OpResult<()> {
    if spec.archive.exists() {
        return Err(OpError::Failed(
            "Changing an existing RAR archive needs the 'rar' command line tool, which is not installed.".into(),
        ));
    }
    let prefix = normalize(&spec.prefix);
    let mut disk: Vec<DiskItem> = Vec::new();
    for item in &spec.items {
        let rel = normalize(item);
        let name = if prefix.is_empty() { rel.clone() } else { format!("{prefix}/{rel}") };
        walk(ctx, &spec.base_dir.join(item), name, &rel, &spec.excludes, &mut disk)?;
    }
    let total: u64 = disk.iter().filter(|d| d.md.is_file()).map(|d| d.md.len()).sum::<u64>().max(1);

    let dir = spec.archive.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".{}.koffer-{}.tmp", util::file_name_of(&spec.archive), std::process::id()));
    util::register_temp(&tmp);
    let prog = rawr::Progress::new();
    let result = std::thread::scope(|scope| -> OpResult<()> {
        let _ticker = Ticker::start(scope, ctx, prog.clone(), total);
        let opts = Options {
            progress: Some(prog.clone()),
            method: method_for(spec.level),
            solid: spec.solid,
            password: spec.password.clone(),
            encrypt_headers: spec.encrypt_names && spec.password.is_some(),
        };
        let mut w = Writer::with_options(BufWriter::new(File::create(&tmp)?), opts).map_err(|e| fail(&spec.archive, e))?;
        for d in &disk {
            ctx.checkpoint()?;
            let entry = Entry {
                mtime: Some(d.md.mtime()),
                mode: Some(d.md.mode()),
                mtime_ns: d.md.mtime_nsec() as u32,
                uid: Some(d.md.uid() as u64),
                gid: Some(d.md.gid() as u64),
                ..Entry::default()
            };
            if d.md.file_type().is_symlink() {
                let target = std::fs::read_link(&d.path)?;
                w.add_symlink(&d.name, &target.to_string_lossy(), &entry).map_err(|e| fail(&d.path, e))?;
            } else if d.md.is_dir() {
                w.add_dir(&d.name, &entry).map_err(|e| fail(&d.path, e))?;
            } else if d.md.is_file() {
                match File::open(&d.path) {
                    Ok(f) => w.add_file_reader(&d.name, f, &entry).map_err(|e| fail(&d.path, e))?,
                    Err(x) => {
                        ctx.msg(format!("Cannot open {}: {x}", d.path.display()));
                        continue;
                    }
                }
            }
        }
        w.finish().map_err(|e| fail(&spec.archive, e))?;
        Ok(())
    });
    let outcome = match result {
        Ok(()) => std::fs::rename(&tmp, &spec.archive).map_err(OpError::from),
        Err(e) => Err(e),
    };
    if outcome.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    util::unregister_temp(&tmp);
    outcome?;
    ctx.progress(100, "");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::job::Choice;
    use std::sync::Mutex;

    /// One big file: progress arrives while it is compressed, not only after it.
    #[test]
    fn one_big_file_reports_progress_inside_the_file() {
        let dir = std::env::temp_dir().join(format!("koffer-rarprog-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // mixed data so compressing takes a moment
        let mut x = 0x2545F491u32;
        let data: Vec<u8> = (0..48 << 20)
            .map(|i: u32| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                if i % 7 < 3 { (x >> 24) as u8 } else { (i >> 10) as u8 }
            })
            .collect();
        std::fs::write(dir.join("big.bin"), &data).unwrap();
        let seen: Arc<Mutex<Vec<u32>>> = Arc::default();
        let s = seen.clone();
        let ctx = Ctx::new(
            Box::new(move |pct, _| s.lock().unwrap().push(pct)),
            Box::new(|_, _| None),
            Box::new(|_| (Choice::Yes, None)),
        );
        let spec = WriteSpec {
            archive: dir.join("out.rar"),
            level: 3,
            solid: false,
            password: None,
            encrypt_names: false,
            base_dir: dir.clone(),
            items: vec!["big.bin".into()],
            prefix: String::new(),
            excludes: vec![],
        };
        write(&ctx, &spec).unwrap();
        let v = seen.lock().unwrap().clone();
        let _ = std::fs::remove_dir_all(&dir);
        let mid = v.iter().filter(|&&p| p > 0 && p < 100).count();
        assert!(mid >= 2, "progress inside the file: {v:?}");
        assert!(v.windows(2).all(|w| w[0] <= w[1]), "never goes back: {v:?}");
    }

    #[test]
    fn cancel_stops_a_big_file_quickly() {
        let dir = std::env::temp_dir().join(format!("koffer-rarcancel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("big.bin"), vec![7u8; 64 << 20]).unwrap();
        let ctx = Ctx::silent(Choice::Yes);
        ctx.cancel.store(true, Ordering::Relaxed);
        let spec = WriteSpec {
            archive: dir.join("out.rar"),
            level: 5,
            solid: false,
            password: None,
            encrypt_names: false,
            base_dir: dir.clone(),
            items: vec!["big.bin".into()],
            prefix: String::new(),
            excludes: vec![],
        };
        let r = write(&ctx, &spec);
        let left = dir.join("out.rar").exists();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(matches!(r, Err(OpError::Cancelled)), "{r:?}");
        assert!(!left);
    }
}
