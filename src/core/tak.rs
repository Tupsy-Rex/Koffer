//! TAK (Tom's lossless Audio Kompressor) decoder.
//!
//! Ported to Rust from FFmpeg's libavcodec/takdec.c, tak.c and takdsp.c
//! (Copyright (c) 2012 Paul B Mahol; GNU Lesser General Public License 2.1 or later).
//! Repacks keep game audio as TAK inside "msc" streams; this turns a complete TAK stream
//! ("tBaK" header, metadata blocks, frames) back into little-endian PCM as stored in WAV files.

// Index loops are kept as in FFmpeg so the port can be checked against it line by line.
#![allow(clippy::needless_range_loop)]

use super::job::{OpError, OpResult};

fn bad(what: &str) -> OpError {
    OpError::Failed(format!("Damaged TAK audio: {what}."))
}

/// Least-significant-bit-first bit reader, like FFmpeg's BITSTREAM_READER_LE.
struct Bits<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Bits<'a> {
    fn new(b: &'a [u8]) -> Self {
        Bits { b, pos: 0 }
    }
    fn left(&self) -> isize {
        self.b.len() as isize * 8 - self.pos as isize
    }
    #[inline]
    fn get(&mut self, n: u32) -> u32 {
        if n == 0 {
            return 0;
        }
        let at = self.pos >> 3;
        let mut w = [0u8; 8];
        let end = (at + 8).min(self.b.len());
        if at < end {
            w[..end - at].copy_from_slice(&self.b[at..end]);
        }
        let v = u64::from_le_bytes(w) >> (self.pos & 7);
        self.pos += n as usize;
        (v & ((1u64 << n) - 1)) as u32
    }
    fn bit(&mut self) -> bool {
        self.get(1) != 0
    }
    #[inline]
    fn sget(&mut self, n: u32) -> i32 {
        if n == 0 {
            return 0;
        }
        let v = self.get(n);
        ((v << (32 - n)) as i32) >> (32 - n)
    }
    fn get64(&mut self, n: u32) -> u64 {
        if n <= 32 {
            return self.get(n) as u64;
        }
        let lo = self.get(32) as u64;
        lo | (self.get(n - 32) as u64) << 32
    }
    /// Counts bits until a 1, at most `max`.
    fn unary(&mut self, max: u32) -> u32 {
        let mut i = 0;
        while i < max && !self.bit() {
            i += 1;
        }
        i
    }
    fn esc4(&mut self) -> u32 {
        if self.bit() {
            self.get(4) + 1
        } else {
            0
        }
    }
    fn align(&mut self) {
        self.pos = (self.pos + 7) & !7;
    }
}

/// CRC-24 as TAK uses it (polynomial 0x864CFB, start 0xCE04B7), computed the way FFmpeg's
/// av_crc does for a 24-bit big-endian CRC: on byte-swapped 32-bit values.
fn crc24(data: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let t = TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (i, v) in t.iter_mut().enumerate() {
            let mut c = (i as u32) << 24;
            for _ in 0..8 {
                c = (c << 1) ^ ((0x864CFBu32 << 8) & ((c as i32 >> 31) as u32));
            }
            *v = c.swap_bytes();
        }
        t
    });
    let mut crc = 0xCE04B7u32;
    for &b in data {
        crc = t[((crc as u8) ^ b) as usize] ^ (crc >> 8);
    }
    crc
}

#[derive(Clone, Default)]
struct Info {
    codec: u32,
    data_type: u32,
    sample_rate: u32,
    bps: u32,
    channels: usize,
    samples: u64,
    frame_samples: usize,
}

const QUANTS: [u32; 10] = [3, 4, 6, 8, 4096, 8192, 16384, 512, 1024, 2048];

