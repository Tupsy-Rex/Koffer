use rawr::crc32::{update_with, Level};
use std::time::Instant;
fn main() {
    let d: Vec<u8> = (0..(64usize << 20)).map(|i| (i.wrapping_mul(2654435761) >> 7) as u8).collect();
    for l in [Level::Scalar, Level::Pclmul, Level::Vpclmul] {
        if !rawr::crc32::supported(l) { continue; }
        let t = Instant::now();
        let mut c = 0;
        for _ in 0..8 { c ^= update_with(l, 0xFFFF_FFFF, &d); }
        let s = t.elapsed().as_secs_f64();
        println!("{l:?}: {:.2} GB/s (crc {c:08x})", 8.0 * d.len() as f64 / s / 1e9);
    }
}
