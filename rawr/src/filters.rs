//! Forward (encoder-side) RAR5 filters. The decoder applies the inverse after
//! decompression. Transform definitions come from libarchive's BSD reader
//! (the inverse transforms are what it implements); each forward transform is
//! verified against an inverse implementation here before it is used.

/// Filter choice for an entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    /// No filter.
    None,
    /// x86 CALL (0xE8) address conversion.
    E8,
    /// x86 CALL and JMP (0xE8, 0xE9) address conversion.
    E8E9,
    /// ARM BL instruction conversion.
    Arm,
    /// Byte delta with 1..=32 interleaved channels.
    Delta(u8),
}

impl Filter {
    pub(crate) fn type_code(self) -> u32 {
        match self {
            Filter::Delta(_) => 0,
            Filter::E8 => 1,
            Filter::E8E9 => 2,
            Filter::Arm => 3,
            Filter::None => unreachable!(),
        }
    }
}

/// One filtered region of a file.
#[derive(Clone, Copy, Debug)]
pub struct FilterBlock {
    pub filter: Filter,
    pub start: usize,
    pub len: usize,
}

const FILE_SIZE: u32 = 0x100_0000;

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

/// Inverse x86 filter (what a decoder does). `base` is the file offset of `data[0]`.
fn e8_inverse(data: &[u8], base: usize, extended: bool) -> Vec<u8> {
    let mut out = data.to_vec();
    let len = data.len();
    let mut i = 0;
    while i + 4 < len {
        let b = data[i];
        i += 1;
        if b == 0xE8 || (extended && b == 0xE9) {
            let offset = ((i + base) as u32) % FILE_SIZE;
            let addr = le32(data, i);
            if addr & 0x8000_0000 != 0 {
                if addr.wrapping_add(offset) & 0x8000_0000 == 0 {
                    out[i..i + 4].copy_from_slice(&addr.wrapping_add(FILE_SIZE).to_le_bytes());
                }
            } else if addr.wrapping_sub(FILE_SIZE) & 0x8000_0000 != 0 {
                out[i..i + 4].copy_from_slice(&addr.wrapping_sub(offset).to_le_bytes());
            }
            i += 4;
        }
    }
    out
}

fn e8_forward(data: &[u8], base: usize, extended: bool) -> Vec<u8> {
    let mut out = data.to_vec();
    let len = data.len();
    let mut i = 0;
    while i + 4 < len {
        let b = data[i];
        i += 1;
        if b == 0xE8 || (extended && b == 0xE9) {
            let offset = ((i + base) as u32) % FILE_SIZE;
            let o = le32(data, i);
            // Try "absolute" form first (decoder case: a < FILE_SIZE -> a - offset).
            let a1 = o.wrapping_add(offset);
            let enc = if a1 & 0x8000_0000 == 0 && a1 < FILE_SIZE {
                a1
            } else {
                // Decoder case: bit31 set and (a + offset) bit31 clear -> a + FILE_SIZE.
                let a2 = o.wrapping_sub(FILE_SIZE);
                if a2 & 0x8000_0000 != 0 && a2.wrapping_add(offset) & 0x8000_0000 == 0 {
                    a2
                } else {
                    o
                }
            };
            out[i..i + 4].copy_from_slice(&enc.to_le_bytes());
            i += 4;
        }
    }
    out
}

fn arm_forward(data: &[u8], base: usize) -> Vec<u8> {
    let mut out = data.to_vec();
    let mut i = 0;
    while i + 3 < data.len() {
        if data[i + 3] == 0xEB {
            let o = le32(data, i) & 0x00FF_FFFF;
            let enc = (o.wrapping_add(((i + base) / 4) as u32) & 0x00FF_FFFF) | 0xEB00_0000;
            out[i..i + 4].copy_from_slice(&enc.to_le_bytes());
        }
        i += 4;
    }
    out
}

fn arm_inverse(data: &[u8], base: usize) -> Vec<u8> {
    let mut out = data.to_vec();
    let mut i = 0;
    while i + 3 < data.len() {
        if data[i + 3] == 0xEB {
            let mut o = le32(data, i) & 0x00FF_FFFF;
            o = o.wrapping_sub(((i + base) / 4) as u32);
            out[i..i + 4].copy_from_slice(&((o & 0x00FF_FFFF) | 0xEB00_0000).to_le_bytes());
        }
        i += 4;
    }
    out
}

