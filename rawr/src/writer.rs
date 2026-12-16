use std::io::{self, Read, Seek, SeekFrom, Write};
use std::sync::Arc;

use crate::compress;
use crate::crc32::{crc32, Crc32};
use crate::progress::{bump, proceed, Progress, Stage};
use crate::vint;

/// The 8-byte RAR5 signature.
pub const SIGNATURE: [u8; 8] = [0x52, 0x61, 0x72, 0x21, 0x1A, 0x07, 0x01, 0x00];

const HEAD_MAIN: u64 = 1;
const HEAD_FILE: u64 = 2;
const HEAD_END: u64 = 5;

const HEAD_SERVICE: u64 = 3;

const HFLAG_EXTRA: u64 = 0x0001;
const HFLAG_DATA: u64 = 0x0002;
const HFLAG_SPLIT_BEFORE: u64 = 0x0008;
const HFLAG_SPLIT_AFTER: u64 = 0x0010;
const ARC_VOLUME: u64 = 0x01;
const ARC_VOLNUM: u64 = 0x02;
const END_NOT_LAST: u64 = 0x01;
/// Bytes kept free in every volume for the end-of-archive header.
const END_RESERVE: u64 = 16;

const EX_CRYPT: u64 = 0x01;
const EX_TIME: u64 = 0x03;
const EX_REDIR: u64 = 0x05;
const EX_OWNER: u64 = 0x06;
const HT_UNIX: u64 = 0x01;
const HT_MTIME: u64 = 0x02;
const HT_UNIX_NS: u64 = 0x10;
const REDIR_UNIX_SYMLINK: u64 = 1;
const MODE_SYMLINK: u32 = 0o120777;

const FFLAG_DIR: u64 = 0x0001;
const FFLAG_UNIX_TIME: u64 = 0x0002;
const FFLAG_CRC: u64 = 0x0004;

const HOST_UNIX: u64 = 1;

/// Default Unix modes (type bits included, as RAR stores the raw st_mode).
const MODE_FILE: u32 = 0o100644;
const MODE_DIR: u32 = 0o040755;

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    /// The entry name cannot be stored (empty, absolute, contains `..`, ...).
    InvalidName(String),
    /// The writer was already finished.
    Finished,
    /// A reader yielded a different number of bytes on its second pass.
    SourceChanged,
    /// `set_comment` was called after entries had been added.
    CommentTooLate,
    /// The volume size is too small to hold even a minimal header.
    VolumeTooSmall,
    /// `finish` was used on a multi-volume writer (use `finish_volumes`).
    WrongFinish,
    /// The caller set `Progress::cancel`. The archive is incomplete: discard it.
    Cancelled,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(e) => write!(f, "I/O error: {e}"),
            Error::InvalidName(n) => write!(f, "invalid entry name: {n:?}"),
            Error::Finished => write!(f, "archive already finished"),
            Error::SourceChanged => write!(f, "file changed while being archived"),
            Error::Cancelled => write!(f, "cancelled"),
            Error::VolumeTooSmall => write!(f, "volume size too small"),
            Error::WrongFinish => write!(f, "use finish_volumes for multi-volume archives"),
            Error::CommentTooLate => write!(f, "archive comment must be set before adding entries"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

/// Per-entry metadata.
#[derive(Clone, Debug, Default)]
pub struct Entry {
    /// Modification time, seconds since the Unix epoch.
    pub mtime: Option<i64>,
    /// Unix st_mode (including file-type bits). Defaults to 0644 file / 0755 dir.
    pub mode: Option<u32>,
    /// Nanoseconds to add to `mtime` (0..1_000_000_000). Stored in a file-time
    /// extra record, which also covers times outside the 32-bit range.
    pub mtime_ns: u32,
    /// Numeric owner IDs and names (Unix owner extra record).
    pub uid: Option<u64>,
    pub gid: Option<u64>,
    pub user: Option<String>,
    pub group: Option<String>,
    /// Compression filter. `None` = choose per block (x86 code, table-like data); use
    /// `Some(Filter::None)` to disable. Ignored in solid archives.
    pub filter: Option<crate::Filter>,
}

/// Compression method.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// No compression.
    Store,
    /// LZ + Huffman. Falls back to store per file if it would not shrink.
    Normal,
    /// Greedy parsing: fastest, larger output than `Normal`.
    Fast,
    /// Same format, much deeper match search: smaller output, several times slower.
    Best,
}

impl Method {
    fn effort(self) -> compress::Effort {
        match self {
            Method::Fast => compress::Effort::FAST,
            Method::Best => compress::Effort::BEST,
            _ => compress::Effort::NORMAL,
        }
    }
}

