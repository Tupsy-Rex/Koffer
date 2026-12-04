//! Streaming decoding of FreeArc solid blocks packed with repack method chains, such as
//! "srep:m5f+msc:tak=9+4x4:b64mb:bcm" or "srep:m3f:l256+dispack070+delta+lollypop". Methods are
//! listed in the order they were applied, so decoding runs right to left.
//!
//! Blocks can be many gigabytes, so nothing is held in memory whole: the output goes straight
//! into the destination files (`Solid`), and SREP reads its matches back from them.

use super::bcm;
use super::delta::DeltaReader;
use super::dispack::DispackReader;
use super::lollypop::LollypopReader;
use super::job::{Ctx, OpError, OpResult};
use super::msc::MscReader;
use super::srep::{self, History};
use std::fs::File;
use std::io::{Read, Write};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

/// One decoding step.
#[derive(Debug, PartialEq)]
pub enum Stage {
    Store,
    Lzma(String),
    Bcm,
    Bcm4x4,
    Msc,
    Lollypop,
    Delta,
    Dispack,
    Srep,
}

/// Turns a method chain into decoding stages, outermost first. On failure returns the method
/// names Koffer cannot decode.
pub fn plan(method: &str) -> Result<Vec<Stage>, Vec<String>> {
    let parts: Vec<&str> = method.split('+').collect();
    let mut stages = Vec::new();
    let mut missing = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        let mut fields = part.split(':');
        let name = fields.next().unwrap_or("");
        let stage = match name {
            "storing" => Some(Stage::Store),
            // FreeArc's LZMA blocks carry no end marker, so the unpacked size must be known
            "lzma" if parts.len() == 1 => Some(Stage::Lzma(part.to_string())),
            "bcm" => Some(Stage::Bcm),
            "4x4" => match part.rsplit(':').next() {
                Some("bcm") => Some(Stage::Bcm4x4),
                _ => {
                    missing.push(part.rsplit(':').next().unwrap_or("4x4").to_string());
                    None
                }
            },
            "msc" => Some(Stage::Msc),
            "lollypop" => Some(Stage::Lollypop),
            "delta" => Some(Stage::Delta),
            "dispack" | "dispack070" => Some(Stage::Dispack),
            // SREP reads back its own output, so it has to be the last step of decoding
            "srep" if i == 0 => Some(Stage::Srep),
            _ => {
                missing.push(name.to_string());
                None
            }
        };
        stages.extend(stage);
    }
    if missing.is_empty() {
        stages.reverse();
        Ok(stages)
    } else {
        Err(missing)
    }
}

/// Reads FreeArc's 4x4 framing and decodes its BCM chunks on several threads, in order.
struct Bcm4x4Reader<R: Read> {
    inner: R,
    threads: usize,
    started: bool,
    ready: std::collections::VecDeque<Vec<u8>>,
    at: usize,
    eof: bool,
}

impl<R: Read> Bcm4x4Reader<R> {
    fn new(inner: R) -> Self {
        // a 64 MB chunk needs about 450 MB while it is decoded
        let cpus = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2);
        let avail = super::util::available_memory().unwrap_or(4 << 30);
        let threads = cpus.min(6).min((avail / (600 << 20)) as usize).max(1);
        Bcm4x4Reader { inner, threads, started: false, ready: Default::default(), at: 0, eof: false }
    }

    fn fill(&mut self) -> OpResult<()> {
        if !self.started {
            let mut v = [0u8; 4];
            self.inner.read_exact(&mut v)?;
            if v != [0; 4] {
                return Err(OpError::Failed("Unknown 4x4 version.".into()));
            }
            self.started = true;
        }
        let mut batch = Vec::new();
        while batch.len() < self.threads {
            let mut h = [0u8; 8];
            match read_full(&mut self.inner, &mut h)? {
                0 => {
                    self.eof = true;
                    break;
                }
                8 => {}
                _ => return Err(OpError::Failed("Damaged 4x4 data: truncated chunk header.".into())),
            }
            let orig = u32::from_le_bytes(h[0..4].try_into().unwrap());
            let n = u32::from_le_bytes(h[4..8].try_into().unwrap()) as usize;
            if n > 1 << 30 {
                return Err(OpError::Failed("Damaged 4x4 data: chunk too large.".into()));
            }
            let mut d = vec![0u8; n];
            self.inner.read_exact(&mut d).map_err(|_| OpError::Failed("Damaged 4x4 data: truncated chunk.".into()))?;
            batch.push((orig, d));
        }
        let out: Vec<OpResult<Vec<u8>>> = std::thread::scope(|s| {
            let hs: Vec<_> = batch
                .into_iter()
                .map(|(orig, d)| s.spawn(move || if orig == u32::MAX { Ok(d) } else { bcm::decode(&d, orig as usize) }))
                .collect();
            hs.into_iter().map(|h| h.join().unwrap_or_else(|_| Err(OpError::Failed("BCM decoder crashed".into())))).collect()
        });
        for r in out {
            self.ready.push_back(r?);
        }
        Ok(())
    }
}