/// Delta forward: channels are stored one after another (planar).
fn delta_forward(data: &[u8], ch: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    for c in 0..ch {
        let mut prev = 0u8;
        let mut k = c;
        while k < data.len() {
            out.push(prev.wrapping_sub(data[k]));
            prev = data[k];
            k += ch;
        }
    }
    out
}

fn delta_inverse(enc: &[u8], ch: usize) -> Vec<u8> {
    let mut out = vec![0u8; enc.len()];
    let mut src = 0;
    for c in 0..ch {
        let mut prev = 0u8;
        let mut k = c;
        while k < enc.len() {
            prev = prev.wrapping_sub(enc[src]);
            out[k] = prev;
            src += 1;
            k += ch;
        }
    }
    out
}

fn inverse(filter: Filter, enc: &[u8], base: usize) -> Vec<u8> {
    match filter {
        Filter::E8 => e8_inverse(enc, base, false),
        Filter::E8E9 => e8_inverse(enc, base, true),
        Filter::Arm => arm_inverse(enc, base),
        Filter::Delta(c) => delta_inverse(enc, c as usize),
        Filter::None => enc.to_vec(),
    }
}

/// Apply `filter` to `data[start..start+len]`. Returns `None` if the result
/// would not round-trip (the caller then leaves the region unfiltered).
pub fn forward(filter: Filter, data: &[u8], start: usize, len: usize) -> Option<Vec<u8>> {
    let region = &data[start..start + len];
    let enc = match filter {
        Filter::E8 => e8_forward(region, start, false),
        Filter::E8E9 => e8_forward(region, start, true),
        Filter::Arm => arm_forward(region, start),
        Filter::Delta(c) if (1..=32).contains(&c) => delta_forward(region, c as usize),
        _ => return None,
    };
    (inverse(filter, &enc, start) == region).then_some(enc)
}

/// Block size used when planning filters.
const PLAN_BLOCK: usize = 32 * 1024;

/// Order-0 entropy of `data`, in bits for the whole slice.
pub(crate) fn entropy_bits(data: &[u8]) -> f64 {
    if data.is_empty() {
        return 0.0;
    }
    let mut h = [0u32; 256];
    for &b in data {
        h[b as usize] += 1;
    }
    let n = data.len() as f64;
    h.iter()
        .filter(|&&c| c > 0)
        .map(|&c| {
            let c = c as f64;
            -c * (c / n).log2()
        })
        .sum()
}

/// Entropy of `data` after a byte delta with `ch` interleaved channels.
fn delta_entropy(data: &[u8], ch: usize) -> f64 {
    let mut h = [0u32; 256];
    for c in 0..ch.min(data.len()) {
        let mut prev = 0u8;
        let mut k = c;
        while k < data.len() {
            h[prev.wrapping_sub(data[k]) as usize] += 1;
            prev = data[k];
            k += ch;
        }
    }
    let n = data.len() as f64;
    h.iter()
        .filter(|&&c| c > 0)
        .map(|&c| {
            let c = c as f64;
            -c * (c / n).log2()
        })
        .sum()
}

/// Fraction of positions that look like an x86 CALL/JMP with a rel32 operand.
fn x86_call_density(blk: &[u8]) -> f64 {
    let mut hits = 0usize;
    for i in 0..blk.len().saturating_sub(5) {
        if (blk[i] == 0xE8 || blk[i] == 0xE9) && (blk[i + 4] == 0x00 || blk[i + 4] == 0xFF) {
            hits += 1;
        }
    }
    hits as f64 / blk.len() as f64
}

/// Pick a filter per 32 KiB block by estimating which transform lowers the
/// byte entropy most: x86 call conversion for code, delta with a fitting
/// stride for table-like data (symbol tables, audio, bitmaps), else none.
/// Adjacent blocks with the same choice are merged up to `max_block` bytes.
pub fn plan(data: &[u8], max_block: usize) -> Vec<FilterBlock> {
    plan_ctl(data, max_block, None).unwrap_or_default()
}

