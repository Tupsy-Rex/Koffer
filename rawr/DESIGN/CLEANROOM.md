# Clean-room provenance log

| Part | Derived from |
|------|--------------|
| vint encoding (`src/vint.rs`) | RARLAB technote "vint" section |
| CRC-32 (`src/crc32.rs`) | standard IEEE CRC-32 (poly 0xEDB88320); check value 0xCBF43926 |
| Signature, block layout, header CRC/size rules | RARLAB technote "General archive block format", "RAR 5.0 signature" |
| Main / end-of-archive headers | RARLAB technote headers sections |
| File header fields (flags, attrs, mtime, CRC, compression info = 0, host OS, name) | RARLAB technote "File header and service header" |
| Empty files must carry the data flag (data size 0) | black-box: bsdtar (libarchive) rejected empty files without it; found by testing, no source consulted |
| Directory entries: dir flag, no data area, no CRC | RARLAB technote flags description |
| Verification | black-box extraction with `7z`, `bsdtar`; `unrar` when installed |

## Stage 2: compression (`src/compress.rs`)
| Part | Derived from |
|------|--------------|
| Compression-info bits (method, dictionary size) | RARLAB technote |
| Compressed block header (flags byte, XOR check byte 0x5A, 1-3 byte size, last-block / table-present flags, bits-in-last-byte) | libarchive `archive_read_support_format_rar5.c` (BSD reader) |
| Huffman table transmission (20-symbol bit-length code as nibbles with 15-escape, RLE symbols 16-19, order literal/distance/low-distance/repeat = 306/64/16/44) | libarchive reader |
| Canonical code assignment, 15-bit max length | libarchive reader (decode table construction) |
| Symbol meanings: <256 literal, 258-261 distance-cache hit, >=262 length slot; length/distance slot formulas, long-distance split into raw high bits + 4-bit Huffman low part, length bonus for distances >0x100/0x2000/0x40000 | libarchive reader |
| Match finder (hash chains), block splitting, length-limited Huffman construction, rep-match choice | own design, no external source |
| Single-symbol tables get a dummy second symbol (complete code) | black-box: 7-Zip rejected incomplete codes; found by testing |
| Verification | black-box extraction with 7z and bsdtar |

Only the libarchive *reader* was consulted for the bitstream; no UnRAR/WinRAR source.

## Stage 3: metadata extras
| Part | Derived from |
|------|--------------|
| Extra area layout (size, type, data), header flag 0x1 | RARLAB technote |
| File time record (flags, 4-byte Unix secs + 4-byte ns, 8-byte FILETIME) | RARLAB technote; item sizes confirmed in libarchive reader |
| Redirection record (Unix symlink = type 1), Unix owner record (name/uid order: user, group, uid, gid) | RARLAB technote; field order confirmed in libarchive reader |
| Archive comment: service header named `CMT`, stored data, placed after main header | RARLAB technote |
| Header mtime omitted when the file-time record carries it | black-box: libarchive overwrites sub-second time with the header field |

No UnRAR/WinRAR/7-Zip RAR-codec source was read or used.

## Stage 1 decisions
- Host OS = Unix, attributes = raw `st_mode`.
- mtime stored as 32-bit Unix seconds in the header; out-of-range values are omitted.
- Header sizes use minimal vint encoding.

## Stage 4: solid archives and lazy matching
| Part | Derived from |
|------|--------------|
| Solid flag in main header (archive flag 0x4) and per-file compression-info bit 0x40 | RARLAB technote |
| Shared window across files; decoder keeps its window between files when solid | libarchive reader (window is only reset when the archive is not solid) |
| Empty files inside a solid chain are written as one empty compressed block | black-box: 7-Zip drops its window on a stored entry (later files fail), libarchive fails on a zero-byte stream |
| Lazy matching, history-aware hash chains | own design |

## Stage 5: filters (`src/filters.rs`)
| Part | Derived from |
|------|--------------|
| Filter symbol (256) layout: start and length as 2-bit byte count + bytes, 3-bit type, 5-bit channels for delta; type codes 0 delta, 1 E8, 2 E8E9, 3 ARM | libarchive reader |
| Inverse transforms (what a decoder does) for delta, x86 E8/E8E9, ARM | libarchive reader |
| Forward transforms | own derivation as the inverse of the above; every block is verified by running the inverse before use |
| Filter blocks of at most min(4 MB, window/2), placed at exact token boundaries | libarchive reader limits; own design |
| x86 auto-detection (MZ / ELF magic) | own heuristic |

