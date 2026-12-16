# Koffer Roadmap

Goal: match the classic Windows archiver click for click, then go past it by using what a native KDE/Linux app can do that it can't.

Effort: **S** = an evening, **M** = a few days, **L** = a week or more.

## Progress

- ✅ **Phase 0 complete:** 0.1 list model, 0.2 CI, 0.3 UI self-test, 0.4 crash cleanup, 0.5 warnings, 0.6 translations
- ✅ **Quick wins:** 2.5 Smart Extract Here, 1.1 test selected files, 2.2 notifications, 2.7 free-space check, 1.4 compression profiles
- ✅ **KDE-native:** 2.1 Plasma job tracker, 2.3 KWallet passwords, 2.8 preview pane
- ✅ **Power features:** 2.10 compare, 2.11 checksums, 2.12 PAR2, 1.3 SFX (.sh), 1.5 convert
- ✅ **Comfort and safety:** 1.2 edit comments, 1.6 volume sets, 1.8 list/icon views, 2.6 safety checks, 2.9 content search
- ✅ **Scripting and data safety:** 2.16 scriptable CLI, 1.7 archive time options, 1.9 backup before modifying, AppStream metadata, portal warning fixed by the installed desktop entry
- ⏸ **Blocked here:** 2.13 mount as folder (needs fuse-archive or archivemount, not in the configured repos), 2.4 Flatpak manifest (needs flatpak-builder to test)
- ✅ **Engine and workflow:** 3.2 multithreaded tar.zst/xz (~9× faster), 2.14 job queue, 2.15 tabs, 3.1 built-in ZIP reader (writing still uses 7-Zip)
- ⏭ **Next:** 3.4 AUR PKGBUILD, 2.17 watch folders, 3.3 benchmark page, 3.5 app icon and user guide

---

# Roadmap 2

Roadmap 1 is nearly finished: Koffer already matches the classic archiver's workflow and goes well past it. Roadmap 2 is about four things: making it **robust** at scale, needing **fewer outside tools**, being **nicer to use every day**, and making it **easy to install and share**.

Effort as before: **S** = an evening, **M** = a few days, **L** = a week or more.

## Phase 4: Robustness at scale (do first)

| # | Item | Why | Effort |
|---|---|---|---|
| 4.1 | **Big-archive benchmark in CI:** generate an archive with 200,000 entries and time open, scroll, select-all, search and extract. Fail CI on large slowdowns. | Every feature so far was checked on small fixtures. This catches performance regressions before users do. | M |
| 4.2 | **Fuzz the parsers** (`cargo fuzz`): the 7-Zip listing parser, the ZIP comment writer, tar reading, the manifest parser and the CLI argument parser. | Archives come from strangers, and malformed input must never crash or corrupt. | M |
| 4.3 | **Persistent error log:** `~/.local/state/koffer/koffer.log` holds the job history with failures and their 7-Zip output; Help → Show log. | When something goes wrong you can see what happened, without rerunning anything in a terminal. | S |
| 4.4 | **Accessibility pass:** screen-reader names on every control, full keyboard reach in all dialogs, high-contrast and large-font check. | Desktop apps should work for everyone. | M |
| 4.5 | **Translations, end to end:** make the Rust-side messages translatable too, and ship a first complete translation as proof. | The scaffolding exists but nothing is translated yet. | M |

## Phase 5: Fewer outside tools

| # | Item | Why | Effort |
|---|---|---|---|
| 5.1 | **Built-in ZIP writing:** create, add, delete, rename and AES-encrypt ZIPs with the `zip` crate. 7-Zip stays as the fallback. | Finishes 3.1: ZIP becomes fully in-process, with exact per-file progress for writing too. | L |
| 5.2 | **Built-in 7z reading:** evaluate a pure-Rust 7z decoder (for example the `sevenz-rust2` crate). Use it if it passes the same comparison tests 3.1 used, keeping 7-Zip as the fallback. | The two most common formats would no longer need an external program. | L |
| 5.3 | **Streaming previews:** read a single entry straight from the archive into memory instead of extracting it to a temp folder (ZIP and tar first). | Faster preview pane and search, and no temp files. | M |
| 5.4 | **Sandboxed extraction:** run untrusted extraction under Linux Landlock rules that only allow writing inside the destination folder. | Even a bug in a decoder cannot write outside the target. | M |

