# Idea: Auto-pick the best method

Goal: user picks **Fastest / Balanced / Smallest** (or just "Auto"). Koffer picks format-method, level, dictionary, solid, threads, per file type. Probe must be near-instant (< 50 ms typical, hard cap 150 ms).

## What exists today
- `ops.rs add_inner`: user picks format + level 0..5 (`Store…Best`) + dict + solid by hand. Level maps: 7z/zip `-mx=[0,1,3,5,7,9]`, zstd `[1,1,3,6,12,19]`, xz `[0,1,3,6,7,9]`, gzip `[0,1,3,6,8,9]`.
- `util.rs is_precompressed`: extension list + 16 magic bytes (jpg, png, mp4, zip, gz, xz, zst…). Binary yes/no only. Reads 16 bytes/file.
- Auto-store pass (7z/zip): `precompressed_files` walks the tree, 2nd 7z pass at `-mx=0` for those files. Costs 2 passes + a 2nd walk.
- `tarfmt.rs Enc::new`: xz + zstd already use all CPU threads; gzip/bzip2 single-thread (so slow for big data).
- 7z/zip go through external `7z` (no `-mmt` set, 7z default = all cores). RAR goes through external `rar`.
- `qml/AddDialog.qml`: profiles (Backup, Send by mail, Fast, Maximum) are fixed presets, blind to the data.
- Rawr (`../rar-writer`; on branch `rawr-rar-fallback` via `rarfmt.rs`, used when `rar` is missing, new archives only; levels 0→Store, 1→Fast, 2-3→Normal, 4-5→Best; options: method, solid, password): `Method` Store/Fast(-m1)/Normal(-m3)/Best(-m5), `-s` solid, per-32 KiB auto filters (x86 E8/E9, delta stride 1..32) chosen by entropy already, falls back to store per file if no gain. Filters off in solid mode.
- `scripts/bench.sh`: list/extract timing only (200k entries). No compress benchmark.

## Gaps
- Precompressed = extension/magic only. Unknown-extension encrypted/compressed blobs (`.bin`, `.dat`, VM images, DBs) get recompressed for nothing.
- Same level for text and binaries. No "this data is 98% JPEG, don't bother" shortcut.
- Level ≠ goal: user does not know that zstd -3 beats gzip -9 on both speed and size.
- Dict/solid are manual; Backup preset with solid + 7z kills random access and update speed.

## Design

### 1. Scan (free, no reads beyond metadata)
- One walk (reuse the `tree_bytes`/`precompressed_files` walk, merge into **one** pass). Per file: size, ext, mtime.
- Class by ext → `Text/Code`, `Binary/Exec`, `Media-compressed`, `Archive`, `Image-raw` (bmp, tiff, wav, raw), `Db/VM` (sqlite, qcow2, img), `Unknown`.
- Totals per class (bytes, count). Tiny files (< 4 KB) count only as "many small" (hint: solid + cheap level).

### 2. Probe (entropy first, trial compress second)
- Per class with ≥ 1% of bytes: take up to 3 samples × 256 KB (head, middle, tail of the biggest files; `pread`, no full read; use 64 KB for small totals).
- Step A, **entropy**: byte histogram + order-0 Shannon entropy on each sample (≈ 1 GB/s, ~0.3 ms per 256 KB). Plus a cheap 2-byte repeat check. `H > 7.85 bit/B` ⇒ treat as incompressible ⇒ **store** (replaces the magic list for unknowns; the list stays as zero-read fast path).
- Step B, **trial**: for classes that pass, compress samples with `zstd -1` (≈ 500+ MB/s/core) and one stronger probe (`zstd -9` or LZ4-HC style) in a thread-pool (all cores, one task per sample). Gives ratio `r1`, `r9`. Extrapolate: `size_est = bytes × r`, `time_est = bytes / speed_measured`.
- Reuse the `zstd` crate already in `Cargo.toml`: no new deps. Whole probe budget: ~1.5 MB per class on 8 cores ≈ 10–30 ms.
- Skip entirely under 4 MB total: just use Balanced defaults.
- Probe cache: key = (path, size, mtime) → class result, in the cache dir. Re-archiving the same folder = 0 ms.
- Output struct: `Plan { per_class: [(class, codec, level, store?)], dict, solid, threads, est_size, est_time, reason }`.

