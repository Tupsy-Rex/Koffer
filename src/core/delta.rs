//! Decoder for FreeArc's "delta" filter (binary tables preprocessor by Bulat Ziganshin).
//!
//! The stream is a run of blocks:
//! `[i32 DataSize][i32 TableSize][skips][types][rows][DataSize bytes]`, where skips, types and
//! rows are each TableSize bytes of little-endian i32, one triple per table found in the block.
//! A table is `rows` records of N bytes; `type` is `(1 << N) | immutable column bits`. The
//! encoder moved immutable columns in front and subtracted each record from the previous one
//! (bytewise, carrying through adjacent diffed columns); decoding undoes both.

use std::io::Read;

const MAX_ELEMENT: usize = 31;

/// Undoes delta on one block in place.
fn undo_block(data: &mut [u8], skips: &[u8], types: &[u8], rows: &[u8]) -> Result<(), &'static str> {
    let get = |b: &[u8], i: usize| i32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap());
    let mut p: usize = 0;
    let mut tmp = Vec::new();
    for i in 0..skips.len() / 4 {
        let (skip, mut ty, nrows) = (get(skips, i), get(types, i) as u32, get(rows, i));
        if skip < 0 || nrows < 0 {
            return Err("negative table field");
        }
        let mut immutable = [false; MAX_ELEMENT];
        let mut n = 0;
        while ty > 1 {
            if n == MAX_ELEMENT {
                return Err("table element too wide");
            }
            immutable[n] = ty & 1 != 0;
            ty >>= 1;
            n += 1;
        }
        p = p.checked_add(skip as usize).ok_or("table out of range")?;
        let len = n.checked_mul(nrows as usize).ok_or("table out of range")?;
        let end = p.checked_add(len).filter(|&e| e <= data.len()).ok_or("table out of range")?;
        let t = &mut data[p..end];
        let rows = nrows as usize;
        // unreorder: immutable columns of all rows were stored first, then the mutable ones
        let imm = immutable[..n].iter().filter(|&&b| b).count();
        if imm != 0 && imm != n {
            tmp.clear();
            tmp.extend_from_slice(t);
            let (mut q, mut q1) = (0, imm * rows);
            for r in 0..rows {
                for k in 0..n {
                    t[r * n + k] = if immutable[k] {
                        q += 1;
                        tmp[q - 1]
                    } else {
                        q1 += 1;
                        tmp[q1 - 1]
                    };
                }
            }
        }
        // undiff, carrying only over adjacent diffed columns
        for r in 1..rows {
            let mut carry = 0u32;
            for k in 0..n {
                if immutable[k] {
                    carry = 0;
                } else {
                    let sum = t[r * n + k] as u32 + t[(r - 1) * n + k] as u32 + carry;
                    t[r * n + k] = sum as u8;
                    carry = sum >> 8;
                }
            }
        }
        p = end;
    }
    Ok(())
}

/// Streams the decoded bytes of a delta stream, one block at a time.
pub struct DeltaReader<R: Read> {
    inner: R,
    buf: Vec<u8>,
    at: usize,
    eof: bool,
}

impl<R: Read> DeltaReader<R> {
    pub fn new(inner: R) -> Self {
        DeltaReader { inner, buf: Vec::new(), at: 0, eof: false }
    }

    fn fill(&mut self) -> std::io::Result<()> {
        let bad = |m: &str| std::io::Error::other(format!("Damaged delta data: {m}."));
        let mut h = [0u8; 4];
        let mut got = 0;
        while got < 4 {
            match self.inner.read(&mut h[got..])? {
                0 if got == 0 => {
                    self.eof = true;
                    return Ok(());
                }
                0 => return Err(bad("truncated block header")),
                n => got += n,
            }
        }
        let data_size = i32::from_le_bytes(h);
        self.inner.read_exact(&mut h).map_err(|_| bad("truncated block header"))?;
        let table_size = i32::from_le_bytes(h);
        if !(0..=1 << 30).contains(&data_size) || !(0..=1 << 28).contains(&table_size) || table_size % 4 != 0 {
            return Err(bad("bad block header"));
        }
        let ts = table_size as usize;
        let mut tables = vec![0u8; 3 * ts];
        self.inner.read_exact(&mut tables).map_err(|_| bad("truncated tables"))?;
        self.buf.resize(data_size as usize, 0);
        self.inner.read_exact(&mut self.buf).map_err(|_| bad("truncated block"))?;
        undo_block(&mut self.buf, &tables[..ts], &tables[ts..2 * ts], &tables[2 * ts..]).map_err(bad)?;
        self.at = 0;
        Ok(())
    }
}

impl<R: Read> Read for DeltaReader<R> {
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

    /// The encoder's transform, for round trips.
    fn encode_table(t: &mut [u8], n: usize, immutable: &[bool]) {
        let rows = t.len() / n;
        for r in (1..rows).rev() {
            let mut carry = 0i32;
            for k in 0..n {
                if immutable[k] {
                    carry = 0;
                } else {
                    let (a, b) = (t[r * n + k] as i32, t[(r - 1) * n + k] as i32 + carry);
                    carry = (a < b) as i32;
                    t[r * n + k] = (a - b) as u8;
                }
            }
        }
        let src = t.to_vec();
        let mut o = 0;
        for want in [true, false] {
            for r in 0..rows {
                for k in 0..n {
                    if immutable[k] == want {
                        t[o] = src[r * n + k];
                        o += 1;
                    }
                }
            }
        }
    }

    #[test]
    fn round_trip() {
        let orig: Vec<u8> = (0..600u32).flat_map(|i| (i * 7919 + 100_000).to_le_bytes()).collect();
        let mut data = orig.clone();
        // 3 junk bytes, then a 150-row table of 4-byte records with column 3 immutable
        let n = 4;
        let imm = [false, false, false, true];
        encode_table(&mut data[3..3 + 150 * n], n, &imm);
        let ty = (1u32 << n) | 1 << 3;
        let mut s = Vec::new();
        s.extend_from_slice(&(data.len() as i32).to_le_bytes());
        s.extend_from_slice(&4i32.to_le_bytes());
        s.extend_from_slice(&3i32.to_le_bytes());
        s.extend_from_slice(&ty.to_le_bytes());
        s.extend_from_slice(&150i32.to_le_bytes());
        s.extend_from_slice(&data);
        let mut out = Vec::new();
        DeltaReader::new(&s[..]).read_to_end(&mut out).unwrap();
        assert_eq!(out, orig);
    }

    #[test]
    fn damaged_table_is_an_error() {
        let mut s = Vec::new();
        for v in [8i32, 4, 6, 1 << 4, 100] {
            s.extend_from_slice(&v.to_le_bytes());
        }
        s.extend_from_slice(&[0; 8]);
        assert!(DeltaReader::new(&s[..]).read_to_end(&mut Vec::new()).is_err());
    }
}
