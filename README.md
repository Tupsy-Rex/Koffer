# Koffer

A toolbar-driven archive manager for KDE Plasma (Qt 6 / Qt Quick, native on Wayland), written in Rust with [cxx-qt](https://github.com/KDAB/cxx-qt). The workflow follows the classic Windows archiver layout: a file-manager view, big toolbar commands, and the familiar dialogs.

![Koffer browsing a folder in the Details tree, with the Photos folder selected and open](docs/screenshots/main.png)

| Inside an archive, with the preview pane | Extract dialog | Add dialog |
|---|---|---|
| ![Inside project-backup.7z with README.md previewed](docs/screenshots/archive.png) | ![Extraction path and options](docs/screenshots/extract.png) | ![Archive name and parameters](docs/screenshots/add.png) |

![Photos inside Holiday photos.zip shown as thumbnails in the Icons view](docs/screenshots/icons.png)

## Features

- Toolbar: **Add, Extract To, Test, View, Delete, Find, Wizard, Info, Repair**
- Browse folders and archives in one details list (Name, Size, Packed, Type, Modified, CRC32). Double-click to open archives, archives nested inside archives, and files.
- **Archive name and parameters** dialog: format, compression method, dictionary size, split to volumes, update mode, delete after archiving, solid, recovery record, test, lock, password with encrypted file names, and exclude masks
- **Extraction path and options** dialog: destination history plus a folder browser, update and overwrite modes, keep broken files, relative/full/no paths, delete archive after extraction
- **Confirm file replace** prompt with Yes / Yes to All / No / No to All / Rename / Cancel
- Progress window with Background, Pause and Cancel
- Password prompts with retry, and a default password (Ctrl+P)
- Drag files out to Dolphin and drop files in; copy and paste through the clipboard
- Find files (also inside archives), internal viewer (text/hex/image), favorites, flat folders view
- Edits made to files opened from an archive can be written back into the archive
- Dolphin context menu: Add to archive…, Add to .7z/.zip, Extract files…, Extract Here, Extract to subfolder

## Formats

| Format | Open / extract / test | Create / add / delete / rename |
|---|---|---|
| 7z, zip | yes (7-Zip) | yes (7-Zip) |
| rar | yes (7-Zip) | create new archives only, with the built-in open-source Rawr writer (no `rar` tool needed) |
| tar, tar.gz, tar.bz2, tar.xz, tar.zst | yes (pure Rust) | yes (pure Rust) |
| iso, cab, wim, cpio, arj, lzh, deb, rpm… | yes (7-Zip) | no |

## Download

From the [latest release](https://github.com/Tupsy-Rex/Koffer/releases/latest):

- **AppImage** (needs glibc 2.41 or newer): make it executable and run it. Update it with
  [AppImageUpdate](https://github.com/AppImageCommunity/AppImageUpdate) or Gear Lever.
- **Flatpak**: `flatpak install --user Koffer-<version>-x86_64.flatpak`. This single file does not
  update itself; install the next one over it.

Both packages carry their own copy of 7-Zip (LGPL, with the unRAR restriction on its RAR
decoder) and par2cmdline (GPL), run as separate programs.

Neither package adds the Dolphin right-click menu; use `./install.sh` for that.

## Build & install

Requirements: Rust, Qt 6 (base, declarative), `qqc2-desktop-style`, `kirigami`, `kwindowsystem` (development files), `kdeclarative` (its `kquickcontrolsaddons` QML module), `7zip`.

The code is all Rust and QML: Qt calls that cxx-qt-lib does not wrap are bound from Rust (`src/bridge.rs`), D-Bus goes through zbus, and file types come from the shared MIME database.

```sh
./install.sh      # builds and installs to ~/.local
./uninstall.sh
```

`install.sh` also installs shell completions for the `koffer` command line: bash and fish pick them
up automatically; zsh needs `fpath=(~/.local/share/zsh/site-functions $fpath)` before `compinit`.

Or run from the source tree: `cargo run --release -- [path]`.

## Keyboard

Alt+A add · Alt+E extract · Alt+W extract without confirmation · Alt+T test · Alt+V view · Del delete · F2 rename · F3 find · Alt+I info · Alt+R repair · Alt+Z wizard · Backspace up · Insert select and move down · Gray + / − / * select group · Ctrl+P default password · F5 refresh · F7 new folder.

## Translating

UI strings in `qml/` are wrapped in `qsTr()`. `i18n/koffer.ts` is the template. To add a language, for example German:

```sh
/usr/lib/qt6/bin/lupdate qml -ts i18n/koffer_de.ts   # create or update
/usr/lib/qt6/bin/linguist i18n/koffer_de.ts          # translate
./install.sh                                       # compiles and installs the .qm
```

Koffer picks the translation for the system locale at startup. Messages produced by the Rust core (status bar totals, error texts) are not translatable yet.

## Development

```sh
cargo test --release          # core tests (7z, zip, tar.gz, tar.zst round trips, passwords, cleanup)
./scripts/ui-selftest.sh      # drives the real UI offscreen; fails on any QML runtime error
./scripts/bench.sh --check    # 200,000-entry archives: times CLI and UI, fails above scripts/bench-limits.txt
./scripts/screenshots.sh      # regenerates docs/screenshots/*.png from the real UI, offscreen, with demo files
KOFFER_FUZZ_ITERS=20000 cargo test --release fuzz   # longer mutation-fuzzing run (CI uses 300)
```

The fuzz tests (`src/core/fuzz.rs`) corrupt real archives and tool output and check that no parser
panics, that extracting a corrupted archive never writes outside the destination, and that path
normalization stays stable. They run on stable Rust; they are not coverage-guided like `cargo fuzz`.

```sh
```