### 3. Rules per goal
Gain = `r9/r1` (how much a stronger codec helps) and speed ratio.

| Class | Fastest | Balanced | Smallest |
|---|---|---|---|
| Incompressible / media / archives | store | store | store |
| Text / code / logs | zstd -3 (tar.zst) | 7z LZMA2 mx3 or zstd -9 | 7z mx9 / rar -m5, solid, dict 64–256 MB (cap by RAM, file bytes) |
| Binary / exec | zstd -1…3 | zstd -9 / LZMA2 mx5 (+BCJ x86/ARM filter) | LZMA2 mx9 + BCJ, solid; Rawr -m5 gets E8/delta for free |
| Raw image / audio (bmp, wav, tiff) | zstd -1 | LZMA2 mx5 + delta filter | LZMA2 mx9 + delta |
| Db / VM | zstd -1 | zstd -6, no solid | LZMA2 mx7 |
| Many tiny files | solid, zstd -3 | solid, 7z mx5 | solid, mx9 |

Rules:
- **Format** (only if user left it on Auto): Fastest → `tar.zst`; Balanced → `7z` (or `zip` if "Send by mail"/target is Windows-naive); Smallest → `7z` or `rar` when data is mostly text/exe.
- **Level**: choose the cheapest level whose probe shows ≥ X gain over the next cheaper one. Fastest X = never raise; Balanced X = +3% size per 2× time; Smallest X = +0.3%.
- **Dict**: `min(next_pow2(largest_class_bytes), 64 MB Balanced / 256 MB Smallest, RAM/4 × threads-factor)`. Never bigger than the data (7z does this too, but we set the memory estimate right).
- **Solid**: on for text/code/tiny files and Smallest; off for already-mixed media, Db/VM, and when `update` mode or "random access" matters (Backup). Solid blocks capped (e.g. 2 GB) so threads stay busy.
- **Threads**: `min(cores, RAM_free / per_thread_mem)`; leave 1 core free for the UI under Fastest/Balanced, all cores on Smallest. Add `-mmt=N` explicitly for 7z; zstd/xz already MT.
- **Mixed content**: split into 2 passes like today's auto-store pass, but generalised: (a) store class, (b) strong class. Keep ≤ 2–3 passes; each extra pass costs a walk + header.
- **User override wins**: any manually set control stays; Auto only fills "Auto"/default fields.

### 4. One-line explanation (shown under the Auto button / in the progress title)
- `Auto · Balanced: 7z LZMA2 level 5, 64 MB dictionary, solid. 1.4 GB of video/JPEG stored as-is. About 38 s, ~410 MB.`
- `Auto · Fastest: tar.zst level 3, 8 threads. Text compresses 4.1×. About 6 s, ~190 MB.`
- Details in a tooltip/"Why?" link: per-class table (class, bytes, sample ratio, choice). Estimates labelled "about" and updated live with the speed meter after 10%.
- Strings through `qsTr`, short; no jargon in main line beyond format name.

### 5. UI
- AddDialog: new profile entry **Auto**, a 3-position goal control (Fastest / Balanced / Smallest) next to method; picking Auto disables nothing but shows the chosen values (grayed, "auto") in method/dict/solid combos; editing any one turns that field manual.
- Drop profiles (`dropProfile`) can use "Auto Balanced" with zero dialog.
- CLI: `koffer a --auto=fast|balanced|small` + `--explain` (prints the plan, no write).

## Measure the gain
- Extend `scripts/bench.sh` (new section, not in `--check` default): fixtures made by a generator with a fixed seed, ~300 MB: (1) source tree text (use the repo + `/usr/include`), (2) mixed home (jpg/mp4 + docs), (3) binaries (`/usr/lib` ELF), (4) VM-like zero-heavy image, (5) already-compressed pile.
- Per fixture & goal print `BENCH auto_<fixture>_<goal>_ms`, `…_bytes`, plus the fixed baselines `Default(3)`, `Fast(2)`, `Maximum(5)`, and `probe_ms`.
- Success criteria:
  - Probe ≤ 50 ms on 100k files / 10 GB (metadata walk dominates; cached second time ≈ 0).
  - Fastest: ≥ 90% of best-fixed speed, size ≤ fixed `Fast`.
  - Balanced: within 3% of Maximum's size at ≤ 50% time on mixed data; **no slower than Default** anywhere.
  - Smallest: ≤ 0.5% bigger than Maximum, faster on incompressible-heavy trees (store pass).
  - Misprediction: estimated vs real size within ±15%, time ±30%, tracked as `BENCH est_err_pct`.