impl<R: Read> Read for Bcm4x4Reader<R> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        loop {
            if let Some(front) = self.ready.front() {
                if self.at < front.len() {
                    let n = out.len().min(front.len() - self.at);
                    out[..n].copy_from_slice(&front[self.at..self.at + n]);
                    self.at += n;
                    return Ok(n);
                }
                self.ready.pop_front();
                self.at = 0;
                continue;
            }
            if self.eof {
                return Ok(0);
            }
            self.fill().map_err(|e| std::io::Error::other(e.to_string()))?;
        }
    }
}

fn read_full(r: &mut impl Read, buf: &mut [u8]) -> OpResult<usize> {
    let mut got = 0;
    while got < buf.len() {
        match r.read(&mut buf[got..])? {
            0 => break,
            n => got += n,
        }
    }
    Ok(got)
}

fn io_err(e: std::io::Error) -> OpError {
    // errors raised by our own readers carry their message through io::Error::other
    match e.kind() {
        std::io::ErrorKind::Other => OpError::Failed(e.to_string()),
        _ => OpError::from(e),
    }
}

/// One file of the solid block as it is written out.
pub struct OutFile {
    pub path: PathBuf,
    pub size: u64,
    pub mtime: u32,
    pub crc: u32,
}

const STOP: &str = "\u{0}koffer-stop";

/// The decoded block, written into its files one after another.
pub struct Solid<'a> {
    ctx: &'a Ctx,
    files: Vec<OutFile>,
    starts: Vec<u64>,
    cur: usize,
    cur_file: Option<File>,
    cur_done: u64,
    hasher: crc32fast::Hasher,
    pos: u64,
    /// decoding stops once this many bytes are out (the end of the last wanted file)
    stop_at: u64,
    reader: Option<(usize, File)>,
    pub crc_ok: usize,
    pub crc_bad: Vec<PathBuf>,
    progress: &'a mut dyn FnMut(u64, &Path),
}

impl<'a> Solid<'a> {
    pub fn new(ctx: &'a Ctx, files: Vec<OutFile>, stop_at: u64, progress: &'a mut dyn FnMut(u64, &Path)) -> Self {
        let mut at = 0;
        let starts = files
            .iter()
            .map(|f| {
                let s = at;
                at += f.size;
                s
            })
            .collect();
        Solid { ctx, files, starts, cur: 0, cur_file: None, cur_done: 0, hasher: crc32fast::Hasher::new(), pos: 0, stop_at, reader: None, crc_ok: 0, crc_bad: vec![], progress }
    }

    fn open_current(&mut self) -> OpResult<()> {
        while self.cur < self.files.len() && self.cur_file.is_none() {
            let f = &self.files[self.cur];
            if let Some(parent) = f.path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            self.cur_file = Some(std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).open(&f.path)?);
            self.cur_done = 0;
            self.hasher = crc32fast::Hasher::new();
            if f.size == 0 {
                self.finish_current()?;
            }
        }
        Ok(())
    }

    fn finish_current(&mut self) -> OpResult<()> {
        let f = &self.files[self.cur];
        let file = self.cur_file.take().unwrap();
        let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(f.mtime as u64);
        let _ = file.set_modified(t);
        let crc = std::mem::replace(&mut self.hasher, crc32fast::Hasher::new()).finalize();
        if f.size > 0 {
            if crc == f.crc {
                self.crc_ok += 1;
            } else {
                self.crc_bad.push(f.path.clone());
            }
        }
        (self.progress)(self.pos, &f.path);
        self.cur += 1;
        Ok(())
    }

    /// Writes the rest of the input (blocks without SREP).
    fn copy_from(&mut self, r: &mut impl Read) -> OpResult<()> {
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = r.read(&mut buf).map_err(io_err)?;
            if n == 0 {
                return Ok(());
            }
            self.append(&buf[..n])?;
        }
    }
}