/// Archive-wide options.
#[derive(Clone, Debug)]
pub struct Options {
    pub method: Method,
    /// Solid archive: files share one compression window, so later files can
    /// reuse data from earlier ones (better ratio, no random access).
    /// Ignored with [`Method::Store`].
    pub solid: bool,
    /// Encrypt file data with this password (AES-256). File names stay visible.
    pub password: Option<String>,
    /// Also encrypt headers (file names, sizes, ...). Needs `password`.
    pub encrypt_headers: bool,
    /// Live progress counters and cancel/pause control (`None` = off, no cost).
    pub progress: Option<Arc<Progress>>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            method: Method::Normal,
            solid: false,
            password: None,
            encrypt_headers: false,
            progress: None,
        }
    }
}

/// Window used for every file of a solid archive (128 KiB << 5 = 4 MiB).
const SOLID_DICT: u32 = 5;
const COMP_SOLID_FLAG: u64 = 0x40;
const ARC_SOLID: u64 = 0x04;

/// Output sink that counts bytes written into `Progress::out`.
struct Counted<T> {
    inner: T,
    prog: Option<Arc<Progress>>,
}

impl<T: Write> Write for Counted<T> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        bump(self.prog.as_deref(), |p| &p.out, n as u64);
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

type OpenVolume = Box<dyn FnMut(u32) -> io::Result<Box<dyn Write>>>;

struct Vols {
    limit: u64,
    num: u32,
    written: u64,
    /// Bytes of the volume start (signature + main header).
    base: u64,
    cur: Counted<Box<dyn Write>>,
    open: OpenVolume,
}

enum Dest<W> {
    One(Counted<W>),
    Many(Vols),
}

impl<W: Write> Write for Dest<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Dest::One(w) => w.write(buf),
            Dest::Many(v) => {
                let n = v.cur.write(buf)?;
                v.written += n as u64;
                Ok(n)
            }
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match self {
            Dest::One(w) => w.flush(),
            Dest::Many(v) => v.cur.flush(),
        }
    }
}

/// RAR5 archive writer. Compressed files are buffered in memory.
pub struct Writer<W: Write> {
    out: Dest<W>,
    finished: bool,
    method: Method,
    solid: bool,
    password: Option<Vec<u8>>,
    fmt: HdrFmt,
    /// Tail of the previously compressed data (solid archives only).
    history: Vec<u8>,
    started: bool,
    progress: Option<Arc<Progress>>,
    /// Input bytes of the file being stored that are not yet counted in `done`.
    store_budget: u64,
    /// Set after `Error::Cancelled`: the archive is incomplete.
    cancelled: bool,
}

/// Normalise and validate an entry name: UTF-8, `/` separators, relative,
/// no empty / `.` / `..` components. Trailing slashes are dropped.
fn clean_name(name: &str) -> Result<String, Error> {
    let bad = || Error::InvalidName(name.to_owned());
    if name.contains('\0') || name.contains('\\') {
        return Err(bad());
    }
    let parts: Vec<&str> = name.trim_end_matches('/').split('/').collect();
    if parts
        .iter()
        .any(|p| p.is_empty() || *p == "." || *p == "..")
    {
        return Err(bad());
    }
    Ok(parts.join("/"))
}

impl Writer<io::Sink> {
    /// Start a multi-volume archive. `open(n)` must return the sink for
    /// volume `n` (0-based); each volume is at most `volume_size` bytes.
    /// Finish with [`Writer::finish_volumes`].
    pub fn with_volumes<F>(opts: Options, volume_size: u64, mut open: F) -> Result<Self, Error>
    where
        F: FnMut(u32) -> io::Result<Box<dyn Write>> + 'static,
    {
        let method = opts.method;
        let solid = opts.solid && method != Method::Store;
        let password = opts.password.map(String::into_bytes);
        let progress = opts.progress;
        let mut cur = Counted {
            inner: open(0)?,
            prog: progress.clone(),
        };
        let fmt = HdrFmt(match &password {
            Some(p) if opts.encrypt_headers => Some(crate::crypto::HeaderCipher::new(p)?),
            _ => None,
        });
        let head = fmt.volume_start(solid, Some(0))?;
        if (head.len() as u64) + END_RESERVE >= volume_size {
            return Err(Error::VolumeTooSmall);
        }
        cur.write_all(&head)?;
        let n = head.len() as u64;
        Ok(Writer {
            out: Dest::Many(Vols {
                limit: volume_size,
                num: 0,
                written: n,
                base: n,
                cur,
                open: Box::new(open),
            }),
            finished: false,
            method,
            solid,
            password,
            fmt,
            history: Vec::new(),
            started: false,
            progress,
            store_budget: 0,
            cancelled: false,
        })
    }

    /// Finish a multi-volume archive; returns the number of volumes written.
    pub fn finish_volumes(mut self) -> Result<u32, Error> {
        self.finish_inner()?;
        match self.out {
            Dest::Many(v) => Ok(v.num + 1),
            Dest::One(_) => Err(Error::WrongFinish),
        }
    }
}

