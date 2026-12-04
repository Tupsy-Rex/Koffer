//! FreeArc archives (`.arc`, and the `.bin` parts of game repacks), read natively.
//!
//! Layout, as written by FreeArc 0.67: the archive starts with "ArC\x01". Each control block
//! (header, directory, footer) is followed by a descriptor: signature, block type, compressor
//! name, original size, packed size and CRC32. The footer descriptor is the last one in the file;
//! its block lists where every other control block starts. A directory block lists solid data
//! blocks (file count, method chain, position, packed size) followed by the files: folder names,
//! file names with their folder, sizes, times, folder flags and CRC32s.
//!
//! Listing always works (control blocks use plain LZMA). Extracting needs every method of a
//! block's chain: "storing" and LZMA are built in. Repack tools add their own methods, several of
//! them closed source; those blocks are reported by name instead of failing vaguely.

use super::arcpipe;
use super::entry::{normalize, Entry, Props};
use super::job::{Ctx, OpError, OpResult};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const SIG: &[u8; 4] = b"ArC\x01";
const DIR_BLOCK: u64 = 3;
const FOOTER_BLOCK: u64 = 4;

/// True when the file starts with the FreeArc signature.
pub fn is_freearc(path: &Path) -> bool {
    let mut b = [0u8; 4];
    File::open(path).and_then(|mut f| f.read_exact(&mut b)).is_ok() && &b == SIG
}

fn bad(what: &str) -> OpError {
    OpError::Failed(format!("Not a readable FreeArc archive ({what})."))
}

/// FreeArc's variable-length integer: the number of low 1-bits in the first byte is the number of
/// extra bytes; the value is the little-endian number shifted right by the byte count.
fn varint(b: &[u8], i: &mut usize) -> OpResult<u64> {
    let first = *b.get(*i).ok_or_else(|| bad("truncated number"))?;
    let len = first.trailing_ones() as usize + 1;
    if len > 8 || *i + len > b.len() {
        return Err(bad("number out of range"));
    }
    let mut v = 0u64;
    for (k, byte) in b[*i..*i + len].iter().enumerate() {
        v |= u64::from(*byte) << (8 * k);
    }
    *i += len;
    Ok(v >> len)
}

fn cstr(b: &[u8], i: &mut usize) -> OpResult<String> {
    let end = b[*i..].iter().position(|&c| c == 0).ok_or_else(|| bad("unterminated name"))? + *i;
    let s = String::from_utf8_lossy(&b[*i..end]).into_owned();
    *i = end + 1;
    Ok(s)
}

fn u32le(b: &[u8], i: &mut usize) -> OpResult<u32> {
    let v = b.get(*i..*i + 4).ok_or_else(|| bad("truncated table"))?;
    *i += 4;
    Ok(u32::from_le_bytes([v[0], v[1], v[2], v[3]]))
}

/// Dictionary size from an "lzma:...:d1m" style method (default 1 MB, FreeArc's control blocks).
pub(crate) fn lzma_dict(method: &str) -> u32 {
    for part in method.split(':') {
        if let Some(d) = part.strip_prefix('d') {
            let (num, mul) = match d.chars().last() {
                Some('k') => (&d[..d.len() - 1], 1u64 << 10),
                Some('m') => (&d[..d.len() - 1], 1 << 20),
                Some('g') => (&d[..d.len() - 1], 1 << 30),
                Some('b') => (&d[..d.len() - 1], 1),
                _ => (d, 1 << 20),
            };
            if let Ok(n) = num.parse::<u64>() {
                return (n * mul).min(u64::from(u32::MAX)) as u32;
            }
        }
    }
    1 << 20
}

/// Decodes FreeArc's raw LZMA (no header; lc3 lp0 pb2, as FreeArc writes it) by putting the
/// classic 13-byte ".lzma" header in front: properties, dictionary size, unpacked size.
fn lzma_decode(method: &str, data: &[u8], orig: usize) -> OpResult<Vec<u8>> {
    let mut framed = Vec::with_capacity(13 + data.len());
    framed.push((2 * 5) * 9 + 3); // (pb * 5 + lp) * 9 + lc
    framed.extend_from_slice(&lzma_dict(method).max(4096).to_le_bytes());
    framed.extend_from_slice(&(orig as u64).to_le_bytes());
    framed.extend_from_slice(data);
    let stream = xz2::stream::Stream::new_lzma_decoder(u64::MAX).map_err(|e| OpError::Failed(e.to_string()))?;
    let mut out = Vec::with_capacity(orig);
    xz2::read::XzDecoder::new_stream(&framed[..], stream).read_to_end(&mut out)?;
    if out.len() != orig {
        return Err(bad("short LZMA block"));
    }
    Ok(out)
}

