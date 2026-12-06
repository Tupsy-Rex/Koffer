//! Built-in ZIP reader (pure Rust): list, test and extract without starting 7-Zip, with
//! per-file progress. Encrypted entries and anything this reader cannot handle make the caller
//! fall back to 7-Zip (see `ops`).

use super::entry::{normalize, Entry, Props};
use super::job::{Ctx, OpError};
use super::util;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;

/// Why the built-in reader handed an operation back to 7-Zip.
#[derive(Debug)]
pub enum Fallback {
    Encrypted,
    Unsupported,
}

fn open(path: &Path) -> Result<zip::ZipArchive<super::memarc::Source>, Fallback> {
    let f = super::memarc::open(path).map_err(|_| Fallback::Unsupported)?;
    zip::ZipArchive::new(f).map_err(|_| Fallback::Unsupported)
}

fn to_unix(dt: zip::DateTime) -> Option<i64> {
    use chrono::{Local, NaiveDate, TimeZone};
    let d = NaiveDate::from_ymd_opt(dt.year() as i32, dt.month() as u32, dt.day() as u32)?;
    let ndt = d.and_hms_opt(dt.hour() as u32, dt.minute() as u32, dt.second() as u32)?;
    Local.from_local_datetime(&ndt).earliest().map(|t| t.timestamp())
}

fn mode_string(mode: u32, is_dir: bool, is_link: bool) -> String {
    let mut s = String::from(if is_dir { 'd' } else if is_link { 'l' } else { '-' });
    for (i, c) in "rwxrwxrwx".chars().enumerate() {
        s.push(if mode & (1 << (8 - i)) != 0 { c } else { '-' });
    }
    s
}

/// Lists a ZIP archive. Works for encrypted entries too (only metadata is read).
pub fn list(path: &Path) -> Result<(Vec<Entry>, Props), Fallback> {
    let mut ar = open(path)?;
    let mut out = Vec::with_capacity(ar.len());
    for i in 0..ar.len() {
        let f = ar.by_index_raw(i).map_err(|_| Fallback::Unsupported)?;
        let name = f.name().map_err(|_| Fallback::Unsupported)?.to_string();
        let mode = f.unix_mode();
        out.push(Entry {
            path: name,
            is_dir: f.is_dir(),
            size: f.size(),
            packed: Some(f.compressed_size()),
            mtime: f.last_modified().and_then(to_unix),
            crc: if f.is_dir() { String::new() } else { format!("{:08X}", f.crc32()) },
            method: f.compression().to_string(),
            attrs: mode.map(|m| mode_string(m, f.is_dir(), f.is_symlink())).unwrap_or_default(),
            encrypted: f.encrypted(),
            synthetic: false,
            unsafe_path: false, // set by Index::new from the raw name
        });
    }
    let props = Props {
        kind: "zip".into(),
        method: String::new(),
        comment: String::from_utf8_lossy(ar.comment()).trim().to_string(),
        physical_size: super::memarc::len(path),
        ..Default::default()
    };
    Ok((out, props))
}

fn selected(p: &str, sel: &[String]) -> bool {
    sel.is_empty() || sel.iter().any(|s| super::entry::is_under(p, s))
}

