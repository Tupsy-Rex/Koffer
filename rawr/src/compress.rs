//! RAR5 LZ + Huffman compressor (method 3-style, no filters, non-solid).
//!
//! Bitstream layout derived from libarchive's BSD-licensed RAR5 *reader*
//! (see DESIGN/CLEANROOM.md). The encoder side (match finder, Huffman
//! construction, block splitting) is our own design.

use crate::filters::{self, Filter, FilterBlock};
use crate::progress::{bump, proceed, Progress};

const NC: usize = 306; // literal / command symbols
const DC: usize = 64; // distance slots
const LDC: usize = 16; // low 4 bits of long distances
const RC: usize = 44; // repeat-length slots
const BC: usize = 20; // symbols of the bit-length code
const MAX_BITS: u8 = 15;

const BLOCK_INPUT: usize = 64 * 1024;
const MIN_MATCH: usize = 4;
const HASH_BYTES: usize = 4;
const MAX_MATCH: usize = 4097;
const HASH_BITS: u32 = 16;

/// Dictionary size code N such that the window is `128 KiB << N`.
pub fn dict_code_for(len: usize) -> u32 {
    let mut n = 0;
    while n < 7 && (128 * 1024usize << n) < len {
        n += 1;
    }
    n
}

struct BitWriter {
    out: Vec<u8>,
    acc: u64,
    nbits: u32, // valid bits in the low end of `acc` (always < 32 between calls)
}

impl BitWriter {
    fn new() -> Self {
        BitWriter {
            out: Vec::new(),
            acc: 0,
            nbits: 0,
        }
    }

    /// Write `n` (<=32) low bits of `v`, MSB first.
    #[inline(always)]
    fn put(&mut self, v: u32, n: u32) {
        let v = if n == 32 {
            v as u64
        } else {
            (v as u64) & ((1u64 << n) - 1)
        };
        self.acc = (self.acc << n) | v;
        self.nbits += n;
        if self.nbits >= 32 {
            self.nbits -= 32;
            let w = (self.acc >> self.nbits) as u32;
            self.out.extend_from_slice(&w.to_be_bytes());
        }
    }

    /// Returns (bytes, bits used in last byte 1..=8).
    fn finish(mut self) -> (Vec<u8>, u8) {
        let full = (self.nbits / 8) as usize;
        let rem = self.nbits % 8;
        // The pending bits, MSB first, in the low `nbits` of `acc`.
        let pending = self.acc & ((1u64 << self.nbits) - 1);
        for k in 0..full {
            let shift = self.nbits - 8 * (k as u32 + 1);
            self.out.push((pending >> shift) as u8);
        }
        if rem > 0 {
            self.out
                .push(((pending & ((1u64 << rem) - 1)) << (8 - rem)) as u8);
            return (self.out, rem as u8);
        }
        if self.out.is_empty() {
            self.out.push(0);
            return (self.out, 1);
        }
        (self.out, 8)
    }
}

/// Length-limited Huffman code lengths for the given frequencies.
fn code_lengths(freq: &[u32]) -> Vec<u8> {
    let n = freq.len();
    let mut lens = vec![0u8; n];
    let used: Vec<usize> = (0..n).filter(|&i| freq[i] > 0).collect();
    match used.len() {
        0 => return lens,
        1 => {
            // Keep the code complete: add a dummy second symbol (some decoders
            // reject incomplete codes).
            lens[used[0]] = 1;
            let other = if used[0] == 0 { 1 } else { 0 };
            lens[other] = 1;
            return lens;
        }
        _ => {}
    }
    // Build a Huffman tree.
    struct Node {
        w: u64,
        kids: Option<(usize, usize)>,
        sym: usize,
    }
    let mut nodes: Vec<Node> = used
        .iter()
        .map(|&s| Node {
            w: freq[s] as u64,
            kids: None,
            sym: s,
        })
        .collect();
    let mut heap: std::collections::BinaryHeap<std::cmp::Reverse<(u64, usize)>> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| std::cmp::Reverse((n.w, i)))
        .collect();
    while heap.len() > 1 {
        let std::cmp::Reverse((wa, a)) = heap.pop().unwrap();
        let std::cmp::Reverse((wb, b)) = heap.pop().unwrap();
        nodes.push(Node {
            w: wa + wb,
            kids: Some((a, b)),
            sym: 0,
        });
        heap.push(std::cmp::Reverse((wa + wb, nodes.len() - 1)));
    }
    let root = heap.pop().unwrap().0 .1;
    let mut stack = vec![(root, 0u32)];
    while let Some((i, d)) = stack.pop() {
        match nodes[i].kids {
            Some((a, b)) => {
                stack.push((a, d + 1));
                stack.push((b, d + 1));
            }
            None => lens[nodes[i].sym] = d.min(255) as u8,
        }
    }
    // Enforce the length limit, then repair the Kraft sum.
    if lens.iter().any(|&l| l > MAX_BITS) {
        for l in lens.iter_mut() {
            if *l > MAX_BITS {
                *l = MAX_BITS;
            }
        }
        let limit = 1u64 << MAX_BITS;
        let kraft = |lens: &[u8]| -> u64 {
            lens.iter()
                .filter(|&&l| l > 0)
                .map(|&l| 1u64 << (MAX_BITS - l))
                .sum()
        };
        while kraft(&lens) > limit {
            // lengthen the longest code that is still below the limit
            let i = (0..n)
                .filter(|&i| lens[i] > 0 && lens[i] < MAX_BITS)
                .max_by_key(|&i| (lens[i], std::cmp::Reverse(freq[i])))
                .expect("repairable");
            lens[i] += 1;
        }
        // Clamping and repairing can leave the code under-subscribed. Fill the
        // gap by shortening the longest codes that fit: 7-Zip rejects
        // incomplete Huffman tables (unrar and libarchive tolerate them).
        let mut deficit = limit - kraft(&lens);
        while deficit > 0 {
            let pick = (0..n)
                .filter(|&i| lens[i] > 1 && (1u64 << (MAX_BITS - lens[i])) <= deficit)
                .max_by_key(|&i| (lens[i], freq[i]));
            let Some(i) = pick else { break };
            deficit -= 1u64 << (MAX_BITS - lens[i]);
            lens[i] -= 1;
        }
        debug_assert_eq!(deficit, 0, "code could not be completed");
    }
    lens
}

/// Canonical codes (shorter first, then by symbol index), MSB-first.
fn canonical_codes(lens: &[u8]) -> Vec<u32> {
    let mut count = [0u32; 16];
    for &l in lens {
        count[l as usize] += 1;
    }
    count[0] = 0;
    let mut next = [0u32; 17];
    let mut code = 0u32;
    for l in 1..=15 {
        code = (code + count[l - 1]) << 1;
        next[l] = code;
    }
    lens.iter()
        .map(|&l| {
            if l == 0 {
                0
            } else {
                let c = next[l as usize];
                next[l as usize] += 1;
                c
            }
        })
        .collect()
}

