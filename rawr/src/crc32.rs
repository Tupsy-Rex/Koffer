//! Plain CRC-32 (IEEE 802.3, reflected, polynomial 0xEDB88320), as used by RAR5.

const fn make_tables() -> [[u32; 256]; 8] {
    let mut t = [[0u32; 256]; 8];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        t[0][i] = c;
        i += 1;
    }
    let mut i = 0;
    while i < 256 {
        let mut c = t[0][i];
        let mut s = 1;
        while s < 8 {
            c = t[0][(c & 0xFF) as usize] ^ (c >> 8);
            t[s][i] = c;
            s += 1;
        }
        i += 1;
    }
    t
}

static TABLES: [[u32; 256]; 8] = make_tables();

/// Incremental CRC-32.
#[derive(Clone, Copy, Debug)]
pub struct Crc32(u32);

impl Default for Crc32 {
    fn default() -> Self {
        Self::new()
    }
}

impl Crc32 {
    pub fn new() -> Self {
        Crc32(0xFFFF_FFFF)
    }

    pub fn update(&mut self, data: &[u8]) {
        self.0 = update_with(level(), self.0, data);
    }

    pub fn finish(&self) -> u32 {
        !self.0
    }
}

/// Which CRC-32 kernel is in use (chosen once at run time).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// Portable slicing-by-8 tables.
    Scalar,
    /// 128-bit carry-less multiply folding (PCLMULQDQ).
    Pclmul,
    /// 512-bit carry-less multiply folding (VPCLMULQDQ + AVX-512).
    Vpclmul,
}

/// Best kernel this CPU supports (detected once, then cached).
pub fn level() -> Level {
    use std::sync::atomic::{AtomicU8, Ordering};
    static CACHE: AtomicU8 = AtomicU8::new(0);
    match CACHE.load(Ordering::Relaxed) {
        1 => return Level::Scalar,
        2 => return Level::Pclmul,
        3 => return Level::Vpclmul,
        _ => {}
    }
    let l = detect();
    CACHE.store(
        match l {
            Level::Scalar => 1,
            Level::Pclmul => 2,
            Level::Vpclmul => 3,
        },
        Ordering::Relaxed,
    );
    l
}

fn detect() -> Level {
    if std::env::var_os("RAWR_NO_SIMD").is_some() {
        return Level::Scalar;
    }
    #[cfg(target_arch = "x86_64")]
    {
        if is_x86_feature_detected!("pclmulqdq") && is_x86_feature_detected!("sse4.1") {
            if is_x86_feature_detected!("vpclmulqdq")
                && is_x86_feature_detected!("avx512f")
                && is_x86_feature_detected!("avx512vl")
            {
                return Level::Vpclmul;
            }
            return Level::Pclmul;
        }
    }
    Level::Scalar
}

/// Whether `l` can run on this CPU (so tests can skip kernels it lacks).
pub fn supported(l: Level) -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        let clmul = is_x86_feature_detected!("pclmulqdq") && is_x86_feature_detected!("sse4.1");
        match l {
            Level::Scalar => true,
            Level::Pclmul => clmul,
            Level::Vpclmul => {
                clmul
                    && is_x86_feature_detected!("vpclmulqdq")
                    && is_x86_feature_detected!("avx512f")
                    && is_x86_feature_detected!("avx512vl")
            }
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        l == Level::Scalar
    }
}

/// Raw (non-inverted) state update with an explicit kernel. A level the CPU
/// lacks falls back to scalar, so this is always safe to call.
pub fn update_with(l: Level, c: u32, data: &[u8]) -> u32 {
    #[cfg(target_arch = "x86_64")]
    {
        if supported(l) {
            match l {
                // SAFETY: `supported` just confirmed the required CPU features.
                Level::Vpclmul if data.len() >= 256 => {
                    return unsafe { simd::update_vpclmul(c, data) }
                }
                Level::Pclmul | Level::Vpclmul if data.len() >= 64 => {
                    return unsafe { simd::update_pclmul(c, data) }
                }
                _ => {}
            }
        }
    }
    update_scalar(c, data)
}

