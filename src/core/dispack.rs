//! Decoder for FreeArc's "dispack070" x86 code filter (DisPack, after Fabian Giesen's
//! disfilter). The encoder splits x86 code into separate streams (opcodes, ModRM, immediates,
//! displacements, call targets...), turns relative call/jump targets into absolute ones, stores
//! wide values big-endian and replaces repeated call targets by their index in a move-to-front
//! list. Decoding walks the opcode stream with the same table-driven disassembler and puts the
//! instructions back together.
//!
//! FreeArc framing: `[i32 chunk size]`, then items: a raw chunk of exactly `chunk size` bytes
//! (its first 4 bytes are not a tag), `TAG_DATA [i32 len] [len bytes]`, or
//! `TAG_EXE [i32 decoded size] [i32 packed size] [packed bytes]`.

use std::io::Read;

const TAG_DATA: u32 = 0xC71B_3AE1;
const TAG_EXE: u32 = TAG_DATA + 1;

fn is_tag(x: u32) -> bool {
    (x ^ TAG_DATA) < 0x10
}

// opcodes of interest
const OP_2BYTE: u8 = 0x0f;
const OP_OSIZE: u8 = 0x66;
const OP_CALLF: u8 = 0x9a;
const OP_RETNI: u8 = 0xc2;
const OP_RETN: u8 = 0xc3;
const OP_ENTER: u8 = 0xc8;
const OP_INT3: u8 = 0xcc;
const OP_CALLN: u8 = 0xe8;
const OP_JMPF: u8 = 0xea;
const ESCAPE: u8 = 0xf1; // icebp
const JUMPTAB: u8 = 0xce; // into

// instruction formats
const F_AM: u8 = 0x1; // no ModRM, address operand
const F_MR: u8 = 0x2; // ModRM present
const F_MEXTRA: u8 = 0x3; // ModRM present, extra opcode bits in it
const F_MODE: u8 = 0x3;
const F_BI: u8 = 0x4;
const F_WI: u8 = 0x8;
const F_DI: u8 = 0xc;
const F_TYPE: u8 = 0xc;
const F_AD: u8 = 0x0;
const F_DA: u8 = 0x4;
const F_BR: u8 = 0x8;

// streams
const ST_OP: usize = 0;
const ST_SIB: usize = 1;
const ST_CALL_IDX: usize = 2;
const ST_DISP8_R0: usize = 3;
const ST_JUMP8: usize = 11;
const ST_IMM8: usize = 12;
const ST_IMM16: usize = 13;
const ST_IMM32: usize = 14;
const ST_DISP32: usize = 15;
const ST_ADDR32: usize = 16;
const ST_CALL32: usize = 17;
const ST_JUMP32: usize = 18;
const ST_MAX: usize = 19;
const ST_MODRM: usize = ST_OP;
const ST_OP2: usize = ST_OP;
const ST_AJUMP32: usize = ST_JUMP32;
const ST_JUMPTBL_COUNT: usize = ST_OP;

/// One-byte opcodes.
#[rustfmt::skip]
const TABLE1: [u8; 256] = [
    0x2, 0x2, 0x2, 0x2, 0x4, 0xc, 0x0, 0x0, 0x2, 0x2, 0x2, 0x2, 0x4, 0xc, 0x0, 0x0,
    0x2, 0x2, 0x2, 0x2, 0x4, 0xc, 0x0, 0x0, 0x2, 0x2, 0x2, 0x2, 0x4, 0xc, 0x0, 0x0,
    0x2, 0x2, 0x2, 0x2, 0x4, 0xc, 0x0, 0x0, 0x2, 0x2, 0x2, 0x2, 0x4, 0xc, 0x0, 0x0,
    0x2, 0x2, 0x2, 0x2, 0x4, 0xc, 0x0, 0x0, 0x2, 0x2, 0x2, 0x2, 0x4, 0xc, 0x0, 0x0,
    0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0,
    0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0,
    0x0, 0x0, 0x2, 0x2, 0x0, 0x0, 0x0, 0x0, 0xc, 0xe, 0x4, 0x6, 0x0, 0x0, 0x0, 0x0,
    0x9, 0x9, 0x9, 0x9, 0x9, 0x9, 0x9, 0x9, 0x9, 0x9, 0x9, 0x9, 0x9, 0x9, 0x9, 0x9,
    0x6, 0xe, 0x6, 0x6, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2,
    0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x5, 0x0, 0x0, 0x0, 0x0, 0x0,
    0x1, 0x1, 0x1, 0x1, 0x0, 0x0, 0x0, 0x0, 0x4, 0xc, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0,
    0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0xc, 0xc, 0xc, 0xc, 0xc, 0xc, 0xc, 0xc,
    0x6, 0x6, 0x8, 0x0, 0x2, 0x2, 0x6, 0xe, 0x4, 0x0, 0x8, 0x0, 0x0, 0x4, 0xf, 0x0,
    0x2, 0x2, 0x2, 0x2, 0x4, 0x4, 0x0, 0x0, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2,
    0x9, 0x9, 0x9, 0x9, 0x4, 0x4, 0x4, 0x4, 0xd, 0xd, 0x1, 0x9, 0x0, 0x0, 0x0, 0x0,
    0x0, 0xf, 0x0, 0x0, 0x0, 0x0, 0x3, 0x3, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x3, 0x3,
];