/// [`plan`] with cancel/pause support; `None` means cancelled.
pub(crate) fn plan_ctl(
    data: &[u8],
    max_block: usize,
    ctl: Option<&crate::progress::Progress>,
) -> Option<Vec<FilterBlock>> {
    if data.len() < 2 * PLAN_BLOCK {
        return Some(Vec::new());
    }
    let looks_x86 = data.starts_with(b"MZ") || data.starts_with(b"\x7fELF");
    let nblocks = data.len() / PLAN_BLOCK; // a short tail stays unfiltered
    let choice = |bi: usize| -> Filter {
        if !crate::progress::proceed(ctl) {
            return Filter::None;
        }
        let start = bi * PLAN_BLOCK;
        let blk = &data[start..start + PLAN_BLOCK];
        // x86 code: CALL/JMP rel32 operands have a 00 or FF top byte.
        if looks_x86 && x86_call_density(blk) >= 0.002 {
            return Filter::E8E9;
        }
        // Already-compressed data (media, archives) sits at ~8 bits per byte;
        // no transform helps and the stride search would be wasted work. A
        // 8 KiB sample is enough to tell.
        let probe = &blk[..8 * 1024];
        if entropy_bits(probe) >= 7.9 * probe.len() as f64 {
            return Filter::None;
        }
        let raw = entropy_bits(blk);
        let mut best = (raw, Filter::None);
        // Stride search on a sample, confirmed on the whole block.
        let sample = &blk[..8 * 1024];
        let mut sbest = (entropy_bits(sample), 0usize);
        for ch in 1..=32usize {
            let e = delta_entropy(sample, ch);
            if e < sbest.0 {
                sbest = (e, ch);
            }
        }
        if sbest.1 != 0 {
            let e = delta_entropy(blk, sbest.1);
            if e < best.0 * 0.7 {
                best = (e, Filter::Delta(sbest.1 as u8));
            }
        }
        best.1
    };
    let choices =
        crate::compress::parallel_map(&(0..nblocks).collect::<Vec<_>>(), |&bi| choice(bi));
    if ctl.is_some_and(|p| p.is_cancelled()) {
        return None;
    }
    let mut out: Vec<FilterBlock> = Vec::new();
    for (bi, f) in choices.into_iter().enumerate() {
        if f == Filter::None {
            continue;
        }
        let start = bi * PLAN_BLOCK;
        match out.last_mut() {
            Some(last)
                if last.filter == f
                    && last.start + last.len == start
                    && last.len + PLAN_BLOCK <= max_block =>
            {
                last.len += PLAN_BLOCK;
            }
            _ => out.push(FilterBlock {
                filter: f,
                start,
                len: PLAN_BLOCK,
            }),
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pseudo(n: usize) -> Vec<u8> {
        let mut s = 12345u32;
        (0..n)
            .map(|_| {
                s = s.wrapping_mul(1664525).wrapping_add(1013904223);
                // many E8/E9/EB bytes
                match (s >> 24) % 5 {
                    0 => 0xE8,
                    1 => 0xE9,
                    2 => 0xEB,
                    _ => (s >> 16) as u8,
                }
            })
            .collect()
    }

    #[test]
    fn all_filters_roundtrip() {
        let d = pseudo(200_000);
        for f in [
            Filter::E8,
            Filter::E8E9,
            Filter::Arm,
            Filter::Delta(1),
            Filter::Delta(3),
            Filter::Delta(32),
        ] {
            // forward() self-verifies; None would mean a non-invertible case.
            assert!(forward(f, &d, 1000, 100_001).is_some(), "{f:?}");
        }
    }

    #[test]
    fn x86_calls_become_absolute() {
        // CALL +0x10 at position 100: operand should be rewritten.
        let mut d = vec![0x90u8; 300];
        d[100] = 0xE8;
        d[101..105].copy_from_slice(&0x10u32.to_le_bytes());
        let e = forward(Filter::E8, &d, 0, 300).unwrap();
        assert_eq!(le32(&e, 101), 0x10 + 101);
    }
}