struct Table {
    lens: Vec<u8>,
    codes: Vec<u32>,
}

impl Table {
    fn from_freq(freq: &[u32]) -> Table {
        let lens = code_lengths(freq);
        let codes = canonical_codes(&lens);
        Table { lens, codes }
    }
    fn put(&self, bw: &mut BitWriter, sym: usize) {
        debug_assert!(self.lens[sym] > 0);
        bw.put(self.codes[sym], self.lens[sym] as u32);
    }
}

#[derive(Clone, Copy)]
enum Tok {
    Lit(u8),
    /// New-distance match: (actual length, distance >= 1)
    Match(u32, u32),
    /// Match via distance cache slot 0..3 with actual length.
    Rep(u8, u32),
    /// Filter definition: (type code, start, length, delta channels).
    Filter(u32, u32, u32, u32),
    /// A run of plain literals: `buf[start..start+len]`, start as (high, low) 32 bits.
    Run(u32, u32, u32),
}

fn run_tok(start: usize, len: usize) -> Tok {
    Tok::Run((start >> 32) as u32, start as u32, len as u32)
}

/// Append a literal run, merging with a directly preceding one.
fn push_run(toks: &mut Vec<Tok>, start: usize, len: usize) {
    if let Some(Tok::Run(hi, lo, l)) = toks.last_mut() {
        let prev = ((*hi as usize) << 32) | *lo as usize;
        if prev + *l as usize == start && (*l as usize) + len <= u32::MAX as usize {
            *l += len as u32;
            return;
        }
    }
    toks.push(run_tok(start, len));
}

fn len_code(len: u32) -> (usize, u32, u32) {
    // returns (slot, extra bits count, extra value) for `len >= 2`
    let v = len - 2;
    if v < 8 {
        return (v as usize, 0, 0);
    }
    let lb = (31 - v.leading_zeros()) - 2;
    let q = (v >> lb) & 3;
    (((lb + 1) * 4 + q) as usize, lb, v & ((1 << lb) - 1))
}

fn dist_bonus(dist: u32) -> u32 {
    if dist > 0x40000 {
        3
    } else if dist > 0x2000 {
        2
    } else if dist > 0x100 {
        1
    } else {
        0
    }
}

/// (slot, high raw bits count, high raw value, low4 symbol or None)
fn dist_code(dist: u32) -> (usize, u32, u32, Option<u32>) {
    let d = dist - 1;
    if d < 4 {
        return (d as usize, 0, 0, None);
    }
    let top = 31 - d.leading_zeros(); // index of highest bit
    let dbits = top - 1;
    let slot = (top * 2 + ((d >> (top - 1)) & 1)) as usize;
    let base = (2 | (slot as u32 & 1)) << dbits;
    let extra = d - base;
    if dbits >= 4 {
        (slot, dbits - 4, extra >> 4, Some(extra & 15))
    } else {
        (slot, dbits, extra, None)
    }
}

// ---------------------------------------------------------------------------
// Match finder
// ---------------------------------------------------------------------------

/// Length of the common prefix of `buf[p..]` and `buf[q..]`, at most `max`
/// (`p < q`, both ranges inside `buf`). Short matches (the common case) are
/// settled 8 bytes at a time; after 16 equal bytes, CPUs with AVX2 continue
/// 32 bytes at a time. Both paths return identical results.
#[inline]
fn match_len(buf: &[u8], p: usize, q: usize, max: usize) -> usize {
    let mut l = 0;
    while l + 8 <= max {
        let x = u64::from_le_bytes(buf[p + l..p + l + 8].try_into().unwrap());
        let y = u64::from_le_bytes(buf[q + l..q + l + 8].try_into().unwrap());
        let d = x ^ y;
        if d != 0 {
            return l + (d.trailing_zeros() / 8) as usize;
        }
        l += 8;
        #[cfg(target_arch = "x86_64")]
        if l == 16 && max >= 48 && has_avx2() {
            // SAFETY: AVX2 detected; `match_len_avx2` bounds-checks via slices.
            #[allow(unsafe_code)]
            return unsafe { match_len_avx2(buf, p, q, l, max) };
        }
    }
    while l < max && buf[p + l] == buf[q + l] {
        l += 1;
    }
    l
}

#[cfg(target_arch = "x86_64")]
#[inline]
fn has_avx2() -> bool {
    is_x86_feature_detected!("avx2")
}

/// Continue a comparison from offset `l` with 32-byte AVX2 steps.
#[cfg(target_arch = "x86_64")]
#[allow(unsafe_code)]
#[target_feature(enable = "avx2")]
unsafe fn match_len_avx2(buf: &[u8], p: usize, q: usize, mut l: usize, max: usize) -> usize {
    use core::arch::x86_64::*;
    while l + 32 <= max {
        let a = &buf[p + l..p + l + 32];
        let b = &buf[q + l..q + l + 32];
        let x = _mm256_loadu_si256(a.as_ptr() as *const __m256i);
        let y = _mm256_loadu_si256(b.as_ptr() as *const __m256i);
        let m = _mm256_movemask_epi8(_mm256_cmpeq_epi8(x, y)) as u32;
        if m != u32::MAX {
            return l + (!m).trailing_zeros() as usize;
        }
        l += 32;
    }
    while l < max && buf[p + l] == buf[q + l] {
        l += 1;
    }
    l
}

/// Software prefetch hint (no-op on other architectures).
#[inline(always)]
#[allow(unsafe_code)]
fn prefetch<T>(p: &T) {
    #[cfg(target_arch = "x86_64")]
    // SAFETY: a prefetch is only a hint; it cannot fault or change program state.
    unsafe {
        core::arch::x86_64::_mm_prefetch(
            p as *const T as *const i8,
            core::arch::x86_64::_MM_HINT_T0,
        );
    }
    #[cfg(not(target_arch = "x86_64"))]
    let _ = p;
}

/// Bucketed-hash match finder over `buf[base..end]`: each hash keeps its `B`
/// most recent positions in one contiguous bucket (one cache line for B = 16).
struct Matcher<'a, const B: usize> {
    buf: &'a [u8],
    base: usize,
    window: usize,
    table: Vec<[u32; B]>,
}

impl<'a, const B: usize> Matcher<'a, B> {
    fn new(buf: &'a [u8], base: usize, _end: usize, window: usize) -> Self {
        Matcher {
            buf,
            base,
            window,
            table: vec![[0u32; B]; 1 << HASH_BITS],
        }
    }