fn unpack_control(method: &str, data: Vec<u8>, orig: usize) -> OpResult<Vec<u8>> {
    match method.split(':').next().unwrap_or("") {
        "storing" => Ok(data),
        "lzma" => lzma_decode(method, &data, orig),
        m => Err(OpError::Failed(format!("FreeArc control block packed with \"{m}\", which Koffer cannot read yet."))),
    }
}

struct Descriptor {
    kind: u64,
    method: String,
    orig: u64,
    packed: u64,
}

fn descriptor(b: &[u8], at: usize) -> OpResult<Descriptor> {
    let mut i = at + 4;
    let kind = varint(b, &mut i)?;
    let method = cstr(b, &mut i)?;
    let orig = varint(b, &mut i)?;
    let packed = varint(b, &mut i)?;
    Ok(Descriptor { kind, method, orig, packed })
}

/// One file of a solid data block.
#[derive(Clone, Debug)]
pub struct ArcFile {
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub mtime: u32,
    pub crc: u32,
}

/// A solid data block: its files in order, the method chain and where its packed bytes are.
#[derive(Clone, Debug)]
pub struct DataBlock {
    pub method: String,
    pub pos: u64,
    pub packed: u64,
    pub files: Vec<ArcFile>,
}

fn read_at(f: &mut File, pos: u64, len: u64) -> OpResult<Vec<u8>> {
    if len > 1 << 30 {
        return Err(bad("control block too large"));
    }
    f.seek(SeekFrom::Start(pos))?;
    let mut v = vec![0u8; len as usize];
    f.read_exact(&mut v)?;
    Ok(v)
}

/// Reads all directory blocks of the archive.
pub fn blocks(path: &Path) -> OpResult<Vec<DataBlock>> {
    let mut f = File::open(path)?;
    let size = f.metadata()?.len();
    let tail_len = size.min(1 << 16);
    let tail = read_at(&mut f, size - tail_len, tail_len)?;
    let at = tail.windows(4).rposition(|w| w == SIG).ok_or_else(|| bad("no footer"))?;
    let d = descriptor(&tail, at)?;
    if d.kind != FOOTER_BLOCK {
        return Err(bad("last block is not the footer"));
    }
    let footer_pos = (size - tail_len + at as u64).checked_sub(d.packed).ok_or_else(|| bad("footer position"))?;
    let footer = unpack_control(&d.method, read_at(&mut f, footer_pos, d.packed)?, d.orig as usize)?;
    let mut i = 0;
    let n = varint(&footer, &mut i)?;
    let mut out = Vec::new();
    for _ in 0..n {
        let kind = varint(&footer, &mut i)?;
        let method = cstr(&footer, &mut i)?;
        let back = varint(&footer, &mut i)?;
        let orig = varint(&footer, &mut i)?;
        let packed = varint(&footer, &mut i)?;
        i += 4; // CRC32 of the packed block
        if kind != DIR_BLOCK {
            continue;
        }
        let pos = footer_pos.checked_sub(back).ok_or_else(|| bad("directory position"))?;
        let dir = unpack_control(&method, read_at(&mut f, pos, packed)?, orig as usize)?;
        out.extend(parse_dir(&dir, pos)?);
    }
    Ok(out)
}