impl<W: Write> Writer<W> {
    /// Start an archive: writes the signature and the main archive header.
    pub fn new(out: W) -> Result<Self, Error> {
        Self::with_method(out, Method::Store)
    }

    /// Like [`Writer::new`] but with an explicit compression method.
    pub fn with_method(out: W, method: Method) -> Result<Self, Error> {
        Self::with_options(
            out,
            Options {
                method,
                solid: false,
                password: None,
                encrypt_headers: false,
                progress: None,
            },
        )
    }

    /// Start an archive with explicit [`Options`].
    pub fn with_options(out: W, opts: Options) -> Result<Self, Error> {
        let method = opts.method;
        let solid = opts.solid && method != Method::Store;
        let password = opts.password.map(String::into_bytes);
        let progress = opts.progress;
        let fmt = HdrFmt(match &password {
            Some(p) if opts.encrypt_headers => Some(crate::crypto::HeaderCipher::new(p)?),
            _ => None,
        });
        let mut out = Counted {
            inner: out,
            prog: progress.clone(),
        };
        out.write_all(&SIGNATURE)?;
        out.write_all(&fmt.volume_start(solid, None)?[SIGNATURE.len()..])?;
        Ok(Writer {
            out: Dest::One(out),
            finished: false,
            method,
            solid,
            password,
            fmt,
            history: Vec::new(),
            started: false,
            progress,
            store_budget: 0,
            cancelled: false,
        })
    }

    /// Add a directory entry.
    pub fn add_dir(&mut self, name: &str, entry: &Entry) -> Result<(), Error> {
        self.check()?;
        let name = clean_name(name)?;
        self.begin_entry(&name, Stage::Writing);
        let mode = entry.mode.unwrap_or(MODE_DIR);
        let body = file_header_body(
            &name,
            FFLAG_DIR,
            0,
            0,
            self.solid_marker(),
            mode,
            entry,
            None,
            &entry_extras(entry, None),
        );
        self.put_header(&body)?;
        Ok(())
    }

    /// Add a Unix symlink pointing at `target`.
    pub fn add_symlink(&mut self, name: &str, target: &str, entry: &Entry) -> Result<(), Error> {
        self.check()?;
        let name = clean_name(name)?;
        self.begin_entry(&name, Stage::Writing);
        if target.is_empty() || target.contains('\0') {
            return Err(Error::InvalidName(target.to_owned()));
        }
        let mode = entry.mode.unwrap_or(MODE_SYMLINK);
        let body = file_header_body(
            &name,
            0,
            0,
            0,
            self.solid_marker(),
            mode,
            entry,
            None,
            &entry_extras(entry, Some(target)),
        );
        self.put_header(&body)?;
        Ok(())
    }

    /// Set the archive comment (UTF-8). Must be called before adding entries.
    pub fn set_comment(&mut self, comment: &str) -> Result<(), Error> {
        if self.started {
            return Err(Error::CommentTooLate);
        }
        self.check()?;
        self.started = false;
        let mut b = Vec::new();
        vint::put(&mut b, HEAD_SERVICE);
        vint::put(&mut b, HFLAG_DATA);
        vint::put(&mut b, comment.len() as u64);
        vint::put(&mut b, FFLAG_CRC);
        vint::put(&mut b, comment.len() as u64);
        vint::put(&mut b, 0); // attributes
        b.extend_from_slice(&crc32(comment.as_bytes()).to_le_bytes());
        vint::put(&mut b, 0); // compression info: stored
        vint::put(&mut b, HOST_UNIX);
        vint::put(&mut b, 3);
        b.extend_from_slice(b"CMT");
        self.ensure_room(self.fmt.total(&b) + comment.len() as u64)?;
        self.fmt.write(&mut self.out, &b)?;
        self.out.write_all(comment.as_bytes())?;
        Ok(())
    }

    /// Add a file from memory.
    pub fn add_file(&mut self, name: &str, data: &[u8], entry: &Entry) -> Result<(), Error> {
        bump(self.progress.as_deref(), |p| &p.read, data.len() as u64);
        self.add_file_loaded(name, data, entry)
    }