fn parse_info(g: &mut Bits) -> OpResult<Info> {
    let codec = g.get(6);
    g.get(4);
    let ftype = g.get(4) as usize;
    let samples = g.get64(35);
    let data_type = g.get(3);
    let sample_rate = g.get(18) + 6000;
    let bps = g.get(5) + 8;
    let channels = g.get(4) as usize + 1;
    if g.bit() {
        g.get(5);
        if g.bit() {
            for _ in 0..channels {
                g.get(6);
            }
        }
    }
    let (n, max) = if ftype <= 3 {
        ((sample_rate * QUANTS[ftype]) >> 5, 16384)
    } else if ftype < QUANTS.len() {
        (QUANTS[ftype], (sample_rate * QUANTS[3]) >> 5)
    } else {
        return Err(bad("frame size type"));
    };
    if n == 0 || n > max {
        return Err(bad("frame size"));
    }
    Ok(Info { codec, data_type, sample_rate, bps, channels, samples, frame_samples: n as usize })
}

const PREDICTOR_SIZES: [usize; 16] = [4, 8, 12, 16, 24, 32, 48, 64, 80, 96, 128, 160, 192, 224, 256, 0];
const MC_DMODES: [i32; 4] = [1, 3, 4, 6];

struct Code {
    init: u32,
    escape: u32,
    scale: u32,
    aescape: u32,
    bias: u32,
}

const fn c(init: u32, escape: u32, scale: u32, aescape: u32, bias: u32) -> Code {
    Code { init, escape, scale, aescape, bias }
}

const XCODES: [Code; 50] = [
    c(0x01, 0x0000001, 0x0000001, 0x0000003, 0x0000008),
    c(0x02, 0x0000003, 0x0000001, 0x0000007, 0x0000006),
    c(0x03, 0x0000005, 0x0000002, 0x000000E, 0x000000D),
    c(0x03, 0x0000003, 0x0000003, 0x000000D, 0x0000018),
    c(0x04, 0x000000B, 0x0000004, 0x000001C, 0x0000019),
    c(0x04, 0x0000006, 0x0000006, 0x000001A, 0x0000030),
    c(0x05, 0x0000016, 0x0000008, 0x0000038, 0x0000032),
    c(0x05, 0x000000C, 0x000000C, 0x0000034, 0x0000060),
    c(0x06, 0x000002C, 0x0000010, 0x0000070, 0x0000064),
    c(0x06, 0x0000018, 0x0000018, 0x0000068, 0x00000C0),
    c(0x07, 0x0000058, 0x0000020, 0x00000E0, 0x00000C8),
    c(0x07, 0x0000030, 0x0000030, 0x00000D0, 0x0000180),
    c(0x08, 0x00000B0, 0x0000040, 0x00001C0, 0x0000190),
    c(0x08, 0x0000060, 0x0000060, 0x00001A0, 0x0000300),
    c(0x09, 0x0000160, 0x0000080, 0x0000380, 0x0000320),
    c(0x09, 0x00000C0, 0x00000C0, 0x0000340, 0x0000600),
    c(0x0A, 0x00002C0, 0x0000100, 0x0000700, 0x0000640),
    c(0x0A, 0x0000180, 0x0000180, 0x0000680, 0x0000C00),
    c(0x0B, 0x0000580, 0x0000200, 0x0000E00, 0x0000C80),
    c(0x0B, 0x0000300, 0x0000300, 0x0000D00, 0x0001800),
    c(0x0C, 0x0000B00, 0x0000400, 0x0001C00, 0x0001900),
    c(0x0C, 0x0000600, 0x0000600, 0x0001A00, 0x0003000),
    c(0x0D, 0x0001600, 0x0000800, 0x0003800, 0x0003200),
    c(0x0D, 0x0000C00, 0x0000C00, 0x0003400, 0x0006000),
    c(0x0E, 0x0002C00, 0x0001000, 0x0007000, 0x0006400),
    c(0x0E, 0x0001800, 0x0001800, 0x0006800, 0x000C000),
    c(0x0F, 0x0005800, 0x0002000, 0x000E000, 0x000C800),
    c(0x0F, 0x0003000, 0x0003000, 0x000D000, 0x0018000),
    c(0x10, 0x000B000, 0x0004000, 0x001C000, 0x0019000),
    c(0x10, 0x0006000, 0x0006000, 0x001A000, 0x0030000),
    c(0x11, 0x0016000, 0x0008000, 0x0038000, 0x0032000),
    c(0x11, 0x000C000, 0x000C000, 0x0034000, 0x0060000),
    c(0x12, 0x002C000, 0x0010000, 0x0070000, 0x0064000),
    c(0x12, 0x0018000, 0x0018000, 0x0068000, 0x00C0000),
    c(0x13, 0x0058000, 0x0020000, 0x00E0000, 0x00C8000),
    c(0x13, 0x0030000, 0x0030000, 0x00D0000, 0x0180000),
    c(0x14, 0x00B0000, 0x0040000, 0x01C0000, 0x0190000),
    c(0x14, 0x0060000, 0x0060000, 0x01A0000, 0x0300000),
    c(0x15, 0x0160000, 0x0080000, 0x0380000, 0x0320000),
    c(0x15, 0x00C0000, 0x00C0000, 0x0340000, 0x0600000),
    c(0x16, 0x02C0000, 0x0100000, 0x0700000, 0x0640000),
    c(0x16, 0x0180000, 0x0180000, 0x0680000, 0x0C00000),
    c(0x17, 0x0580000, 0x0200000, 0x0E00000, 0x0C80000),
    c(0x17, 0x0300000, 0x0300000, 0x0D00000, 0x1800000),
    c(0x18, 0x0B00000, 0x0400000, 0x1C00000, 0x1900000),
    c(0x18, 0x0600000, 0x0600000, 0x1A00000, 0x3000000),
    c(0x19, 0x1600000, 0x0800000, 0x3800000, 0x3200000),
    c(0x19, 0x0C00000, 0x0C00000, 0x3400000, 0x6000000),
    c(0x1A, 0x2C00000, 0x1000000, 0x7000000, 0x6400000),
    c(0x1A, 0x1800000, 0x1800000, 0x6800000, 0xC000000),
];