/// Two-byte opcodes (after 0x0f).
#[rustfmt::skip]
const TABLE2: [u8; 256] = [
    0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0x0, 0xf, 0x0, 0x0, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf,
    0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf,
    0x2, 0x2, 0x2, 0x2, 0xf, 0xf, 0xf, 0xf, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2,
    0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0xf, 0x0, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf,
    0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2,
    0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2,
    0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2,
    0x6, 0x6, 0x6, 0x6, 0x2, 0x2, 0x2, 0x0, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0x2, 0x2,
    0xd, 0xd, 0xd, 0xd, 0xd, 0xd, 0xd, 0xd, 0xd, 0xd, 0xd, 0xd, 0xd, 0xd, 0xd, 0xd,
    0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2,
    0x0, 0x0, 0x0, 0x2, 0x6, 0x2, 0x2, 0x2, 0xf, 0xf, 0xf, 0x2, 0x6, 0x2, 0xf, 0x2,
    0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0xf, 0xf, 0xf, 0x2, 0x2, 0x2, 0x2, 0x2,
    0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0,
    0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2,
    0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2,
    0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0xf,
];

/// Opcodes 0xf6, 0xf7, 0xfe, 0xff, told apart by the ModRM reg field.
#[rustfmt::skip]
const TABLE_X: [u8; 32] = [
    0x6, 0xf, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0xe, 0xf, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2,
    0x2, 0x2, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0x2, 0x2, 0x2, 0xf, 0x2, 0xf, 0x2, 0xf,
];

struct Streams<'a> {
    s: [&'a [u8]; ST_MAX],
}

impl<'a> Streams<'a> {
    fn take(&mut self, st: usize, n: usize) -> Option<&'a [u8]> {
        if self.s[st].len() < n {
            return None;
        }
        let (a, b) = self.s[st].split_at(n);
        self.s[st] = b;
        Some(a)
    }
    fn u8(&mut self, st: usize) -> Option<u8> {
        self.take(st, 1).map(|b| b[0])
    }
    fn u32b(&mut self, st: usize) -> Option<u32> {
        self.take(st, 4).map(|b| u32::from_be_bytes(b.try_into().unwrap()))
    }
}

fn move_to_front(t: &mut [u32; 256], pos: usize, val: u32) -> u32 {
    t.copy_within(0..pos, 1);
    t[0] = val;
    val
}