/// Reads (and optionally writes) every selected entry. ZIP's CRC32 is checked by the reader at
/// the end of each entry. Returns the number of entries with errors (also reported via ctx.msg).
fn walk(ctx: &Ctx, path: &Path, sel: &[String], dest: Option<&Path>) -> Result<usize, Result<OpError, Fallback>> {
    let mut ar = open(path).map_err(Err)?;
    // anything we cannot read ourselves goes to 7-Zip before a single byte is written
    let mut total = 0u64;
    for i in 0..ar.len() {
        let f = ar.by_index_raw(i).map_err(|_| Err(Fallback::Unsupported))?;
        let name = normalize(&f.name().map(|n| n.to_string()).unwrap_or_default());
        if !selected(&name, sel) {
            continue;
        }
        if f.encrypted() {
            return Err(Err(Fallback::Encrypted));
        }
        total += f.size();
    }
    let mut done = 0u64;
    let mut errors = 0;
    let mut buf = vec![0u8; 1 << 16];
    for i in 0..ar.len() {
        ctx.checkpoint().map_err(Ok)?;
        let mut f = match ar.by_index(i) {
            Ok(f) => f,
            Err(zip::result::ZipError::UnsupportedArchive(_)) => return Err(Err(Fallback::Unsupported)),
            Err(e) => {
                ctx.msg(format!("Entry {i}: {e}"));
                errors += 1;
                continue;
            }
        };
        let name = normalize(&f.name().map(|n| n.to_string()).unwrap_or_default());
        if name.is_empty() || !selected(&name, sel) {
            continue;
        }
        ctx.progress_bytes(done, total, &name);
        let target = match dest {
            None => None,
            Some(d) => match f.enclosed_name() {
                Some(rel) => Some(d.join(rel)),
                None => {
                    ctx.msg(format!("Skipped unsafe path: {name}"));
                    continue;
                }
            },
        };
        if f.is_dir() {
            if let Some(t) = &target {
                std::fs::create_dir_all(t).map_err(|e| Ok(e.into()))?;
            }
            continue;
        }
        if let Some(t) = &target {
            if let Some(parent) = t.parent() {
                std::fs::create_dir_all(parent).map_err(|e| Ok(e.into()))?;
            }
        }
        if f.is_symlink() {
            let mut link = String::new();
            if f.read_to_string(&mut link).is_err() {
                ctx.msg(format!("{name}: unreadable symbolic link"));
                errors += 1;
                continue;
            }
            if let Some(t) = &target {
                let _ = std::fs::remove_file(t);
                if let Err(e) = std::os::unix::fs::symlink(&link, t) {
                    ctx.msg(format!("{name}: {e}"));
                }
            }
            continue;
        }
        let mut out: Box<dyn Write> = match &target {
            Some(t) => Box::new(io::BufWriter::new(File::create(t).map_err(|e| Ok(OpError::Failed(format!("{}: {e}", t.display()))))?)),
            None => Box::new(io::sink()),
        };
        let ok = loop {
            if ctx.checkpoint().is_err() {
                return Err(Ok(OpError::Cancelled));
            }
            match f.read(&mut buf) {
                Ok(0) => break true,
                Ok(n) => {
                    out.write_all(&buf[..n]).map_err(|e| Ok(e.into()))?;
                    done += n as u64;
                    ctx.progress_bytes(done, total, &name);
                }
                Err(e) => {
                    ctx.msg(format!("{name}: {e}"));
                    break false;
                }
            }
        };
        out.flush().map_err(|e| Ok(e.into()))?;
        drop(out);
        if !ok {
            errors += 1;
            continue;
        }
        if let Some(t) = &target {
            use std::os::unix::fs::PermissionsExt;
            if let Some(mode) = f.unix_mode() {
                let _ = std::fs::set_permissions(t, std::fs::Permissions::from_mode(mode & 0o7777));
            }
            if let Some(secs) = f.last_modified().and_then(to_unix) {
                let when = std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs.max(0) as u64);
                let _ = File::options().write(true).open(t).and_then(|h| h.set_modified(when));
            }
        }
    }
    ctx.progress(100, "");
    Ok(errors)
}

/// Reads the entries `wanted` (normalized archive paths of files) into memory, at most `limit`
/// bytes of each, without writing anything to disk: `found(path, data, whole size)`. Entries that
/// are missing, folders or symbolic links are skipped. Encrypted ones hand the job back to 7-Zip.
pub fn read_entries(ctx: &Ctx, path: &Path, wanted: &[String], limit: u64, found: &mut dyn FnMut(&str, Vec<u8>, u64)) -> Result<(), Result<OpError, Fallback>> {
    let mut ar = open(path).map_err(Err)?;
    let mut at = std::collections::HashMap::new();
    for i in 0..ar.len() {
        let f = ar.by_index_raw(i).map_err(|_| Err(Fallback::Unsupported))?;
        let name = normalize(&f.name().map(|n| n.to_string()).unwrap_or_default());
        if wanted.contains(&name) && !f.is_dir() {
            if f.encrypted() {
                return Err(Err(Fallback::Encrypted));
            }
            at.insert(name, i);
        }
    }
    for w in wanted {
        let Some(&i) = at.get(w) else { continue };
        ctx.checkpoint().map_err(Ok)?;
        let mut f = match ar.by_index(i) {
            Ok(f) => f,
            Err(zip::result::ZipError::UnsupportedArchive(_)) => return Err(Err(Fallback::Unsupported)),
            Err(e) => return Err(Ok(OpError::Failed(format!("{w}: {e}")))),
        };
        if f.is_symlink() {
            continue;
        }
        let size = f.size();
        let mut data = Vec::with_capacity(size.min(limit) as usize);
        f.by_ref().take(limit).read_to_end(&mut data).map_err(|e| Ok(OpError::Failed(format!("{w}: {e}"))))?;
        found(w, data, size);
    }
    Ok(())
}

/// Extracts `sel` (empty = all) with full paths into `dest`.
pub fn extract(ctx: &Ctx, path: &Path, dest: &Path, sel: &[String]) -> Result<(), Result<OpError, Fallback>> {
    std::fs::create_dir_all(dest).map_err(|e| Ok(e.into()))?;
    match walk(ctx, path, sel, Some(dest))? {
        0 => Ok(()),
        n => Err(Ok(OpError::Failed(format!("{n} entries could not be extracted (see the details).")))),
    }
}

/// Tests `sel` (empty = all). Ok(true) when every entry reads back with a matching CRC32.
pub fn test(ctx: &Ctx, path: &Path, sel: &[String]) -> Result<bool, Result<OpError, Fallback>> {
    Ok(walk(ctx, path, sel, None)? == 0)
}

/// True when `path` looks like a plain ZIP file this reader should try first.
pub fn handles(path: &Path) -> bool {
    let n = util::file_name_of(path).to_lowercase();
    (n.ends_with(".zip") || n.ends_with(".jar")) && !n.ends_with(".zip.001")
}