#[inline]
fn clip13(v: i32) -> i32 {
    v.clamp(-(1 << 13), (1 << 13) - 1)
}

fn decode_lpc(c: &mut [i32], mode: i32, length: usize) {
    if length < 2 {
        return;
    }
    let w = |x: i32| x as u32;
    match mode {
        1 => {
            let mut a1 = w(c[0]);
            let mut k = 1;
            for _ in 0..(length - 1) >> 1 {
                c[k] = w(c[k]).wrapping_add(a1) as i32;
                c[k + 1] = w(c[k + 1]).wrapping_add(w(c[k])) as i32;
                a1 = w(c[k + 1]);
                k += 2;
            }
            if (length - 1) & 1 != 0 {
                c[k] = w(c[k]).wrapping_add(a1) as i32;
            }
        }
        2 => {
            let mut a1 = w(c[1]);
            let mut a2 = a1.wrapping_add(w(c[0]));
            c[1] = a2 as i32;
            if length > 2 {
                let mut k = 2;
                for _ in 0..(length - 2) >> 1 {
                    let a3 = w(c[k]).wrapping_add(a1);
                    let a4 = a3.wrapping_add(a2);
                    c[k] = a4 as i32;
                    a1 = w(c[k + 1]).wrapping_add(a3);
                    a2 = a1.wrapping_add(a4);
                    c[k + 1] = a2 as i32;
                    k += 2;
                }
                if length & 1 != 0 {
                    c[k] = w(c[k]).wrapping_add(a1).wrapping_add(a2) as i32;
                }
            }
        }
        3 => {
            let a1 = w(c[1]);
            let a2 = a1.wrapping_add(w(c[0]));
            c[1] = a2 as i32;
            if length > 2 {
                let mut a3 = w(c[2]);
                let mut a4 = a3.wrapping_add(a1);
                let mut a5 = a4.wrapping_add(a2);
                c[2] = a5 as i32;
                for v in c.iter_mut().take(length).skip(3) {
                    a3 = a3.wrapping_add(w(*v));
                    a4 = a4.wrapping_add(a3);
                    a5 = a5.wrapping_add(a4);
                    *v = a5 as i32;
                }
            }
        }
        _ => {}
    }
}

struct Dec {
    info: Info,
    uval: usize,
    subframe_scale: i32,
    nb_samples: usize,
    lpc_mode: [i32; 16],
    sample_shift: [u32; 16],
    predictors: [i16; 256],
    filter: [i16; 256],
    residues: [i16; 544],
    coding_mode: [i32; 128],
}

