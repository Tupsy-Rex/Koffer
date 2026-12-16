//! Pure-Rust tar family backend (.tar, .tar.gz, .tar.bz2, .tar.xz, .tar.zst).
//! Modifications (add/delete/rename) rewrite the archive into a temp file, then replace it.

use super::entry::{is_under, normalize, Entry};
use super::job::{Ctx, OpError, OpResult};
use super::util;
use std::cell::RefCell;
use std::rc::Rc;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Comp {
    None,
    Gzip,
    Bzip2,
    Xz,
    Zstd,
}

impl Comp {
    pub fn name(self) -> &'static str {
        match self {
            Comp::None => "TAR",
            Comp::Gzip => "TAR + GZip",
            Comp::Bzip2 => "TAR + BZip2",
            Comp::Xz => "TAR + XZ",
            Comp::Zstd => "TAR + Zstandard",
        }
    }
}

pub fn comp_for(path: &Path) -> Option<Comp> {
    let n = path.file_name()?.to_string_lossy().to_lowercase();
    if n.ends_with(".tar") {
        Some(Comp::None)
    } else if n.ends_with(".tar.gz") || n.ends_with(".tgz") {
        Some(Comp::Gzip)
    } else if n.ends_with(".tar.bz2") || n.ends_with(".tbz2") || n.ends_with(".tbz") {
        Some(Comp::Bzip2)
    } else if n.ends_with(".tar.xz") || n.ends_with(".txz") {
        Some(Comp::Xz)
    } else if n.ends_with(".tar.zst") || n.ends_with(".tzst") {
        Some(Comp::Zstd)
    } else {
        None
    }
}

struct Counting<'a, R> {
    inner: R,
    n: Arc<AtomicU64>,
    watch: Option<Watch<'a>>,
}

/// Lets a job pause, cancel and see progress in the middle of one big file, not only between files.
struct Watch<'a> {
    ctx: &'a Ctx,
    total: u64,
    /// the entry being read, for the progress display
    name: Rc<RefCell<String>>,
}

impl<R: Read> Read for Counting<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if let Some(w) = &self.watch {
            if w.ctx.checkpoint().is_err() {
                return Err(io::Error::other("cancelled"));
            }
        }
        let r = self.inner.read(buf)?;
        let n = self.n.fetch_add(r as u64, Ordering::Relaxed) + r as u64;
        if let Some(w) = &self.watch {
            w.ctx.progress_bytes(n, w.total, &w.name.borrow());
        }
        Ok(r)
    }
}

fn open_reader<'a>(path: &Path, comp: Comp, counter: Arc<AtomicU64>, watch: Option<Watch<'a>>) -> io::Result<Box<dyn Read + 'a>> {
    let f = Counting { inner: super::memarc::open(path)?, n: counter, watch };
    Ok(match comp {
        Comp::None => Box::new(f),
        Comp::Gzip => Box::new(flate2::read::MultiGzDecoder::new(f)),
        Comp::Bzip2 => Box::new(bzip2::read::MultiBzDecoder::new(f)),
        Comp::Xz => Box::new(xz2::read::XzDecoder::new_multi_decoder(f)),
        Comp::Zstd => Box::new(zstd::Decoder::new(f)?),
    })
}

fn mode_string(mode: u32, kind: tar::EntryType) -> String {
    let t = if kind.is_dir() {
        'd'
    } else if kind.is_symlink() {
        'l'
    } else {
        '-'
    };
    let mut s = String::from(t);
    for (i, c) in "rwxrwxrwx".chars().enumerate() {
        s.push(if mode & (1 << (8 - i)) != 0 { c } else { '-' });
    }
    s
}

fn err(e: io::Error) -> OpError {
    OpError::Failed(e.to_string())
}

pub fn list(path: &Path) -> OpResult<Vec<Entry>> {
    list_with(None, path)
}

