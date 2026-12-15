# Idea: live speed meter

Goal: archiving always **feels fast** and **never looks frozen**. Real throughput, honest ETA, per-stage status.
Owner's complaint: "I don't see archiving progress" (big RAR from Dolphin).

> Note: `src/core/rarfmt.rs` lives on branch `rawr-rar-fallback` (read there; not in main yet). Checked against it, see section 2b.

## 1. What exists (read)

- `job.rs` `Meter`: 4 s sliding window, 1.5 s gap = stall, 100 ms min spacing, history for the graph. `Ctx::progress_bytes` / `progress(pct)` + `estimate_bytes` (7-Zip %). Good base, keep it.
- `Ctx::progress_bytes` takes **two mutexes per call** (`Meter.state`, `Ctx.last`). Fine per file, too heavy per 8 KB read at GB/s.
- tar / zip: byte progress through `Counting` / `Progress` readers (inside one big file too). 7-Zip: percent parsed from stdout.
- `ProgressWindow.qml`: elapsed, remaining, speed, `%`, graph. ETA falls back to `elapsed*(100-p)/p`.
- Tray: `tray_update` starts the Plasma job view after 1 s; `tray_refresh` runs 1 Hz. Window is skipped when `tray_covers_focus()`.

## 2. Why RAR shows nothing

- Rawr `add_file(name, &[u8])` gets the **whole file in RAM**, `compress_inner` runs `parallel_map` over chunks (256 KB .. MAX_CHUNK) and returns only at the end. No hook inside. Solid + big files = one long silent call.
- `add_file_reader` for non-store reads the whole file first (`read_to_end`): the "Reading" stage is silent too.
- The only `progress` call is between files, so one big file = 0% for a minute.
- Headless (Dolphin): no window (350 ms delay, tray covers it), Plasma notification sits at 0%, speed 0 -> looks dead.

## 2b. Checked against `rarfmt.rs` (branch `rawr-rar-fallback`)

- `write()` loops files; per file `add_file_reader(name, File, &entry)`, then `ctx.progress_bytes(done += len)` **after** the file. So progress = between files only, as suspected.
- `ctx.checkpoint()` only between files: Cancel/Pause also wait for the current file.
- `total` is already summed from the `walk` scan: good, no extra pass needed.
- Hook: build `Arc<rawr::Progress>`, put it in `Options`, spawn a scoped ticker thread in `write()` that reads it every 100-250 ms -> `ctx.progress_bytes(p.done, total, name)` and `ctx.checkpoint()` -> sets `p.cancel` / `p.pause`. Stage comes from `p.stage`. About 25 lines in `rarfmt.rs`.
- Incompressible big files (store method): `add_file_reader` copies in 256 KB steps, so the same counters can be bumped there cheaply.

## 3. Design

### 3.1 Counters, not callbacks (near-zero cost)

In `rar-writer` add one tiny public type:

```rust
pub struct Progress {            // Arc<Progress> in Options
    pub stage: AtomicU8,         // Reading, Compressing, Writing, Finishing
    pub read:  AtomicU64,        // input bytes loaded
    pub done:  AtomicU64,        // input bytes compressed (match-finder passed them)
    pub out:   AtomicU64,        // archive bytes written
    pub cancel: AtomicBool,      // set by Koffer (Ctx.cancel), polled by workers
    pub pause:  AtomicBool,
}
```

- Workers `fetch_add(.., Relaxed)` **once per ~64 KB block** (`encode_tokens` boundary / every `BLOCK_INPUT` in `tokenize_chunk`). That is 1 atomic per ~64 KB of work (about 0.5 ms of CPU): overhead far below 0.01 %.
- Different chunks run on different cores: use one cache-line-padded counter per worker (or add per chunk, 256 KB+) to avoid false sharing. Plain `AtomicU64` per chunk is fine in practice.
- Cancel/pause: workers check `cancel` at the same points (fixes "Cancel does nothing for a minute"); `pause` = park-wait loop at block boundary.
- Koffer side: **pull model**. The Rawr call runs on the job thread; a tiny ticker (the existing 1 s `tray_refresh` is too slow, use 100-250 ms) reads the atomics and calls `ctx.progress_bytes(done, total, file)`. No locks on the hot path, no UI callback from worker threads.
- Same fix for others: `Counting` / `Progress` readers keep a local `u64` and only publish every 256 KB (or time based), or just `fetch_add` an atomic and let the ticker feed `Meter`. Removes 2 mutexes per read.
- Files: need current file name too: `Mutex<String>` set once per file (not hot).

### 3.2 Stages

`Reading -> Compressing -> Writing -> Testing` (+ `Finishing` for flush/fsync/rename, `Scanning` before the total is known).

- Rawr: `read` / `done` / `out` give three separate meters. In compress-bound jobs `done` is the headline speed (input MB/s, what the user compares with other tools). Show `out` and the live ratio ("saved 38 %") as secondary.
- Stage shown = the slowest one now: if `read - done` large -> disk is limiting, else CPU. Cheap hint: "Compressing (CPU)" vs "Reading (disk)".
- Test after add: second pass uses `ctx.set_span(0..60)` then `(60..100)`; weight by bytes, not equal halves (test is about 3-5x faster than compress; estimate with the measured decode/encode ratio once the first stage ended).
- 7-Zip / external rar: stage only from its text (`Add`, `Testing`...) if parseable; otherwise just "Working". Percent bytes via `estimate_bytes` as today. Add interpolation (3.3) so 1 % steps do not look like stalls.

### 3.3 Smoothing / ETA