impl Dec {
    fn set_rate(&mut self) {
        let sr = self.info.sample_rate as i64;
        let shift = if sr < 11025 {
            3
        } else if sr < 22050 {
            2
        } else if sr < 44100 {
            1
        } else {
            0
        };
        let a = (((sr + 511) >> 9) + 3) & !3;
        self.uval = (a << shift) as usize;
        self.subframe_scale = (a << 1) as i32;
    }

    fn segment(&self, g: &mut Bits, mode: i32, out: &mut [i32]) -> OpResult<()> {
        if mode == 0 {
            out.fill(0);
            return Ok(());
        }
        if !(1..=50).contains(&mode) {
            return Err(bad("coding mode"));
        }
        let code = &XCODES[mode as usize - 1];
        for o in out.iter_mut() {
            let mut x = g.get(code.init);
            if x >= code.escape && g.bit() {
                x |= 1 << code.init;
                if x >= code.aescape {
                    let mut scale = g.unary(9);
                    if scale == 9 {
                        let mut sb = g.get(3);
                        if sb > 0 {
                            if sb == 7 {
                                sb += g.get(5);
                                if sb > 29 {
                                    return Err(bad("escape"));
                                }
                            }
                            scale = g.get(sb).wrapping_add(1);
                            x = x.wrapping_add(code.scale.wrapping_mul(scale));
                        }
                        x = x.wrapping_add(code.bias);
                    } else {
                        x = x.wrapping_add(code.scale.wrapping_mul(scale)).wrapping_sub(code.escape);
                    }
                } else {
                    x = x.wrapping_sub(code.escape);
                }
            }
            *o = ((x >> 1) ^ 0u32.wrapping_sub(x & 1)) as i32;
        }
        Ok(())
    }

    fn residues(&mut self, g: &mut Bits, out: &mut [i32], length: usize) -> OpResult<()> {
        if length > self.nb_samples || length > out.len() {
            return Err(bad("residue length"));
        }
        if g.bit() {
            let uval = self.uval;
            let mut wlength = length / uval;
            let mut rval = length - wlength * uval;
            if rval < uval / 2 {
                rval += uval;
            } else {
                wlength += 1;
            }
            if wlength <= 1 || wlength > 128 {
                return Err(bad("segment count"));
            }
            let mut mode = g.get(6) as i32;
            self.coding_mode[0] = mode;
            for i in 1..wlength {
                match g.unary(6) {
                    6 => mode = g.get(6) as i32,
                    c @ 3..=5 => {
                        let sign = g.get(1) as i32;
                        mode += (-sign ^ (c as i32 - 1)) + sign;
                    }
                    2 => mode += 1,
                    1 => mode -= 1,
                    _ => {}
                }
                self.coding_mode[i] = mode;
            }
            let mut i = 0;
            let mut at = 0;
            while i < wlength {
                let mut len = 0;
                let mode = self.coding_mode[i];
                loop {
                    len += if i >= wlength - 1 { rval } else { uval };
                    i += 1;
                    if i == wlength || self.coding_mode[i] != mode {
                        break;
                    }
                }
                let seg = out.get_mut(at..at + len).ok_or_else(|| bad("segment length"))?;
                self.segment(g, mode, seg)?;
                at += len;
            }
        } else {
            let mode = g.get(6) as i32;
            self.segment(g, mode, &mut out[..length])?;
        }
        Ok(())
    }

