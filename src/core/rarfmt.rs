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
    let result = (|| -> OpResult<()> {
        let opts = Options {
            method: method_for(spec.level),
            solid: spec.solid,
            password: spec.password.clone(),
            encrypt_headers: spec.encrypt_names && spec.password.is_some(),
        };
        let mut w = Writer::with_options(BufWriter::new(File::create(&tmp)?), opts).map_err(|e| err(&spec.archive, e))?;
        let mut done = 0u64;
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
                w.add_symlink(&d.name, &target.to_string_lossy(), &entry).map_err(|e| err(&d.path, e))?;
            } else if d.md.is_dir() {
                w.add_dir(&d.name, &entry).map_err(|e| err(&d.path, e))?;
            } else if d.md.is_file() {
                match File::open(&d.path) {
                    Ok(f) => w.add_file_reader(&d.name, f, &entry).map_err(|e| err(&d.path, e))?,
                    Err(x) => {
                        ctx.msg(format!("Cannot open {}: {x}", d.path.display()));
                        continue;
                    }
                }
                done += d.md.len();
                ctx.progress_bytes(done, total, &d.name);
            }
        }
        w.finish().map_err(|e| err(&spec.archive, e))?;
        Ok(())
    })();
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
