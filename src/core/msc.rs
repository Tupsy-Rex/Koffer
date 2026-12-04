//! Decoder for "msc" streams, a media preprocessor used in game repacks (FreeArc method "msc").
//! Written for Koffer from a study of the stream layout; it shares no code with the original.
//!
//! Stream: "MSC " and a u32 version (1), then records until a 0xFF tag or the end. A record
//! starts with a tag byte: the low nibble is the record type, the high nibble plus one is the
//! byte count of the little-endian payload size that follows.
//!
//! - type 0: payload copied as is.
//! - type 3: a WAV file: codec byte, u16 header size, the header (its "RIFF" and "WAVE" marks
//!   blanked), then the compressed samples.
//! - type 6: raw PCM found inside other data: a flag byte (low nibble codec; bits 4 and 5 give 0,
//!   2 or 4 bytes of alignment kept aside: the first goes before the samples, the rest after),
//!   those bytes, then the compressed samples.
//!
//! Codec 0 is TAK, a lossless audio codec; the samples are a complete TAK stream. Other record
//! types (DDS textures, MP3, BMF images) are reported as unsupported.

use super::job::{OpError, OpResult};
use std::io::Read;

fn bad(what: &str) -> OpError {
    OpError::Failed(format!("Damaged msc data: {what}."))
}

/// Decodes a TAK stream to little-endian PCM laid out as in a WAV file.
pub type TakFn = dyn Fn(&[u8]) -> OpResult<Vec<u8>> + Send + Sync;

pub struct MscReader<'a, R: Read> {
    inner: R,
    tak: &'a TakFn,
    started: bool,
    raw_left: u64,
    buf: Vec<u8>,
    at: usize,
    done: bool,
}

impl<'a, R: Read> MscReader<'a, R> {
    pub fn new(inner: R, tak: &'a TakFn) -> Self {
        MscReader { inner, tak, started: false, raw_left: 0, buf: Vec::new(), at: 0, done: false }
    }

    fn exact(&mut self, n: usize) -> OpResult<Vec<u8>> {
        let mut v = vec![0u8; n];
        self.inner.read_exact(&mut v).map_err(|_| bad("truncated record"))?;
        Ok(v)
    }

    /// Reads the next record header and prepares its output. False at the end of the stream.
    fn next_record(&mut self) -> OpResult<bool> {
        if !self.started {
            let h = self.exact(8)?;
            if &h[..4] != b"MSC " || h[4..8] != 1u32.to_le_bytes() {
                return Err(bad("unknown header"));
            }
            self.started = true;
        }
        let mut tag = [0u8; 1];
        if self.inner.read(&mut tag)? == 0 || tag[0] == 0xFF {
            return Ok(false);
        }
        let n = (tag[0] >> 4) as usize + 1;
        let mut size = [0u8; 8];
        self.inner.read_exact(&mut size[..n]).map_err(|_| bad("truncated record"))?;
        let size = u64::from_le_bytes(size);
        self.buf.clear();
        self.at = 0;
        match tag[0] & 15 {
            0 => self.raw_left = size,
            3 => {
                if size > 1 << 31 {
                    return Err(bad("record too large"));
                }
                let rec = self.exact(size as usize)?;
                let hlen = *rec.get(1).ok_or_else(|| bad("short record"))? as usize | (rec[2] as usize) << 8;
                let mut header = rec.get(3..3 + hlen).ok_or_else(|| bad("short record"))?.to_vec();
                if hlen >= 12 {
                    header[..4].copy_from_slice(b"RIFF");
                    header[8..12].copy_from_slice(b"WAVE");
                }
                let pcm = self.codec(rec[0], &rec[3 + hlen..])?;
                self.buf = header;
                self.buf.extend_from_slice(&pcm);
            }
            6 => {
                if size > 1 << 31 {
                    return Err(bad("record too large"));
                }
                let rec = self.exact(size as usize)?;
                let f = *rec.first().ok_or_else(|| bad("short record"))?;
                let pad = (((f >> 3) & 2) << ((f >> 5) & 1)) as usize;
                let aside = rec.get(1..1 + pad).ok_or_else(|| bad("short record"))?;
                let pcm = self.codec(f & 15, &rec[1 + pad..])?;
                if pad > 0 {
                    self.buf.push(aside[0]);
                }
                self.buf.extend_from_slice(&pcm);
                if pad > 1 {
                    self.buf.extend_from_slice(&aside[1..]);
                }
            }
            t => {
                let what = match t {
                    1 => "DDS texture",
                    4 => "MP3",
                    5 => "BMF image",
                    _ => "unknown",
                };
                return Err(OpError::Failed(format!("This msc stream uses {what} records (type {t}), which Koffer cannot decode yet.")));
            }
        }
        Ok(true)
    }

    fn codec(&self, codec: u8, data: &[u8]) -> OpResult<Vec<u8>> {
        match codec {
            0 => (self.tak)(data),
            c => Err(OpError::Failed(format!("This msc stream uses audio codec {c}, which Koffer cannot decode yet."))),
        }
    }
}

impl<R: Read> Read for MscReader<'_, R> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        loop {
            if self.done || out.is_empty() {
                return Ok(0);
            }
            if self.raw_left > 0 {
                let n = (out.len() as u64).min(self.raw_left) as usize;
                let got = self.inner.read(&mut out[..n])?;
                if got == 0 {
                    return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "truncated msc record"));
                }
                self.raw_left -= got as u64;
                return Ok(got);
            }
            if self.at < self.buf.len() {
                let n = out.len().min(self.buf.len() - self.at);
                out[..n].copy_from_slice(&self.buf[self.at..self.at + n]);
                self.at += n;
                return Ok(n);
            }
            match self.next_record() {
                Ok(true) => continue,
                Ok(false) => {
                    self.done = true;
                    return Ok(0);
                }
                Err(e) => return Err(std::io::Error::other(e.to_string())),
            }
        }
    }
}