impl History for Solid<'_> {
    fn append(&mut self, mut data: &[u8]) -> OpResult<()> {
        self.ctx.checkpoint()?;
        while !data.is_empty() {
            self.open_current()?;
            if self.cur >= self.files.len() {
                return Err(OpError::Failed("The block holds more data than its files.".into()));
            }
            let left = self.files[self.cur].size - self.cur_done;
            let n = (data.len() as u64).min(left) as usize;
            self.cur_file.as_mut().unwrap().write_all(&data[..n])?;
            self.hasher.update(&data[..n]);
            self.cur_done += n as u64;
            self.pos += n as u64;
            data = &data[n..];
            if self.cur_done == self.files[self.cur].size {
                self.finish_current()?;
            }
        }
        self.open_current()?;
        (self.progress)(self.pos, self.files.get(self.cur).map(|f| f.path.as_path()).unwrap_or(Path::new("")));
        if self.pos >= self.stop_at {
            return Err(OpError::Failed(STOP.into()));
        }
        Ok(())
    }

    fn read_at(&mut self, mut pos: u64, mut buf: &mut [u8]) -> OpResult<()> {
        while !buf.is_empty() {
            let i = self.starts.partition_point(|&s| s <= pos).saturating_sub(1);
            let (start, size) = (self.starts[i], self.files[i].size);
            let n = (buf.len() as u64).min(start + size - pos) as usize;
            if n == 0 {
                return Err(OpError::Failed("Damaged SREP data: match past the decoded data.".into()));
            }
            if i == self.cur {
                self.cur_file.as_ref().unwrap().read_exact_at(&mut buf[..n], pos - start)?;
            } else {
                if self.reader.as_ref().map(|r| r.0) != Some(i) {
                    self.reader = Some((i, File::open(&self.files[i].path)?));
                }
                self.reader.as_ref().unwrap().1.read_exact_at(&mut buf[..n], pos - start)?;
            }
            pos += n as u64;
            buf = &mut buf[n..];
        }
        Ok(())
    }
}

/// Decodes one block from `input` (its packed bytes) into `out`.
pub fn decode_block(stages: &[Stage], input: impl Read + Send, total: u64, out: &mut Solid) -> OpResult<()> {
    let mut r: Box<dyn Read + Send + '_> = Box::new(std::io::BufReader::with_capacity(1 << 20, input));
    let mut srep_last = false;
    for s in stages {
        r = match s {
            Stage::Store => r,
            Stage::Lzma(m) => {
                let mut head = vec![(2 * 5) * 9 + 3];
                head.extend_from_slice(&super::freearc::lzma_dict(m).max(4096).to_le_bytes());
                head.extend_from_slice(&total.to_le_bytes());
                let stream = xz2::stream::Stream::new_lzma_decoder(u64::MAX).map_err(|e| OpError::Failed(e.to_string()))?;
                Box::new(xz2::read::XzDecoder::new_stream(std::io::Cursor::new(head).chain(r), stream))
            }
            Stage::Bcm => {
                let mut all = Vec::new();
                r.take(1 << 30).read_to_end(&mut all)?;
                Box::new(std::io::Cursor::new(bcm::decode(&all, total as usize)?))
            }
            Stage::Bcm4x4 => Box::new(std::io::BufReader::with_capacity(1 << 20, Bcm4x4Reader::new(r))),
            Stage::Msc => Box::new(std::io::BufReader::with_capacity(1 << 20, MscReader::new(r, &super::tak::decode))),
            Stage::Lollypop => Box::new(std::io::BufReader::with_capacity(1 << 20, LollypopReader::new(r))),
            Stage::Delta => Box::new(std::io::BufReader::with_capacity(1 << 20, DeltaReader::new(r))),
            Stage::Dispack => Box::new(std::io::BufReader::with_capacity(1 << 20, DispackReader::new(r))),
            Stage::Srep => {
                srep_last = true;
                r
            }
        };
    }
    let res = if srep_last { srep::decode(&mut r, out, |_| Ok(())).map(|_| ()) } else { out.copy_from(&mut r) };
    match res {
        Err(OpError::Failed(m)) if m == STOP => Ok(()),
        Err(e) => Err(e),
        Ok(()) if out.pos < out.stop_at.min(total) => Err(OpError::Failed("The packed data ended early.".into())),
        Ok(()) => Ok(()),
    }
}

/// MD5 (RFC 1321), used to check repack parts against the lists that come with them.
pub struct Md5 {
    s: [u32; 4],
    buf: Vec<u8>,
    len: u64,
}

impl Default for Md5 {
    fn default() -> Self {
        Md5 { s: [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476], buf: Vec::with_capacity(64), len: 0 }
    }
}