    /// Decodes one subframe into `ch[off..]`; `ch[..off]` holds earlier samples of the channel.
    fn subframe(&mut self, g: &mut Bits, ch: &mut [i32], mut off: usize, mut size: usize, prev: usize) -> OpResult<()> {
        if !g.bit() {
            return self.residues(g, &mut ch[off..], size);
        }
        let order = PREDICTOR_SIZES[g.get(4) as usize];
        if prev > 0 && g.bit() {
            if order > prev || order > off {
                return Err(bad("filter order"));
            }
            off -= order;
            size += order;
        } else {
            if order > size {
                return Err(bad("filter order"));
            }
            let lpc = g.get(2) as i32;
            if lpc > 2 {
                return Err(bad("LPC mode"));
            }
            self.residues(g, &mut ch[off..], order)?;
            if lpc != 0 {
                decode_lpc(&mut ch[off..], lpc, order);
            }
        }
        let dshift = g.esc4();
        let fsize = g.get(1) + 6;
        let mut fq: i32 = 10;
        if g.bit() {
            fq -= g.get(3) as i32 + 1;
            if fq < 3 {
                return Err(bad("filter precision"));
            }
        }
        if g.left() < (2 * 10 + 2 * fsize) as isize {
            return Err(bad("truncated frame"));
        }
        let p = &mut self.predictors;
        p[0] = g.sget(10) as i16;
        p[1] = g.sget(10) as i16;
        p[2] = (g.sget(fsize) << (10 - fsize)) as i16;
        p[3] = (g.sget(fsize) << (10 - fsize)) as i16;
        if order > 4 {
            let tmp = fsize - g.get(1);
            let mut x = 0;
            for i in 4..order {
                if i & 3 == 0 {
                    x = tmp - g.get(2);
                }
                p[i] = (g.sget(x).wrapping_mul(1 << (10 - fsize))) as i16;
            }
        }
        let mut tf = [0u32; 256];
        if order > 0 {
            tf[0] = (p[0] as i32 * 64) as u32;
        }
        for i in 1..order {
            let pi = p[i] as i32 as u32;
            let (mut a, mut b) = (0usize, i - 1);
            for _ in 0..i.div_ceil(2) {
                let x = tf[a].wrapping_add((pi.wrapping_mul(tf[b]).wrapping_add(256) as i32 >> 9) as u32);
                tf[b] = tf[b].wrapping_add((pi.wrapping_mul(tf[a]).wrapping_add(256) as i32 >> 9) as u32);
                tf[a] = x;
                a += 1;
                b = b.wrapping_sub(1);
            }
            tf[i] = (p[i] as i32 * 64) as u32;
        }
        let sh = 15 - fq;
        let x = 1i32.wrapping_shl((32 - sh) as u32);
        let y = 1i32 << (sh - 1);
        let mut j = order;
        for i in 0..order / 2 {
            j -= 1;
            self.filter[j] = x.wrapping_sub((tf[i] as i32).wrapping_add(y) >> sh) as i16;
            self.filter[i] = x.wrapping_sub((tf[j] as i32).wrapping_add(y) >> sh) as i16;
        }
        if size < order {
            return Err(bad("subframe size"));
        }
        self.residues(g, &mut ch[off + order..], size - order)?;
        for i in 0..order {
            self.residues[i] = (ch[off + i] >> dshift) as i16;
        }
        let mut d = off + order;
        let y = self.residues.len() - order;
        let mut x = size - order;
        while x > 0 {
            let tmp = y.min(x);
            for i in 0..tmp {
                let mut v = (1i32 << (fq - 1)) as u32;
                for k in 0..order {
                    v = v.wrapping_add((self.residues[i + k] as i32 as u32).wrapping_mul(self.filter[k] as i32 as u32));
                }
                let v = (clip13((v as i32) >> fq) as u32).wrapping_mul(1u32 << dshift).wrapping_sub(ch[d] as u32) as i32;
                ch[d] = v;
                d += 1;
                self.residues[order + i] = (v >> dshift) as i16;
            }
            x -= tmp;
            if x > 0 {
                self.residues.copy_within(y..y + order, 0);
            }
        }
        Ok(())
    }