    #[inline]
    fn hash(&self, i: usize) -> usize {
        let d = self.buf;
        let v = u32::from_le_bytes([d[i], d[i + 1], d[i + 2], d[i + 3]]);
        (v.wrapping_mul(0x9E37_79B1) >> (32 - HASH_BITS)) as usize
    }

    /// Stage 1: start loading the bucket for position `i`.
    #[inline]
    fn prefetch_bucket(&self, i: usize) {
        if i + HASH_BYTES <= self.buf.len() {
            prefetch(&self.table[self.hash(i)]);
        }
    }

    /// Stage 2 (bucket already cached): start loading the first candidates' data.
    #[inline]
    fn prefetch_data(&self, i: usize) {
        if i + HASH_BYTES <= self.buf.len() {
            for &e in self.table[self.hash(i)].iter().take(PREFETCH_CANDS) {
                if e == 0 {
                    break;
                }
                prefetch(&self.buf[e as usize - 1 + self.base]);
            }
        }
    }

    #[inline]
    fn insert(&mut self, i: usize) {
        if i + HASH_BYTES <= self.buf.len() {
            let h = self.hash(i);
            let bucket = &mut self.table[h];
            bucket.copy_within(0..B - 1, 1);
            bucket[0] = (i - self.base + 1) as u32;
        }
    }

    /// All (len, dist) candidates with strictly increasing length.
    fn candidates(&self, i: usize, cap: usize, depth: usize, out: &mut Vec<(usize, usize)>) {
        out.clear();
        let d = self.buf;
        let n = d.len();
        if i + HASH_BYTES > n {
            return;
        }
        let maxl = (n - i).min(MAX_MATCH).min(cap);
        if maxl < HASH_BYTES {
            return;
        }
        let mut best = HASH_BYTES - 1;
        for &e in self.table[self.hash(i)].iter().take(depth.min(B)) {
            if e == 0 {
                break;
            }
            let c = e as usize - 1 + self.base;
            let dist = i - c;
            if dist > self.window {
                break;
            }
            if d[c + best.min(maxl - 1)] == d[i + best.min(maxl - 1)] {
                let l = match_len(d, c, i, maxl);
                if l > best {
                    best = l;
                    out.push((l, dist));
                    if l == maxl {
                        break;
                    }
                }
            }
        }
    }
}

/// Run-length tokens for the code-length array.
enum Rle {
    Len(u8),
    Rep(usize, u32),  // symbol 16/17 with extra value
    Zero(usize, u32), // symbol 18/19 with extra value
}

fn rle_lengths(all: &[u8]) -> Vec<Rle> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < all.len() {
        let v = all[i];
        let mut r = 1;
        while i + r < all.len() && all[i + r] == v {
            r += 1;
        }
        i += r;
        if v == 0 {
            while r >= 3 {
                if r >= 11 {
                    let c = r.min(138);
                    out.push(Rle::Zero(19, (c - 11) as u32));
                    r -= c;
                } else {
                    out.push(Rle::Zero(18, (r - 3) as u32));
                    r = 0;
                }
            }
            for _ in 0..r {
                out.push(Rle::Len(0));
            }
        } else {
            out.push(Rle::Len(v));
            r -= 1;
            while r >= 3 {
                if r >= 11 {
                    let c = r.min(138);
                    out.push(Rle::Rep(17, (c - 11) as u32));
                    r -= c;
                } else {
                    out.push(Rle::Rep(16, (r - 3) as u32));
                    r = 0;
                }
            }
            for _ in 0..r {
                out.push(Rle::Len(v));
            }
        }
    }
    out
}

/// Filter parameter: 2 bits (byte count - 1), then that many bytes, LSB first.
fn put_filter_value(bw: &mut BitWriter, v: u32) {
    let n = if v < 1 << 8 {
        1
    } else if v < 1 << 16 {
        2
    } else if v < 1 << 24 {
        3
    } else {
        4
    };
    bw.put(n - 1, 2);
    for k in 0..n {
        bw.put((v >> (8 * k)) & 0xFF, 8);
    }
}

fn encode_block(toks: &[Tok], buf: &[u8], last: bool) -> Vec<u8> {
    // histograms
    let mut fl = vec![0u32; NC];
    let mut fd = vec![0u32; DC];
    let mut fld = vec![0u32; LDC];
    let mut fr = vec![0u32; RC];
    for t in toks {
        match *t {
            Tok::Filter(..) => fl[256] += 1,
            Tok::Lit(b) => fl[b as usize] += 1,
            Tok::Run(hi, lo, len) => {
                let st = ((hi as usize) << 32) | lo as usize;
                for &b in &buf[st..st + len as usize] {
                    fl[b as usize] += 1;
                }
            }
            Tok::Match(len, dist) => {
                let (slot, _, _) = len_code(len - dist_bonus(dist));
                fl[262 + slot] += 1;
                let (ds, _, _, low) = dist_code(dist);
                fd[ds] += 1;
                if let Some(l) = low {
                    fld[l as usize] += 1;
                }
            }
            Tok::Rep(k, len) => {
                fl[258 + k as usize] += 1;
                fr[len_code(len).0] += 1;
            }
        }
    }
    let tl = Table::from_freq(&fl);
    let td = Table::from_freq(&fd);
    let tld = Table::from_freq(&fld);
    let tr = Table::from_freq(&fr);

    let mut all = Vec::with_capacity(NC + DC + LDC + RC);
    all.extend_from_slice(&tl.lens);
    all.extend_from_slice(&td.lens);
    all.extend_from_slice(&tld.lens);
    all.extend_from_slice(&tr.lens);
    let rle = rle_lengths(&all);
    let mut fb = vec![0u32; BC];
    for r in &rle {
        match r {
            Rle::Len(v) => fb[*v as usize] += 1,
            Rle::Rep(s, _) | Rle::Zero(s, _) => fb[*s] += 1,
        }
    }
    let tb = Table::from_freq(&fb);

    let mut bw = BitWriter::new();
    for &l in &tb.lens {
        if l == 15 {
            bw.put(15, 4);
            bw.put(0, 4);
        } else {
            bw.put(l as u32, 4);
        }
    }
    for r in &rle {
        match *r {
            Rle::Len(v) => tb.put(&mut bw, v as usize),
            Rle::Rep(s, e) | Rle::Zero(s, e) => {
                tb.put(&mut bw, s);
                bw.put(e, if s == 16 || s == 18 { 3 } else { 7 });
            }
        }
    }
    for t in toks {
        match *t {
            Tok::Filter(ty, start, len, ch) => {
                tl.put(&mut bw, 256);
                put_filter_value(&mut bw, start);
                put_filter_value(&mut bw, len);
                bw.put(ty, 3);
                if ty == 0 {
                    bw.put(ch - 1, 5);
                }
            }
            Tok::Lit(b) => tl.put(&mut bw, b as usize),
            Tok::Run(hi, lo, len) => {
                let st = ((hi as usize) << 32) | lo as usize;
                for &b in &buf[st..st + len as usize] {
                    bw.put(tl.codes[b as usize], tl.lens[b as usize] as u32);
                }
            }
            Tok::Match(len, dist) => {
                let (slot, eb, ev) = len_code(len - dist_bonus(dist));
                tl.put(&mut bw, 262 + slot);
                if eb > 0 {
                    bw.put(ev, eb);
                }
                let (ds, hb, hv, low) = dist_code(dist);
                td.put(&mut bw, ds);
                if hb > 0 {
                    bw.put(hv, hb);
                }
                if let Some(l) = low {
                    tld.put(&mut bw, l as usize);
                }
            }
            Tok::Rep(k, len) => {
                tl.put(&mut bw, 258 + k as usize);
                let (slot, eb, ev) = len_code(len);
                tr.put(&mut bw, slot);
                if eb > 0 {
                    bw.put(ev, eb);
                }
            }
        }
    }
    let (payload, used) = bw.finish();
    let size = payload.len();
    let nbytes = if size < 1 << 8 {
        1
    } else if size < 1 << 16 {
        2
    } else {
        3
    };
    let flags = (used - 1) | ((nbytes as u8 - 1) << 3) | ((last as u8) << 6) | 0x80;
    let mut out = vec![flags, 0];
    for i in 0..nbytes {
        out.push((size >> (8 * i)) as u8);
    }
    out[1] = 0x5A
        ^ out[0]
        ^ out[2]
        ^ out.get(3).copied().unwrap_or(0)
        ^ out.get(4).copied().unwrap_or(0);
    out.extend_from_slice(&payload);
    out
}

