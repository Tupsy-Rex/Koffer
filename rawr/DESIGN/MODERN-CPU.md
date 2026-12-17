# Modern-CPU plan for the RAR5 encoder

RAR5 is LZ77 + Huffman with a fixed filter set (x86 E8/E8E9, ARM, delta) and
fixed dictionary sizes (128 KiB..). "Newer" can only mean a faster, smarter
**encoder** for the same format. No new codec, and every output must stay a
valid RAR5 stream (7-Zip, unrar, libarchive decode it).

Rules: runtime dispatch (`is_x86_feature_detected!`, cached), `std::arch`
only, scalar fallback always present, one test per path proving identical
output. `RAWR_NO_SIMD=1` forces scalar CRC.

## Done in this branch
- **CRC-32** (every byte of every file): slicing-by-8 -> PCLMULQDQ 4x128 fold
  -> VPCLMULQDQ 4x512 fold. Bit-identical; tests cover all lengths/alignments
  around the thresholds. ~1.4 -> 6.4 -> 15.4 GB/s on the dev box.
- **Match compare** (`match_len`): 8-byte compare for short matches, AVX2
  32-byte compare once 16 bytes matched. Same lengths, so archives are
  byte-identical to before (checked by md5 at -m1/-m3/-m5).

## Already hardware-accelerated (no work needed)
- AES-256-CBC and PBKDF2-HMAC-SHA256: the `aes` and `sha2` crates detect
  AES-NI / SHA-NI at run time. Only gap: PBKDF2 is serial per password
  (iteration count is fixed by the format), so nothing to parallelize
  inside one key; VAES helps only multi-block *parallel* modes, and CBC
  encrypt is serial. Not worth it.

## Candidates, in payoff order (not done)
- **Parallel scaling**: chunks are already split across cores. Next: work
  stealing with smaller tail chunks; pipeline file read / CRC / tokenize /
  Huffman as stages so cores never idle on IO; avoid re-concatenating
  history into `buf` (extra copy per call).
- **Hash chain/bucket**: buckets are one cache line (B=16 u32). AVX-512
  could compare 16 candidate head-bytes at once (gather + cmpeq + mask) to
  prune before `match_len`; BMI2 `pext`/`tzcnt` for bucket scans. Needs
  benchmarking: gather is slow on some cores.
- **Hash function**: CRC32C (`_mm_crc32_u32`, SSE4.2) as the 4-byte hash is
  one instruction, but changes bucket layout, so output changes (still
  valid). Do only with ratio check.
- **Huffman encode**: histogram with multiple tables (AVX2 does not help
  scatter); bit-writer with BMI2 `pdep`; marginal vs. parsing cost.
- **Fewer copies**: filter output is copied back into `buf`; encode blocks
  are `concat`ed at the end. Write blocks into one preallocated buffer.
- **Cache-aware tables**: table is 2^16 x 64 B = 4 MiB per thread, bigger
  than L2 on many CPUs. Smaller table at -m1, or huge pages, or
  per-thread NUMA locality.

## Where ratio can still win (same format)
- Optimal parsing (price-based shortest path over a bounded window, as in
  zstd -19 / LZMA) instead of lazy/greedy: typically 2-5 % smaller, slower.
  SIMD helps its price evaluation.
- Better block splitting (entropy-driven instead of fixed ~64 KiB input).
- Repeat-distance (rep0..3) aware cost model; larger dictionary up to the
  format maximum; solid mode across files; choosing filters per block by
  trial.