Verification: libarchive, the official `unrar` and 7-Zip decode all filtered test archives byte-identically.
(An earlier note here claimed 7-Zip rejected some filtered archives for an unknown reason. The cause was
found later: see stage 14 below.) Filters are not used in solid archives.

## Stage 6: split volumes
| Part | Derived from |
|------|--------------|
| Main header archive flags: volume (0x1), volume number present (0x2) with number vint for volumes after the first | RARLAB technote |
| File header flags split-before (0x8) / split-after (0x10) | RARLAB technote |
| CRC32 of a non-final part = CRC of that part's packed bytes; final part = CRC of the whole unpacked file | RARLAB technote (file header "Data CRC32") |
| Unpacked size repeated in every part; split may fall anywhere inside a compressed stream (blocks may span volumes) | libarchive reader behaviour (block merging across volumes) |
| End-of-archive flag 0x1 on every volume except the last | RARLAB technote |
| `name.partNNN.rar` naming, sizing, packing | own design; verified black-box with 7z and unrar, which locate later volumes by name |

## Stage 7: file data encryption (`src/crypto.rs`)
| Part | Derived from |
|------|--------------|
| File-encryption extra record layout (version 0, flags, KDF count byte, 16-byte salt, 16-byte IV, optional 12-byte check value); AES-256; PBKDF2 with 2^count iterations | RARLAB technote |
| KDF hash = HMAC-SHA256, CBC mode, zero padding to 16 bytes, password as UTF-8 | hypotheses; confirmed black-box: official `unrar` and 7-Zip decrypt the output and reject wrong passwords |
| Check value: 8 bytes = XOR-fold of a 32-byte PBKDF2 output with 2^count + 32 iterations, plus 4 bytes = first bytes of SHA-256 over those 8 | RARLAB technote describes "additional PBKDF2 rounds" and a 4-byte checksum; exact construction found by hypothesis and confirmed black-box (unrar accepts the right password and answers "Incorrect password" for wrong ones) |
| Plain (untweaked) CRC32 in encrypted headers | RARLAB technote flag 0x2 left unset |
| Randomness | OS random via the `getrandom` crate; AES, CBC, PBKDF2, HMAC, SHA-2 from the RustCrypto crates |

libarchive's reader does not decrypt, so it was not a source here. No UnRAR source was read.
Not implemented: tweaked checksums.

## Stage 8: header encryption
| Part | Derived from |
|------|--------------|
| Archive encryption header (type 4: version, flags, KDF count, salt, check value), written right after the signature in every volume | RARLAB technote |
| Every later header = 16-byte IV + AES-256-CBC of the whole serialized header (CRC, size, body), zero-padded to 16 bytes; data areas are not covered | RARLAB technote describes IV + padded data; that the CRC and size are inside the encrypted block, and the zero padding, were hypotheses confirmed black-box (unrar and 7-Zip open the archive, reject wrong passwords) |
| Same key derivation and check value as file data | stage 7 |

## Stage 9: compression quality
| Part | Derived from |
|------|--------------|
| Cost-based ("optimal") parsing: first lazy pass gives symbol statistics, Huffman code lengths become bit costs, a dynamic-programming pass over 32 KiB segments picks the cheapest literal / match / repeat-match sequence | own design (standard LZ optimal-parsing technique), no external source |
| Larger hash table (2^20), 64 KiB token blocks, `Method::Best` search depth 300 vs 48 | own tuning; measured by output size |
| Comparison baseline | black-box: sizes of archives made by the official `rar` 7.23 (`-m3`, `-m5`) on the same inputs; the `rar` binary was only run, never inspected |

Measured on a 2.2 MB ELF (libc): rar -m3 829 KB, RAWR Normal 847 KB, RAWR Best 839 KB; on text and mixed data RAWR is slightly smaller than rar -m3.

## Stage 10: speed
| Part | Derived from |
|------|--------------|
| Multi-threaded compression: input split into independent chunks that parse in parallel, each indexing a bounded amount of earlier data; blocks Huffman-encoded in parallel | own design |
| `Method::Fast` (`-m1`): greedy + one-step lazy parse with distance-cache matches; `Normal` / `Best`: cost-based parse with adaptive per-segment cost model | own design |
| Slice-by-8 CRC-32, heap-based Huffman construction | standard techniques |
| Timing baseline | black-box: wall-clock of the official `rar` 7.23 on the same input |