/// Compression effort.
#[derive(Clone, Copy, Debug)]
pub struct Effort {
    /// Hash-chain steps per position.
    pub depth: usize,
    /// Cost-based parsing (slower, smaller) instead of greedy/lazy.
    pub optimal: bool,
    /// How much earlier data each parallel chunk indexes.
    pub history: usize,
    /// Candidates remembered per hash bucket (8, 16 or 64).
    pub bucket: usize,
}

impl Effort {
    pub const FAST: Effort = Effort {
        depth: 16,
        optimal: false,
        history: 256 * 1024,
        bucket: 8,
    };
    pub const NORMAL: Effort = Effort {
        depth: 16,
        optimal: true,
        history: 1024 * 1024,
        bucket: 16,
    };
    pub const BEST: Effort = Effort {
        depth: 64,
        optimal: true,
        history: 4 * 1024 * 1024,
        bucket: 64,
    };
}

/// Window size in bytes for a dictionary code.
pub fn window_size(dict_code: u32) -> usize {
    128 * 1024usize << dict_code
}

/// Compress `data` into a RAR5 compressed stream with window `128 KiB << dict_code`.
pub fn compress(data: &[u8], dict_code: u32, effort: Effort) -> Vec<u8> {
    compress_with_history(&[], data, dict_code, effort)
}

/// Like [`compress`], but matches may reach into `history`: the tail of the
/// previously compressed data of a solid archive (at most one window long).
pub fn compress_with_history(
    history: &[u8],
    data: &[u8],
    dict_code: u32,
    effort: Effort,
) -> Vec<u8> {
    compress_ctl(history, data, dict_code, &[], effort, None).expect("no progress, cannot cancel")
}

/// Compress `data` after applying `filters` (non-solid only). Regions whose
/// forward transform cannot be verified are silently left unfiltered.
pub fn compress_filtered(
    data: &[u8],
    dict_code: u32,
    filters: &[FilterBlock],
    effort: Effort,
) -> Vec<u8> {
    compress_ctl(&[], data, dict_code, filters, effort, None).expect("no progress, cannot cancel")
}

/// Run `f` over `items` on up to all cores; results keep the input order.
pub(crate) fn parallel_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .min(items.len());
    if threads <= 1 {
        return items.iter().map(f).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let slots: Vec<std::sync::Mutex<Option<R>>> = (0..items.len())
        .map(|_| std::sync::Mutex::new(None))
        .collect();
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if i >= items.len() {
                    break;
                }
                *slots[i].lock().unwrap() = Some(f(&items[i]));
            });
        }
    });
    slots
        .into_iter()
        .map(|m| m.into_inner().unwrap().unwrap())
        .collect()
}

/// Compress with optional progress/cancel control; `None` means cancelled.
pub(crate) fn compress_ctl(
    history: &[u8],
    data: &[u8],
    dict_code: u32,
    filters: &[FilterBlock],
    effort: Effort,
    ctl: Option<&Progress>,
) -> Option<Vec<u8>> {
    let window = window_size(dict_code);
    let mut buf = Vec::with_capacity(history.len() + data.len());
    buf.extend_from_slice(history);
    buf.extend_from_slice(data);
    let mut ftoks: Vec<(usize, Tok)> = Vec::new();
    let encoded = parallel_map(filters, |fb| {
        if !proceed(ctl) {
            return Err(());
        }
        Ok(filters::forward(fb.filter, data, fb.start, fb.len))
    });
    for (fb, enc) in filters.iter().zip(encoded) {
        if let Some(enc) = enc.ok()? {
            buf[fb.start..fb.start + fb.len].copy_from_slice(&enc);
            let ch = if let Filter::Delta(c) = fb.filter {
                c as u32
            } else {
                0
            };
            // relative start 0: the symbol sits exactly at the block start
            ftoks.push((
                fb.start,
                Tok::Filter(fb.filter.type_code(), 0, fb.len as u32, ch),
            ));
        }
    }

    // Independent chunks, parsed and encoded in parallel; each may match into earlier data.
    let start = history.len();
    let total = buf.len() - start;
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    let chunk = (total / (threads * 2).max(1)).clamp(MIN_CHUNK, MAX_CHUNK);
    let mut chunks = Vec::new();
    let mut a = start;
    while a < buf.len() {
        let b = (a + chunk).min(buf.len());
        // do not leave a tiny tail
        let b = if buf.len() - b < chunk / 4 {
            buf.len()
        } else {
            b
        };
        chunks.push((a, b));
        a = b;
    }
    if chunks.is_empty() {
        chunks.push((start, start));
    }
    let parts = parallel_map(&chunks, |&(a, b)| {
        let toks = tokenize_chunk(&buf, a, b, window, &ftoks, effort, ctl)?;
        encode_tokens(&toks, &buf, ctl)
    });
    let mut blocks: Vec<Vec<u8>> = Vec::new();
    for part in parts {
        blocks.extend(part?);
    }
    if blocks.is_empty() {
        blocks.push(encode_block(&[], &[], true));
    } else {
        mark_last(blocks.last_mut().unwrap());
    }
    Some(blocks.concat())
}

