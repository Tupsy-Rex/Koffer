# Changelog

All notable changes to Koffer. Versions follow [Semantic Versioning](https://semver.org/).

## [0.2.0] - 2026-12-28

- RAR archives are created by Rawr, a clean-room writer in Rust; the proprietary `rar` tool is
  no longer used. Existing RAR archives can be opened and extracted (through 7-Zip), not changed.
- Much faster compression of data that does not compress (FLAC, video, archives), hardware CRC-32.
- Instant previews inside tar archives.
- "Goal" box in the Add dialog: Fastest, Balanced or Smallest picks the settings for you.
- Live speed and progress inside big files, with Pause and Cancel, for RAR too.
- Adding from Dolphin no longer quits before the job is done.
- Flatpak and AppImage downloads; the AppImage supports delta updates.

## [0.1.0] - unreleased

First release. Koffer (formerly QRAR) is a toolbar-driven archive manager for KDE Plasma,
written in Rust with Qt Quick.

### Browse and manage
- Folders and archives in one file list with Details, List and Icons views, tabs, a quick
  filter, preview pane, flat view, favorites, recent archives and optional session restore.
- Details view works like Dolphin's: arrows open folders in place (Right/Left keys too), folders
  show how many items they hold, and Desktop, Documents, Downloads and the other user folders
  have their own icons.
- Back / Forward history per tab (Alt+Left / Alt+Right, toolbar arrows, mouse side buttons).
- A menu button in the toolbar, KDE style; the classic menu bar is a setting (Ctrl+M).
- The Wizard shows the archive and the files to pack as editable paths with Browse buttons,
  filled in from the selection, and says what is missing before going on.
- Archives open in that tree like folders: their contents are read in the background, folders
  inside open further, entries can be dragged out, and double-clicking one opens the archive there.
- Progress lives in Plasma's job notification: percent, current file, time spent and left, and
  working Pause/Resume/Cancel buttons; the separate progress window only appears without it.
  Pause and Cancel now also act in the middle of one huge file in .tar archives.
- Live speed: the progress window, the Jobs list, Plasma's job notification and the `koffer`
  command line show MB/s, and time left now comes from the measured speed of the last seconds.
- Selecting a folder in the Details tree selects its whole subtree: open folders inside it show
  as part of the selection, and files inside a selected folder are no longer extracted, tested,
  hashed, deleted or counted twice when they are selected too.
- Screenshots in the README and the AppStream metadata, made by `scripts/screenshots.sh` from the
  real UI (offscreen, with made-up demo files); CI builds them on every push.
- Dialog field labels no longer show a raw "&" ("&Dictionary size"): the letter is underlined while
  Alt is held, and Alt+letter jumps to the field, like in other KDE apps.
- Universal opener: disk images (ISO, IMG, DMG, VHD, VMDK, QCOW2, WIM), installers and packages
  (MSI, DEB, RPM, APK, AppX, MSIX) open like archives; programs, Office files, EPUBs, comics and
  AppImages can be opened inside with Ctrl+PgDn or the tree arrow, and extracted from.
- FreeArc archives (.arc, and the .bin parts of game repacks) are read natively: their files list,
  browse and expand in the tree. Koffer has its own decoders for the methods repacks use most:
  srep, msc (game audio stored as TAK), bcm and FreeArc's 4x4 chunking, besides storing and LZMA;
  huge solid blocks stream straight into the files. Repack parts are checked against the MD5 list
  that comes with them first, so an unfinished download is reported before anything is written.
  Methods whose source was never published (lolz, lollypop, magic2, xt, ...) are named instead.
- A Dolphin-style status box in the bottom-left corner: "7 folders, 8 files (13,9 GiB)", sizes
  in your locale.
- Drag files and folders out of an archive onto Dolphin or the desktop: the drag starts at once
  and extraction runs as a background job when you drop (KDE's drop-extract protocol, as in Ark).
- 7z, ZIP, TAR (gz, bz2, xz, zst) and everything 7-Zip can read, including RAR; RAR creation
  with the separate `rar` tool. Built-in ZIP reader; multithreaded tar.zst and tar.xz.
- Add dialog with formats, methods, dictionary, volumes, passwords, update modes, exclude
  masks, archive time options and compression profiles. Self-extracting `.sh` archives.
- 7z and ZIP: photos, videos, music and archives (recognised by name and by content) are
  stored as they are instead of being recompressed, which saves a lot of time for almost no
  size. On by default, one checkbox in the Add dialog, saved in compression profiles.
- Drop profiles (Settings, Dropping): files dropped on a folder can be packed in one step with
  a compression profile into a chosen folder, such as "Backup into ~/Archives". A drop can use
  one profile by default or offer them all in a menu; without profiles it opens the Add dialog.
- The progress window can show a speed graph ("Speed graph" under the numbers, remembered):
  speed over the whole job with peak and average, and gaps where it paused or stalled.
- Extract dialog with update and overwrite modes, "Confirm file replace", Smart Extract Here,
  free-space check and safety checks against decompression bombs, path escapes and disguised
  launchers.
- The Extract dialog previews what would happen at the destination before anything is
  written: how many files are new, replaced, skipped, renamed or will need an answer, and
  which existing folders get merged. "Details..." lists every clash with both sizes and dates.
- Inside archives: view, edit and update files, delete, rename, comments (ZIP, RAR), test
  selected files, volume sets, and one-step undo (Ctrl+Z).
- Files and folders inside an archive can be dragged onto another of its folders (or onto
  "..") to move them there, without extracting and repacking; Ctrl+Z moves them back.
- The preview pane and text search read files inside ZIP and tar archives straight into
  memory: faster, and no temporary files.
- Icons view shows thumbnails of pictures, in folders and inside archives. Folders share
  Dolphin's thumbnail cache, so thumbnails Dolphin already made (videos too) appear at once.
- ZIP and tar archives inside other archives (backup.zip/photos.tar.zst) open from memory:
  quicker, and nothing is written to disk to browse, preview, search, test or extract them.
- Changes made inside an archive that sits in another archive are saved into the outer archive
  (up to the real file), and Ctrl+Z undoes them there. Before, they only changed a temporary
  copy and were lost.

### Tools
- Find with text and regular-expression search inside archives, checksums (CRC32, SHA-256,
  BLAKE3) with manifests, compare, convert, PAR2 recovery files, join volumes.
- Background job queue with a Jobs window; light jobs run alongside long ones.

### Desktop integration
- Plasma system-tray progress, notifications, KWallet passwords, optional frosted window,
  Dolphin service menus, app icon, built-in user guide (F1), translations scaffolding.
- Scriptable command line (`koffer a/x/l/t/d`) with shell completions for bash, zsh and fish.

### Quality
- All Rust and QML, no hand-written C++: Qt calls cxx-qt-lib lacks are bound from Rust, D-Bus
  (notifications, job tracker, KWallet, drag-out) uses zbus, file types come from the shared MIME
  database, and thumbnails are decoded and written in Rust.
- Unit, fuzz and UI self-tests, a 200,000-entry benchmark and a job log, all run in CI.