- Keep the 4 s window for the **speed** number but compute it as EMA (tau about 3 s) on 250 ms samples; the graph keeps raw window values. Stall rule stays (gap > 1.5 s -> "--", stage text "Waiting...").
- ETA = `remaining_bytes / blended_rate`, `blended = 0.7*ema + 0.3*overall_avg`. Overall average damps the swings from incompressible/compressible files.
- Weight remaining work by **input bytes**, not by file count; known `total` comes from the existing scan (`estimate_bytes` / pre-count).
- Hide ETA until >= 3 s and >= 2 % done. Then only let it move smoothly: `shown = shown + clamp(new - shown, -1 s, +3 s)` per update (never jumps), and **never count up** while the bar moves forward (small upward corrections are held).
- Format: > 90 s -> "about 3 min", > 1 h -> "1 h 05 min", last 10 s -> exact. Fewer digits = calmer.
- Progress value: **permille** (0..1000) internally and in QML, bar animated (`Behavior on value`, 250 ms). Monotonic (never goes back) except a new pass resets by design. Between ticks interpolate at the current rate, capped at the next known value (no overshoot).
- Heartbeat: if counters did not change for 2 s -> bar shows a pulse + "Working on <file>..." and the speed is "--" (not 0 B/s). Counters stuck for 10 s -> add "Waiting for disk?".

### 3.4 Where it is shown

Progress window (`ProgressWindow.qml`):
- Stage row: four dots `Reading  Compressing  Writing  Testing`, current one bold, done ones with a check. One line, no clutter.
- Big line: `48 MB/s  ·  about 1 min left`. Under it: `612 MB of 1.5 GB  ·  saved 38 %`.
- Keep Elapsed / graph (graph default on for jobs > 10 s). Percent label with one decimal for jobs > 1 GB.

Tray / Plasma job notification (`jobview_*` in host.rs):
- Fix the root cause first (3.1): percent then moves smoothly, speed is non-zero.
- Description field 0 "File", field 1 "Time" (exist). Add field 2 "Status": `Compressing - 48 MB/s`. Use `setInfoMessage` for the stage; `setProcessedAmount/setTotalAmount` (bytes) if present on JobViewV2 so Plasma can show "612 MB of 1.5 GB" itself (verify the method set on KUiServer first).
- Update 2 Hz while visible instead of 1 Hz; skip DBus call if text/percent unchanged (saves wakeups).
- Headless fallback: if `jobview_start` fails (`tray_off`), open the window after 350 ms anyway so a run is never invisible. Today this case shows nothing.
- Taskbar/Dock progress: `com.canonical.Unity.LauncherEntry` `Update(progress, progress-visible)` over D-Bus (Plasma honours it), set from the same ticker. Works while minimized to background.

Status bar (Main.qml, next to `statusText`):
- While a job runs: slim 80 px progress bar + `Compressing 43 % · 52 MB/s · 0:40 left`; click = open window. Replaces the totals text only on the active tab's right side, so selection info stays. Several jobs: show the focus job + the existing "N jobs" button.

CLI (`cli.rs`, not `-q`): single line with `\r`: `Compressing 43 %  52 MB/s  0:40 left`. Same fields, same formatter (shared Rust fn `fmt_status(&JobSnapshot)`).

### 3.5 One snapshot struct

`JobSnapshot { stage, permille, done, total, rate_in, rate_out, eta, file, stalled }` built once per tick from `Meter` + `Progress`; bridge, tray, CLI all format from it. Replaces the scattered `job_speed`/`job_eta` strings and keeps window, tray and status bar identical.

## 4. Cost

- Hot path: 1 relaxed `fetch_add` per >= 64 KB (Rawr) / per 256 KB (readers). Unmeasurable.
- Ticker: 4-10 reads/s, one `Meter` lock per tick (instead of per read). Net **less** locking than today.
- No allocations on the hot path, no UI wakeups faster than 10 Hz (QML property sets only when the text changed).
- Verify: benchmark `rawr create` on 1.5 GB with and without `Progress`; require < 0.5 % difference.

## 5. Plan

| # | Step | Effort |
|---|------|--------|
| 1 | Rawr: `Progress` atomics + cancel/pause in workers + `Options::progress` (rar-writer crate) | M |
| 2 | Koffer: ticker pulling atomics into `Meter`; lock-free reader counters in tar/zip; `JobSnapshot` | M |
| 3 | EMA + blended ETA + monotonic permille + heartbeat/stall text (+ unit tests in `job.rs`) | S |
| 4 | Window: stage row, speed/ETA line, animated bar, one-decimal percent | S |
| 5 | Tray: stage/status field, processed amount, 2 Hz, headless window fallback | S |
| 6 | Status bar segment + taskbar (Unity LauncherEntry) + CLI line | S-M |
| 7 | Rawr streaming input (per-chunk read instead of whole file in RAM): real "Reading" stage, less memory | L (optional) |

Do 1-3 first: they fix the complaint. 4-6 are polish on top of the same snapshot.

## 6. Risks

- Rawr API change: counters are additive, `Progress` optional (`None` = no cost, no behaviour change). Keep rar-writer standalone-publishable.
- False sharing / contention if every thread hits one counter every block: pad per worker, or add per chunk.
- Solid mode is sequential per block: progress accurate but only 1 core busy; ETA formula still fine.
- Pause inside workers: must park without holding chunk memory forever; cancel must free buffers.
- ETA on mixed data (already-compressed media then text) jumps; blended rate + slew limit hides most, never perfect. Say "about".
- Plasma `JobViewV2` method availability varies by version: feature-detect, fall back to the current fields.
- Test pass weight is an estimate; if wrong the bar stalls at 60 % then speeds up. Re-weight from measured rates after stage 1.
- Interpolating the bar must never run ahead of reality: cap at the last known value + one tick of rate.