/// Like `list`; with a job context, reading the (possibly huge) archive can be paused, cancelled
/// and shows progress.
pub fn list_with(ctx: Option<&Ctx>, path: &Path) -> OpResult<Vec<Entry>> {
    let comp = comp_for(path).unwrap_or(Comp::None);
    let watch = ctx.map(|ctx| Watch { ctx, total: super::memarc::len(path).unwrap_or(1), name: Rc::default() });
    let mut ar = tar::Archive::new(open_reader(path, comp, Arc::default(), watch)?);
    let cancelled = |x: io::Error| if ctx.map(|c| c.cancelled()).unwrap_or(false) { OpError::Cancelled } else { err(x) };
    let mut out = Vec::new();
    // listing decodes the whole archive anyway: keep the heads of files for instant previews
    let mut heads = ctx.map(|_| super::headcache::Collector::new());
    for e in ar.entries().map_err(cancelled)? {
        let mut e = e.map_err(cancelled)?;
        let h = e.header();
        let kind = h.entry_type();
        if matches!(kind, tar::EntryType::XGlobalHeader | tar::EntryType::XHeader) {
            continue;
        }
        let p = e.path().map_err(err)?.to_string_lossy().to_string();
        if let (Some(c), true) = (heads.as_mut(), kind.is_file()) {
            let size = e.size();
            let n = c.want(&p, size);
            if n > 0 {
                let mut data = Vec::with_capacity(n as usize);
                if io::Read::read_to_end(&mut io::Read::take(&mut e, n), &mut data).is_ok() && data.len() as u64 == n {
                    c.add(&p, data, size);
                }
            }
        }
        let h = e.header();
        out.push(Entry {
            path: p,
            is_dir: kind.is_dir(),
            size: if kind.is_file() { h.size().unwrap_or(0) } else { 0 },
            packed: None,
            mtime: h.mtime().ok().map(|m| m as i64),
            crc: String::new(),
            method: comp.name().to_string(),
            attrs: mode_string(h.mode().unwrap_or(0o644), kind),
            encrypted: false,
            synthetic: false,
            unsafe_path: false,
        });
    }
    if let Some(c) = heads {
        c.finish(path);
    }
    Ok(out)
}

fn selected(p: &str, sel: &[String]) -> bool {
    sel.is_empty() || sel.iter().any(|s| is_under(p, s))
}

pub fn extract(ctx: &Ctx, path: &Path, dest: &Path, sel: &[String]) -> OpResult<()> {
    let comp = comp_for(path).unwrap_or(Comp::None);
    let total = super::memarc::len(path).ok_or_else(|| err(io::ErrorKind::NotFound.into()))?.max(1);
    let counter = Arc::new(AtomicU64::new(0));
    let name = Rc::new(RefCell::new(String::new()));
    let watch = Watch { ctx, total, name: name.clone() };
    let mut ar = tar::Archive::new(open_reader(path, comp, counter.clone(), Some(watch))?);
    ar.set_preserve_permissions(true);
    ar.set_preserve_mtime(true);
    ar.set_overwrite(true);
    std::fs::create_dir_all(dest)?;
    for e in ar.entries().map_err(err)? {
        ctx.checkpoint()?;
        let mut e = e.map_err(err)?;
        let p = normalize(&e.path().map_err(err)?.to_string_lossy());
        if p.is_empty() || !selected(&p, sel) {
            continue;
        }
        name.borrow_mut().clone_from(&p);
        ctx.progress_bytes(counter.load(Ordering::Relaxed), total, &p);
        match e.unpack_in(dest) {
            Ok(true) => {}
            Ok(false) => ctx.msg(format!("Skipped unsafe path: {p}")),
            Err(x) => ctx.msg(format!("{p}: {x}")),
        }
    }
    ctx.progress(100, "");
    Ok(())
}