/// Undoes the filter on one chunk of code: `src` is the packed chunk, `size` the decoded size
/// and `mem_start` the address the chunk was assumed to be loaded at.
pub fn unfilter(src: &[u8], size: usize, mem_start: u32) -> Option<Vec<u8>> {
    if src.len() < ST_MAX * 4 {
        return None;
    }
    let mut st = Streams { s: [&[][..]; ST_MAX] };
    let mut cur = ST_MAX * 4;
    for i in 0..ST_MAX {
        let n = u32::from_le_bytes(src[i * 4..i * 4 + 4].try_into().unwrap()) as usize;
        let end = cur.checked_add(n).filter(|&e| e <= src.len())?;
        st.s[i] = &src[cur..end];
        cur = end;
    }
    if cur != src.len() {
        return None;
    }
    let mut d: Vec<u8> = Vec::with_capacity(size);
    let mut func = [0u32; 256];
    let mut next_is_func = true;
    // copies big-endian stream values back as little-endian
    fn copy(d: &mut Vec<u8>, st: &mut Streams, s: usize, n: usize) -> Option<u32> {
        let b = st.take(s, n)?;
        let v = b.iter().fold(0u32, |a, &x| a << 8 | x as u32);
        d.extend_from_slice(&v.to_le_bytes()[..n]);
        Some(v)
    }
    fn call_target(st: &mut Streams, func: &mut [u32; 256]) -> Option<u32> {
        let ind = st.u8(ST_CALL_IDX)? as usize;
        if ind != 0 {
            Some(move_to_front(func, ind - 1, func[ind - 1]))
        } else {
            let t = st.u32b(ST_CALL32)?;
            move_to_front(func, 255, t);
            Some(t)
        }
    }
    while !st.s[ST_OP].is_empty() {
        if d.len() > size {
            return None;
        }
        let start = d.len();
        let memory = mem_start.wrapping_add(start as u32);
        let mut code = st.u8(ST_OP)?;
        if code == JUMPTAB {
            let count = st.u8(ST_JUMPTBL_COUNT)? as usize + 1;
            for _ in 0..count {
                let t = call_target(&mut st, &mut func)?;
                d.extend_from_slice(&t.to_le_bytes());
            }
            continue;
        }
        if next_is_func && code != OP_INT3 {
            move_to_front(&mut func, 255, memory);
            next_is_func = false;
        }
        if code == ESCAPE {
            copy(&mut d, &mut st, ST_OP, 1)?;
            continue;
        }
        d.push(code);
        let mut o16 = false;
        if code == OP_OSIZE {
            o16 = true;
            code = copy(&mut d, &mut st, ST_OP, 1)? as u8;
        }
        if code == OP_RETNI || code == OP_RETN || code == OP_INT3 {
            next_is_func = true;
        }
        let mut flags = if code == OP_2BYTE { TABLE2[copy(&mut d, &mut st, ST_OP2, 1)? as usize] } else { TABLE1[code as usize] };
        if code == OP_CALLF || code == OP_JMPF || code == OP_ENTER {
            copy(&mut d, &mut st, ST_IMM16, 2)?;
        }
        if flags & F_MR != 0 {
            let modrm = copy(&mut d, &mut st, ST_MODRM, 1)? as u8;
            let mut sib = 0;
            if flags == F_MEXTRA {
                flags = TABLE_X[(((modrm >> 3) & 7) | ((code & 0x01) << 3) | ((code & 0x08) << 1)) as usize];
            }
            if modrm & 0x07 == 4 && modrm < 0xc0 {
                sib = copy(&mut d, &mut st, ST_SIB, 1)? as u8;
            }
            if modrm & 0xc0 == 0x40 {
                copy(&mut d, &mut st, (modrm & 0x07) as usize + ST_DISP8_R0, 1)?;
            }
            if modrm & 0xc0 == 0x80 || modrm & 0xc7 == 0x05 || (modrm < 0x40 && sib & 0x07 == 0x05) {
                let s = if modrm & 0xc7 == 5 { ST_ADDR32 } else { ST_DISP32 };
                copy(&mut d, &mut st, s, 4)?;
            }
        }
        if flags & F_MODE == F_AM {
            match flags & F_TYPE {
                F_AD => drop(copy(&mut d, &mut st, ST_ADDR32, 4)?),
                F_DA => drop(copy(&mut d, &mut st, ST_AJUMP32, 4)?),
                F_BR => drop(copy(&mut d, &mut st, ST_JUMP8, 1)?),
                _ => {
                    let target = if code == OP_CALLN { call_target(&mut st, &mut func)? } else { st.u32b(ST_JUMP32)? };
                    let rel = target.wrapping_sub((d.len() - start) as u32 + 4).wrapping_sub(memory);
                    d.extend_from_slice(&rel.to_le_bytes());
                }
            }
        } else {
            match flags & F_TYPE {
                F_BI => drop(copy(&mut d, &mut st, ST_IMM8, 1)?),
                F_WI => drop(copy(&mut d, &mut st, ST_IMM16, 2)?),
                F_DI if o16 => drop(copy(&mut d, &mut st, ST_IMM16, 2)?),
                F_DI => drop(copy(&mut d, &mut st, ST_IMM32, 4)?),
                _ => {}
            }
        }
    }
    (d.len() == size).then_some(d)
}

/// Streams the decoded bytes of a dispack070 stream.
pub struct DispackReader<R: Read> {
    inner: R,
    chunk: usize,
    started: bool,
    base: u32,
    buf: Vec<u8>,
    at: usize,
    eof: bool,
}

impl<R: Read> DispackReader<R> {
    pub fn new(inner: R) -> Self {
        DispackReader { inner, chunk: 0, started: false, base: 1 << 30, buf: Vec::new(), at: 0, eof: false }
    }

    /// Reads a u32, or None at a clean end of the stream.
    fn read_u32(&mut self) -> std::io::Result<Option<u32>> {
        let mut h = [0u8; 4];
        let mut got = 0;
        while got < 4 {
            match self.inner.read(&mut h[got..])? {
                0 if got == 0 => return Ok(None),
                0 => return Err(bad("truncated header")),
                n => got += n,
            }
        }
        Ok(Some(u32::from_le_bytes(h)))
    }