## Phase 6: Nicer every day

| # | Item | Why | Effort |
|---|---|---|---|
| 6.1 | **Dual-pane mode (F10):** two file lists side by side, for example a folder on the left and an archive on the right. Copy between them with F5 or drag. | The fastest way to move files in and out of archives. | L |
| 6.2 | **Quick filter box:** type to narrow the current list (with wildcards), Esc to clear. | Finding one file in a big folder without opening Find. | S |
| 6.3 | **Image thumbnails** in Icons view, inside archives too (generated in the background and cached). | Icons view becomes useful for photo archives. | M |
| 6.4 | **Session restore and recent archives:** reopen last session's tabs (opt-in), and a File → Recent archives list. | Pick up where you left off. | S |
| 6.5 | **Breadcrumb path bar:** clickable path segments, including folders inside archives, with the editable text field one click away. | Faster navigation, and it matches Dolphin. | M |
| 6.6 | **Undo last change to an archive** (Ctrl+Z), restoring from the automatic backup (1.9) when it is enabled. | Safety net for deletes and renames inside archives. | S |
| 6.7 | **Watch folders** (from 2.17): auto-extract or auto-archive files dropped into a chosen folder, with rules. | Automation for downloads and backups. | M |

## Phase 7: Install and share

| # | Item | Why | Effort |
|---|---|---|---|
| 7.1 | **AUR package** (from 3.4): `koffer-git` PKGBUILD, built and checked with `namcap` in CI. | Installs and updates like any other Arch package. | M |
| 7.2 | **Tagged releases:** version numbers, CHANGELOG, and GitHub releases with a prebuilt tarball made by CI. | A stable thing to install and to refer to. | S |
| 7.3 | **App icon and user guide** (from 3.5): an original SVG icon, and a short guide opened with F1 (Markdown, rendered in-app). | Looks finished; questions get answered. | M |
| 7.4 | **Shell completions** for the CLI (bash, zsh, fish), installed by `install.sh` and the package. | Tab completion makes the CLI pleasant. | S |
| 7.5 | **Flatpak and mount-as-folder** (from 2.4 and 2.13), as soon as `flatpak-builder` and a FUSE archive tool are available to test with. | Unblocks the two parked items. | M |

## Roadmap 2 progress

- ✅ **Step 1, measure and harden:** 4.1 big-archive benchmark in CI, 4.3 job log, 4.2 fuzzing (plus the fixes they found)
- ✅ **Renamed** QRAR to **Koffer**, with migration of settings, log and KWallet passwords
- ✅ **Step 2, quick daily wins:** 6.2 quick filter, 6.4 recent archives and session restore, 6.6 undo (Ctrl+Z), 7.4 shell completions
- ✅ **Step 3, install and share (prepared, not published):** 7.3 app icon and user guide (F1), 7.2 version + CHANGELOG + release workflow + tested tarball, 7.1 koffer-git PKGBUILD (builds and passes tests with makepkg; namcap runs in CI)
- ⏭ **Before publishing:** confirm the license (currently GPL-3.0-or-later in Cargo.toml) and add a LICENSE file; make the repo public; fill in the PKGBUILD URL and maintainer
- ✅ **5.3 streaming previews:** `ops::read_entries` hands the contents of single entries to the caller in memory: ZIP by seeking straight to each entry, tar (plain, gz, bz2, xz, zst) in one pass that stops once all were seen. The preview pane (images as `data:` URLs) and text search inside archives use it, so they write nothing to disk for ZIP and tar. Other formats and encrypted ZIP entries still go through 7-Zip and a temporary folder that is removed right after.
- ✅ **6.3 thumbnails:** the Icons view shows pictures as thumbnails, made in the background and sent in small groups as they are ready (newest request wins). Files on disk use the shared freedesktop cache (`~/.cache/thumbnails/normal`, Thumb::URI/MTime), so Dolphin's thumbnails, videos and documents included, appear at once and ours help Dolphin. Pictures inside archives are read in one batch through `ops::read_entries` (one pass over a tar, direct seeks in a ZIP) and cached in `~/.cache/koffer/thumbnails`, keyed by the archive's path, size and time and the entry; archives held in memory get session-only thumbnails. Qt's image reader scales them (JPEGs decode straight at the small size) and applies EXIF rotation. Encrypted entries without a known password and images over 64 MB are skipped. The Koffer cache is not trimmed yet.
- ⏭ **Next, step 4:** 6.1 dual pane, 5.1 built-in ZIP writing