/// Reads the entries `wanted` (normalized paths of files) into memory in one pass over the
/// archive, at most `limit` bytes of each: `found(path, data, whole size)`. Stops reading as soon
/// as all of them were seen. Folders, links and missing entries are skipped.
pub fn read_entries(ctx: &Ctx, path: &Path, wanted: &[String], limit: u64, found: &mut dyn FnMut(&str, Vec<u8>, u64)) -> OpResult<()> {
    let comp = comp_for(path).unwrap_or(Comp::None);
    let mut left: std::collections::HashSet<&str> = wanted.iter().map(String::as_str).collect();
    let mut ar = tar::Archive::new(open_reader(path, comp, Arc::default(), None)?);
    for e in ar.entries().map_err(err)? {
        if left.is_empty() {
            break;
        }
        ctx.checkpoint()?;
        let e = e.map_err(err)?;
        let p = normalize(&e.path().map(|p| p.to_string_lossy().to_string()).unwrap_or_default());
        if !e.header().entry_type().is_file() || !left.remove(p.as_str()) {
            continue;
        }
        let size = e.size();
        let mut data = Vec::with_capacity(size.min(limit) as usize);
        e.take(limit).read_to_end(&mut data).map_err(err)?;
        found(&p, data, size);
    }
    Ok(())
}

pub fn test(ctx: &Ctx, path: &Path, sel: &[String]) -> OpResult<()> {
    let comp = comp_for(path).unwrap_or(Comp::None);
    let total = super::memarc::len(path).ok_or_else(|| err(io::ErrorKind::NotFound.into()))?.max(1);
    let counter = Arc::new(AtomicU64::new(0));
    let name = Rc::new(RefCell::new(String::new()));
    let watch = Watch { ctx, total, name: name.clone() };
    let mut ar = tar::Archive::new(open_reader(path, comp, counter.clone(), Some(watch))?);
    for e in ar.entries().map_err(err)? {
        ctx.checkpoint()?;
        let mut e = match e {
            Ok(e) => e,
            Err(x) => {
                ctx.msg(format!("Data error: {x}"));
                return Ok(());
            }
        };
        let p = e.path().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
        if !selected(&normalize(&p), sel) {
            continue;
        }
        name.borrow_mut().clone_from(&p);
        ctx.progress_bytes(counter.load(Ordering::Relaxed), total, &p);
        if let Err(x) = io::copy(&mut e, &mut io::sink()) {
            ctx.msg(format!("{p}: {x}"));
        }
    }
    Ok(())
}

pub struct WriteSpec {
    pub archive: PathBuf,
    pub comp: Comp,
    pub level: usize, // 0..=5: store, fastest, fast, normal, good, best
    pub base_dir: PathBuf,
    pub items: Vec<String>,
    pub prefix: String,
    pub deletes: Vec<String>,
    pub renames: Vec<(String, String)>,
    pub update: u8, // 0 replace, 1 update, 2 freshen, 3 synchronize
    pub excludes: Vec<String>,
}

