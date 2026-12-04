//! Decoder for "lollypop", a closed-source LZ77 + rANS coder used by game repacks, written from
//! a static analysis of its decoder (cls-lollypop_x64.exe). Notes: target/re/lollypop-notes.md.
//!
//! Stream: `[u32 lo][u32 hi]` parameters, then for the (single) thread `[u16][u32 n][n bytes]`,
//! a separate coder stream holding the sub-block headers, then chunks `[u32 len][len bytes]`
//! ending with len 0. Each chunk is a run of sub-blocks, each either stored or coded with its
//! own rANS state (x renormalised to >= 2^23, bytes read forward). Models, the repeat-distance
//! list and the literal state carry over from one sub-block and chunk to the next.
//!
//! Probabilities: binary models are 14-bit (header coder: 15-bit); 16- and 8-symbol models
//! are cumulative tables moved towards a per-symbol target row at a fixed rate. Literals and
//! match tokens mix two such tables with an adaptive 16-bit weight.
//!
//! Not supported yet: the typed field coders that some sub-block types use for 2/4/6/8-byte
//! records, multi-threaded streams and the parameter sets that enable extra models.

use std::io::{self, Read};

fn bad(m: &str) -> io::Error {
    io::Error::other(format!("Damaged lollypop data: {m}."))
}

fn unsupported(m: &str) -> io::Error {
    io::Error::other(format!("This lollypop stream uses a feature Koffer cannot decode yet ({m})."))
}

/// Target rows: lanes up to the decoded symbol move to `mul*k`, the others to `0x7fff + mul*k`.
fn target(mul: u16, sym: usize, k: usize) -> u16 {
    let v = mul.wrapping_mul(k as u16);
    if k <= sym { v } else { v.wrapping_add(0x7fff) }
}

fn bitlen(v: u32) -> usize {
    32 - v.leading_zeros() as usize
}