    fn channel(&mut self, g: &mut Bits, ch: &mut [i32], c: usize) -> OpResult<()> {
        let bps = self.info.bps;
        let shift = g.esc4();
        if shift >= bps {
            return Err(bad("sample shift"));
        }
        self.sample_shift[c] = shift;
        ch[0] = g.sget(bps - shift);
        self.lpc_mode[c] = g.get(2) as i32;
        let nsub = g.get(3) as usize + 1;
        let mut left = self.nb_samples as i32 - 1;
        let mut lens = [0i32; 8];
        let mut prev = 0i32;
        if nsub > 1 {
            if g.left() < ((nsub - 1) * 6) as isize {
                return Err(bad("truncated frame"));
            }
            for l in lens.iter_mut().take(nsub - 1) {
                let v = g.get(6) as i32;
                *l = (v - prev) * self.subframe_scale;
                if *l <= 0 {
                    return Err(bad("subframe length"));
                }
                left -= *l;
                prev = v;
            }
            if left <= 0 {
                return Err(bad("subframe length"));
            }
        }
        lens[nsub - 1] = left;
        let mut off = 1usize;
        let mut prev = 0usize;
        for &l in lens.iter().take(nsub) {
            let l = l as usize;
            if off + l > ch.len() {
                return Err(bad("subframe length"));
            }
            self.subframe(g, ch, off, l, prev)?;
            off += l;
            prev = l;
        }
        Ok(())
    }

    fn decorrelate(&mut self, g: &mut Bits, chans: &mut [Vec<i32>], c1: usize, c2: usize, length: usize, dmode: i32) -> OpResult<()> {
        if c1 == c2 {
            return Err(bad("channel pair"));
        }
        // two distinct channels, borrowed at once
        let (a, b) = if c1 < c2 {
            let (l, r) = chans.split_at_mut(c2);
            (&mut l[c1], &mut r[0])
        } else {
            let (l, r) = chans.split_at_mut(c1);
            (&mut r[0], &mut l[c2])
        };
        let o = (dmode > 5) as usize;
        let (mut p1, mut p2): (&mut [i32], &mut [i32]) = (&mut a[o..], &mut b[o..]);
        let (mut bp1, mut bp2) = (p1[0], p2[0]);
        let length = length + (dmode < 6) as usize;
        if length > p1.len() || length > p2.len() {
            return Err(bad("decorrelation length"));
        }
        match dmode {
            1 => {
                for i in 0..length {
                    p2[i] = (p1[i] as u32).wrapping_add(p2[i] as u32) as i32;
                }
            }
            2 => {
                for i in 0..length {
                    p1[i] = (p2[i] as u32).wrapping_sub(p1[i] as u32) as i32;
                }
            }
            3 => {
                for i in 0..length {
                    let bb = p2[i];
                    let aa = (p1[i] as u32).wrapping_sub((bb >> 1) as u32);
                    p1[i] = aa as i32;
                    p2[i] = aa.wrapping_add(bb as u32) as i32;
                }
            }
            4 | 5 => {
                if dmode == 4 {
                    std::mem::swap(&mut p1, &mut p2);
                    std::mem::swap(&mut bp1, &mut bp2);
                }
                let dshift = g.esc4();
                let dfactor = g.sget(10);
                for i in 0..length {
                    let aa = p1[i] as u32;
                    let bb = p2[i];
                    let bb = (((dfactor as u32).wrapping_mul((bb >> dshift) as u32).wrapping_add(128) as i32 >> 8) as u32) << dshift;
                    p1[i] = bb.wrapping_sub(aa) as i32;
                }
            }
            6 | 7 => {
                if dmode == 6 {
                    std::mem::swap(&mut p1, &mut p2);
                }
                if length < 256 {
                    return Err(bad("decorrelation length"));
                }
                let dshift = g.esc4();
                let order = 8usize << g.get(1);
                let dval1 = g.bit();
                let dval2 = g.bit();
                let mut cs = 0;
                for i in 0..order {
                    if i & 3 == 0 {
                        cs = 14 - g.get(3);
                    }
                    self.filter[i] = g.sget(cs) as i16;
                }
                let half = order / 2;
                let mut length2 = length as isize - (order as isize - 1);
                if dval1 {
                    for i in 0..half {
                        p1[i] = p1[i].wrapping_add(p2[i]);
                    }
                }
                if dval2 {
                    for i in (length2 as usize + half)..length {
                        p1[i] = p1[i].wrapping_add(p2[i]);
                    }
                }
                let mut q2 = 0usize;
                for i in 0..order {
                    self.residues[i] = (p2[q2] >> dshift) as i16;
                    q2 += 1;
                }
                let mut q1 = half;
                let x = self.residues.len() - order;
                while length2 > 0 {
                    let tmp = (length2 as usize).min(x);
                    let fill = tmp - (tmp as isize == length2) as usize;
                    for i in 0..fill {
                        self.residues[order + i] = (p2[q2] >> dshift) as i16;
                        q2 += 1;
                    }
                    for i in 0..tmp {
                        let mut v: i32 = 1 << 9;
                        for k in 0..order {
                            v = v.wrapping_add(self.residues[i + k] as i32 * self.filter[k] as i32);
                        }
                        let v = (clip13(v >> 10) as u32).wrapping_mul(1u32 << dshift).wrapping_sub(p1[q1] as u32) as i32;
                        p1[q1] = v;
                        q1 += 1;
                    }
                    self.residues.copy_within(tmp..tmp + order, 0);
                    length2 -= tmp as isize;
                }
            }
            _ => {}
        }
        if dmode > 0 && dmode < 6 {
            p1[0] = bp1;
            p2[0] = bp2;
        }
        Ok(())
    }