enum Enc {
    Plain(BufWriter<File>),
    Gz(flate2::write::GzEncoder<BufWriter<File>>),
    Bz(bzip2::write::BzEncoder<BufWriter<File>>),
    Xz(xz2::write::XzEncoder<BufWriter<File>>),
    Zst(zstd::Encoder<'static, BufWriter<File>>),
}

impl Write for Enc {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        match self {
            Enc::Plain(w) => w.write(b),
            Enc::Gz(w) => w.write(b),
            Enc::Bz(w) => w.write(b),
            Enc::Xz(w) => w.write(b),
            Enc::Zst(w) => w.write(b),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match self {
            Enc::Plain(w) => w.flush(),
            Enc::Gz(w) => w.flush(),
            Enc::Bz(w) => w.flush(),
            Enc::Xz(w) => w.flush(),
            Enc::Zst(w) => w.flush(),
        }
    }
}

impl Enc {
    fn new(f: File, comp: Comp, level: usize) -> io::Result<Enc> {
        let w = BufWriter::with_capacity(1 << 16, f);
        let l = level.min(5);
        // xz and zstd compress on all CPU threads; the output stays a standard single stream
        let threads = std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(1);
        Ok(match comp {
            Comp::None => Enc::Plain(w),
            Comp::Gzip => Enc::Gz(flate2::write::GzEncoder::new(w, flate2::Compression::new([0, 1, 3, 6, 8, 9][l]))),
            Comp::Bzip2 => Enc::Bz(bzip2::write::BzEncoder::new(w, bzip2::Compression::new([1, 1, 3, 6, 8, 9][l]))),
            Comp::Xz => {
                let stream = xz2::stream::MtStreamBuilder::new()
                    .preset([0, 1, 3, 6, 7, 9][l])
                    .threads(threads)
                    .check(xz2::stream::Check::Crc64)
                    .encoder()
                    .map_err(io::Error::other)?;
                Enc::Xz(xz2::write::XzEncoder::new_stream(w, stream))
            }
            Comp::Zstd => {
                let mut e = zstd::Encoder::new(w, [1, 1, 3, 6, 12, 19][l])?;
                e.multithread(threads)?;
                Enc::Zst(e)
            }
        })
    }
    fn finish(self) -> io::Result<()> {
        let mut w = match self {
            Enc::Plain(w) => w,
            Enc::Gz(e) => e.finish()?,
            Enc::Bz(e) => e.finish()?,
            Enc::Xz(e) => e.finish()?,
            Enc::Zst(e) => e.finish()?,
        };
        w.flush()?;
        w.get_ref().sync_all()
    }
}

pub(super) struct DiskItem {
    pub(super) name: String,
    pub(super) path: PathBuf,
    pub(super) md: std::fs::Metadata,
}

pub(super) fn walk(ctx: &Ctx, path: &Path, name: String, rel: &str, excludes: &[String], out: &mut Vec<DiskItem>) -> OpResult<()> {
    ctx.checkpoint()?;
    let md = std::fs::symlink_metadata(path)?;
    let fname = util::file_name_of(path);
    if !excludes.is_empty() && (util::any_wildcard(excludes, &fname) || util::any_wildcard(excludes, rel)) {
        return Ok(());
    }
    let is_dir = md.is_dir();
    out.push(DiskItem { name: name.clone(), path: path.to_path_buf(), md });
    if is_dir {
        let mut kids: Vec<_> = std::fs::read_dir(path)?.filter_map(|e| e.ok()).collect();
        kids.sort_by_key(|e| e.file_name());
        for k in kids {
            let n = k.file_name().to_string_lossy().to_string();
            walk(ctx, &k.path(), format!("{name}/{n}"), &format!("{rel}/{n}"), excludes, out)?;
        }
    }
    Ok(())
}

/// Reader that reports progress and stops on cancel.
struct Progress<'a, R> {
    inner: R,
    ctx: &'a Ctx,
    done: &'a mut u64,
    total: u64,
    name: &'a str,
}

impl<R: Read> Read for Progress<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.ctx.checkpoint().is_err() {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
        }
        let n = self.inner.read(buf)?;
        *self.done += n as u64;
        self.ctx.progress_bytes(*self.done, self.total, self.name);
        Ok(n)
    }
}

fn renamed(p: &str, renames: &[(String, String)]) -> String {
    for (from, to) in renames {
        if is_under(p, from) {
            return format!("{to}{}", &p[from.len()..]);
        }
    }
    p.to_string()
}