    /// `add_file` for data whose loading is already counted in `Progress::read`.
    fn add_file_loaded(&mut self, name: &str, data: &[u8], entry: &Entry) -> Result<(), Error> {
        self.check()?;
        let name = clean_name(name)?;
        self.begin_entry(&name, Stage::Compressing);
        let mode = entry.mode.unwrap_or(MODE_FILE);
        let Some(crc) = crc_ctl(data, self.progress.as_deref()) else {
            return Err(self.cancel_err());
        };
        let effort = self.method.effort();
        let compressing =
            !data.is_empty() && matches!(self.method, Method::Normal | Method::Best | Method::Fast);
        let packed = match self.method {
            Method::Normal | Method::Best
                if data.is_empty() && self.solid && !self.history.is_empty() =>
            {
                // Keep the solid chain intact: 7-Zip resets its window on a
                // stored entry, so an empty file continues the stream with a
                // single empty block (libarchive dislikes a zero-byte stream).
                let info = (3u64 << 7) | ((SOLID_DICT as u64) << 10) | COMP_SOLID_FLAG;
                Some((
                    compress::compress(&[], SOLID_DICT, compress::Effort::FAST),
                    info,
                ))
            }
            Method::Normal | Method::Best | Method::Fast if !data.is_empty() && self.solid => {
                let Some(c) = compress::compress_ctl(
                    &self.history,
                    data,
                    SOLID_DICT,
                    &[],
                    effort,
                    self.progress.as_deref(),
                ) else {
                    return Err(self.cancel_err());
                };
                let mut info = (3u64 << 7) | ((SOLID_DICT as u64) << 10);
                if !self.history.is_empty() {
                    info |= COMP_SOLID_FLAG;
                }
                // Always keep the compressed form in a solid archive: the
                // decoder's window must see this file's data.
                self.history.extend_from_slice(data);
                let w = compress::window_size(SOLID_DICT);
                if self.history.len() > w {
                    self.history.drain(..self.history.len() - w);
                }
                Some((c, info))
            }
            Method::Normal | Method::Best | Method::Fast if !data.is_empty() => {
                let dict = compress::dict_code_for(data.len());
                let blk = (0x10_0000usize).min(compress::window_size(dict) / 2);
                let fbs = match entry.filter {
                    Some(crate::Filter::None) => Vec::new(),
                    Some(kind) => {
                        // One explicit filter over the whole file.
                        let mut v = Vec::new();
                        let mut at = 0;
                        while data.len() - at >= 4 {
                            let len = blk.min(data.len() - at);
                            v.push(crate::filters::FilterBlock {
                                filter: kind,
                                start: at,
                                len,
                            });
                            at += len;
                        }
                        v
                    }
                    None => match crate::filters::plan_ctl(data, blk, self.progress.as_deref()) {
                        Some(v) => v,
                        None => return Err(self.cancel_err()),
                    },
                };
                let Some(c) =
                    compress::compress_ctl(&[], data, dict, &fbs, effort, self.progress.as_deref())
                else {
                    return Err(self.cancel_err());
                };
                (c.len() < data.len()).then_some((c, (3u64 << 7) | ((dict as u64) << 10)))
            }
            _ => None,
        };
        // Stored data is counted in `done` as it is written (see `write_data`).
        self.store_budget = if compressing { 0 } else { data.len() as u64 };
        let (info, payload) = match packed {
            Some((c, info)) => (info, std::borrow::Cow::Owned(c)),
            None => (0, std::borrow::Cow::Borrowed(data)),
        };
        let (payload, enc) = match &self.password {
            Some(pw) if !data.is_empty() => {
                let c = crate::crypto::FileCipher::new(pw)?;
                let mut rec = Vec::new();
                extra_record(&mut rec, EX_CRYPT, &c.record());
                let Some(ct) = c.encrypt_ctl(&payload, self.progress.as_deref()) else {
                    return Err(self.cancel_err());
                };
                (std::borrow::Cow::Owned(ct), rec)
            }
            _ => (payload, Vec::new()),
        };
        self.emit_file(
            &name,
            info,
            entry,
            mode,
            crc,
            data.len() as u64,
            &payload,
            &enc,
        )
    }

    /// Compression info for entries that carry no data (directories, links).
    /// In a solid archive that already holds compressed data they must keep
    /// the solid bit, like `rar` does: 7-Zip resets its window at any entry
    /// without it, which broke every file after a directory.
    fn solid_marker(&self) -> u64 {
        if self.solid && !self.history.is_empty() {
            COMP_SOLID_FLAG
        } else {
            0
        }
    }

    /// Note which entry is being processed and in which stage.
    fn begin_entry(&self, name: &str, stage: Stage) {
        if let Some(p) = &self.progress {
            p.set_file(name);
            p.set_stage(stage);
        }
    }

    /// Mark the archive as cancelled and return the error to hand back.
    fn cancel_err(&mut self) -> Error {
        self.cancelled = true;
        Error::Cancelled
    }

    /// Write packed data in 1 MiB pieces, honouring pause and cancel.
    fn write_data(&mut self, data: &[u8]) -> Result<(), Error> {
        for chunk in data.chunks(1 << 20) {
            if !proceed(self.progress.as_deref()) {
                return Err(self.cancel_err());
            }
            self.out.write_all(chunk)?;
            if self.store_budget > 0 {
                let n = (chunk.len() as u64).min(self.store_budget);
                self.store_budget -= n;
                bump(self.progress.as_deref(), |p| &p.done, n);
            }
        }
        Ok(())
    }

