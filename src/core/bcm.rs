//! Decoder for BCM 1.x streams ("BCM!"), the BWT compressor by Ilya Muravyov (MIT license),
//! ported from its published source. Game repacks use it as the last stage of FreeArc chains,
//! usually wrapped in FreeArc's "4x4" framing (see `unframe_4x4`).
//!
//! A stream is "BCM!" followed by one binary arithmetic-coded sequence: per block a 32-bit
//! length (0 ends the stream) and a 32-bit BWT index, then the block's bytes from an order-2
//! context-mixing model, and finally the CRC-32 of the output.

use super::job::{OpError, OpResult};

fn bad(what: &str) -> OpError {
    OpError::Failed(format!("Damaged BCM data: {what}."))
}

struct Coder<'a> {
    low: u32,
    high: u32,
    code: u32,
    input: &'a [u8],
    at: usize,
}

impl<'a> Coder<'a> {
    fn new(input: &'a [u8]) -> Self {
        let mut c = Coder { low: 0, high: u32::MAX, code: 0, input, at: 0 };
        for _ in 0..4 {
            c.code = (c.code << 8) | c.byte();
        }
        c
    }

    #[inline]
    fn byte(&mut self) -> u32 {
        // the encoder's flush ends the stream; reading past it does not change decoded bits
        let b = self.input.get(self.at).copied().unwrap_or(0);
        self.at += 1;
        b as u32
    }

    /// `p` is the probability of a 1 bit, out of 1 << 18.
    #[inline]
    fn bit(&mut self, p: u32) -> bool {
        let mid = self.low.wrapping_add(((self.high.wrapping_sub(self.low) as u64 * p as u64) >> 18) as u32);
        let bit = self.code <= mid;
        if bit {
            self.high = mid;
        } else {
            self.low = mid.wrapping_add(1);
        }
        while (self.low ^ self.high) < (1 << 24) {
            self.low <<= 8;
            self.high = (self.high << 8) | 255;
            self.code = (self.code << 8) | self.byte();
        }
        bit
    }

    fn u32(&mut self) -> u32 {
        let mut n = 0u32;
        for _ in 0..32 {
            n = n.wrapping_add(n).wrapping_add(self.bit(1 << 17) as u32);
        }
        n
    }
}

#[inline]
fn up<const RATE: u32>(p: &mut u16, bit: bool) {
    if bit {
        *p += (*p ^ 0xFFFF) >> RATE;
    } else {
        *p -= *p >> RATE;
    }
}

struct Model {
    c0: [u16; 256],
    c1: Vec<[u16; 256]>,
    c2: Vec<[[u16; 17]; 256]>,
    last1: usize,
    last2: usize,
    run: u32,
}

impl Model {
    fn new() -> Self {
        let mut row = [[0u16; 17]; 256];
        for r in row.iter_mut() {
            for (k, v) in r.iter_mut().enumerate() {
                *v = ((k << 12) - (k == 16) as usize) as u16;
            }
        }
        Model { c0: [1 << 15; 256], c1: vec![[1 << 15; 256]; 256], c2: vec![row; 2], last1: 0, last2: 0, run: 0 }
    }

    #[inline]
    fn byte(&mut self, rc: &mut Coder) -> u8 {
        if self.last1 == self.last2 {
            self.run += 1;
        } else {
            self.run = 0;
        }
        let f = (self.run > 2) as usize;
        let (c1, c2) = (self.last1, self.last2);
        let mut ctx = 1usize;
        while ctx < 256 {
            let p0 = self.c0[ctx] as u32;
            let p1 = self.c1[c1][ctx] as u32;
            let p2 = self.c1[c2][ctx] as u32;
            let p = ((p0 + p1) * 7 + p2 + p2) >> 4;
            let j = (p >> 12) as usize;
            let s = &self.c2[f][ctx];
            let (x1, x2) = (s[j] as i32, s[j + 1] as i32);
            let ssep = (x1 + (((x2 - x1) * (p & 4095) as i32) >> 12)) as u32;
            let bit = rc.bit(ssep * 3 + p);
            up::<2>(&mut self.c0[ctx], bit);
            up::<4>(&mut self.c1[c1][ctx], bit);
            let s = &mut self.c2[f][ctx];
            up::<6>(&mut s[j], bit);
            up::<6>(&mut s[j + 1], bit);
            ctx = ctx * 2 + bit as usize;
        }
        self.last2 = self.last1;
        self.last1 = ctx & 255;
        self.last1 as u8
    }
}

/// Decodes a whole "BCM!" stream and checks its CRC-32. `hint` is the expected output size.
pub fn decode(input: &[u8], hint: usize) -> OpResult<Vec<u8>> {
    if !input.starts_with(b"BCM!") {
        return Err(bad("missing signature"));
    }
    let mut rc = Coder::new(&input[4..]);
    let mut m = Model::new();
    let mut out = Vec::with_capacity(hint);
    let mut bsize = 0usize;
    let mut buf: Vec<u8> = Vec::new();
    let mut next: Vec<u32> = Vec::new();
    loop {
        let n = rc.u32() as usize;
        if n == 0 || n > i32::MAX as usize {
            break;
        }
        if bsize == 0 {
            if n > 1 << 30 {
                return Err(bad("block too large"));
            }
            bsize = n;
            buf = vec![0; n];
            next = vec![0; n];
        }
        let idx = rc.u32() as usize;
        if n > bsize || idx < 1 || idx > n {
            return Err(bad("block header"));
        }
        if rc.at > input.len() + 8 {
            return Err(bad("truncated stream"));
        }
        let mut t = [0u32; 257];
        for b in buf.iter_mut().take(n) {
            *b = m.byte(&mut rc);
            t[*b as usize + 1] += 1;
        }
        for i in 1..256 {
            t[i] += t[i - 1];
        }
        for (i, &c) in buf[..n].iter().enumerate() {
            let c = c as usize;
            next[t[c] as usize] = (i + (i >= idx) as usize) as u32;
            t[c] += 1;
        }
        let mut p = idx;
        for _ in 0..n {
            p = next[p.checked_sub(1).ok_or_else(|| bad("inverse BWT"))?] as usize;
            if p > n {
                return Err(bad("inverse BWT"));
            }
            out.push(buf[p - (p >= idx) as usize]);
        }
    }
    let crc = rc.u32();
    if crc != crc32fast::hash(&out) {
        return Err(bad("CRC mismatch"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_bad_streams() {
        assert!(decode(b"nope", 0).is_err());
        assert!(decode(b"BCM!\xff\xff\xff\xff", 0).is_err());
    }
}