impl Md5 {
    /// floor(abs(sin(i + 1)) * 2^32)
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
        0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
        0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
    ];
    const R: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];

    fn block(&mut self, b: &[u8]) {
        let m: Vec<u32> = b.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect();
        let [mut a, mut bb, mut c, mut d] = self.s;
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((bb & c) | (!bb & d), i),
                1 => ((d & bb) | (!d & c), (5 * i + 1) % 16),
                2 => (bb ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (bb | !d), (7 * i) % 16),
            };
            let t = d;
            d = c;
            c = bb;
            bb = bb.wrapping_add(a.wrapping_add(f).wrapping_add(Self::K[i]).wrapping_add(m[g]).rotate_left(Self::R[i]));
            a = t;
        }
        for (s, v) in self.s.iter_mut().zip([a, bb, c, d]) {
            *s = s.wrapping_add(v);
        }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.len += data.len() as u64;
        if !self.buf.is_empty() {
            let n = (64 - self.buf.len()).min(data.len());
            self.buf.extend_from_slice(&data[..n]);
            data = &data[n..];
            if self.buf.len() == 64 {
                let b = std::mem::take(&mut self.buf);
                self.block(&b);
                self.buf = b;
                self.buf.clear();
            }
        }
        let (chunks, rest) = data.as_chunks::<64>();
        for c in chunks {
            self.block(c);
        }
        self.buf.extend_from_slice(rest);
    }

    pub fn hex(mut self) -> String {
        let bits = self.len.wrapping_mul(8);
        let mut pad = vec![0x80u8];
        pad.resize((55usize.wrapping_sub(self.len as usize % 64)) % 64 + 1, 0);
        pad.extend_from_slice(&bits.to_le_bytes());
        let len = self.len;
        self.update(&pad);
        self.len = len;
        self.s.iter().flat_map(|w| w.to_le_bytes()).map(|b| format!("{b:02x}")).collect()
    }
}

/// The MD5 that a repack's "MD5" folder lists for this part, if there is one.
pub fn listed_md5(part: &Path) -> Option<String> {
    let name = part.file_name()?.to_string_lossy().to_lowercase();
    let dir = part.parent()?.join("MD5");
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        if !e.file_name().to_string_lossy().to_lowercase().ends_with(".md5") {
            continue;
        }
        let text = String::from_utf8_lossy(&std::fs::read(e.path()).ok()?).to_string();
        for line in text.lines() {
            let line = line.trim();
            if line.len() < 34 || line.starts_with(';') {
                continue;
            }
            let (hash, file) = line.split_at(32);
            let file = file.trim_start_matches([' ', '*']).replace('\\', "/").to_lowercase();
            if file.rsplit('/').next() == Some(name.as_str()) && hash.chars().all(|c| c.is_ascii_hexdigit()) {
                return Some(hash.to_lowercase());
            }
        }
    }
    None
}

/// Checks a repack part against the MD5 list next to it, reporting progress.
pub fn check_md5(ctx: &Ctx, part: &Path) -> OpResult<()> {
    // KOFFER_SKIP_REPACK_MD5=1 skips the check (to recover what is readable from a damaged part)
    if std::env::var_os("KOFFER_SKIP_REPACK_MD5").is_some() {
        return Ok(());
    }
    let Some(want) = listed_md5(part) else { return Ok(()) };
    let mut f = File::open(part)?;
    let total = f.metadata()?.len().max(1);
    let name = part.file_name().unwrap_or_default().to_string_lossy().to_string();
    let mut h = Md5::default();
    let mut buf = vec![0u8; 4 << 20];
    let mut done = 0u64;
    loop {
        ctx.checkpoint()?;
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        done += n as u64;
        ctx.progress((done * 100 / total) as u32, &format!("Checking {name}"));
    }
    if h.hex() != want {
        return Err(OpError::Failed(format!(
            "{name} does not match the MD5 list that came with it, so the download is incomplete or damaged. Let your download program check and finish it (for torrents: \"Force recheck\"), then try again."
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn md5_known_values() {
        let md5 = |s: &[u8]| {
            let mut h = Md5::default();
            h.update(s);
            h.hex()
        };
        assert_eq!(md5(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5(b"The quick brown fox jumps over the lazy dog"), "9e107d9d372bb6826bd81d3542a419d6");
        let long = vec![b'a'; 1000];
        let mut h = Md5::default();
        for c in long.chunks(7) {
            h.update(c);
        }
        assert_eq!(h.hex(), md5(&long));
    }

    #[test]
    fn plans_repack_chains() {
        assert_eq!(plan("srep:m5f+msc:raw=1:tak=9+4x4:b64mb:bcm"), Ok(vec![Stage::Bcm4x4, Stage::Msc, Stage::Srep]));
        assert_eq!(plan("storing"), Ok(vec![Stage::Store]));
        assert_eq!(
            plan("srep:m3f:l256+dispack070+delta+lollypop:d1024:al1"),
            Ok(vec![Stage::Lollypop, Stage::Delta, Stage::Dispack, Stage::Srep])
        );
        assert_eq!(plan("srep+magic2:d64m"), Err(vec!["magic2".to_string()]));
        assert_eq!(plan("srep+lzma"), Err(vec!["lzma".to_string()]));
        assert_eq!(plan("msc+srep"), Err(vec!["srep".to_string()]));
    }
}