    /// Add a file from a seekable reader. The data is read twice (first to
    /// compute size and CRC32, which the header needs up front, then to copy).
    pub fn add_file_reader<R: Read + Seek>(
        &mut self,
        name: &str,
        mut reader: R,
        entry: &Entry,
    ) -> Result<(), Error> {
        self.check()?;
        let prog = self.progress.clone();
        let prog = prog.as_deref();
        if let Some(p) = prog {
            p.set_file(name);
            p.set_stage(Stage::Reading);
        }
        let mut buf = vec![0u8; 256 * 1024];
        if self.method != Method::Store
            || self.password.is_some()
            || matches!(self.out, Dest::Many(_))
        {
            let mut data = Vec::new();
            loop {
                if !proceed(prog) {
                    return Err(self.cancel_err());
                }
                let n = reader.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                data.extend_from_slice(&buf[..n]);
                bump(prog, |p| &p.read, n as u64);
            }
            return self.add_file_loaded(name, &data, entry);
        }
        let name = clean_name(name)?;
        let start = reader.stream_position()?;
        let mut crc = Crc32::new();
        let mut size = 0u64;
        loop {
            if !proceed(prog) {
                return Err(self.cancel_err());
            }
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            crc.update(&buf[..n]);
            size += n as u64;
            bump(prog, |p| &p.read, n as u64);
        }
        reader.seek(SeekFrom::Start(start))?;
        if let Some(p) = prog {
            p.set_stage(Stage::Writing);
        }
        let mode = entry.mode.unwrap_or(MODE_FILE);
        let body = file_header_body(
            &name,
            0,
            size,
            size,
            0,
            mode,
            entry,
            Some(crc.finish()),
            &entry_extras(entry, None),
        );
        self.fmt.write(&mut self.out, &body)?;
        let mut copied = 0u64;
        loop {
            if !proceed(prog) {
                return Err(self.cancel_err());
            }
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            copied += n as u64;
            if copied > size {
                return Err(Error::SourceChanged);
            }
            self.out.write_all(&buf[..n])?;
            bump(prog, |p| &p.done, n as u64);
        }
        if copied != size {
            return Err(Error::SourceChanged);
        }
        Ok(())
    }

    /// Write the end-of-archive header and return the inner writer.
    pub fn finish(mut self) -> Result<W, Error> {
        self.finish_inner()?;
        match self.out {
            Dest::One(w) => Ok(w.inner),
            Dest::Many(_) => Err(Error::WrongFinish),
        }
    }

    fn finish_inner(&mut self) -> Result<(), Error> {
        self.check()?;
        if let Some(p) = &self.progress {
            p.set_stage(Stage::Finishing);
        }
        self.fmt.write(&mut self.out, &end_header_body(false))?;
        self.out.flush()?;
        self.finished = true;
        Ok(())
    }

    fn put_header(&mut self, body: &[u8]) -> Result<(), Error> {
        self.ensure_room(self.fmt.total(body))?;
        self.fmt.write(&mut self.out, body)?;
        Ok(())
    }

    /// Multi-volume: make sure `n` more bytes fit in the current volume,
    /// starting a new volume when they do not.
    fn ensure_room(&mut self, n: u64) -> Result<(), Error> {
        let Dest::Many(v) = &self.out else {
            return Ok(());
        };
        let room = v.limit.saturating_sub(v.written + END_RESERVE);
        if n <= room {
            return Ok(());
        }
        if v.written > v.base {
            self.roll_volume()?;
        }
        let Dest::Many(v) = &self.out else {
            unreachable!()
        };
        if n > v.limit.saturating_sub(v.written + END_RESERVE) {
            return Err(Error::VolumeTooSmall);
        }
        Ok(())
    }

    /// Close the current volume (not last) and open the next one.
    fn roll_volume(&mut self) -> Result<(), Error> {
        let solid = self.solid;
        let fmt = self.fmt.clone();
        let prog = self.progress.clone();
        let Dest::Many(v) = &mut self.out else {
            unreachable!()
        };
        fmt.write(&mut v.cur, &end_header_body(true))?;
        v.cur.flush()?;
        v.num += 1;
        v.cur = Counted {
            inner: (v.open)(v.num)?,
            prog,
        };
        v.written = 0;
        let head = fmt.volume_start(solid, Some(v.num))?;
        v.cur.write_all(&head)?;
        v.written = head.len() as u64;
        v.base = v.written;
        Ok(())
    }