## Suggested order for Roadmap 2

1. **Measure and harden:** 4.1 big-archive benchmark, 4.3 error log, 4.2 fuzzing.
2. **Quick daily wins:** 6.2 quick filter, 6.4 recent archives and session restore, 6.6 undo, 7.4 shell completions.
3. **Install and share:** 7.2 releases, 7.1 AUR, 7.3 icon and guide.
4. **Big features, one at a time:** 6.1 dual pane, 5.1 ZIP writing, 5.3 streaming previews, 6.3 thumbnails.
5. **Deep work:** 5.2 built-in 7z, 5.4 sandboxing, 4.4 accessibility, 4.5 translations, 6.5 breadcrumbs, 6.7 watch folders.

---

# Roadmap 3

Ideas from an early master plan, checked against the code: these are the parts not covered by Roadmaps 1 and 2. Breadcrumbs (6.5) and Flatpak (7.5) from that plan were already listed above.

Effort as before: **S** = an evening, **M** = a few days, **L** = a week or more.

## Phase 8: See what is happening

| # | Item | Why | Effort |
|---|---|---|---|
| 8.1 | **Live throughput:** show MB/s and time left in the progress window and the Plasma job, for extract, add, test and convert. | Today you see percent done but not how fast it goes or how long it will take. | S |
| 8.2 | **Throughput graph:** an expandable speed-over-time graph in the progress window (like the file copy dialog in other desktops). | Shows at a glance whether the disk or the CPU is the bottleneck, and when it stalls. | M |
| 8.3 | **Collision preview before extracting:** the Extract dialog lists how many files would be overwritten, merged or skipped (with the list one click away), before anything is written. | Today conflicts appear one by one in the Replace dialog during extraction. | M |

## Phase 9: Smarter packing

| # | Item | Why | Effort |
|---|---|---|---|
| 9.1 | **Auto-store already compressed files:** detect media and archives (jpg, png, mp4, mkv, mp3, zip, 7z, …, by content as well as extension) and store them without recompressing, in formats that allow per-file methods (ZIP, 7z). Option in compression profiles. | Recompressing them wastes minutes and saves almost nothing. | M |
| 9.2 | **Drop profiles:** saved rules such as "dropped on the window with Ctrl → pack as tar.zst with the Backup profile to ~/Archives". Pick one from a menu when dropping, or set a default. | One drag instead of a drag plus a dialog for the things you do every day. | M |
| 9.3 | **Select a whole folder subtree** in the tree (with all its contents), for extract, test, delete and checksums. | Working on one folder of a big archive without selecting files by hand. | S |

## Phase 10: Inside archives

| # | Item | Why | Effort |
|---|---|---|---|
| 10.1 | **Move by drag inside an archive:** drag files or folders onto another folder in the same archive to move them (a rename of their paths), with undo (6.6). | Reorganizing an archive without extracting and repacking it. | M |
| 10.2 | **Nested archive peeking without temp files:** list and preview an archive inside an archive by streaming it from the outer one (ZIP and tar first). Builds on 5.3 streaming previews. | Opening `backup.zip/photos.tar.zst` is instant and leaves nothing on disk. | L |

## Phase 11: Show it

| # | Item | Why | Effort |
|---|---|---|---|
| 11.1 | **Screenshots and a short demo in the README** (and the AppStream metadata), made from the UI self-test so they stay current. | People decide in seconds whether to try an app. Needed before publishing (see Roadmap 2 progress). | S |

## Roadmap 3 progress

