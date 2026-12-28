<div align="center">

<img src="packaging/icons/org.koffer.Koffer.svg" width="112" alt="Koffer icon">

# Koffer

**The archive manager for KDE Plasma that feels like the classic ones, written in Rust.**

Big toolbar buttons, familiar dialogs, right-click in Dolphin, and no proprietary `rar` tool.

[![Release](https://img.shields.io/github/v/release/Tupsy-Rex/Koffer)](https://github.com/Tupsy-Rex/Koffer/releases/latest)
[![CI](https://github.com/Tupsy-Rex/Koffer/actions/workflows/ci.yml/badge.svg)](https://github.com/Tupsy-Rex/Koffer/actions/workflows/ci.yml)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)](LICENSE)

[**Download**](#download) · [Features](#what-it-does) · [Formats](#formats) · [User guide](docs/user-guide.md) · [Build](#build-from-source) · [Roadmap](ROADMAP.md)

<img src="docs/screenshots/main.png" alt="Koffer browsing a folder, with the Photos folder opened and selected">

</div>

## Download

Get it from the [**latest release**](https://github.com/Tupsy-Rex/Koffer/releases/latest) (x86-64 Linux).

| Package | How | Updates | Dolphin menu |
|---|---|---|---|
| **AppImage** | `chmod +x Koffer-*.AppImage`, then run it | Delta updates with [Gear Lever](https://github.com/mijorus/gearlever) or [AppImageUpdate](https://github.com/AppImageCommunity/AppImageUpdate) | no |
| **Flatpak** | `flatpak install --user Koffer-*.flatpak` | install the newer file over it | no |
| **From source** | `./install.sh` ([steps](#build-from-source)) | `git pull` and run it again | **yes** |

The AppImage needs glibc 2.41 or newer (a distribution from 2025 or later).

## What it does

### Feels familiar
- **One toolbar for the common jobs:** Add, Extract To, Test, View, Delete, Find, Wizard, Info, Repair.
- **Archives open like folders.** Archives inside archives too.
- **Dialogs you already know:** format, compression level, password, volumes, update mode, overwrite choices.
- **Keyboard first:** almost everything has a [shortcut](#keyboard).

### Fits into Plasma
- **Dolphin right-click:** Add to archive…, Add to .7z / .zip, Extract Here (smart), Extract to subfolder.
- **Progress in the system tray**, with speed, time left, Pause and Cancel.
- **Drag and drop** to and from Dolphin, KWallet passwords, desktop notifications.
- **Native on Wayland**, with an optional frosted-glass window.

### Does the thinking
- **Goal instead of settings:** pick *Fastest*, *Balanced* or *Smallest* and Koffer looks at your files and chooses.
- **Instant previews** of files inside tar archives.
- **Edit in place:** change a file opened from an archive and Koffer offers to save it back.
- **Undo** the last change to an archive.

### Keeps you safe
Before extracting, Koffer checks for decompression bombs, paths that try to leave the destination
folder, launchers posing as documents, and too little free space. It asks first; **No** writes nothing.

### And more
Search inside archives (with regular expressions) · compare an archive with a folder · convert
between formats · CRC32, SHA-256 and BLAKE3 checksums · PAR2 recovery files · self-extracting
`.sh` archives · tabs, thumbnails, preview pane · a job queue.

<div align="center">

| Inside an archive | Creating one | Extracting |
|:---:|:---:|:---:|
| <img src="docs/screenshots/archive.png" alt="Inside a 7z archive with a file previewed" width="300"> | <img src="docs/screenshots/add.png" alt="Add to archive dialog" width="300"> | <img src="docs/screenshots/extract.png" alt="Extraction dialog" width="300"> |

<img src="docs/screenshots/icons.png" alt="Photos inside a ZIP shown as thumbnails">

</div>

## Formats

| Format | Open, extract, test | Create and change |
|---|---|---|
| **7z, ZIP** | yes | yes |
| **TAR, TAR.GZ, TAR.BZ2, TAR.XZ, TAR.ZST** | yes | yes |
| **RAR** | yes | **create new archives only** (solid, password, hidden file names) |
| **SFX (.sh)** | | create |
| **ISO, CAB, WIM, CPIO, ARJ, LZH, DEB, RPM, MSI, disk images…** | yes, read-only | no |
| **FreeArc** (including several repack codecs) | yes, read-only | no |

## Rawr: RAR without the `rar` tool

Koffer creates RAR5 archives with [**Rawr**](rawr/), a clean-room writer in Rust that lives in this
repository. It was built from the public format description and black-box testing, without
reading UnRAR or WinRAR source ([the log](rawr/DESIGN/CLEANROOM.md)).

- Skips the hard work on data that will not shrink (music, video, archives).
- Uses your CPU's CRC and vector instructions when it has them.
- Output is tested against 7-Zip and libarchive.

**Good to know:** Rawr reads each file into memory before compressing it, so a single file that is
a large part of your RAM is a bad fit for RAR. Use 7z for those. It cannot change existing RAR
archives. Koffer does not offer recovery records or split volumes for RAR.

## Command line

```sh
koffer a backup.7z ~/Documents        # add files; the extension picks the format
koffer x photos.zip ~/Pictures        # extract
koffer l --json archive.tar.zst       # list
koffer t archive.rar                  # test
koffer d archive.zip old/notes.txt    # delete entries
```

`koffer --help` lists every option. Exit codes: 0 ok, 1 problems found, 2 failure, 3 cancelled.

## Keyboard

| Keys | Action | Keys | Action |
|---|---|---|---|
| Alt+A | Add | Alt+E | Extract to… |
| Alt+W | Extract without asking | Alt+H | Extract here, smart |
| Alt+T | Test | Alt+V | View |
| F3 | Find | Alt+I | Info |
| F2 | Rename | Del | Delete |
| Ctrl+T | New tab | F9 | Preview pane |
| Backspace | Up | Ctrl+Z | Undo |

## Build from source

On Arch Linux:

```sh
sudo pacman -S --needed git rust pkgconf qt6-base qt6-declarative qt6-tools \
    kirigami qqc2-desktop-style kwindowsystem kdeclarative 7zip
git clone https://github.com/Tupsy-Rex/Koffer.git
cd Koffer
./install.sh
```

It installs to `~/.local`, with the Dolphin menu and shell completions. `./uninstall.sh` removes it.
On other distributions, install the same Qt 6 and KDE Frameworks 6 packages. `par2cmdline` is optional.

## Development

```sh
cargo test --release          # core tests, including mutation fuzzing
(cd rawr && cargo test)       # the RAR writer
./scripts/ui-selftest.sh      # drives the real UI offscreen
./scripts/bench.sh --check    # 200,000-entry archives, fails on big slowdowns
./scripts/screenshots.sh      # regenerates the pictures above (needs ImageMagick)
```

Run from the source tree with `cargo run --release -- [path]`.

**How it is put together:** the app is Rust and QML, using [cxx-qt](https://github.com/KDAB/cxx-qt)
for Qt. tar formats are handled in Rust; 7z, ZIP writing and most read-only formats use the 7-Zip
program, run separately.

## Translating

Strings are in `qml/`, the template is `i18n/koffer.ts`. For German, for example:

```sh
/usr/lib/qt6/bin/lupdate qml -ts i18n/koffer_de.ts
/usr/lib/qt6/bin/linguist i18n/koffer_de.ts
./install.sh
```

Status-bar totals and error messages are not translatable yet.

## License

Koffer is [GPL-3.0-or-later](LICENSE). Rawr is MIT or Apache-2.0, your choice.

The AppImage and Flatpak also carry **7-Zip** (LGPL; its RAR decoder has the unRAR restriction)
and **par2cmdline** (GPL), which Koffer runs as separate programs.