fn parse_dir(d: &[u8], dir_pos: u64) -> OpResult<Vec<DataBlock>> {
    let mut i = 0;
    let nb = varint(d, &mut i)? as usize;
    if nb > 1 << 20 {
        return Err(bad("too many blocks"));
    }
    let counts: Vec<u64> = (0..nb).map(|_| varint(d, &mut i)).collect::<OpResult<_>>()?;
    let methods: Vec<String> = (0..nb).map(|_| cstr(d, &mut i)).collect::<OpResult<_>>()?;
    let offsets: Vec<u64> = (0..nb).map(|_| varint(d, &mut i)).collect::<OpResult<_>>()?;
    let packed: Vec<u64> = (0..nb).map(|_| varint(d, &mut i)).collect::<OpResult<_>>()?;
    let nd = varint(d, &mut i)? as usize;
    if nd > d.len() {
        return Err(bad("too many folders"));
    }
    let dirs: Vec<String> = (0..nd).map(|_| cstr(d, &mut i)).collect::<OpResult<_>>()?;
    let nf: u64 = counts.iter().sum();
    if nf > d.len() as u64 {
        return Err(bad("too many files"));
    }
    let nf = nf as usize;
    let names: Vec<String> = (0..nf).map(|_| cstr(d, &mut i)).collect::<OpResult<_>>()?;
    let dir_of: Vec<u64> = (0..nf).map(|_| varint(d, &mut i)).collect::<OpResult<_>>()?;
    let sizes: Vec<u64> = (0..nf).map(|_| varint(d, &mut i)).collect::<OpResult<_>>()?;
    let times: Vec<u32> = (0..nf).map(|_| u32le(d, &mut i)).collect::<OpResult<_>>()?;
    let flags = d.get(i..i + nf).ok_or_else(|| bad("truncated folder flags"))?.to_vec();
    i += nf;
    let crcs: Vec<u32> = (0..nf).map(|_| u32le(d, &mut i)).collect::<OpResult<_>>()?;
    let mut files = (0..nf).map(|k| {
        let dir = dirs.get(dir_of[k] as usize).map(String::as_str).unwrap_or("");
        let full = if dir.is_empty() { names[k].clone() } else { format!("{dir}/{}", names[k]) };
        ArcFile { path: full.replace('\\', "/"), is_dir: flags[k] != 0, size: sizes[k], mtime: times[k], crc: crcs[k] }
    });
    let mut out = Vec::with_capacity(nb);
    for b in 0..nb {
        let pos = dir_pos.checked_sub(offsets[b]).ok_or_else(|| bad("block position"))?;
        out.push(DataBlock { method: methods[b].clone(), pos, packed: packed[b], files: files.by_ref().take(counts[b] as usize).collect() });
    }
    Ok(out)
}

/// Short names of a method chain: "srep:m3f+lzma:d64m" -> ["srep", "lzma"].
fn chain(method: &str) -> Vec<String> {
    method.split('+').map(|m| m.split(':').next().unwrap_or("").to_string()).collect()
}

/// Methods made by repack tools whose source code is not published.
const CLOSED: &[&str] = &["lolz", "lollypop", "magic", "magic2", "magic2l", "xt", "xtool", "oodle", "kraken", "leviathan", "razor"];

pub fn list(path: &Path) -> OpResult<(Vec<Entry>, Props)> {
    let blocks = blocks(path)?;
    let mut entries = Vec::new();
    let mut methods: Vec<String> = Vec::new();
    for b in &blocks {
        let short = chain(&b.method).join("+");
        if !b.files.iter().all(|f| f.is_dir) && !methods.contains(&short) {
            methods.push(short.clone());
        }
        for f in &b.files {
            let p = normalize(&f.path);
            if p.is_empty() {
                continue;
            }
            entries.push(Entry {
                path: p,
                is_dir: f.is_dir,
                size: if f.is_dir { 0 } else { f.size },
                packed: None,
                mtime: Some(i64::from(f.mtime)),
                crc: if f.is_dir { String::new() } else { format!("{:08X}", f.crc) },
                method: if f.is_dir { String::new() } else { short.clone() },
                attrs: String::new(),
                encrypted: false,
                synthetic: false,
                unsafe_path: super::entry::is_unsafe_raw(&f.path),
            });
        }
    }
    let props = Props {
        kind: "FreeArc".into(),
        method: methods.join(", "),
        physical_size: std::fs::metadata(path).ok().map(|m| m.len()),
        solid: true,
        ..Default::default()
    };
    Ok((entries, props))
}

fn selected(p: &str, sel: &[String]) -> bool {
    sel.is_empty() || sel.iter().any(|s| super::entry::is_under(p, s))
}

/// Unpacks into a temporary folder and checks every CRC32; true when nothing was damaged.
pub fn test(ctx: &Ctx, path: &Path, sel: &[String]) -> OpResult<bool> {
    let tmp = super::util::new_temp_dir("freearc-test");
    let r = extract(ctx, path, &tmp, sel);
    let _ = std::fs::remove_dir_all(&tmp);
    r?;
    Ok(ctx.messages().is_empty())
}