- Add limits in `scripts/bench-limits.txt` for probe time only (stable); size/time are reported, not gated.

- Rawr has no dictionary or thread knob: for RAR Auto sets method + solid only.

## Recommended plan
1. **Scan + class + goal table** (S): merge the two tree walks, class by ext/magic, rules from the table with no probing. Wire an "Auto" profile + goal selector + one-line reason. Already beats fixed presets for mixed trees. 
2. **Entropy probe** (S): histogram on 3×64 KB samples for Unknown/large files; replaces "recompress blindly". Needs only `pread`.
3. **Trial compress probe** (M): zstd -1 / -9 on samples in a thread pool; extrapolate size/time; level picker by marginal gain; dict/threads/RAM limits; probe cache by (path,size,mtime).
4. **Bench** (S): compress section in `bench.sh` + fixtures; use it to tune thresholds (steps 1–3 numbers are starting guesses).
5. **Explain + CLI** (S): tooltip table, `--auto`, `--explain`.
6. **Rawr hook** (S, once `rawr-rar-fallback` is merged): `rarfmt::WriteSpec` already takes level + solid, so Auto just sets them; map goal → `-m1/-m3/-m5`, solid, per-file store fallback already there; skip RAR at -m5 when probe says text-poor and slow (Rawr -m5 is several times slower than -m3).
7. **Live correction** (M, optional): after 5–10% done, compare actual speed to estimate (speed meter); if > 2× off, switch remaining pass (e.g. drop level) at a solid-block boundary. Only for zstd/tar; 7z can't switch mid-stream.

Total effort: **M** for 1–5 (≈ 1–2 weeks), **L** with 6–7.

## Risks
- **Sampling lies**: head/middle/tail miss structure (e.g. text then JPEG blobs in one file; PDFs, DBs). Mitigate: 3 spread samples; Balanced tolerates error; show "about".
- **Extrapolating ratio** is wrong for solid/long-range matches (LZMA gains on duplicates the 256 KB sample can't see). Smallest should prefer a strong codec regardless of probe; dedupe idea overlaps here.
- **Probe cost on slow disks / network mounts**: random reads of 768 KB × files-classes is small but latency-bound; cap by time, bypass on remote/FUSE, skip when total < 4 MB.
- **Memory**: big dict × threads can OOM; use `util::available_memory()`, fall back to smaller dict, say so in the reason line.
- **Compat**: auto picking `7z`/`tar.zst` over `zip` may surprise users who send files; only auto-pick format if the user left Format on Auto; keep format fixed otherwise.
- **Determinism**: same folder may give different plans over time (cache, mtime). Show plan before start, allow "Why?" and lock.
- **External `7z`/`rar`** limit what we can control (no per-class codec in one pass, no live switch). More gain from native Rust paths (tar.zst, Rawr) than 7z.
- Extra passes (store vs strong) cost 2× walk and larger header overhead for many-small-file trees.

## Stage 1 status (implemented)
- `src/core/automethod.rs`: one walk, class by extension, ~1 MB zstd-1 sample probe (walk capped at 120 ms), rules -> level / dict / solid / store-media; format is left as the user set it. Unit-tested.
- Add dialog: "Goal" box (Manual / Fastest / Balanced / Smallest) + one-line reason; profile "Auto (balanced)"; dropped files honour it. Touching method/dict/solid returns to Manual.
- Mixed test set (470 MB text/source, 650 MB libraries, 134 MB media, 7z): Default 160 s / 379 MB; Auto Fastest 19 s / 418 MB; Auto Balanced 69 s / 340 MB; Maximum preset 198 s / 308 MB; Auto Smallest 150 s / 274 MB. Probe 65-110 ms for 32k files (walk-bound).
- Not done: entropy check for unknown types, per-class passes, live correction, `--auto` CLI.