/// Split tokens into blocks of roughly BLOCK_INPUT input bytes and encode each.
fn encode_tokens(toks: &[Tok], buf: &[u8], ctl: Option<&Progress>) -> Option<Vec<Vec<u8>>> {
    let mut out = Vec::new();
    let mut cur: Vec<Tok> = Vec::new();
    let mut covered = 0usize;
    let n = toks.len();
    for (i, t) in toks.iter().enumerate() {
        let more = i + 1 < n;
        match *t {
            Tok::Run(hi, lo, len) => {
                let mut start = ((hi as usize) << 32) | lo as usize;
                let mut left = len as usize;
                while left > 0 {
                    let take = left.min(BLOCK_INPUT - covered);
                    cur.push(run_tok(start, take));
                    covered += take;
                    start += take;
                    left -= take;
                    if covered >= BLOCK_INPUT && (left > 0 || more) {
                        if !proceed(ctl) {
                            return None;
                        }
                        out.push(encode_block(&cur, buf, false));
                        cur.clear();
                        covered = 0;
                    }
                }
            }
            other => {
                covered += match other {
                    Tok::Lit(_) => 1,
                    Tok::Match(l, _) | Tok::Rep(_, l) => l as usize,
                    _ => 0,
                };
                cur.push(other);
                if covered >= BLOCK_INPUT && more {
                    if !proceed(ctl) {
                        return None;
                    }
                    out.push(encode_block(&cur, buf, false));
                    cur.clear();
                    covered = 0;
                }
            }
        }
    }
    if !cur.is_empty() {
        out.push(encode_block(&cur, buf, false));
    }
    Some(out)
}

/// Set the "last block" flag on an encoded block and fix its header checksum.
fn mark_last(block: &mut [u8]) {
    block[0] |= 0x40;
    let nbytes = ((block[0] >> 3) & 7) as usize + 1;
    let mut x = 0x5A ^ block[0];
    for k in 0..nbytes {
        x ^= block[2 + k];
    }
    block[1] = x;
}

#[cfg(test)]
mod tests {
    fn naive_len(buf: &[u8], p: usize, q: usize, max: usize) -> usize {
        (0..max).take_while(|&i| buf[p + i] == buf[q + i]).count()
    }

    /// `match_len` (8-byte path, plus AVX2 when present) and the AVX2 kernel
    /// itself must equal a byte-by-byte comparison for every mismatch position.
    #[test]
    fn match_len_paths_agree_with_naive() {
        let n = 400;
        for mismatch in (0..n).chain([n + 5]) {
            let mut buf = vec![0u8; 2 * n + 64];
            for (i, b) in buf.iter_mut().enumerate().take(n + 32) {
                *b = (i * 7 % 251) as u8;
            }
            // second copy at offset n+32, differing at `mismatch`
            let (a, b) = buf.split_at_mut(n + 32);
            b[..n + 32].copy_from_slice(&a[..n + 32]);
            if mismatch < n {
                b[mismatch] ^= 0x55;
            }
            for max in [0, 1, 7, 8, 15, 16, 17, 47, 48, 49, 63, 64, 65, 200, n] {
                let want = naive_len(&buf, 0, n + 32, max);
                assert_eq!(super::match_len(&buf, 0, n + 32, max), want, "m={mismatch} max={max}");
                #[cfg(target_arch = "x86_64")]
                if is_x86_feature_detected!("avx2") && max >= 16 {
                    // SAFETY: AVX2 detected above.
                    #[allow(unsafe_code)]
                    let got = unsafe { super::match_len_avx2(&buf, 0, n + 32, 16.min(want), max) };
                    assert_eq!(got, want, "avx2 m={mismatch} max={max}");
                }
            }
        }
    }

    use super::*;

    #[test]
    fn len_and_dist_codes_invert() {
        for len in 2..=4097u32 {
            let (slot, eb, ev) = len_code(len);
            let back = if slot < 8 {
                2 + slot as u32
            } else {
                let lb = slot as u32 / 4 - 1;
                assert_eq!(lb, eb);
                2 + ((4 | (slot as u32 & 3)) << lb) + ev
            };
            assert_eq!(back, len);
            assert!(slot < 44);
        }
        for dist in [
            1u32,
            2,
            4,
            5,
            16,
            17,
            32,
            100,
            257,
            4096,
            70000,
            1 << 20,
            1 << 24,
        ] {
            let (slot, hb, hv, low) = dist_code(dist);
            let (dbits, add) = if slot < 4 {
                (0, slot as u32)
            } else {
                let dbits = slot as u32 / 2 - 1;
                (dbits, (2 | (slot as u32 & 1)) << dbits)
            };
            let extra = match low {
                Some(l) => {
                    assert_eq!(hb, dbits - 4);
                    (hv << 4) | l
                }
                None => {
                    assert_eq!(hb, dbits);
                    hv
                }
            };
            assert_eq!(1 + add + extra, dist, "dist {dist}");
        }
    }

    /// Every code the encoder writes must be complete (Kraft sum exactly 1):
    /// 7-Zip rejects under-subscribed Huffman tables that unrar and libarchive tolerate.
    #[test]
    fn code_lengths_are_always_complete() {
        let mut x = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        for _ in 0..4000 {
            let n = 2 + (next() % 305) as usize;
            let spread = 1 + (next() % 26) as u32;
            let freq: Vec<u32> = (0..n)
                .map(|_| match next() % 4 {
                    0 => 0,
                    _ => 1u32 << (next() % spread as u64),
                })
                .collect();
            let used = freq.iter().filter(|&&f| f > 0).count();
            if used < 2 {
                continue;
            }
            let lens = code_lengths(&freq);
            assert!(lens.iter().all(|&l| l <= MAX_BITS));
            let kraft: u64 = lens
                .iter()
                .filter(|&&l| l > 0)
                .map(|&l| 1u64 << (MAX_BITS - l))
                .sum();
            assert_eq!(
                kraft,
                1u64 << MAX_BITS,
                "incomplete code for {freq:?} -> {lens:?}"
            );
            for (f, l) in freq.iter().zip(&lens) {
                assert_eq!(*f > 0, *l > 0, "used symbols must have a code");
            }
        }
    }

    #[test]
    fn limited_lengths_are_valid() {
        let freq: Vec<u32> = (0..300).map(|i| 1u32 << (i % 28).min(27)).collect();
        let lens = code_lengths(&freq);
        assert!(lens.iter().all(|&l| l <= 15));
        let k: u64 = lens
            .iter()
            .filter(|&&l| l > 0)
            .map(|&l| 1u64 << (15 - l))
            .sum();
        assert!(k <= 1 << 15);
    }
}