    /// Decodes one frame starting at `data[0]`; appends interleaved PCM to `out` and returns
    /// the frame's size in bytes and whether it was the last frame.
    fn frame(&mut self, data: &[u8], out: &mut Vec<u8>) -> OpResult<(usize, bool)> {
        let mut g = Bits::new(data);
        if g.get(16) != 0xA0FF {
            return Err(bad("missing frame sync"));
        }
        let flags = g.get(3);
        g.get(21);
        let mut last_samples = 0;
        if flags & 1 != 0 {
            last_samples = g.get(14) as usize + 1;
            g.get(2);
        }
        if flags & 2 != 0 {
            let rate = self.info.sample_rate;
            self.info = parse_info(&mut g)?;
            if self.info.sample_rate != rate {
                self.set_rate();
            }
            if g.get(6) != 0 {
                g.get(25);
            }
            g.align();
        }
        if flags & 4 != 0 {
            return Err(bad("metadata inside a frame"));
        }
        let hsize = g.pos / 8;
        if data.len() < hsize + 3 || crc24(&data[..hsize]) != u32::from_be_bytes([0, data[hsize], data[hsize + 1], data[hsize + 2]]) {
            return Err(bad("frame header checksum"));
        }
        g.get(24);
        let info = &self.info;
        if info.codec != 2 && info.codec != 4 {
            return Err(OpError::Failed(format!("TAK codec type {} is not supported.", info.codec)));
        }
        if info.data_type != 0 || info.channels > 6 || (info.codec == 2 && info.channels > 2) || info.frame_samples == 0 {
            return Err(bad("stream format"));
        }
        if ![8, 16, 24].contains(&info.bps) {
            return Err(OpError::Failed(format!("TAK with {} bits per sample is not supported.", info.bps)));
        }
        let nch = info.channels;
        let bps = info.bps;
        let n = if last_samples > 0 { last_samples } else { info.frame_samples };
        self.nb_samples = n;
        let mut ch: Vec<Vec<i32>> = vec![vec![0i32; n + 1]; nch];
        if n < 16 {
            for c in ch.iter_mut() {
                for v in c.iter_mut().take(n) {
                    *v = g.sget(bps);
                }
            }
        } else if info.codec == 2 {
            for (c, buf) in ch.iter_mut().enumerate() {
                self.channel(&mut g, buf, c)?;
            }
            if nch == 2 {
                if g.get(1) + 1 > 1 {
                    g.get(6);
                }
                let dmode = g.get(3) as i32;
                self.decorrelate(&mut g, &mut ch, 0, 1, n - 1, dmode)?;
            }
        } else {
            let mut params = [(false, 0usize, 0usize, 0usize); 16]; // present, index, chan1, chan2
            let count;
            if g.bit() {
                let mut mask = 0u32;
                count = g.get(4) as usize + 1;
                if count > nch {
                    return Err(bad("channel count"));
                }
                for p in params.iter_mut().take(count) {
                    let nbit = g.get(4) as usize;
                    if nbit >= nch || mask & 1 << nbit != 0 {
                        return Err(bad("channel list"));
                    }
                    p.0 = g.bit();
                    if p.0 {
                        p.1 = g.get(2) as usize;
                        p.3 = g.get(4) as usize;
                        if p.3 >= nch {
                            return Err(bad("channel list"));
                        }
                        if p.1 == 1 {
                            if nbit == p.3 || mask & 1 << p.3 != 0 {
                                return Err(bad("channel list"));
                            }
                            mask |= 1 << p.3;
                        } else if mask & 1 << p.3 == 0 {
                            return Err(bad("channel list"));
                        }
                    }
                    p.2 = nbit;
                    mask |= 1 << nbit;
                }
                if mask != (1 << nch) - 1 {
                    return Err(bad("channel list"));
                }
            } else {
                count = nch;
                for (i, p) in params.iter_mut().take(count).enumerate() {
                    *p = (false, 0, i, 0);
                }
            }
            for &(present, index, c1, c2) in params.iter().take(count) {
                if present && index == 1 {
                    self.channel(&mut g, &mut ch[c2], c2)?;
                }
                self.channel(&mut g, &mut ch[c1], c1)?;
                if present {
                    self.decorrelate(&mut g, &mut ch, c2, c1, n - 1, MC_DMODES[index])?;
                }
            }
        }
        if n >= 16 {
            for (c, buf) in ch.iter_mut().enumerate() {
                if self.lpc_mode[c] != 0 {
                    decode_lpc(buf, self.lpc_mode[c], n);
                }
                if self.sample_shift[c] > 0 {
                    for v in buf.iter_mut().take(n) {
                        *v = (*v as u32).wrapping_mul(1 << self.sample_shift[c]) as i32;
                    }
                }
            }
        }
        g.align();
        let end = g.pos / 8;
        if end + 3 > data.len() {
            return Err(bad("truncated frame"));
        }
        if crc24(&data[hsize + 3..end]) != u32::from_be_bytes([0, data[end], data[end + 1], data[end + 2]]) {
            return Err(bad("frame checksum"));
        }
        let bytes = (bps / 8) as usize;
        out.reserve(n * nch * bytes);
        for i in 0..n {
            for c in &ch {
                let v = c[i];
                match bytes {
                    1 => out.push((v as u32).wrapping_add(0x80) as u8),
                    2 => out.extend_from_slice(&(v as i16).to_le_bytes()),
                    _ => out.extend_from_slice(&v.to_le_bytes()[..3]),
                }
            }
        }
        Ok((end + 3, flags & 1 != 0))
    }
}