    /// Write a file entry, splitting it across volumes when needed.
    /// `payload` is the packed data; `unpacked` the original size.
    #[allow(clippy::too_many_arguments)]
    fn emit_file(
        &mut self,
        name: &str,
        info: u64,
        entry: &Entry,
        mode: u32,
        file_crc: u32,
        unpacked: u64,
        payload: &[u8],
        enc: &[u8],
    ) -> Result<(), Error> {
        let mut extras = entry_extras(entry, None);
        extras.extend_from_slice(enc);
        let build = |part: usize, split: u64, crc: u32| {
            file_header_body(
                name,
                split << 32,
                part as u64,
                unpacked,
                info,
                mode,
                entry,
                Some(crc),
                &extras,
            )
        };
        if let Some(p) = &self.progress {
            p.set_stage(Stage::Writing);
        }
        if matches!(self.out, Dest::One(_)) {
            let body = build(payload.len(), 0, file_crc);
            self.fmt.write(&mut self.out, &body)?;
            self.write_data(payload)?;
            return Ok(());
        }
        let mut off = 0usize;
        let mut before = 0u64;
        loop {
            let rem = payload.len() - off;
            let Dest::Many(v) = &self.out else {
                unreachable!()
            };
            let room = v.limit.saturating_sub(v.written + END_RESERVE);
            let whole = build(rem, before, file_crc);
            if self.fmt.total(&whole) + rem as u64 <= room {
                self.fmt.write(&mut self.out, &whole)?;
                self.write_data(&payload[off..])?;
                return Ok(());
            }
            // Split: size the part so that header + data fill the volume.
            let probe = build(room.min(rem as u64) as usize, before | HFLAG_SPLIT_AFTER, 0);
            let p = room.saturating_sub(self.fmt.total(&probe)).min(rem as u64) as usize;
            if p == 0 {
                if v.written > v.base {
                    self.roll_volume()?;
                    continue;
                }
                return Err(Error::VolumeTooSmall);
            }
            let part = &payload[off..off + p];
            let hdr = build(p, before | HFLAG_SPLIT_AFTER, crc32(part));
            self.fmt.write(&mut self.out, &hdr)?;
            self.write_data(part)?;
            off += p;
            before = HFLAG_SPLIT_BEFORE;
            self.roll_volume()?;
        }
    }

    fn check(&mut self) -> Result<(), Error> {
        if self.cancelled {
            return Err(Error::Cancelled);
        }
        self.started = true;
        if self.finished {
            Err(Error::Finished)
        } else {
            Ok(())
        }
    }
}

/// CRC-32 in 8 MiB pieces so a cancel is noticed quickly; `None` = cancelled.
fn crc_ctl(data: &[u8], ctl: Option<&Progress>) -> Option<u32> {
    if ctl.is_none() {
        return Some(crc32(data));
    }
    let mut c = Crc32::new();
    for chunk in data.chunks(8 << 20) {
        if !proceed(ctl) {
            return None;
        }
        c.update(chunk);
    }
    Some(c.finish())
}

/// One extra-area record: `size | type | data`.
fn extra_record(out: &mut Vec<u8>, ty: u64, data: &[u8]) {
    let mut t = Vec::new();
    vint::put(&mut t, ty);
    vint::put(out, (t.len() + data.len()) as u64);
    out.extend_from_slice(&t);
    out.extend_from_slice(data);
}

fn has_time_extra(entry: &Entry) -> bool {
    entry
        .mtime
        .is_some_and(|t| entry.mtime_ns != 0 || u32::try_from(t).is_err())
}

/// Extra area for a file header: high-precision time, owner, link target.
/// `symlink` is the target of a Unix symlink entry.
fn entry_extras(entry: &Entry, symlink: Option<&str>) -> Vec<u8> {
    let mut out = Vec::new();
    if let Some(t) = entry.mtime {
        let fits = u32::try_from(t).is_ok();
        if has_time_extra(entry) {
            let mut d = Vec::new();
            if fits {
                // Unix format: seconds, then (flag 0x10) nanoseconds.
                vint::put(&mut d, HT_UNIX | HT_MTIME | HT_UNIX_NS);
                d.extend_from_slice(&(t as u32).to_le_bytes());
                d.extend_from_slice(&entry.mtime_ns.min(999_999_999).to_le_bytes());
            } else {
                // Windows FILETIME: 100 ns ticks since 1601-01-01.
                vint::put(&mut d, HT_MTIME);
                let ticks = (t as i128 + 11_644_473_600) * 10_000_000
                    + (entry.mtime_ns.min(999_999_999) / 100) as i128;
                let ticks = u64::try_from(ticks).unwrap_or(0);
                d.extend_from_slice(&ticks.to_le_bytes());
            }
            extra_record(&mut out, EX_TIME, &d);
        }
    }
    if let Some(target) = symlink {
        let mut d = Vec::new();
        vint::put(&mut d, REDIR_UNIX_SYMLINK);
        vint::put(&mut d, 0);
        vint::put(&mut d, target.len() as u64);
        d.extend_from_slice(target.as_bytes());
        extra_record(&mut out, EX_REDIR, &d);
    }
    let mut oflags = 0u64;
    let mut d = Vec::new();
    if let Some(u) = &entry.user {
        oflags |= 1;
        vint::put(&mut d, u.len() as u64);
        d.extend_from_slice(u.as_bytes());
    }
    if let Some(g) = &entry.group {
        oflags |= 2;
        vint::put(&mut d, g.len() as u64);
        d.extend_from_slice(g.as_bytes());
    }
    if let Some(u) = entry.uid {
        oflags |= 4;
        vint::put(&mut d, u);
    }
    if let Some(g) = entry.gid {
        oflags |= 8;
        vint::put(&mut d, g);
    }
    if oflags != 0 {
        let mut all = Vec::new();
        vint::put(&mut all, oflags);
        all.extend_from_slice(&d);
        extra_record(&mut out, EX_OWNER, &all);
    }
    out
}