// ---------------------------------------------------------------------------
// Cost-based ("optimal") parsing
// ---------------------------------------------------------------------------

const MIN_CHUNK: usize = 256 * 1024;
const MAX_CHUNK: usize = 4 * 1024 * 1024;
const PREFETCH_CANDS: usize = 8;
const AHEAD_BUCKET: usize = 28;
const AHEAD_DATA: usize = 12;
const SEGMENT: usize = 16 * 1024;
const NICE_LEN: usize = 192;

/// Adaptive bit-cost model: symbol statistics -> Huffman code lengths.
struct Model {
    fl: Vec<u32>,
    fd: Vec<u32>,
    fld: Vec<u32>,
    fr: Vec<u32>,
    lit: Vec<f32>,
    dist: Vec<f32>,
    low: Vec<f32>,
    /// Cost of a new-distance length code by (adjusted) length, index 0..=MAX_MATCH.
    lenc: Vec<f32>,
    /// Cost of a repeat-match length by length.
    replen: Vec<f32>,
}

impl Model {
    fn new() -> Model {
        let mut m = Model {
            fl: vec![1; NC],
            fd: vec![1; DC],
            fld: vec![1; LDC],
            fr: vec![1; RC],
            lit: vec![],
            dist: vec![],
            low: vec![],
            lenc: vec![0.0; MAX_MATCH + 1],
            replen: vec![0.0; MAX_MATCH + 1],
        };
        m.refresh();
        m
    }

    fn add(&mut self, t: &Tok) {
        match *t {
            Tok::Filter(..) => self.fl[256] += 1,
            Tok::Run(..) => {}
            Tok::Lit(b) => self.fl[b as usize] += 4,
            Tok::Match(len, dist) => {
                self.fl[262 + len_code(len - dist_bonus(dist)).0] += 4;
                let (ds, _, _, low) = dist_code(dist);
                self.fd[ds] += 4;
                if let Some(l) = low {
                    self.fld[l as usize] += 4;
                }
            }
            Tok::Rep(k, len) => {
                self.fl[258 + k as usize] += 4;
                self.fr[len_code(len).0] += 4;
            }
        }
    }

    fn refresh(&mut self) {
        let f = |fr: &[u32]| -> Vec<f32> {
            code_lengths(fr).iter().map(|&l| l.max(1) as f32).collect()
        };
        self.lit = f(&self.fl);
        self.dist = f(&self.fd);
        self.low = f(&self.fld);
        let rep = f(&self.fr);
        for l in 2..=MAX_MATCH {
            let (slot, eb, _) = len_code(l as u32);
            self.lenc[l] = self.lit[262 + slot] + eb as f32;
            self.replen[l] = rep[slot] + eb as f32;
        }
    }

    #[inline]
    fn dist_cost(&self, dist: u32) -> f32 {
        let (ds, hb, _, low) = dist_code(dist);
        self.dist[ds] + hb as f32 + low.map_or(0.0, |l| self.low[l as usize])
    }
}

#[derive(Clone, Copy)]
enum Step {
    Lit,
    Match(u32, u32),
    Rep(u8, u32),
}

/// Cost-based parse of `buf[a..b]`; earlier data in `buf` serves as history.
fn tokenize_chunk(
    buf: &[u8],
    a: usize,
    b: usize,
    window: usize,
    marks: &[(usize, Tok)],
    effort: Effort,
    ctl: Option<&Progress>,
) -> Option<Vec<Tok>> {
    match effort.bucket {
        8 => chunk::<8>(buf, a, b, window, marks, effort, ctl),
        16 => chunk::<16>(buf, a, b, window, marks, effort, ctl),
        _ => chunk::<64>(buf, a, b, window, marks, effort, ctl),
    }
}

/// Skip-ahead for incompressible data (media, archives): when a probe parse
/// finds almost no matches, the next stretches are emitted as plain literals
/// without any match search, then probed again at growing intervals.
struct Skipper {
    backoff: u32,
    left: u32,
}

/// Matches must cover at least 1/SKIP_RATIO of a probe, else it counts as incompressible.
const SKIP_RATIO: usize = 50;
/// Initial and maximum skip length, in segments of `SEGMENT` bytes.
const SKIP_START: u32 = 16;
const SKIP_MAX: u32 = 32;

impl Skipper {
    fn new() -> Self {
        Skipper {
            backoff: 0,
            left: 0,
        }
    }
    fn start(&mut self) {
        self.backoff = SKIP_START;
        self.left = SKIP_START;
    }
    fn skipping(&self) -> bool {
        self.left > 0
    }
    /// Account for one skipped segment.
    fn consume(&mut self) {
        self.left -= 1;
    }
    /// Feed the result of a probe/normal parse of `len` bytes, `matched` of them covered by matches.
    fn observe(&mut self, matched: usize, len: usize, random: bool) {
        if len > 0 && random && matched * SKIP_RATIO < len {
            self.backoff = (self.backoff * 2).clamp(2, SKIP_MAX);
            self.left = self.backoff;
        } else {
            self.backoff = 0;
            self.left = 0;
        }
    }
}

/// Order-0 entropy of at least 7.9 bits per byte: compressed or encrypted data.
fn random_like(data: &[u8]) -> bool {
    crate::filters::entropy_bits(data) >= 7.8 * data.len() as f64
}

/// Cheap look at a chunk: run the fast parser (greedy matches plus
/// repeat-distance matches, 32 KiB of history) over two 16 KiB windows, one at
/// the start and one in the middle. The chunk counts as incompressible only if
/// in both windows matches cover less than 2% and the bytes look random.
/// Uses the real parsing machinery, so it agrees with the later per-segment probes.
fn looks_compressible(buf: &[u8], a: usize, b: usize, window: usize) -> bool {
    let probe = |from: usize| -> bool {
        let e = b.min(from + 16 * 1024);
        if e < from + 4096 {
            return true; // too small to be worth skipping
        }
        let effort = Effort {
            depth: 8,
            optimal: false,
            history: 32 * 1024,
            bucket: 8,
        };
        let Some(toks) = tokenize_fast_core::<8>(buf, from, e, window, &[], effort, None, false)
        else {
            return true;
        };
        let matched: usize = toks
            .iter()
            .map(|t| match *t {
                Tok::Match(l, _) | Tok::Rep(_, l) => l as usize,
                _ => 0,
            })
            .sum();
        matched * SKIP_RATIO >= e - from || !random_like(&buf[from..e])
    };
    probe(a) || (b - a >= 64 * 1024 && probe(a + (b - a) / 2))
}

