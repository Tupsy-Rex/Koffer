//! Decoder for SREP streams (huge-dictionary LZ77 preprocessor by Bulat Ziganshin), written
//! for Koffer from the published description of the format; it shares no code with SREP.
//!
//! Stream: four little-endian u32 words: 0x26351817, "SREP", flags (format version in the low
//! byte, hash number, hash seed size, hash size - 16), minimum match length. Then the hash
//! seed, then blocks until a header of two zero words or the end of the input.
//!
//! Block: u32 literal bytes, u32 original size, u32 match-list size, the block hash, the match
//! list and the literal bytes. Each match is four u32 words: literal run, distance (low and high
//! word) and length minus the minimum.
//!
//! Format 3 ("future LZ", what repacks use) lists matches in the block holding their source:
//! source = previous source + literal run, destination = source + distance. A match is copied
//! when the output reaches its destination, from data written earlier. Formats 1 and 2 ("I/O
//! LZ") list matches in the block holding their destination, between runs of literals.

use super::job::{OpError, OpResult};
use std::collections::BTreeMap;
use std::io::Read;

const SIG1: u32 = 0x2635_1817;
const SIG2: u32 = 0x5045_5253;

fn bad(what: &str) -> OpError {
    OpError::Failed(format!("Damaged SREP data: {what}."))
}

/// Where decoded bytes go. Matches read back from data written earlier.
pub trait History {
    fn append(&mut self, data: &[u8]) -> OpResult<()>;
    fn read_at(&mut self, pos: u64, buf: &mut [u8]) -> OpResult<()>;
}

/// History kept in memory (tests and small streams).
impl History for Vec<u8> {
    fn append(&mut self, data: &[u8]) -> OpResult<()> {
        self.extend_from_slice(data);
        Ok(())
    }
    fn read_at(&mut self, pos: u64, buf: &mut [u8]) -> OpResult<()> {
        let s = self.get(pos as usize..pos as usize + buf.len()).ok_or_else(|| bad("match before the start"))?;
        buf.copy_from_slice(s);
        Ok(())
    }
}

/// History in a file opened for reading and writing.
impl History for std::fs::File {
    fn append(&mut self, data: &[u8]) -> OpResult<()> {
        use std::io::Write;
        Ok(self.write_all(data)?)
    }
    fn read_at(&mut self, pos: u64, buf: &mut [u8]) -> OpResult<()> {
        use std::os::unix::fs::FileExt;
        Ok(FileExt::read_exact_at(self, buf, pos)?)
    }
}

fn u32s(b: &[u8]) -> impl Iterator<Item = u32> + '_ {
    b.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c))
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

/// Copies `len` bytes from `src` to `dst` inside `out`, forward, so overlapping matches repeat.
fn copy_within_forward(out: &mut [u8], src: usize, dst: usize, len: usize) {
    if src + len <= dst {
        out.copy_within(src..src + len, dst);
    } else {
        for i in 0..len {
            out[dst + i] = out[src + i];
        }
    }
}