fn update_scalar(mut c: u32, data: &[u8]) -> u32 {
    let mut chunks = data.chunks_exact(8);
    for ch in &mut chunks {
        let lo = u32::from_le_bytes([ch[0], ch[1], ch[2], ch[3]]) ^ c;
        let hi = u32::from_le_bytes([ch[4], ch[5], ch[6], ch[7]]);
        c = TABLES[7][(lo & 0xFF) as usize]
            ^ TABLES[6][((lo >> 8) & 0xFF) as usize]
            ^ TABLES[5][((lo >> 16) & 0xFF) as usize]
            ^ TABLES[4][(lo >> 24) as usize]
            ^ TABLES[3][(hi & 0xFF) as usize]
            ^ TABLES[2][((hi >> 8) & 0xFF) as usize]
            ^ TABLES[1][((hi >> 16) & 0xFF) as usize]
            ^ TABLES[0][(hi >> 24) as usize];
    }
    for &b in chunks.remainder() {
        c = TABLES[0][((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    c
}

#[cfg(target_arch = "x86_64")]
#[allow(unsafe_code)]
mod simd {
    use super::update_scalar;
    use core::arch::x86_64::*;

    // x^(D+32) mod P and x^(D-32) mod P, bit-reflected and shifted left by one,
    // for fold distances D = 128, 512 and 2048 bits.
    const K128: (i64, i64) = (0x1_7519_97d0, 0x0_ccaa_009e);
    const K512: (i64, i64) = (0x1_5444_2bd4, 0x1_c6e4_1596);
    const K2048: (i64, i64) = (0x1_1542_778a, 0x1_322d_1430);
    const K5: i64 = 0x1_63cd_6124;
    const POLY: (i64, i64) = (0x1_db71_0641, 0x1_f701_1641);

    #[inline]
    #[target_feature(enable = "pclmulqdq,sse2,sse4.1")]
    unsafe fn fold128(a: __m128i, b: __m128i, k: __m128i) -> __m128i {
        _mm_xor_si128(
            _mm_xor_si128(_mm_clmulepi64_si128::<0x00>(a, k), _mm_clmulepi64_si128::<0x11>(a, k)),
            b,
        )
    }

    #[inline]
    #[target_feature(enable = "sse2")]
    unsafe fn load(p: &[u8]) -> __m128i {
        debug_assert!(p.len() >= 16);
        _mm_loadu_si128(p.as_ptr() as *const __m128i)
    }

    /// Fold the 16-byte tail loop, reduce 128 -> 32 bits, handle the last <16 bytes.
    #[inline]
    #[target_feature(enable = "pclmulqdq,sse2,sse4.1")]
    unsafe fn finish(mut x: __m128i, mut data: &[u8]) -> u32 {
        let k3k4 = _mm_set_epi64x(K128.1, K128.0);
        while data.len() >= 16 {
            x = fold128(x, load(data), k3k4);
            data = &data[16..];
        }
        let mask = _mm_setr_epi32(!0, 0, !0, 0);
        // 128 -> 64 bits
        x = _mm_xor_si128(_mm_clmulepi64_si128::<0x10>(x, k3k4), _mm_srli_si128::<8>(x));
        let k5 = _mm_set_epi64x(0, K5);
        x = _mm_xor_si128(
            _mm_clmulepi64_si128::<0x00>(_mm_and_si128(x, mask), k5),
            _mm_srli_si128::<4>(x),
        );
        // Barrett reduction 64 -> 32 bits
        let pu = _mm_set_epi64x(POLY.1, POLY.0);
        let t1 = _mm_clmulepi64_si128::<0x10>(_mm_and_si128(x, mask), pu);
        let t2 = _mm_clmulepi64_si128::<0x00>(_mm_and_si128(t1, mask), pu);
        let c = _mm_extract_epi32::<1>(_mm_xor_si128(x, t2)) as u32;
        update_scalar(c, data)
    }

    /// 4 x 128-bit accumulators; needs `data.len() >= 64`.
    #[target_feature(enable = "pclmulqdq,sse2,sse4.1")]
    pub unsafe fn update_pclmul(crc: u32, data: &[u8]) -> u32 {
        let mut x3 = load(&data[0..]);
        let mut x2 = load(&data[16..]);
        let mut x1 = load(&data[32..]);
        let mut x0 = load(&data[48..]);
        let mut data = &data[64..];
        x3 = _mm_xor_si128(x3, _mm_cvtsi32_si128(crc as i32));
        let k = _mm_set_epi64x(K512.1, K512.0);
        while data.len() >= 64 {
            x3 = fold128(x3, load(&data[0..]), k);
            x2 = fold128(x2, load(&data[16..]), k);
            x1 = fold128(x1, load(&data[32..]), k);
            x0 = fold128(x0, load(&data[48..]), k);
            data = &data[64..];
        }
        let k3k4 = _mm_set_epi64x(K128.1, K128.0);
        let mut x = fold128(x3, x2, k3k4);
        x = fold128(x, x1, k3k4);
        x = fold128(x, x0, k3k4);
        finish(x, data)
    }

    #[inline]
    #[target_feature(enable = "avx512f,vpclmulqdq")]
    unsafe fn fold512(a: __m512i, b: __m512i, k: __m512i) -> __m512i {
        // a.k_lo ^ a.k_hi ^ b in one ternary-logic op
        _mm512_ternarylogic_epi64::<0x96>(
            _mm512_clmulepi64_epi128::<0x00>(a, k),
            _mm512_clmulepi64_epi128::<0x11>(a, k),
            b,
        )
    }

    #[inline]
    #[target_feature(enable = "avx512f")]
    unsafe fn load512(p: &[u8]) -> __m512i {
        debug_assert!(p.len() >= 64);
        _mm512_loadu_si512(p.as_ptr() as *const _)
    }

    /// 4 x 512-bit accumulators (256 bytes per round); needs `data.len() >= 256`.
    #[target_feature(enable = "avx512f,avx512vl,vpclmulqdq,pclmulqdq,sse2,sse4.1")]
    pub unsafe fn update_vpclmul(crc: u32, data: &[u8]) -> u32 {
        let mut a0 = load512(&data[0..]);
        let mut a1 = load512(&data[64..]);
        let mut a2 = load512(&data[128..]);
        let mut a3 = load512(&data[192..]);
        let mut data = &data[256..];
        a0 = _mm512_xor_si512(a0, _mm512_zextsi128_si512(_mm_cvtsi32_si128(crc as i32)));
        let k2048 = _mm512_broadcast_i32x4(_mm_set_epi64x(K2048.1, K2048.0));
        while data.len() >= 256 {
            a0 = fold512(a0, load512(&data[0..]), k2048);
            a1 = fold512(a1, load512(&data[64..]), k2048);
            a2 = fold512(a2, load512(&data[128..]), k2048);
            a3 = fold512(a3, load512(&data[192..]), k2048);
            data = &data[256..];
        }
        let k512 = _mm512_broadcast_i32x4(_mm_set_epi64x(K512.1, K512.0));
        let mut z = fold512(a0, a1, k512);
        z = fold512(z, a2, k512);
        z = fold512(z, a3, k512);
        while data.len() >= 64 {
            z = fold512(z, load512(data), k512);
            data = &data[64..];
        }
        let k3k4 = _mm_set_epi64x(K128.1, K128.0);
        let l0 = _mm512_castsi512_si128(z);
        let l1 = _mm512_extracti32x4_epi32::<1>(z);
        let l2 = _mm512_extracti32x4_epi32::<2>(z);
        let l3 = _mm512_extracti32x4_epi32::<3>(z);
        let mut x = fold128(l0, l1, k3k4);
        x = fold128(x, l2, k3k4);
        x = fold128(x, l3, k3k4);
        finish(x, data)
    }
}

/// One-shot CRC-32 of `data`.
pub fn crc32(data: &[u8]) -> u32 {
    let mut c = Crc32::new();
    c.update(data);
    c.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_values() {
        assert_eq!(crc32(b""), 0);
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn long_inputs_match_bytewise() {
        let data: Vec<u8> = (0..10_007u32)
            .map(|i| (i.wrapping_mul(2654435761) >> 13) as u8)
            .collect();
        let mut c = 0xFFFF_FFFFu32;
        for &b in &data {
            let mut x = (c ^ b as u32) & 0xFF;
            for _ in 0..8 {
                x = if x & 1 != 0 {
                    0xEDB8_8320 ^ (x >> 1)
                } else {
                    x >> 1
                };
            }
            c = x ^ (c >> 8);
        }
        assert_eq!(crc32(&data), !c);
    }

    #[test]
    fn incremental_matches_oneshot() {
        let mut c = Crc32::new();
        c.update(b"1234");
        c.update(b"56789");
        assert_eq!(c.finish(), 0xCBF4_3926);
    }

    fn data(n: usize) -> Vec<u8> {
        let mut x = 0x1234_5678u32;
        (0..n)
            .map(|_| {
                x = x.wrapping_mul(1664525).wrapping_add(1013904223);
                (x >> 24) as u8
            })
            .collect()
    }

    /// Every kernel the CPU has must equal the scalar one on all lengths and
    /// alignments, including the thresholds (63/64/65, 255/256/257, ...).
    fn check(l: Level) {
        if !supported(l) {
            eprintln!("skipping {l:?}: CPU lacks the feature");
            return;
        }
        let d = data(20_000);
        for len in (0..600).chain([1023, 1024, 1025, 4095, 4096, 4097, 19_999, 20_000]) {
            for off in [0usize, 1, 7, 33] {
                if off + len > d.len() {
                    continue;
                }
                let s = &d[off..off + len];
                for init in [0xFFFF_FFFFu32, 0, 0xDEAD_BEEF] {
                    assert_eq!(
                        update_with(l, init, s),
                        update_scalar(init, s),
                        "{l:?} len={len} off={off}"
                    );
                }
            }
        }
    }

    #[test]
    fn pclmul_matches_scalar() {
        check(Level::Pclmul);
    }

    #[test]
    fn vpclmul_matches_scalar() {
        check(Level::Vpclmul);
    }

    #[test]
    fn scalar_level_works() {
        check(Level::Scalar);
        assert_eq!(update_with(Level::Scalar, 0xFFFF_FFFF, b"123456789") ^ 0xFFFF_FFFF, 0xCBF4_3926);
    }

    #[test]
    fn dispatch_known_value_big() {
        // incremental over odd chunk sizes through the dispatcher
        let d = data(100_000);
        let mut c = Crc32::new();
        for ch in d.chunks(777) {
            c.update(ch);
        }
        assert_eq!(c.finish(), !update_scalar(0xFFFF_FFFF, &d));
    }
}
