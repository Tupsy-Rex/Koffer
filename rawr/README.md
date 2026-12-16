# RAWR

A **clean-room, open-source RAR5 archive writer** in Rust (library + small CLI).

Status: **stage 8** — archives with files, directories, UTF-8 names, mtime, Unix
mode and CRC32, stored or compressed (LZ + Huffman, optionally solid, x86/ARM/delta filters),
symlinks, owner info, nanosecond mtimes and archive comments. split volumes (`-v<size>`) and AES-256 encryption (`-p<password>` for data, `-hp<password>` for data and headers). Recovery records are not implemented yet.

```
rawr create [-m0|-m1|-m3|-m5] [-s] out.rar file-or-dir...   # -m0 store, -m1 fast, -m3 default, -m5 smallest
```

```rust
let mut w = rawr::Writer::with_method(std::fs::File::create("out.rar")?, rawr::Method::Normal)?;
w.add_dir("docs", &rawr::Entry::default())?;
w.add_file("docs/a.txt", b"hello", &rawr::Entry::default())?;
w.finish()?;
```

Output is verified in CI-style integration tests (`cargo test`) by extracting with
`7z` and `bsdtar` (libarchive), plus `unrar` when installed, and comparing bytes.

## Clean-room rules

This project is built without reference to the RAR decompression/compression
source code. Contributors must follow these rules:

1. **Never read, copy or paraphrase** UnRAR or WinRAR source code.
2. **Do not use 7-Zip's RAR codec source** (it descends from UnRAR code).
3. Allowed references only:
   - RARLAB's public format documentation, the RAR 5.0 technote at https://www.rarlab.com/technote.htm (container, vint, headers, CRC32, extra areas, encryption header; not copied into this repository),
   - libarchive's independently written BSD-licensed RAR5 reader,
   - black-box testing against archives produced or extracted by the official `rar`/`unrar`/`7z` tools.
4. Record the sources used for each part in [`DESIGN/CLEANROOM.md`](DESIGN/CLEANROOM.md).

## License

MIT OR Apache-2.0, at your option.