pub fn write(ctx: &Ctx, spec: &WriteSpec) -> OpResult<()> {
    // 1. files on disk
    let mut disk = Vec::new();
    let prefix = normalize(&spec.prefix);
    for item in &spec.items {
        let rel = normalize(item);
        let name = if prefix.is_empty() { rel.clone() } else { format!("{prefix}/{rel}") };
        walk(ctx, &spec.base_dir.join(item), name, &rel, &spec.excludes, &mut disk)?;
    }
    // 2. existing archive
    let exists = spec.archive.exists();
    let existing: HashMap<String, Option<i64>> = if exists {
        list(&spec.archive)?.into_iter().map(|e| (normalize(&e.path), e.mtime)).collect()
    } else {
        HashMap::new()
    };
    // 3. decide what to add
    let newer = |d: &DiskItem| -> bool {
        match existing.get(&d.name) {
            None => true,
            Some(t) => util::mtime_of(&d.md).unwrap_or(0) > t.unwrap_or(0) + 1,
        }
    };
    let to_add: Vec<&DiskItem> = disk
        .iter()
        .filter(|d| match spec.update {
            1 | 3 => newer(d),
            2 => existing.contains_key(&d.name) && !d.md.is_dir() && newer(d),
            _ => true,
        })
        .collect();
    let add_names: HashSet<&str> = to_add.iter().map(|d| d.name.as_str()).collect();
    let disk_names: HashSet<&str> = disk.iter().map(|d| d.name.as_str()).collect();
    let roots: Vec<String> = spec
        .items
        .iter()
        .map(|i| {
            let r = normalize(i);
            if prefix.is_empty() {
                r
            } else {
                format!("{prefix}/{r}")
            }
        })
        .collect();
    let dropped = |p: &str| -> bool {
        spec.deletes.iter().any(|d| is_under(p, d))
            || add_names.contains(p)
            || (spec.update == 3 && roots.iter().any(|r| is_under(p, r)) && !disk_names.contains(p))
    };
    let total: u64 = existing.len() as u64 * 512
        + to_add.iter().filter(|d| d.md.is_file()).map(|d| d.md.len()).sum::<u64>()
        + if exists { std::fs::metadata(&spec.archive)?.len() } else { 0 };
    let mut done = 0u64;

    // 4. write the new archive next to the old one
    let dir = spec.archive.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".{}.koffer-{}.tmp", util::file_name_of(&spec.archive), std::process::id()));
    util::register_temp(&tmp);
    let result = (|| -> OpResult<()> {
        let mut b = tar::Builder::new(Enc::new(File::create(&tmp)?, spec.comp, spec.level)?);
        b.follow_symlinks(false);
        if exists {
            let comp = comp_for(&spec.archive).unwrap_or(spec.comp);
            let mut ar = tar::Archive::new(open_reader(&spec.archive, comp, Arc::default(), None)?);
            for e in ar.entries().map_err(err)? {
                ctx.checkpoint()?;
                let mut e = e.map_err(err)?;
                let kind = e.header().entry_type();
                if matches!(kind, tar::EntryType::XGlobalHeader | tar::EntryType::XHeader) {
                    continue;
                }
                let p = normalize(&e.path().map_err(err)?.to_string_lossy());
                if p.is_empty() || dropped(&p) {
                    continue;
                }
                let name = renamed(&p, &spec.renames);
                let mut h = e.header().clone();
                if kind.is_symlink() || kind.is_hard_link() {
                    let target = e.link_name().map_err(err)?.map(|t| t.into_owned()).unwrap_or_default();
                    let target = if kind.is_hard_link() {
                        PathBuf::from(renamed(&normalize(&target.to_string_lossy()), &spec.renames))
                    } else {
                        target
                    };
                    b.append_link(&mut h, &name, &target).map_err(err)?;
                } else {
                    let size = h.size().unwrap_or(0);
                    let mut r = Progress { inner: &mut e, ctx, done: &mut done, total, name: &name };
                    b.append_data(&mut h, &name, &mut r).map_err(|x| if ctx.cancelled() { OpError::Cancelled } else { err(x) })?;
                    let _ = size;
                }
            }
        }
        for d in &to_add {
            ctx.checkpoint()?;
            let mut h = tar::Header::new_gnu();
            h.set_metadata_in_mode(&d.md, tar::HeaderMode::Complete);
            if d.md.is_dir() {
                h.set_size(0);
                b.append_data(&mut h, format!("{}/", d.name), io::empty()).map_err(err)?;
            } else if d.md.file_type().is_symlink() {
                let target = std::fs::read_link(&d.path)?;
                h.set_size(0);
                b.append_link(&mut h, &d.name, &target).map_err(err)?;
            } else if d.md.is_file() {
                let f = match File::open(&d.path) {
                    Ok(f) => f,
                    Err(x) => {
                        ctx.msg(format!("Cannot open {}: {x}", d.path.display()));
                        continue;
                    }
                };
                let mut r = Progress { inner: BufReader::new(f), ctx, done: &mut done, total, name: &d.name };
                b.append_data(&mut h, &d.name, &mut r).map_err(|x| if ctx.cancelled() { OpError::Cancelled } else { err(x) })?;
            }
        }
        let enc = b.into_inner().map_err(err)?;
        enc.finish()?;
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
    match outcome {
        Ok(()) => {
            ctx.progress(100, "");
            Ok(())
        }
        Err(e) => Err(e),
    }
}