    fn fill(&mut self) -> std::io::Result<()> {
        if !self.started {
            self.started = true;
            match self.read_u32()? {
                None => {
                    self.eof = true;
                    return Ok(());
                }
                Some(c) if (4..=1 << 30).contains(&c) => self.chunk = c as usize,
                Some(_) => return Err(bad("bad chunk size")),
            }
        }
        let Some(tag) = self.read_u32()? else {
            self.eof = true;
            return Ok(());
        };
        if !is_tag(tag) || tag == TAG_DATA {
            let (done, n) = if tag == TAG_DATA {
                (0, self.read_u32()?.ok_or_else(|| bad("truncated header"))? as usize)
            } else {
                (4, self.chunk)
            };
            if n > 1 << 30 || n < done {
                return Err(bad("bad chunk length"));
            }
            self.buf.resize(n, 0);
            self.buf[..done].copy_from_slice(&tag.to_le_bytes()[..done]);
            self.inner.read_exact(&mut self.buf[done..]).map_err(|_| bad("truncated chunk"))?;
        } else if tag == TAG_EXE {
            let out = self.read_u32()?.ok_or_else(|| bad("truncated header"))? as usize;
            let inp = self.read_u32()?.ok_or_else(|| bad("truncated header"))? as usize;
            if out > 1 << 30 || inp > 1 << 30 {
                return Err(bad("bad chunk length"));
            }
            let mut src = vec![0u8; inp];
            self.inner.read_exact(&mut src).map_err(|_| bad("truncated chunk"))?;
            self.buf = unfilter(&src, out, self.base).ok_or_else(|| bad("bad code chunk"))?;
        } else {
            return Err(bad("unknown chunk tag"));
        }
        self.base = self.base.wrapping_add(self.buf.len() as u32);
        if self.base >= 3 << 30 {
            self.base -= 2 << 30;
        }
        self.at = 0;
        Ok(())
    }
}

fn bad(m: &str) -> std::io::Error {
    std::io::Error::other(format!("Damaged dispack data: {m}."))
}

impl<R: Read> Read for DispackReader<R> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        while self.at == self.buf.len() {
            if self.eof {
                return Ok(0);
            }
            self.fill()?;
        }
        let n = out.len().min(self.buf.len() - self.at);
        out[..n].copy_from_slice(&self.buf[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Packs streams the way the encoder lays them out.
    fn pack(streams: &[(usize, &[u8])]) -> Vec<u8> {
        let mut s = vec![Vec::new(); ST_MAX];
        for (i, b) in streams {
            s[*i].extend_from_slice(b);
        }
        let mut out: Vec<u8> = s.iter().flat_map(|v| (v.len() as u32).to_le_bytes()).collect();
        for v in s {
            out.extend(v);
        }
        out
    }

    #[test]
    fn call_targets_and_operands() {
        // push ebp; mov ebp,esp; call +0x10; call (same target, from the MTF list); mov eax,imm32; ret
        let base = 0x4000_0000u32;
        let target = base + 1 + 2 + 5 + 0x10;
        let packed = pack(&[
            (ST_OP, &[0x55, 0x8b, 0xec, 0xe8, 0xe8, 0xb8, 0xc3]),
            (ST_CALL_IDX, &[0, 1]),
            (ST_CALL32, &target.to_be_bytes()),
            (ST_IMM32, &0x1234_5678u32.to_be_bytes()),
        ]);
        let mut want = vec![0x55, 0x8b, 0xec, 0xe8];
        want.extend_from_slice(&0x10u32.to_le_bytes());
        want.push(0xe8);
        want.extend_from_slice(&(target.wrapping_sub(base + 13)).to_le_bytes());
        want.push(0xb8);
        want.extend_from_slice(&0x1234_5678u32.to_le_bytes());
        want.push(0xc3);
        assert_eq!(unfilter(&packed, want.len(), base).unwrap(), want);
        // a wrong size is rejected
        assert!(unfilter(&packed, want.len() + 1, base).is_none());
    }

    #[test]
    fn framing() {
        let code = pack(&[(ST_OP, &[0x90, 0xc3])]);
        let mut s = Vec::new();
        s.extend_from_slice(&8u32.to_le_bytes());
        s.extend_from_slice(b"rawchunk"); // a full untagged chunk
        s.extend_from_slice(&TAG_DATA.to_le_bytes());
        s.extend_from_slice(&3u32.to_le_bytes());
        s.extend_from_slice(b"abc");
        s.extend_from_slice(&TAG_EXE.to_le_bytes());
        s.extend_from_slice(&2u32.to_le_bytes());
        s.extend_from_slice(&(code.len() as u32).to_le_bytes());
        s.extend_from_slice(&code);
        let mut out = Vec::new();
        DispackReader::new(&s[..]).read_to_end(&mut out).unwrap();
        assert_eq!(out, b"rawchunkabc\x90\xc3");
    }
}