/// Index the history before `a` into the match finder in slices, so a cancel
/// is noticed quickly even when a chunk starts with megabytes of history.
fn index_history<const B: usize>(
    m: &mut Matcher<'_, B>,
    from: usize,
    a: usize,
    ctl: Option<&Progress>,
) -> Option<usize> {
    let mut ins = from;
    while ins < a {
        if !proceed(ctl) {
            return None;
        }
        let end = (ins + 16 * 1024).min(a);
        for j in ins..end {
            m.insert(j);
        }
        ins = end;
    }
    Some(ins)
}

fn chunk<const B: usize>(
    buf: &[u8],
    a: usize,
    b: usize,
    window: usize,
    marks: &[(usize, Tok)],
    effort: Effort,
    ctl: Option<&Progress>,
) -> Option<Vec<Tok>> {
    if !effort.optimal {
        return tokenize_fast::<B>(buf, a, b, window, marks, effort, ctl);
    }
    let depth = effort.depth;
    let base = a.saturating_sub(window.min(effort.history));
    let mut m = Matcher::<B>::new(buf, base, b, window);
    let mut skipper = Skipper::new();
    let mut ins;
    if looks_compressible(buf, a, b, window) {
        ins = index_history(&mut m, base, a, ctl)?;
    } else {
        // Incompressible: no history indexing, start in skip mode.
        ins = a;
        skipper.start();
    }
    let mut toks = Vec::with_capacity((b - a) / 3);
    let mut model = Model::new();
    let mut cache = [0u32; 4];
    let mut ncache = 0u8;
    let mut mi = marks.partition_point(|mk| mk.0 < a);
    let mut i0 = a;
    let mut cands: Vec<(usize, usize)> = Vec::new();
    let mut cost = vec![0f32; SEGMENT + 1];
    let mut from = vec![(0u32, Step::Lit); SEGMENT + 1];
    let mut cch = vec![([0u32; 4], 0u8); SEGMENT + 1];
    let end_marks = marks.partition_point(|mk| mk.0 < b);
    while i0 < b {
        if !proceed(ctl) {
            return None;
        }
        while mi < end_marks && marks[mi].0 <= i0 {
            toks.push(marks[mi].1);
            mi += 1;
        }
        let mut i1 = (i0 + SEGMENT).min(b);
        if mi < end_marks {
            i1 = i1.min(marks[mi].0);
        }
        let len = i1 - i0;
        if skipper.skipping() {
            push_run(&mut toks, i0, len);
            ins = ins.max(i1);
            skipper.consume();
            bump(ctl, |p| &p.done, len as u64);
            i0 = i1;
            continue;
        }
        for c in cost[..=len].iter_mut() {
            *c = f32::INFINITY;
        }
        cost[0] = 0.0;
        cch[0] = (cache, ncache);
        for k in 0..len {
            let i = i0 + k;
            m.prefetch_bucket(i + AHEAD_BUCKET);
            m.prefetch_data(i + AHEAD_DATA);
            while ins < i {
                m.insert(ins);
                ins += 1;
            }
            let base_cost = cost[k];
            let (cc, nc) = cch[k];
            let cap = len - k;
            // literal
            let c = base_cost + model.lit[buf[i] as usize];
            if c < cost[k + 1] {
                cost[k + 1] = c;
                from[k + 1] = (k as u32, Step::Lit);
                cch[k + 1] = (cc, nc);
            }
            // repeat matches
            for j in 0..nc as usize {
                let cd = cc[j] as usize;
                if cd == 0 || cd > i || cd > window {
                    continue;
                }
                let maxl = (b - i).min(MAX_MATCH).min(cap);
                let l = match_len(buf, i - cd, i, maxl);
                if l < 2 {
                    continue;
                }
                let mut newc = [cc[j], 0, 0, 0];
                let mut w = 1;
                for (q, &v) in cc.iter().enumerate().take(nc as usize) {
                    if q != j {
                        newc[w] = v;
                        w += 1;
                    }
                }
                let sym = model.lit[258 + j];
                let mut try_rep = |ll: usize| {
                    let c = base_cost + sym + model.replen[ll];
                    if c < cost[k + ll] {
                        cost[k + ll] = c;
                        from[k + ll] = (k as u32, Step::Rep(j as u8, ll as u32));
                        cch[k + ll] = (newc, nc);
                    }
                };
                for ll in 2..=l.min(5) {
                    try_rep(ll);
                }
                for ll in l.saturating_sub(3).max(6)..=l {
                    try_rep(ll);
                }
            }
            // new matches
            m.candidates(i, cap, depth, &mut cands);
            for ci in 0..cands.len() {
                let (lc, dc) = cands[ci];
                let lo = if ci == 0 {
                    MIN_MATCH
                } else {
                    cands[ci - 1].0 + 1
                };
                let bonus = dist_bonus(dc as u32) as usize;
                let dcost = base_cost + model.dist_cost(dc as u32);
                let newc = [dc as u32, cc[0], cc[1], cc[2]];
                let nn = (nc + 1).min(4);
                let mut try_len = |ll: usize| {
                    if ll < 2 + bonus || ll < MIN_MATCH {
                        return;
                    }
                    let c = dcost + model.lenc[ll - bonus];
                    if c < cost[k + ll] {
                        cost[k + ll] = c;
                        from[k + ll] = (k as u32, Step::Match(ll as u32, dc as u32));
                        cch[k + ll] = (newc, nn);
                    }
                };
                // Try the shortest few lengths and the longest few: the
                // cheapest choice is almost always at one of the ends.
                for ll in lo..=lc.min(lo + 3) {
                    try_len(ll);
                }
                for ll in lc.saturating_sub(3).max(lo)..=lc {
                    try_len(ll);
                }
                if lc >= NICE_LEN {
                    break;
                }
            }
        }
        // backtrack
        let mut path = Vec::new();
        let mut k = len;
        while k > 0 {
            let (p, step) = from[k];
            path.push(step);
            k = p as usize;
        }
        path.reverse();
        let first_new = toks.len();
        let mut pos = i0;
        for s in path {
            match s {
                Step::Lit => {
                    toks.push(Tok::Lit(buf[pos]));
                    pos += 1;
                }
                Step::Match(l, d) => {
                    toks.push(Tok::Match(l, d));
                    pos += l as usize;
                }
                Step::Rep(j, l) => {
                    toks.push(Tok::Rep(j, l));
                    pos += l as usize;
                }
            }
        }
        (cache, ncache) = cch[len];
        for t in &toks[first_new..] {
            model.add(t);
        }
        model.refresh();
        let matched: usize = toks[first_new..]
            .iter()
            .map(|t| match *t {
                Tok::Match(l, _) | Tok::Rep(_, l) => l as usize,
                _ => 0,
            })
            .sum();
        skipper.observe(matched, len, random_like(&buf[i0..i1]));
        bump(ctl, |p| &p.done, (i1 - i0) as u64);
        i0 = i1;
    }
    while mi < end_marks {
        toks.push(marks[mi].1);
        mi += 1;
    }
    Some(toks)
}