/// Extracts the selected entries. Blocks whose methods Koffer cannot decode are skipped and
/// reported by name; folders are always created. Repack parts are first checked against the
/// MD5 list that comes with them.
pub fn extract(ctx: &Ctx, path: &Path, dest: &Path, sel: &[String]) -> OpResult<()> {
    let blocks = blocks(path)?;
    let mut unsupported: Vec<String> = Vec::new();
    let mut skipped_files = 0usize;
    // per block: decoding stages and how far decoding has to go (end of the last wanted file)
    let mut work = Vec::new();
    for b in &blocks {
        for x in b.files.iter().filter(|x| x.is_dir && selected(&normalize(&x.path), sel)) {
            std::fs::create_dir_all(dest.join(normalize(&x.path)))?;
        }
        let mut at = 0u64;
        let mut stop_at = 0u64;
        for x in b.files.iter().filter(|x| !x.is_dir) {
            at += x.size;
            if selected(&normalize(&x.path), sel) {
                stop_at = at;
            }
        }
        let wanted = b.files.iter().filter(|x| !x.is_dir && selected(&normalize(&x.path), sel)).count();
        if wanted == 0 {
            continue;
        }
        match arcpipe::plan(&b.method) {
            Ok(stages) => work.push((b, stages, stop_at)),
            Err(missing) => {
                for m in missing {
                    if !unsupported.contains(&m) {
                        unsupported.push(m);
                    }
                }
                skipped_files += wanted;
            }
        }
    }
    let grand: u64 = work.iter().map(|w| w.2).sum::<u64>().max(1);
    if !work.is_empty() {
        arcpipe::check_md5(ctx, path)?;
    }
    let tmp = dest.join(format!(".koffer-solid-{}", std::process::id()));
    let mut crc_ok = 0usize;
    let mut crc_bad: Vec<String> = Vec::new();
    let mut base = 0u64;
    let res = (|| -> OpResult<()> {
        for (b, stages, stop_at) in &work {
            let mut files = Vec::new();
            let mut wanted_paths = std::collections::HashSet::new();
            for (i, x) in b.files.iter().filter(|x| !x.is_dir).enumerate() {
                let p = normalize(&x.path);
                let out = if selected(&p, sel) && !p.is_empty() {
                    wanted_paths.insert(dest.join(&p));
                    dest.join(&p)
                } else {
                    tmp.join(i.to_string())
                };
                files.push(arcpipe::OutFile { path: out, size: x.size, mtime: x.mtime, crc: x.crc });
            }
            let block_total: u64 = files.iter().map(|f| f.size).sum();
            let mut f = File::open(path)?;
            f.seek(SeekFrom::Start(b.pos))?;
            let start = base;
            let mut prog = |pos: u64, p: &Path| {
                let shown = p.strip_prefix(dest).map(|r| r.to_string_lossy().to_string()).unwrap_or_default();
                ctx.progress(((start + pos.min(*stop_at)) * 100 / grand) as u32, &shown);
            };
            let mut solid = arcpipe::Solid::new(ctx, files, *stop_at, &mut prog);
            arcpipe::decode_block(stages, f.take(b.packed), block_total, &mut solid)?;
            crc_ok += solid.crc_ok;
            for p in solid.crc_bad.iter().filter(|p| wanted_paths.contains(*p)) {
                crc_bad.push(p.strip_prefix(dest).unwrap_or(p).to_string_lossy().to_string());
            }
            base += stop_at;
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    res?;
    if !crc_bad.is_empty() {
        if crc_ok == 0 {
            ctx.msg("The checksums stored in this archive use a scheme Koffer does not know, so the extracted files could not be checked against them.");
        } else {
            for p in crc_bad {
                ctx.msg(format!("{p}: CRC mismatch, the data is damaged"));
            }
        }
    }
    if !unsupported.is_empty() {
        let closed: Vec<&String> = unsupported.iter().filter(|m| CLOSED.contains(&m.as_str())).collect();
        let open: Vec<&String> = unsupported.iter().filter(|m| !CLOSED.contains(&m.as_str())).collect();
        let mut msg = format!("{skipped_files} file(s) were not extracted. ");
        if !closed.is_empty() {
            msg += &format!(
                "They are packed with {}, made by repack tools whose source code is not published, so no other program can unpack them. Run the installer that came with them (setup.exe) through Wine instead. ",
                closed.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
            );
        }
        if !open.is_empty() {
            msg += &format!("Koffer cannot decode {} yet.", open.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", "));
        }
        return Err(OpError::Failed(msg.trim().to_string()));
    }
    ctx.progress(100, "");
    Ok(())
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::job::Choice;

    fn vint(v: u64, out: &mut Vec<u8>) {
        assert!(v < 1 << 14);
        if v < 128 {
            out.push((v << 1) as u8);
        } else {
            out.extend_from_slice(&(((v << 2) | 1) as u16).to_le_bytes());
        }
    }

    fn cs(s: &str, out: &mut Vec<u8>) {
        out.extend_from_slice(s.as_bytes());
        out.push(0);
    }

    fn desc(kind: u64, len: usize, out: &mut Vec<u8>) {
        out.extend_from_slice(SIG);
        vint(kind, out);
        cs("storing", out);
        vint(len as u64, out);
        vint(len as u64, out);
        out.extend_from_slice(&[0; 4]);
    }

    /// A stored archive: docs/a.txt and b.txt in one block, c.bin in a second block packed with
    /// a closed method.
    fn sample(damage: bool) -> Vec<u8> {
        let a = b"hello freearc";
        let b = b"second file";
        let mut out = SIG.to_vec();
        let block1 = out.len();
        out.extend_from_slice(a);
        out.extend_from_slice(b);
        if damage {
            out[block1] ^= 1;
        }
        let block2 = out.len();
        out.extend_from_slice(b"????");
        let dir_pos = out.len();
        let mut d = Vec::new();
        vint(2, &mut d);
        vint(3, &mut d); // docs folder, a.txt, b.txt
        vint(1, &mut d);
        cs("storing", &mut d);
        cs("lolz:dtb1", &mut d);
        vint((dir_pos - block1) as u64, &mut d);
        vint((dir_pos - block2) as u64, &mut d);
        vint((a.len() + b.len()) as u64, &mut d);
        vint(4, &mut d);
        vint(2, &mut d);
        cs("", &mut d);
        cs("docs", &mut d);
        for n in ["docs", "a.txt", "b.txt", "c.bin"] {
            cs(n, &mut d);
        }
        for k in [0, 1, 0, 0] {
            vint(k, &mut d);
        }
        for n in [0, a.len(), b.len(), 4] {
            vint(n as u64, &mut d);
        }
        for _ in 0..4 {
            d.extend_from_slice(&1_600_000_000u32.to_le_bytes());
        }
        d.extend_from_slice(&[1, 0, 0, 0]);
        for c in [0, crc32fast::hash(a), crc32fast::hash(b), 0] {
            d.extend_from_slice(&c.to_le_bytes());
        }
        d.push(0);
        out.extend_from_slice(&d);
        desc(DIR_BLOCK, d.len(), &mut out);
        let footer_pos = out.len();
        let mut f = Vec::new();
        vint(1, &mut f);
        vint(DIR_BLOCK, &mut f);
        cs("storing", &mut f);
        vint((footer_pos - dir_pos) as u64, &mut f);
        vint(d.len() as u64, &mut f);
        vint(d.len() as u64, &mut f);
        f.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&f);
        desc(FOOTER_BLOCK, f.len(), &mut out);
        out
    }

    #[test]
    fn lists_extracts_and_names_closed_methods() {
        let dir = crate::core::util::new_temp_dir("freearc");
        let arc = dir.join("fg-01.bin");
        std::fs::write(&arc, sample(false)).unwrap();
        assert!(is_freearc(&arc));
        let (entries, props) = list(&arc).unwrap();
        let paths: Vec<&str> = entries.iter().map(|e| e.path.as_str()).collect();
        assert!(paths.contains(&"docs/a.txt") && paths.contains(&"b.txt") && paths.contains(&"c.bin"), "{paths:?}");
        assert_eq!(props.kind, "FreeArc");

        let ctx = Ctx::silent(Choice::YesAll);
        let out = dir.join("out");
        let err = extract(&ctx, &arc, &out, &[]).unwrap_err().to_string();
        assert!(err.contains("lolz") && err.contains("1 file"), "{err}");
        assert_eq!(std::fs::read(out.join("docs/a.txt")).unwrap(), b"hello freearc");
        assert_eq!(std::fs::read(out.join("b.txt")).unwrap(), b"second file");

        let ctx = Ctx::silent(Choice::YesAll);
        extract(&ctx, &arc, &dir.join("one"), &["b.txt".to_string()]).unwrap();
        assert!(dir.join("one/b.txt").exists() && !dir.join("one/docs/a.txt").exists());

        std::fs::write(&arc, sample(true)).unwrap();
        let ctx = Ctx::silent(Choice::YesAll);
        assert!(!test(&ctx, &arc, &["docs".to_string()]).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