- ✅ **8.1 live throughput:** MB/s and time left from a speed meter in the job context; shown in the progress window, Jobs list, Plasma job (`setSpeed`) and CLI. 7-Zip and RAR jobs, which report only percentages, are turned into bytes with the entry or input sizes.
- ✅ **9.3 subtree selection:** a selected folder already brought its contents to every operation; now the tree shows them as selected, and names inside a selected folder are dropped before any operation or count (no double work).
- ✅ **11.1 screenshots:** `koffer --screenshots` + `scripts/screenshots.sh` grab the main window, an archive with the preview pane, and the Extract and Add dialogs offscreen; in the README and AppStream metadata (image URLs use the `OWNER` placeholder until the repo is public); CI regenerates them as an artifact. No animated demo yet.
- ✅ **8.3 collision preview:** the Extract dialog plans the extraction against the destination as the options change (debounced, in the background) and shows a one-line summary: new, replaced, asked, renamed, skipped, cannot be written, merged folders. "Details..." opens the list of clashes with sizes and dates on both sides. The planner follows the same rules as the real merge, and a test checks them against an actual extraction for every update/overwrite combination. Works inside an archive and for one selected archive in a folder; several archives at once only extract.
- ✅ **9.1 auto-store:** for 7z and ZIP, files that are already compressed (by extension, or by their first bytes: JPEG, PNG, MP4/MOV/HEIC, Matroska, Ogg, FLAC, MP3, ZIP, 7z, RAR, gzip, xz, zstd, …) go into a second 7-Zip pass with the Copy/Store method; the first pass compresses everything else and skips them with an exclusion list. Password, header encryption, prefix, excludes and update modes apply to both passes ("synchronize" only adds in the second, so it keeps the first pass's files). Progress spans both passes. Off for split archives (volumes cannot be updated) and the Store level. On by default; a checkbox in the Add dialog and a field in profiles ("Maximum compression" leaves it off). The CLI always uses it.
- ✅ **9.2 drop profiles:** a drop profile is a name, a compression profile (built-in or saved) and a destination folder ("~" works; empty = the folder shown; created when missing). Settings has a Dropping tab to add and remove them and to choose what a drop on a folder does: open the Add dialog (as before), show a menu of the drop profiles, or run one of them right away. The archive is named like in the Add dialog; dropping the same folder again updates it with the profile's update mode. Drops inside an open archive still add to it. Modifier keys were left out: during a drag on Wayland the window usually has no keyboard focus, so Ctrl/Shift cannot be read reliably.
- ✅ **8.2 throughput graph:** the job's speed meter also keeps a history (a point every half second, thinned out to at most 600 points for long jobs). "Speed graph" in the progress window expands a graph of it, drawn with the system colours: speed over time, the average as a dashed line, peak and average in figures, and gaps where the job paused or stalled. Shown or hidden is remembered. Only in the progress window: Plasma's job notification has no place for it.
- ✅ **10.1 move by drag:** dragging rows inside an open archive and dropping them on one of its folders (or on "..", one folder up) moves them: one rename of all their paths (tar rewrite, 7-Zip `rn`, `rar rn`), so nothing is extracted or recompressed, and one Undo step. The target row is highlighted while dragging; a folder cannot go into itself, a name that exists in the target is refused before anything changes, and items already in that folder stay. Dragging out to the file manager works as before.
- ✅ **10.2 nested archives without temp files:** opening a ZIP or tar (plain, gz, bz2, xz, zst) that sits inside another archive reads it into memory (via 5.3) and opens it under a made-up path that never touches the disk; the built-in ZIP and tar readers read such paths from memory, so listing, preview, search, test and extract leave nothing behind, any number of levels deep. Up to 256 MB per inner archive; bigger ones and other formats are extracted to a temporary file as before. Anything that needs a real file (7-Zip, changing the inner archive) writes it out first. The memory is released when no tab shows that archive any more.
- ✅ **Changes inside nested archives are written back:** renaming, moving, deleting, adding or editing inside an archive that sits in another archive used to change only a temporary copy. Now the new version is put back into the archive it came from, and so on up to the real file (`ops::write_back`), and the outer levels' listings are refreshed. The Undo step names where the change went ("… (inside outer.zip)") and restores the real file; the view then goes back to that archive.

## Suggested order for Roadmap 3

1. **Quick and visible:** 8.1 throughput, 9.3 subtree selection, 11.1 screenshots.
2. **Safer extracting:** 8.3 collision preview.
3. **Packing:** 9.1 auto-store, 9.2 drop profiles.
4. **Bigger:** 8.2 graph, 10.1 move by drag, then 10.2 after 5.3 lands.

Not taken from the plan: splitting the code into a Cargo workspace (`core` / `engine` / `cli` crates). Worth doing only if the engine is published as a library.

---

## Phase 0: Foundations (do first)

These make everything after them cheaper and safer.

| # | Item | Why | Effort |
|---|---|---|---|
| 0.1 | **Real list model instead of JSON rows.** Replace the `rows` JSON string with a Rust `QAbstractListModel` (cxx-qt supports it). | Today the whole folder is serialized and re-parsed on every change. That's fine for 1,000 entries but slow for 100,000+. A real model also lets selection survive refreshes cleanly. | M |
| 0.2 | **CI on GitHub Actions:** `cargo build`, `cargo test`, `cargo clippy`, and QML lint (`qmllint`). | Catch breakage on every push. | S |
| 0.3 | **UI smoke tests** using `QT_QPA_PLATFORM=offscreen`: open each dialog, run the add/extract/test flows, assert there are no QML warnings. | The dialogs are currently only checked by hand. | M |
| 0.4 | **Crash hygiene:** on startup, remove stale `.koffer-extract-*` staging folders and old `koffer-<pid>` temp folders. | A killed process can leave staging folders behind today. | S |
| 0.5 | **Clean up the compiler warnings,** and use the `method` and `attrs` entry fields (show them as optional columns). | Hygiene. | S |
| 0.6 | **Translations scaffolding** (Qt `qsTr` + `.ts` files). | It has to be done before strings multiply. | S |

## Phase 1: Close the parity gaps

| # | Item | Notes | Effort |
|---|---|---|---|
| 1.1 | **Test selected files only**, not the whole archive. | Pass the selection to `7z t` and the tar tester. | S |
| 1.2 | **Archive comments: edit as well as view.** | ZIP comments through the `zip` crate, RAR through `rar c` when available. | M |
| 1.3 | **Self-extracting archives for Linux.** | A shell-script header plus a tar.zst payload (runs anywhere with `sh`). Optionally a 7-Zip SFX module for Windows `.exe` output if one is installed. | M |
| 1.4 | **Compression profiles:** named presets ("Backup", "Send by mail", "Max compression"), selectable in the Add dialog. | Stored in settings. | S |
| 1.5 | **Convert archives** (format → format, batch). | Extract to a temp folder and re-pack with the chosen options. Keep the original until the new one tests OK. | M |
| 1.6 | **Volume sets:** open from any part, show "volume N of M", and join parts. | 7-Zip already reads them; the UI needs to show it. | S |
| 1.7 | **Archive time options:** set the archive's modified time to its newest file, keep the original time when modifying. | Small ops-layer change. | S |
| 1.8 | **View modes:** List and Icons views besides Details, plus a column chooser. | | M |
| 1.9 | **Keep a backup of the archive before modifying it** (option). | Cheap insurance for delete and rename inside archives. | S |

## Phase 2: Beyond the classic archiver

### Native KDE integration (the biggest win)
| # | Item | Notes | Effort |
|---|---|---|---|
| 2.1 | **Progress in Plasma's job tracker.** Operations appear in the system tray like Dolphin's copy jobs, with pause and cancel there. | `org.kde.JobViewServer` over D-Bus. | M |
| 2.2 | **Desktop notifications** when long jobs finish or fail, with "Open folder" and "Show errors" actions. | freedesktop Notifications D-Bus API. | S |
| 2.3 | **Passwords in KWallet / Secret Service:** remember the password per archive (opt-in), autofill on open. | Safer than a plain-text password list. | M |
| 2.4 | **Fix the portal app-ID warning,** and make the app Flatpak-ready (portal file chooser, trash, open-with). | | M |

### Smarter extraction
| # | Item | Notes | Effort |
|---|---|---|---|
| 2.5 | **Smart Extract Here:** if the archive has a single top-level folder, extract it as is; otherwise create a folder named after the archive. | No more "file spray" or `folder/folder/` nesting. | S |
| 2.6 | **Safety checks before extracting:** warn on zip bombs (extreme ratios or sizes), absolute or `..` paths, symlinks pointing outside the destination, and executables or `.desktop` files. | Defense in depth on top of the backends' own checks. | M |
| 2.7 | **Free-space check** before extracting, with a clear message. | | S |

### Working with contents
| # | Item | Notes | Effort |
|---|---|---|---|
| 2.8 | **Preview pane:** image, text, PDF and media thumbnails for the selected entry without a full extract (extract a single entry to memory). | Toggle with F3/Space-style quick look. | M |
| 2.9 | **Content search inside archives** (text and regex), not just names. | Streams entries through the search; no temp files. | M |
| 2.10 | **Compare:** archive vs folder, or archive vs archive. Shows added, removed and changed files (size, CRC or hash). | "What changed since my last backup?" | M |
| 2.11 | **Checksums:** show CRC32, SHA-256 or BLAKE3 per entry; generate and verify a checksum manifest. | | M |
| 2.12 | **Error recovery for any format** using PAR2 (`par2cmdline`): "Protect" creates recovery files for 7z/zip/tar, and "Repair" uses them. | Brings recovery records beyond RAR. | M |
| 2.13 | **Mount an archive as a folder** (FUSE via `fuse-archive`, falling back to `archivemount`) so any app can read files directly. | Read-only first. | M |

### Workflow
| # | Item | Notes | Effort |
|---|---|---|---|
| 2.14 | **Job queue:** run or queue several operations, with a jobs panel. | The backend already isolates jobs; this needs a list instead of one slot. | L |
| 2.15 | **Tabs** (several folders or archives open at once). | | L |
| 2.16 | **Scriptable CLI:** `koffer a/x/l/t` with JSON output for `l`, for use in scripts without the GUI. | Reuses `core::ops` directly. | M |
| 2.17 | **Watch-folder automation:** auto-extract or auto-archive files dropped into a chosen folder. | Niche but nice. | M |

## Phase 3: Engine and distribution

| # | Item | Notes | Effort |
|---|---|---|---|
| 3.1 | **Pure-Rust ZIP backend** (`zip` crate) for per-file progress, streaming previews and comment editing; 7-Zip remains the fallback. | Fewer external-process round trips. | L |
| 3.2 | **Parallel compression** for tar.zst and tar.xz (multithreaded encoders). | Big speed-up on many-core CPUs. | S |
| 3.3 | **Benchmark page** comparing formats and levels on the user's own sample files (size vs time chart). | Helps choose a format. | M |
| 3.4 | **Packaging:** AUR `PKGBUILD` (`koffer-git`), Flatpak manifest, AppImage, plus release builds via GitHub Actions. | | M |
| 3.5 | **App icon of its own** and a short user guide. | | S |

---

## Suggested order

1. **Phase 0 in full**: 0.4, 0.5, 0.2 and 0.1 first.
2. **Quick wins that users notice right away:** 2.5 Smart Extract Here, 1.1 test selection, 2.2 notifications, 2.7 free-space check, 1.4 profiles.
3. **The KDE differentiators:** 2.1 Plasma job tracker, 2.3 KWallet passwords, 2.8 preview pane.
4. **Power features:** 2.10 compare, 2.11 checksums, 2.12 PAR2, 1.3 SFX, 1.5 convert.
5. **Scale:** 2.14 job queue, 2.15 tabs, 3.1 native ZIP, 3.4 packaging.

## Known limits today

- RAR: only new archives can be created (built-in Rawr writer). Editing existing RARs, RAR recovery records, locking and split volumes are not available, because they would need the proprietary `rar` tool.
- File search stops at 5,000 results, and the viewer shows only the first 4 MB of a file.
- The file list is rebuilt as JSON on every change (see 0.1).