/// Body of a file header (everything after the header-size field).
#[allow(clippy::too_many_arguments)]
fn file_header_body(
    name: &str,
    extra_file_flags: u64,
    packed_size: u64,
    data_size: u64,
    comp_info: u64,
    attrs: u32,
    entry: &Entry,
    crc: Option<u32>,
    extra: &[u8],
) -> Vec<u8> {
    // When the file-time extra record carries the mtime, omit the 32-bit field:
    // libarchive would otherwise overwrite the sub-second part with it.
    let mtime = entry
        .mtime
        .filter(|_| !has_time_extra(entry))
        .and_then(|t| u32::try_from(t).ok());
    let split = extra_file_flags >> 32;
    let mut file_flags = extra_file_flags & 0xFFFF_FFFF;
    if mtime.is_some() {
        file_flags |= FFLAG_UNIX_TIME;
    }
    if crc.is_some() {
        file_flags |= FFLAG_CRC;
    }
    // Files always carry the data flag, even when empty: libarchive rejects
    // empty files without it. Directories have no data area.
    let has_data = file_flags & FFLAG_DIR == 0;
    let mut hflags = if has_data { HFLAG_DATA } else { 0 } | split;
    if !extra.is_empty() {
        hflags |= HFLAG_EXTRA;
    }

    let mut b = Vec::with_capacity(32 + name.len() + extra.len());
    vint::put(&mut b, HEAD_FILE);
    vint::put(&mut b, hflags);
    if !extra.is_empty() {
        vint::put(&mut b, extra.len() as u64);
    }
    if has_data {
        vint::put(&mut b, packed_size);
    }
    vint::put(&mut b, file_flags);
    vint::put(&mut b, data_size); // unpacked size
    vint::put(&mut b, attrs as u64);
    if let Some(t) = mtime {
        b.extend_from_slice(&t.to_le_bytes());
    }
    if let Some(c) = crc {
        b.extend_from_slice(&c.to_le_bytes());
    }
    vint::put(&mut b, comp_info); // version 0 | method<<7 | dict<<10
    vint::put(&mut b, HOST_UNIX);
    vint::put(&mut b, name.len() as u64);
    b.extend_from_slice(name.as_bytes());
    b.extend_from_slice(extra);
    b
}

fn main_header_body(solid: bool, volume: Option<u32>) -> Vec<u8> {
    let mut body = Vec::new();
    vint::put(&mut body, HEAD_MAIN);
    vint::put(&mut body, 0); // header flags
    let mut flags = if solid { ARC_SOLID } else { 0 };
    if let Some(n) = volume {
        flags |= ARC_VOLUME;
        if n > 0 {
            flags |= ARC_VOLNUM;
        }
    }
    vint::put(&mut body, flags);
    if let Some(n) = volume.filter(|&n| n > 0) {
        vint::put(&mut body, n as u64);
    }
    body
}

fn end_header_body(more_volumes: bool) -> Vec<u8> {
    let mut body = Vec::new();
    vint::put(&mut body, HEAD_END);
    vint::put(&mut body, 0); // header flags
    vint::put(&mut body, if more_volumes { END_NOT_LAST } else { 0 });
    body
}

/// Header serialisation: plain, or sealed with the archive header cipher.
#[derive(Clone, Default)]
struct HdrFmt(Option<crate::crypto::HeaderCipher>);

impl HdrFmt {
    /// `CRC32 | size vint | body`: the CRC covers the size field and body.
    fn plain_bytes(body: &[u8]) -> Vec<u8> {
        let mut sized = Vec::with_capacity(body.len() + 4);
        vint::put(&mut sized, body.len() as u64);
        sized.extend_from_slice(body);
        let mut out = crc32(&sized).to_le_bytes().to_vec();
        out.extend_from_slice(&sized);
        out
    }