/// Decodes a whole SREP stream from `input` into `out`. `progress` gets the bytes written so far.
pub fn decode(input: &mut impl Read, out: &mut impl History, mut progress: impl FnMut(u64) -> OpResult<()>) -> OpResult<u64> {
    let mut h = [0u8; 16];
    if read_full(input, &mut h)? != 16 {
        return Err(bad("truncated header"));
    }
    let w: Vec<u32> = u32s(&h).collect();
    if w[0] != SIG1 || w[1] != SIG2 {
        return Err(bad("missing signature"));
    }
    let version = w[2] & 255;
    let seed = ((w[2] >> 16) & 255) as usize;
    let hash = (((w[2] >> 24) + 16) & 255) as usize;
    let min_len = w[3] as u64;
    if !(1..=3).contains(&version) {
        return Err(OpError::Failed(format!("SREP format {version} is not supported yet.")));
    }
    let round = version == 1;
    let future = version == 3;
    let mut skip = vec![0u8; seed];
    if read_full(input, &mut skip)? != seed {
        return Err(bad("truncated header"));
    }

    // future-LZ matches waiting for their destination: (dest, order) -> (src, len)
    let mut pending: BTreeMap<(u64, u64), (u64, u64)> = BTreeMap::new();
    let mut order = 0u64;
    let mut pos = 0u64; // decoded bytes so far = start of the current block
    let mut head = vec![0u8; 12 + hash];
    let mut stats = Vec::new();
    let mut lits = Vec::new();
    let mut block = Vec::new();
    loop {
        let got = read_full(input, &mut head)?;
        let w: Vec<u32> = u32s(&head[..got.min(12) / 4 * 4]).collect();
        let eof = got == 0 || (w.len() >= 2 && w[0] == 0 && w[1] == 0);
        if eof {
            if !pending.is_empty() {
                return Err(bad("stream ends before all matches were copied"));
            }
            return Ok(pos);
        }
        if got != head.len() {
            return Err(bad("truncated block header"));
        }
        let (lit_size, orig, stat_size) = (w[0] as usize, w[1] as usize, w[2] as usize);
        if orig > 1 << 30 || lit_size > orig || stat_size > (orig + 64) * 4 {
            return Err(bad("block header"));
        }
        stats.resize(stat_size, 0);
        lits.resize(lit_size, 0);
        if read_full(input, &mut stats)? != stat_size || read_full(input, &mut lits)? != lit_size {
            return Err(bad("truncated block"));
        }
        block.clear();
        block.resize(orig, 0);
        let (start, end) = (pos, pos + orig as u64);
        let per = if round { 3 } else { 4 };
        let l1 = if round { min_len } else { 1 };
        let words: Vec<u32> = u32s(&stats).collect();
        let mut at = 0usize; // write position in `block`
        let mut li = 0usize; // read position in `lits`

        // copy one match into the block at `dest`, after the literals before it
        let emit = |block: &mut Vec<u8>, at: &mut usize, li: &mut usize, dest: u64, src: u64, len: u64, out: &mut dyn FnMut(u64, &mut [u8]) -> OpResult<()>| -> OpResult<()> {
            let d = dest.checked_sub(start).ok_or_else(|| bad("match behind the output"))? as usize;
            let run = d.checked_sub(*at).ok_or_else(|| bad("overlapping matches"))?;
            let len = len as usize;
            if *li + run > lits.len() || d + len > block.len() || src >= dest {
                return Err(bad("match outside its block"));
            }
            block[*at..d].copy_from_slice(&lits[*li..*li + run]);
            *li += run;
            *at = d;
            let mut n = 0usize;
            if src < start {
                // the part of the source in earlier blocks
                n = len.min((start - src) as usize);
                out(src, &mut block[d..d + n])?;
            }
            if n < len {
                let s = (src + n as u64 - start) as usize;
                copy_within_forward(block, s, d + n, len - n);
            }
            *at = d + len;
            Ok(())
        };
        let mut read_back = |p: u64, buf: &mut [u8]| out.read_at(p, buf);

        if future {
            let mut base = start;
            for m in words.chunks_exact(per) {
                let (lit, dist, len) = (m[0] as u64, m[1] as u64 | (m[2] as u64) << 32, m[3] as u64 + min_len);
                let src = base + lit;
                let dest = src + dist;
                if src < base || src >= end || len > end - src || dest <= src {
                    return Err(bad("match list"));
                }
                pending.insert((dest, order), (src, len));
                order += 1;
                base = src;
            }
            while let Some((&(dest, o), &(src, len))) = pending.iter().next() {
                if dest >= end {
                    break;
                }
                pending.remove(&(dest, o));
                emit(&mut block, &mut at, &mut li, dest, src, len, &mut read_back)?;
            }
        } else {
            for m in words.chunks_exact(per) {
                let lit = m[0] as u64;
                let mut dist = m[1] as u64;
                let mut k = 2;
                if !round {
                    dist |= (m[2] as u64) << 32;
                    k = 3;
                }
                let dist = dist * l1;
                let len = m[k] as u64 * l1 + min_len;
                let dest = start + at as u64 + lit;
                let src = (dest / l1 * l1).checked_sub(dist).ok_or_else(|| bad("match before the start"))?;
                emit(&mut block, &mut at, &mut li, dest, src, len, &mut read_back)?;
            }
        }
        if lits.len() - li != block.len() - at {
            return Err(bad("literal count"));
        }
        block[at..].copy_from_slice(&lits[li..]);
        out.append(&block)?;
        pos = end;
        progress(pos)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(version: u32, min_len: u32) -> Vec<u8> {
        [SIG1, SIG2, version | 1 << 8, min_len].iter().flat_map(|w| w.to_le_bytes()).collect()
    }

    fn block(out: &mut Vec<u8>, lits: &[u8], orig: usize, stats: &[u32]) {
        for w in [lits.len() as u32, orig as u32, (stats.len() * 4) as u32] {
            out.extend_from_slice(&w.to_le_bytes());
        }
        out.extend_from_slice(&[0; 16]);
        for w in stats {
            out.extend_from_slice(&w.to_le_bytes());
        }
        out.extend_from_slice(lits);
    }

    #[test]
    fn future_lz_across_blocks() {
        // block 1: "abcdefgh"; block 2: "xx" + "cdef" (match from block 1) + "yy" + "yyyy" (overlap)
        let mut s = header(3, 4);
        // matches with source in block 1: src 2 len 4 -> dest 10
        block(&mut s, b"abcdefgh", 8, &[2, 8, 0, 0]);
        // block 2: src 14 (a 'y') len 4 -> dest 15, an overlapping run
        block(&mut s, b"xxy", 11, &[6, 1, 0, 0]);
        s.extend_from_slice(&[0; 8]);
        let mut out = Vec::new();
        let n = decode(&mut &s[..], &mut out, |_| Ok(())).unwrap();
        assert_eq!(&out[..], b"abcdefghxxcdefyyyyy");
        assert_eq!(n, 19);
    }

    #[test]
    fn rejects_bad_streams() {
        assert!(decode(&mut &b"nope"[..], &mut Vec::new(), |_| Ok(())).is_err());
        let mut s = header(3, 4);
        block(&mut s, b"ab", 8, &[0, 9, 0, 2]); // match runs past its block
        assert!(decode(&mut &s[..], &mut Vec::new(), |_| Ok(())).is_err());
    }
}