/// Decodes a complete TAK stream ("tBaK" ...) to PCM.
pub fn decode(data: &[u8]) -> OpResult<Vec<u8>> {
    if !data.starts_with(b"tBaK") {
        return Err(bad("missing signature"));
    }
    let mut at = 4;
    let mut info: Option<Info> = None;
    loop {
        let h = data.get(at..at + 4).ok_or_else(|| bad("truncated header"))?;
        let kind = h[0] & 0x7f;
        let size = u32::from_le_bytes([h[1], h[2], h[3], 0]) as usize;
        at += 4;
        if kind == 0 {
            break;
        }
        let body = data.get(at..at + size).ok_or_else(|| bad("truncated header"))?;
        if kind == 1 && size > 3 {
            info = Some(parse_info(&mut Bits::new(&body[..size - 3]))?);
        }
        at += size;
    }
    let info = info.ok_or_else(|| bad("no stream info"))?;
    let total = info.samples;
    let bytes = info.bps as u64 / 8 * info.channels as u64;
    let mut d = Dec {
        info,
        uval: 0,
        subframe_scale: 0,
        nb_samples: 0,
        lpc_mode: [0; 16],
        sample_shift: [0; 16],
        predictors: [0; 256],
        filter: [0; 256],
        residues: [0; 544],
        coding_mode: [0; 128],
    };
    d.set_rate();
    let mut out = Vec::with_capacity((total * bytes).min(1 << 30) as usize);
    while at < data.len() {
        let (len, last) = d.frame(&data[at..], &mut out)?;
        at += len;
        if last {
            break;
        }
    }
    if out.len() as u64 != total * bytes {
        return Err(bad("sample count"));
    }
    Ok(out)
}