    fn pack(&self, body: &[u8]) -> io::Result<Vec<u8>> {
        let plain = Self::plain_bytes(body);
        match &self.0 {
            Some(c) => c.seal(&plain),
            None => Ok(plain),
        }
    }

    /// Total on-disk size of a header with this body.
    fn total(&self, body: &[u8]) -> u64 {
        let mut t = Vec::new();
        vint::put(&mut t, body.len() as u64);
        let plain = 4 + t.len() + body.len();
        match &self.0 {
            Some(_) => crate::crypto::HeaderCipher::sealed_len(plain) as u64,
            None => plain as u64,
        }
    }

    fn write<W: Write>(&self, out: &mut W, body: &[u8]) -> io::Result<()> {
        out.write_all(&self.pack(body)?)
    }

    /// Signature, optional archive-encryption header, main header.
    fn volume_start(&self, solid: bool, volume: Option<u32>) -> io::Result<Vec<u8>> {
        let mut head = SIGNATURE.to_vec();
        if let Some(c) = &self.0 {
            head.extend_from_slice(&Self::plain_bytes(&c.header_body()));
        }
        head.extend_from_slice(&self.pack(&main_header_body(solid, volume))?);
        Ok(head)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Minimal structural parser used only to check what we wrote.
    fn parse(buf: &[u8]) -> Vec<(u64, Vec<u8>, Vec<u8>)> {
        assert_eq!(&buf[..8], &SIGNATURE);
        let mut pos = 8;
        let mut out = vec![];
        while pos < buf.len() {
            let crc = u32::from_le_bytes(buf[pos..pos + 4].try_into().unwrap());
            let (size, n) = vint::get(&buf[pos + 4..]).unwrap();
            let start = pos + 4;
            let end = start + n + size as usize;
            assert_eq!(crc32(&buf[start..end]), crc, "header CRC");
            let body = &buf[start + n..end];
            let (ty, tn) = vint::get(body).unwrap();
            let (hflags, hn) = vint::get(&body[tn..]).unwrap();
            let mut data = vec![];
            pos = end;
            if hflags & HFLAG_DATA != 0 {
                let (ds, _) = vint::get(&body[tn + hn..]).unwrap();
                data = buf[pos..pos + ds as usize].to_vec();
                pos += ds as usize;
            }
            out.push((ty, body.to_vec(), data));
        }
        out
    }

    #[test]
    fn empty_archive_has_main_and_end() {
        let mut buf = Vec::new();
        Writer::new(&mut buf).unwrap().finish().unwrap();
        let h = parse(&buf);
        assert_eq!(h.iter().map(|x| x.0).collect::<Vec<_>>(), [1, 5]);
        // Known-good shape: sig + main (CRC,size=3,1,0,0) + end.
        assert_eq!(buf.len(), 8 + 4 + 1 + 3 + 4 + 1 + 3);
    }

    #[test]
    fn files_and_dirs_roundtrip_structure() {
        let mut buf = Vec::new();
        let mut w = Writer::new(&mut buf).unwrap();
        let e = Entry {
            mtime: Some(1_700_000_000),
            ..Entry::default()
        };
        w.add_dir("d", &e).unwrap();
        w.add_file("d/ü.txt", b"hello", &e).unwrap();
        w.add_file("empty", b"", &e).unwrap();
        w.add_file_reader("r", io::Cursor::new(vec![7u8; 1_000_000]), &e)
            .unwrap();
        w.finish().unwrap();
        let h = parse(&buf);
        assert_eq!(
            h.iter().map(|x| x.0).collect::<Vec<_>>(),
            [1, 2, 2, 2, 2, 5]
        );
        assert_eq!(h[2].2, b"hello");
        assert!(h[3].2.is_empty());
        assert_eq!(h[4].2.len(), 1_000_000);
    }

    #[test]
    fn name_validation() {
        for bad in ["", "/abs", "a/../b", "..", "a//b", "a\\b", "./a"] {
            assert!(clean_name(bad).is_err(), "{bad:?}");
        }
        assert_eq!(clean_name("a/b/").unwrap(), "a/b");
    }

    #[test]
    fn reader_shrinking_is_detected_not_silent() {
        struct Flaky(bool);
        impl Read for Flaky {
            fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
                if self.0 {
                    return Ok(0);
                }
                self.0 = true;
                b[0] = 1;
                Ok(1)
            }
        }
        impl Seek for Flaky {
            fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
                Ok(0)
            }
        }
        let mut w = Writer::new(Vec::new()).unwrap();
        assert!(matches!(
            w.add_file_reader("x", Flaky(false), &Entry::default()),
            Err(Error::SourceChanged)
        ));
    }
}
