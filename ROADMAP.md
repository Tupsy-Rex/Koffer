# QRAR Roadmap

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

## Phase 0: Foundations (do first)

These make everything after them cheaper and safer.

| # | Item | Why | Effort |
|---|---|---|---|
| 0.1 | **Real list model instead of JSON rows.** Replace the `rows` JSON string with a Rust `QAbstractListModel` (cxx-qt supports it). | Today the whole folder is serialized and re-parsed on every change. That's fine for 1,000 entries but slow for 100,000+. A real model also lets selection survive refreshes cleanly. | M |
| 0.2 | **CI on GitHub Actions:** `cargo build`, `cargo test`, `cargo clippy`, and QML lint (`qmllint`). | Catch breakage on every push. | S |
| 0.3 | **UI smoke tests** using `QT_QPA_PLATFORM=offscreen`: open each dialog, run the add/extract/test flows, assert there are no QML warnings. | The dialogs are currently only checked by hand. | M |
| 0.4 | **Crash hygiene:** on startup, remove stale `.qrar-extract-*` staging folders and old `qrar-<pid>` temp folders. | A killed process can leave staging folders behind today. | S |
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
| 2.16 | **Scriptable CLI:** `qrar a/x/l/t` with JSON output for `l`, for use in scripts without the GUI. | Reuses `core::ops` directly. | M |
| 2.17 | **Watch-folder automation:** auto-extract or auto-archive files dropped into a chosen folder. | Niche but nice. | M |

## Phase 3: Engine and distribution

| # | Item | Notes | Effort |
|---|---|---|---|
| 3.1 | **Pure-Rust ZIP backend** (`zip` crate) for per-file progress, streaming previews and comment editing; 7-Zip remains the fallback. | Fewer external-process round trips. | L |
| 3.2 | **Parallel compression** for tar.zst and tar.xz (multithreaded encoders). | Big speed-up on many-core CPUs. | S |
| 3.3 | **Benchmark page** comparing formats and levels on the user's own sample files (size vs time chart). | Helps choose a format. | M |
| 3.4 | **Packaging:** AUR `PKGBUILD` (`qrar-git`), Flatpak manifest, AppImage, plus release builds via GitHub Actions. | | M |
| 3.5 | **App icon of its own** and a short user guide. | | S |

---

## Suggested order

1. **Phase 0 in full**: 0.4, 0.5, 0.2 and 0.1 first.
2. **Quick wins that users notice right away:** 2.5 Smart Extract Here, 1.1 test selection, 2.2 notifications, 2.7 free-space check, 1.4 profiles.
3. **The KDE differentiators:** 2.1 Plasma job tracker, 2.3 KWallet passwords, 2.8 preview pane.
4. **Power features:** 2.10 compare, 2.11 checksums, 2.12 PAR2, 1.3 SFX, 1.5 convert.
5. **Scale:** 2.14 job queue, 2.15 tabs, 3.1 native ZIP, 3.4 packaging.

## Known limits today

- RAR creation, repair and lock need the proprietary `rar` CLI.
- File search stops at 5,000 results, and the viewer shows only the first 4 MB of a file.
- The file list is rebuilt as JSON on every change (see 0.1).