const ROWS: [[u8; 16]; 16] = [
    [0; 16],
    [55, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [56, 57, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [58, 59, 60, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [61, 62, 63, 64, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [31, 32, 33, 34, 35, 36, 37, 38, 0, 0, 0, 0, 0, 0, 0, 0],
    [39, 40, 41, 42, 43, 44, 45, 46, 31, 32, 33, 34, 35, 36, 37, 38],
    [47, 48, 49, 50, 51, 52, 53, 54, 31, 32, 33, 34, 35, 36, 37, 38],
    [0; 16],
    [0; 16],
    [0; 16],
    [0; 16],
    [1, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [3, 4, 5, 6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [7, 8, 9, 10, 11, 12, 13, 14, 0, 0, 0, 0, 0, 0, 0, 0],
    [15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30],
];
/// Field coder per slot; 9 = plain bytes.
#[rustfmt::skip]
const CLS: [u8; 65] = [
    9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 2,
    9, 9, 9, 3, 9, 9, 9, 4, 9, 9, 9, 9, 9, 9, 9, 0, 9, 1, 9, 9, 9, 9, 9, 5, 6, 9, 7, 9, 9, 8, 9, 9, 9,
];
/// Slot-row mask per sub-block type.
const MASKS: [u8; 16] = [0, 0, 0, 0, 0, 7, 15, 15, 15, 0, 0, 0, 1, 3, 7, 15];
const S_LIT: [u8; 16] = [0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 7, 8, 0];
const S_MATCH: [u8; 16] = [10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 13, 13, 13, 13, 13, 10];
const S_REP: [u8; 16] = [11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 14, 14, 14, 14, 14, 11];
const S_SHORT: [u8; 16] = [12, 12, 12, 12, 12, 12, 12, 12, 12, 12, 14, 14, 14, 14, 14, 12];
const REPIDX: [usize; 11] = [0, 0, 0, 0, 0, 1, 2, 3, 17, 18, 0];
const REPIDX10: [usize; 16] = [4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 19, 20, 21];
const LEN_BITS: [u8; 16] = [3, 3, 3, 3, 3, 4, 4, 4, 5, 5, 6, 7, 8, 9, 10, 11];
const DIST_BITS: [u8; 31] = [5, 5, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 5, 6, 7, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30];

/// (base, extra bits) per slot.
fn slots<const N: usize>(bits: &[u8; N]) -> [(u32, u32); N] {
    let mut out = [(0, 0); N];
    let mut base = 0u32;
    for (o, &b) in out.iter_mut().zip(bits) {
        *o = (base, b as u32);
        base = base.wrapping_add(1 << b);
    }
    out
}

/// Model memory of one of the decoder's tables, addressed by byte offset like the original.
/// Each model gets its initial value the first time it is touched.
struct Region {
    v: Vec<u16>,
    init: Vec<bool>,
}

impl Region {
    fn new(bytes: usize) -> Self {
        Region { v: vec![0; bytes / 2 + 18], init: vec![false; bytes / 2 + 18] }
    }
    /// Index of the model at byte offset `off`, `len` words long.
    fn at(&mut self, off: usize, len: usize, fill: impl Fn(usize) -> u16) -> io::Result<usize> {
        let i = off / 2;
        if i + len > self.v.len() {
            return Err(bad("model index out of range"));
        }
        if !self.init[i] {
            self.init[i] = true;
            for k in 0..len {
                self.v[i + k] = fill(k);
            }
        }
        Ok(i)
    }
    fn cdf16(&mut self, off: usize) -> io::Result<usize> {
        self.at(off, 17, |k| if k == 16 { 0x8000 } else { k as u16 * 2048 })
    }
    fn cdf8(&mut self, off: usize) -> io::Result<usize> {
        self.at(off, 9, |k| if k == 8 { 0x8000 } else { k as u16 * 4096 })
    }
    fn prob(&mut self, off: usize) -> io::Result<usize> {
        self.at(off, 1, |_| 0x2000)
    }
    fn weight(&mut self, off: usize) -> io::Result<usize> {
        self.at(off, 1, |_| 0x8000)
    }
}

/// The main rANS decoder over one sub-block.
struct Rans<'a> {
    b: &'a [u8],
    p: usize,
    x: u32,
}

impl<'a> Rans<'a> {
    fn new(b: &'a [u8], pos: usize) -> Self {
        let x = (0..4).fold(0u32, |a, i| a | (b.get(pos + i).copied().unwrap_or(0) as u32) << (8 * i));
        Rans { b, p: pos + 4, x }
    }
    fn renorm(&mut self) {
        while self.x < 0x80_0000 {
            self.x = self.x << 8 | self.b.get(self.p).copied().unwrap_or(0) as u32;
            self.p += 1;
        }
    }
    fn bit(&mut self, r: &mut Region, off: usize) -> io::Result<usize> {
        let i = r.prob(off)?;
        let p = &mut r.v[i];
        let pv = *p as u32;
        let v = self.x & 0x3fff;
        let b = if v < pv {
            self.x = (self.x >> 14).wrapping_mul(pv).wrapping_add(v);
            *p += ((0x4000 - pv) >> 5) as u16;
            0
        } else {
            self.x = self.x.wrapping_sub((self.x >> 14).wrapping_mul(pv)).wrapping_sub(pv);
            *p -= *p >> 5;
            1
        };
        self.renorm();
        Ok(b)
    }
    /// Finds the symbol in a cumulative table of n lanes (+ the 0x8000 end) and steps x.
    fn find(&mut self, cdf: &[u16], n: usize) -> usize {
        let v = self.x & 0x7fff;
        let s = (0..n).find(|&k| cdf[k] as i16 as i32 > v as i32).unwrap_or(n);
        let sym = s.max(1) - 1;
        let (lo, hi) = (cdf[sym] as u32, cdf[sym + 1] as u32);
        self.x = v.wrapping_sub(lo).wrapping_add((hi.wrapping_sub(lo) & 0xffff).wrapping_mul(self.x >> 15));
        sym
    }
    fn update(cdf: &mut [u16], n: usize, sym: usize, mul: u16, rate: u32) {
        for (k, c) in cdf.iter_mut().take(n).enumerate() {
            let d = target(mul, sym, k).wrapping_sub(*c) as i16;
            *c = c.wrapping_add((d >> rate) as u16);
        }
    }
    /// A 16-symbol (n = 16) or 8-symbol (n = 8) model at `off`.
    fn sym(&mut self, r: &mut Region, off: usize, n: usize, mul: u16, rate: u32) -> io::Result<usize> {
        let i = if n == 16 { r.cdf16(off)? } else { r.cdf8(off)? };
        let cdf = &mut r.v[i..i + n + 1];
        let s = self.find(cdf, n);
        Self::update(cdf, n, s, mul, rate);
        self.renorm();
        Ok(s)
    }
    /// Two 16-symbol models mixed by weight w (and 0x10000 - w); w drifts towards the table
    /// that gave the decoded symbol the wider range.
    #[allow(clippy::too_many_arguments)]
    fn mixed(&mut self, r: &mut Region, a: usize, b: usize, w: usize, mul: u16, rate: u32) -> io::Result<usize> {
        let (ia, ib, iw) = (r.cdf16(a)?, r.cdf16(b)?, r.weight(w)?);
        let mut ta = [0u16; 17];
        let mut tb = [0u16; 17];
        ta.copy_from_slice(&r.v[ia..ia + 17]);
        tb.copy_from_slice(&r.v[ib..ib + 17]);
        let wv = r.v[iw];
        let (wa, wb) = (wv as u32, wv.wrapping_neg() as u32);
        let mut mix = [0u16; 17];
        for k in 0..16 {
            mix[k] = (((wa * ta[k] as u32) >> 16) as u16).wrapping_add(((wb * tb[k] as u32) >> 16) as u16);
        }
        mix[16] = 0x8000;
        let sym = self.find(&mix, 16);
        let ra = ta[sym + 1].wrapping_sub(ta[sym]);
        let rb = tb[sym + 1].wrapping_sub(tb[sym]);
        let mut nw = wv - (wv >> 4);
        if rb <= ra {
            nw = nw.wrapping_add(0xfff);
        }
        Self::update(&mut ta, 16, sym, mul, rate);
        Self::update(&mut tb, 16, sym, mul, rate);
        r.v[ia..ia + 16].copy_from_slice(&ta[..16]);
        r.v[ib..ib + 16].copy_from_slice(&tb[..16]);
        r.v[iw] = nw;
        self.renorm();
        Ok(sym)
    }
    fn raw(&mut self, n: u32) -> u32 {
        let r = self.x & ((1u32 << n) - 1);
        self.x >>= n;
        self.renorm();
        r
    }
}

/// Decoder state that lives across sub-blocks and chunks.
struct Core {
    m0: Region, // match tokens, repeat lengths
    m8: Region, // literals
    mc: Region, // new-match distances and lengths
    /// st[0..17]: repeat distances (move-to-front), st[17..22]: recent new distances (FIFO)
    st: [u32; 22],
    st8f8: u32,
    state: usize,
    prev: u8,
    /// context shifts (decoder offsets 0x971..0x975)
    sh: [u32; 5],
    lens: [(u32, u32); 16],
    dists: [(u32, u32); 31],
    /// decoded bytes kept for matches; `base` is the stream position of hist[0]
    hist: Vec<u8>,
    base: u64,
}

impl Core {
    fn new(sh: [u32; 5]) -> Self {
        Core {
            m0: Region::new(0xec162),
            m8: Region::new(0x2b3a40),
            mc: Region::new(0xc1bfc),
            st: [0; 22],
            st8f8: 7,
            state: 0,
            prev: 0,
            sh,
            lens: slots(&LEN_BITS),
            dists: slots(&DIST_BITS),
            hist: Vec::new(),
            base: 0,
        }
    }

    /// Byte at stream position pos (zero before the start, as in the decoder's fresh window).
    fn byte_at(&self, pos: i64) -> u8 {
        if pos < self.base as i64 { 0 } else { self.hist.get((pos - self.base as i64) as usize).copied().unwrap_or(0) }
    }

    /// Length coder with an escape to extra bits (models in m0 or mc).
    fn long_len(rc: &mut Rans, r: &mut Region, lens: &[(u32, u32); 16], first: usize, escape: usize) -> io::Result<u32> {
        let v = rc.sym(r, first, 16, 4, 6)? as u32;
        if v <= 7 {
            return Ok(v);
        }
        let (lb, lbits) = lens[rc.sym(r, escape, 16, 4, 6)?];
        let mut v = v + lb;
        if lbits > 3 {
            v += rc.raw(lbits - 3) * 8;
        }
        Ok(v)
    }

    /// Decodes a match (decoder function 1400109c0); returns (length, distance - 1).
    fn token(&mut self, rc: &mut Rans, slot: usize, mb: u8) -> io::Result<(u32, u32)> {
        let state = self.state;
        let rep0 = self.st[0];
        let a = 0x1040 + slot * 0x220 + state * 0x22;
        let b = 0x9a60 + (mb as usize >> self.sh[0]) * 0x440 + bitlen(rep0) * 0x22;
        let w = 0x4da60 + (self.prev as usize >> self.sh[4]) * 0x20 + state * 2;
        let tok = rc.mixed(&mut self.m0, a, b, w, 4, 6)?;
        let st = &mut self.st;
        match tok {
            0 => {
                self.state = S_SHORT[state] as usize;
                Ok((1, st[0]))
            }
            1..=3 => {
                let mc = &mut self.mc;
                let (ln, dist) = if tok == 1 {
                    let a = rc.sym(mc, slot * 0x12, 8, 8, 6)?;
                    let b = rc.sym(mc, slot * 0x900 + state * 0x90 + 0x492 + a * 0x12, 8, 16, 7)?;
                    (2, (b + a * 8) as u32)
                } else {
                    let bl = bitlen(rep0);
                    let (base0, s) = if tok == 2 {
                        (0x2cf92, rc.mixed(mc, 0x2cf92, 0x2cf92 + bl * 0x22 + 0x44, 0x2d416 + state * 2, 2, 5)?)
                    } else {
                        let mut s = rc.mixed(mc, 0xbcb18, 0xbcb5c + bl * 0x22, 0xbcf9c + state * 2, 2, 5)?;
                        if s == 15 {
                            s = 15 + rc.sym(mc, 0xbcb3a, 16, 2, 5)?;
                        }
                        (0xbcb18, s)
                    };
                    let (mut base, bits) = self.dists[s];
                    let row = base0 + s * 0x22;
                    let mut e = 0;
                    if bits >= 6 {
                        e = rc.sym(mc, row + 0x4a4, 16, 4, 6)?;
                        if bits < 9 {
                            base += e as u32 * 32;
                        } else {
                            base += (e as u32) << (bits - 4);
                            if bits > 9 {
                                base += rc.raw(bits - 9) * 32;
                            }
                        }
                    }
                    let low = rc.sym(mc, row + e * 0x440 + 0x8e4, 16, 8, 7)? as u32;
                    let boff = if tok == 2 { 0x2cf92 + s * 2 + e * 0x40 + 0x4ce4 } else { s * 2 + 0xc17fc + e * 0x40 };
                    let dist = base + 2 * low + rc.bit(mc, boff)? as u32;
                    let ctx = (dist as usize & 1) + (bitlen(dist) >> 2) * 2;
                    let ln = if tok == 2 {
                        3 + rc.bit(mc, slot * 0x200 + state * 2 + ctx * 0x20 + 0x24d92)? as u32
                    } else {
                        5 + Self::long_len(rc, mc, &self.lens, slot * 0x2200 + state * 0x22 + ctx * 0x220 + 0x32076, ctx * 0x22 + 0xbc276)?
                    };
                    (ln, dist)
                };
                st.copy_within(17..21, 18);
                st[17] = dist;
                self.state = S_MATCH[state] as usize;
                Ok((ln, dist))
            }
            4..=10 => {
                let idx = if tok == 10 {
                    REPIDX10[rc.sym(&mut self.m0, slot * 0x220 + 0x4fa60 + state * 0x22, 16, 4, 6)?]
                } else {
                    REPIDX[tok]
                };
                let sel = st[idx];
                if idx != 0 {
                    if idx < 17 {
                        st.copy_within(0..idx, 1);
                    } else {
                        st.copy_within(0..16, 1);
                        st.copy_within(idx + 1..22, idx);
                        st[21] = self.st8f8;
                    }
                    st[0] = sel;
                }
                let rep = (idx != 0) as usize;
                let m0 = &mut self.m0;
                let s = rc.sym(m0, slot * 0x240 + state * 0x24 + rep * 0x12 + 0x58480, 8, 16, 7)? as u32;
                let ln = if s < 7 {
                    s + 3
                } else {
                    10 + Self::long_len(rc, m0, &self.lens, slot * 0x2200 + state * 0x22 + 0x616c0 + rep * 0x220, 0x616c0 + rep * 0x22 + 0x8a200)?
                };
                self.state = S_REP[state] as usize;
                Ok((ln, sel))
            }
            11 => Err(unsupported("token 11")),
            _ => {
                let k = tok - 12;
                let sel = st[k];
                st.copy_within(0..k, 1);
                st[0] = sel;
                self.state = S_REP[state] as usize;
                Ok((2, sel))
            }
        }
    }

    /// Decodes one coded sub-block of `n` bytes (decoder function 14000d010).
    fn run(&mut self, rc: &mut Rans, n: usize, rowtype: usize, mask: usize) -> io::Result<()> {
        let row = ROWS[rowtype.min(15)];
        let start = self.hist.len();
        let end = start + n;
        let [_, s972, s973, s974, s975] = self.sh;
        while self.hist.len() < end {
            let pos = self.base as i64 + self.hist.len() as i64;
            let slot = row[(self.hist.len() - start) & mask] as usize;
            let state = self.state;
            let is_match = rc.bit(&mut self.m0, state * 4 + slot * 0x40)?;
            if is_match == 0 && CLS[slot] < 9 && rc.bit(&mut self.m0, state * 4 + slot * 0x40 + 2)? != 0 {
                return Err(unsupported("typed record fields"));
            }
            let mb = self.byte_at(pos - self.st[0] as i64 - 1);
            let prev = self.prev as usize;
            if is_match == 0 {
                let wi = (prev >> s975) * 0x820 + state * 2 + slot * 0x20;
                let m8 = &mut self.m8;
                let a = slot * 0x2200 + (mb as usize >> s973) * 0x22;
                let b = 0x8a200 + slot * 0x2200 + (prev >> s972) * 0x22;
                let h = rc.mixed(m8, a, b, 0x114400 + wi, 4, 6)?;
                let ctx = if h == (mb >> 4) as usize { 0x10 + (mb & 15) as usize } else { h };
                let a = 0x196400 + slot * 0x440 + ctx * 0x22;
                let b = 0x1a7840 + slot * 0x2200 + (prev >> s974) * 0x22;
                let l = rc.mixed(m8, a, b, 0x231a40 + wi, 8, 7)?;
                let byte = (h * 16 + l) as u8;
                self.hist.push(byte);
                self.prev = byte;
                self.state = S_LIT[state] as usize;
            } else {
                let (ln, dist) = self.token(rc, slot, mb)?;
                if self.hist.len() + ln as usize > end {
                    return Err(bad("match past the end of a block"));
                }
                let src = pos - dist as i64 - 1;
                for i in 0..ln as i64 {
                    let v = self.byte_at(src + i);
                    self.hist.push(v);
                }
                self.prev = *self.hist.last().unwrap();
            }
        }
        Ok(())
    }
}

/// The header coder: a separate rANS stream (15-bit probabilities) giving each sub-block's
/// type, decoded size and packed size.
struct HeaderCoder {
    b: Vec<u8>,
    p: usize,
    x: u32,
    rep: [u16; 8],
    rctx: usize,
    tcdf: [u16; 17],
    tesc: [u16; 17],
    prev_type: u8,
    nums: [NumModel; 2],
}

struct NumModel {
    h: usize,
    prevn: usize,
    flag: [u16; 16],
    cdf: [[u16; 17]; 32],
    esc: [[u16; 17]; 32],
    bits: [[u16; 64]; 32],
}

fn uniform() -> [u16; 17] {
    std::array::from_fn(|k| if k == 16 { 0x8000 } else { k as u16 * 2048 })
}

impl NumModel {
    fn new() -> Self {
        NumModel { h: 0, prevn: 0, flag: [0x4000; 16], cdf: [uniform(); 32], esc: [uniform(); 32], bits: [[0x4000; 64]; 32] }
    }
}

const TYPE_MAP: [u8; 15] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 0x0c, 0x0d, 0x0e, 0x0f, 0x3f, 0x3e];
const ESC_MAP: [u8; 5] = [0x10, 0x11, 0x12, 0x12, 0x20];

impl HeaderCoder {
    fn new(b: Vec<u8>) -> Self {
        let x = (0..4).fold(0u32, |a, i| a | (b.get(i).copied().unwrap_or(0) as u32) << (8 * i));
        HeaderCoder { b, p: 4, x, rep: [0x4000; 8], rctx: 0, tcdf: uniform(), tesc: uniform(), prev_type: 0, nums: [NumModel::new(), NumModel::new()] }
    }
    fn renorm(&mut self) {
        while self.x < 0x80_0000 {
            self.x = self.x << 8 | self.b.get(self.p).copied().unwrap_or(0) as u32;
            self.p += 1;
        }
    }
    fn bit(&mut self, p: &mut u16, rate: u32) -> usize {
        let pv = *p as u32;
        let v = self.x & 0x7fff;
        let b = if v < pv {
            self.x = (self.x >> 15).wrapping_mul(pv).wrapping_add(v);
            *p = (pv + ((0x8000 - pv) >> rate)) as u16;
            0
        } else {
            self.x = self.x.wrapping_sub((self.x >> 15).wrapping_mul(pv)).wrapping_sub(pv);
            *p = (pv - (pv >> rate)) as u16;
            1
        };
        self.renorm();
        b
    }
    fn nib(&mut self, cdf: &mut [u16; 17]) -> usize {
        let v = self.x & 0x7fff;
        let s = (0..16).find(|&k| cdf[k] as i16 as i32 > v as i32).unwrap_or(16);
        let sym = s.max(1) - 1;
        let (lo, hi) = (cdf[sym] as u32, cdf[sym + 1] as u32);
        self.x = v.wrapping_sub(lo).wrapping_add((hi.wrapping_sub(lo) & 0xffff).wrapping_mul(self.x >> 15));
        Rans::update(cdf, 16, sym, 2, 5);
        self.renorm();
        sym
    }
    fn number(&mut self, which: usize) -> u32 {
        let mut m = std::mem::replace(&mut self.nums[which], NumModel { h: 0, prevn: 0, flag: [0; 16], cdf: [[0; 17]; 32], esc: [[0; 17]; 32], bits: [[0; 64]; 32] });
        let f = { let h = m.h; self.bit(&mut m.flag[h], 4) };
        m.h = (m.h * 2 + f) & 3;
        let v = if f == 0 {
            m.prevn = 0;
            0
        } else {
            let pn = m.prevn;
            let mut n = self.nib(&mut m.cdf[pn]);
            if n == 15 {
                n = 15 + self.nib(&mut m.esc[pn]);
            }
            m.prevn = n + 1;
            let (mut v, mut c) = (1u32, 1usize);
            for _ in 0..n {
                let b = self.bit(&mut m.bits[n][c], 4);
                c = (c * 2 + b) & 0x3f;
                v = v.wrapping_mul(2).wrapping_add(b as u32);
            }
            v
        };
        self.nums[which] = m;
        v
    }
    /// (type, decoded size, packed size)
    fn next(&mut self) -> (u8, u32, u32) {
        let mut rep = self.rep;
        let b = self.bit(&mut rep[self.rctx], 5);
        self.rep = rep;
        let t = if b == 0 {
            self.rctx = 0;
            let mut c = self.tcdf;
            let s = self.nib(&mut c);
            self.tcdf = c;
            if s < 15 {
                TYPE_MAP[s]
            } else {
                let mut c = self.tesc;
                let e = self.nib(&mut c);
                self.tesc = c;
                ESC_MAP.get(e).copied().unwrap_or(0)
            }
        } else {
            self.rctx = 1;
            self.prev_type
        };
        self.prev_type = t;
        let v1 = self.number(0);
        let v2 = if t != 0x3f { self.number(1) } else { v1 };
        (t, v1, v2)
    }
}

/// Streams the decoded bytes of a lollypop stream, one chunk at a time.
pub struct LollypopReader<R: Read> {
    inner: R,
    started: bool,
    hdr: Option<HeaderCoder>,
    core: Option<Box<Core>>,
    mask: usize,
    dict: usize,
    /// position in core.hist of the first byte not yet handed out
    at: usize,
    eof: bool,
}

impl<R: Read> LollypopReader<R> {
    pub fn new(inner: R) -> Self {
        LollypopReader { inner, started: false, hdr: None, core: None, mask: 0, dict: 0, at: 0, eof: false }
    }

    fn u32(&mut self) -> io::Result<u32> {
        let mut b = [0u8; 4];
        self.inner.read_exact(&mut b).map_err(|_| bad("truncated stream"))?;
        Ok(u32::from_le_bytes(b))
    }

    fn start(&mut self) -> io::Result<()> {
        let lo = self.u32()?;
        let hi = self.u32()?;
        if lo >> 31 != 0 {
            return Err(unsupported("no header stream"));
        }
        if (lo >> 30) & 1 == 0 {
            return Err(unsupported("second core"));
        }
        if (hi >> 8) & 7 != 0 || (hi >> 11) & 3 != 0 {
            return Err(unsupported("extra models"));
        }
        if (hi >> 20) & 15 != 0 {
            return Err(unsupported("several threads"));
        }
        let p = |s: u32| 8u32.wrapping_sub((lo >> s) & 15);
        // shifts for offsets 0x971..0x975 come from parameter nibbles 0, 4, 3, 2, 1
        let sh = [p(0), p(16), p(12), p(8), p(4)];
        if sh.iter().any(|&s| s > 8) {
            return Err(bad("bad parameters"));
        }
        self.dict = (((hi >> 13) & 0x7f) as usize) << 24;
        let mut h = [0u8; 6];
        self.inner.read_exact(&mut h).map_err(|_| bad("truncated stream"))?;
        let n = u32::from_le_bytes(h[2..6].try_into().unwrap()) as usize;
        if n > 1 << 28 {
            return Err(bad("header stream too large"));
        }
        let mut aux = vec![0u8; n];
        self.inner.read_exact(&mut aux).map_err(|_| bad("truncated stream"))?;
        self.hdr = Some(HeaderCoder::new(aux));
        self.core = Some(Box::new(Core::new(sh)));
        Ok(())
    }

    /// Decodes the next chunk into core.hist.
    fn chunk(&mut self) -> io::Result<()> {
        let len = self.u32()? as usize;
        if len == 0 {
            self.eof = true;
            return Ok(());
        }
        if len > 1 << 30 {
            return Err(bad("chunk too large"));
        }
        let mut data = vec![0u8; len];
        self.inner.read_exact(&mut data).map_err(|_| bad("truncated chunk"))?;
        let core = self.core.as_mut().unwrap();
        // drop history the matches can no longer reach
        let keep = self.dict.max(1 << 24);
        if self.at > keep + (8 << 20) {
            let cut = self.at - keep;
            core.hist.drain(..cut);
            core.base += cut as u64;
            self.at -= cut;
        }
        let hdr = self.hdr.as_mut().unwrap();
        let mut cpos = 0usize;
        loop {
            let (t, v1, v2) = hdr.next();
            if t == 0 || (5..16).contains(&t) {
                self.mask = MASKS[t as usize] as usize;
            }
            core.st8f8 = (self.mask as u32).max(7);
            let (v1, v2) = (v1 as usize, v2 as usize);
            if t == 0x3f {
                if v1 == 0 {
                    break;
                }
                let blk = data.get(cpos..cpos + v1).ok_or_else(|| bad("stored block past the chunk"))?;
                core.hist.extend_from_slice(blk);
                core.prev = *core.hist.last().unwrap();
                cpos += v1;
                continue;
            }
            if t > 15 {
                return Err(unsupported(&format!("block type {t:#x}")));
            }
            if cpos > data.len() || v1 > 1 << 30 {
                return Err(bad("block past the chunk"));
            }
            core.prev = core.hist.last().copied().unwrap_or(0);
            let mut rc = Rans::new(&data, cpos);
            core.run(&mut rc, v1, t as usize, self.mask)?;
            cpos += v2;
        }
        Ok(())
    }
}

impl<R: Read> Read for LollypopReader<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if !self.started {
            self.started = true;
            self.start()?;
        }
        loop {
            let core = self.core.as_ref().unwrap();
            if self.at < core.hist.len() {
                let n = out.len().min(core.hist.len() - self.at);
                out[..n].copy_from_slice(&core.hist[self.at..self.at + n]);
                self.at += n;
                return Ok(n);
            }
            if self.eof {
                return Ok(0);
            }
            self.chunk()?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_rows() {
        // the rows found in the decoder: T5 row 3 and T8b row 0
        assert_eq!((0..5).map(|k| target(2, 3, k)).collect::<Vec<_>>(), [0, 2, 4, 6, 0x7fff + 8]);
        assert_eq!(target(16, 0, 1), 0x800f);
        assert_eq!(slots(&LEN_BITS)[15], (2136, 11));
        assert_eq!(slots(&DIST_BITS)[30], (1073742080, 30));
    }

    #[test]
    fn rejects_unsupported_streams() {
        // P17 set: no header stream
        let s = [0u8, 0, 0, 0x80, 0, 0, 0, 0];
        assert!(LollypopReader::new(&s[..]).read_to_end(&mut Vec::new()).is_err());
        // truncated
        assert!(LollypopReader::new(&[0x44u8, 0x48][..]).read_to_end(&mut Vec::new()).is_err());
    }
}