/// Greedy parse with one-step lazy matching and distance-cache matches:
/// much faster than the cost-based parse, somewhat larger output.
fn tokenize_fast<const B: usize>(
    buf: &[u8],
    a: usize,
    b: usize,
    window: usize,
    marks: &[(usize, Tok)],
    effort: Effort,
    ctl: Option<&Progress>,
) -> Option<Vec<Tok>> {
    tokenize_fast_core::<B>(buf, a, b, window, marks, effort, ctl, true)
}

/// The fast parser. `allow_skip` enables the incompressible-data skip logic
/// (off when it is used as the compressibility probe itself).
#[allow(clippy::too_many_arguments)]
fn tokenize_fast_core<const B: usize>(
    buf: &[u8],
    a: usize,
    b: usize,
    window: usize,
    marks: &[(usize, Tok)],
    effort: Effort,
    ctl: Option<&Progress>,
    allow_skip: bool,
) -> Option<Vec<Tok>> {
    let base = a.saturating_sub(window.min(effort.history));
    let mut m = Matcher::<B>::new(buf, base, b, window);
    let mut skipper = Skipper::new();
    let mut ins;
    if !allow_skip || looks_compressible(buf, a, b, window) {
        ins = index_history(&mut m, base, a, ctl)?;
    } else {
        ins = a;
        skipper.start();
    }
    let mut skip_until = a;
    let mut win_start = a;
    let mut win_matched = 0usize;
    let mut toks = Vec::with_capacity((b - a) / 4);
    let mut mi = marks.partition_point(|mk| mk.0 < a);
    let end_marks = marks.partition_point(|mk| mk.0 < b);
    let eff = |len: usize, dist: usize| len.saturating_sub(dist_bonus(dist as u32) as usize);
    let mut cands: Vec<(usize, usize)> = Vec::new();
    let mut cache = [0u32; 4];
    let mut ncache = 0usize;
    let mut i = a;
    let mut counted = a;
    let mut next_check = a + 16 * 1024;
    // Best repeat match at `pos`: (slot, len).
    let rep_at =
        |pos: usize, cap: usize, cache: &[u32; 4], ncache: usize| -> Option<(usize, usize)> {
            let maxl = (b - pos).min(MAX_MATCH).min(cap);
            let mut best: Option<(usize, usize)> = None;
            for (k, &cd) in cache.iter().enumerate().take(ncache) {
                let cd = cd as usize;
                if cd == 0 || cd > pos || cd > window {
                    continue;
                }
                let mut l = 0;
                while l < maxl && buf[pos - cd + l] == buf[pos + l] {
                    l += 1;
                }
                if l >= 2 && best.map_or(true, |(_, bl)| l > bl) {
                    best = Some((k, l));
                }
            }
            best
        };
    if skipper.skipping() {
        skip_until = (a + skipper.left as usize * SEGMENT).min(b);
        skipper.left = 0;
    }
    while i < b {
        if i >= next_check {
            if !proceed(ctl) {
                return None;
            }
            bump(ctl, |p| &p.done, (i - counted) as u64);
            counted = i;
            next_check = i + 16 * 1024;
        }
        while mi < end_marks && marks[mi].0 <= i {
            toks.push(marks[mi].1);
            mi += 1;
        }
        let limit = if mi < end_marks { marks[mi].0 } else { b };
        if i < skip_until {
            // Skip mode: plain literals, no match search, no indexing.
            let end = skip_until.min(limit).min(next_check);
            push_run(&mut toks, i, end - i);
            i = end;
            ins = ins.max(i);
            if i >= skip_until {
                win_start = i;
                win_matched = 0;
                next_check = next_check.max(i + 1).min(i + 16 * 1024);
            }
            continue;
        }
        if allow_skip && i >= win_start + 16 * 1024 {
            // Probe window finished: decide whether to start skipping.
            skipper.observe(win_matched, i - win_start, random_like(&buf[win_start..i]));
            win_start = i;
            win_matched = 0;
            if skipper.skipping() {
                skip_until = (i + skipper.left as usize * SEGMENT).min(b);
                skipper.left = 0;
                continue;
            }
        }
        let cap = limit - i;
        m.prefetch_bucket(i + AHEAD_BUCKET);
        m.prefetch_data(i + AHEAD_DATA);
        while ins < i {
            m.insert(ins);
            ins += 1;
        }
        m.candidates(i, cap, effort.depth, &mut cands);
        let (len, dist) = cands.last().copied().unwrap_or((0, 0));
        let new_ok = len >= MIN_MATCH && eff(len, dist) >= 2;
        let rep = rep_at(i, cap, &cache, ncache);
        let mut take_rep = false;
        if let Some((_, rl)) = rep {
            take_rep = !new_ok || rl + 1 >= eff(len, dist);
        }
        if !take_rep && !new_ok {
            toks.push(Tok::Lit(buf[i]));
            i += 1;
            continue;
        }
        // Lazy: a clearly better match one byte later wins.
        let cur = if take_rep {
            rep.unwrap().1
        } else {
            eff(len, dist)
        };
        if cur < 32 && cap > 1 {
            m.insert(i);
            ins = i + 1;
            m.candidates(i + 1, cap - 1, effort.depth, &mut cands);
            if let Some(&(l2, d2)) = cands.last() {
                if eff(l2, d2) > cur + 1 {
                    toks.push(Tok::Lit(buf[i]));
                    i += 1;
                    continue;
                }
            }
        }
        let step;
        if take_rep {
            let (k, rl) = rep.unwrap();
            let d = cache[k];
            for j in (1..=k).rev() {
                cache[j] = cache[j - 1];
            }
            cache[0] = d;
            toks.push(Tok::Rep(k as u8, rl as u32));
            step = rl;
        } else {
            cache = [dist as u32, cache[0], cache[1], cache[2]];
            ncache = (ncache + 1).min(4);
            toks.push(Tok::Match(len as u32, dist as u32));
            step = len;
        }
        win_matched += step;
        // Index only the start of long matches: the interior rarely pays off.
        let stop = if step > 24 { i + 8 } else { i + step };
        while ins < stop {
            m.insert(ins);
            ins += 1;
        }
        i += step;
        ins = ins.max(i.saturating_sub(4)).min(i);
    }
    while mi < end_marks {
        toks.push(marks[mi].1);
        mi += 1;
    }
    bump(ctl, |p| &p.done, (b - counted) as u64);
    Some(toks)
}
