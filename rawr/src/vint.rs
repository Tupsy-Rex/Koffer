//! RAR5 variable-length integers: 7 data bits per byte, little-endian group
//! order, high bit set on every byte except the last.

/// Append the shortest vint encoding of `v` to `out`.
pub fn put(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8 & 0x7F) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

/// Decode a vint from the start of `data`; returns value and bytes consumed.
pub fn get(data: &[u8]) -> Option<(u64, usize)> {
    let mut v = 0u64;
    for (i, &b) in data.iter().enumerate().take(10) {
        v |= ((b & 0x7F) as u64).checked_shl(7 * i as u32)?;
        if b & 0x80 == 0 {
            return Some((v, i + 1));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enc(v: u64) -> Vec<u8> {
        let mut o = Vec::new();
        put(&mut o, v);
        o
    }

    #[test]
    fn encodings() {
        assert_eq!(enc(0), [0x00]);
        assert_eq!(enc(0x7F), [0x7F]);
        assert_eq!(enc(0x80), [0x80, 0x01]);
        assert_eq!(enc(300), [0xAC, 0x02]);
        assert_eq!(enc(u64::MAX).len(), 10);
    }

    #[test]
    fn roundtrip() {
        for v in [0, 1, 127, 128, 16383, 16384, 1 << 32, u64::MAX] {
            let e = enc(v);
            assert_eq!(get(&e), Some((v, e.len())));
        }
    }
}