## Stage 11: faster match finding
| Part | Derived from |
|------|--------------|
| Bucketed hash table (the 8/16/64 most recent positions per 4-byte hash, one cache line each) replaces hash chains; 4-byte minimum match for new-distance matches (2+ for repeat matches) | own design; standard technique |
| 64-bit accumulator bit writer | standard technique |
| Measured against the official `rar` 7.23 (wall clock and size), `rar` binary only run, never inspected | black-box |

## Stage 12: profiling-driven speedups
| Part | Derived from |
|------|--------------|
| 8-bytes-at-a-time match length comparison; software prefetching of hash buckets and candidate data (`_mm_prefetch`, the crate's only `unsafe`, a pure hint) | own design; found with `perf` sampling of our own code |
| Block encoding and the x86 filter transform moved into the parallel chunk workers (no serial token concatenation) | own design |

## Stage 13: automatic per-block filters
| Part | Derived from |
|------|--------------|
| Black-box study of the official `rar` 7.23: a small analysis decoder (Python, scratch only) read rar's own output and showed it uses x86 filters on code blocks, and delta filters with strides 4, 8, 16, 20, 24 on table-like regions (about 7% of an ELF library), plus the "repeat last length" symbol | black-box observation of produced archives only |
| Filter planner: per 32 KiB block, x86 E8/E9 when CALL/JMP-like operands are dense; otherwise delta with the stride (1..32) that lowers byte entropy by more than 30%; adjacent equal choices merged | own design |

## Stage 14: complete Huffman codes (7-Zip data errors)
| Part | Derived from |
|------|--------------|
| Bug: the length limiter clamped codes longer than 15 bits and repaired an over-subscribed code, but could leave the code under-subscribed (Kraft sum below 1). unrar and libarchive decode such tables; 7-Zip reports a data error for the whole file | black-box: bisected a real FLAC (3.6 MB) down to one block whose main table summed to 0.99997; limiting codes to 11 bits (which happens to give a complete code) made 7-Zip accept it |
| Fix: after limiting, shorten the longest codes that fit until the Kraft sum is exactly 1, so every table we write is a complete prefix code | standard Huffman length-limiting practice |
| This was also the cause of the earlier unexplained 7-Zip failures on some filtered (Delta) archives and of the -m3/-m5 differences reported against -m1 | confirmed: those tests now pass without any 7-Zip exemption |
| Regression tests: a unit test requiring complete codes for thousands of random skewed frequency tables, and an integration test running `7z t` on skewed-noise archives (-m1/-m3/-m5, solid, encrypted); both fail on the old code | own tests |

## Stage 15: progress, cancel and pause
| Part | Derived from |
|------|--------------|
| `Progress` (relaxed atomic counters read / done / out, cancel and pause flags, current file name) shared as `Arc<Progress>` through `Options::progress`; workers poll at 16 KiB parse segments, per encoded block, per 1 MiB write, per 8 MiB CRC piece, per 4 MiB AES piece and while indexing history | own design, from the Koffer integration spec; no format change |
| Cancel returns `Error::Cancelled` (writer then refuses further calls); pause waits at the same checkpoints and a cancel wakes it | own design |

## Stage 16: solid archives with directories
| Part | Derived from |
|------|--------------|
| Bug: directory and symlink headers in a solid archive had compression info 0 (no solid bit). 7-Zip drops its dictionary at such an entry, so every file after a directory failed (data error / CRC failed) | black-box: reproduced with `7z t`; bsdtar and unrar were lenient |
| Fix: once compressed data is part of the solid stream, directory and symlink headers carry the solid bit (compression info 0x40) | black-box: the official `rar` 7.23 writes exactly this for directories in solid archives (compared header dumps) |

## Stage 17: skipping match search on incompressible data
| Part | Derived from |
|------|--------------|
| Per chunk, two 16 KiB probe windows (start and middle) run through the fast parser; a chunk is "incompressible" only if matches cover under 2% AND the bytes have order-0 entropy of at least 7.8 bits | own design; thresholds measured on real FLAC (median window entropy 7.97) and on synthetic audio that must stay compressible (entropy 7.6) |
| Incompressible chunks are emitted as literal runs (`Tok::Run` pointing into the input) without match search or history indexing, re-probed after 16, then 32 segments of 16 KiB (probe more often when matches show up) | own design |
| Filter planner skips the stride search when an 8 KiB sample has at least 7.9 bits of entropy; 64-bit bit writer | own design |
| Measured against the previous build on 24 and 173 real FLAC files (see commit message) | black-box timing |

