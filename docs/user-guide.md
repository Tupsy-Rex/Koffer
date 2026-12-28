# Koffer user guide

Koffer is an archive manager: it browses folders and archives in one file list, and puts the
common jobs on the toolbar. This guide covers the essentials; hover over any toolbar button to
see its shortcut.

## Getting around

- **Open an archive** by double-clicking it, dropping it on the window, or with **Ctrl+O**.
  Archives inside archives open the same way.
- **Look inside almost anything:** disk images (ISO, IMG, DMG, VHD, VMDK, QCOW2), installers and
  packages (MSI, DEB, RPM, APK, AppX) open like archives. Programs, Office documents, EPUBs,
  comics and AppImages still open in their own app on double-click; use **Open inside
  (Ctrl+PgDn)** or the arrow in the Details view to see what they are made of. These are
  read-only.
- **Go up** with **Backspace**, the **Up** button, or by double-clicking **..**.
- **Back and forward** through the folders and archives you visited with **Alt+Left** /
  **Alt+Right**, the arrow buttons left of the path bar, or the mouse's side buttons. Each tab
  keeps its own history.
- **Menus** are behind the menu button at the right end of the toolbar. **Ctrl+M** (or Settings)
  switches to a classic menu bar instead.
- **The Wizard (Alt+Z)** walks through unpacking, creating or adding to an archive: type the
  paths or pick them with **Browse**; it starts from the files you selected.
- **Type a path** in the path bar and press Enter. Paths inside archives work too, for example
  `~/Downloads/photos.zip/2024`.
- **Filter** the list with the box next to the path bar (or press **/**). Plain text matches
  anywhere in a name; `*` and `?` are wildcards. **Esc** clears it.
- **Tabs:** **Ctrl+T** opens a new tab, **Ctrl+W** closes it, **Ctrl+Tab** switches.
- **Views:** **Ctrl+1** Details, **Ctrl+2** List, **Ctrl+3** Icons. **F9** shows a preview pane.

Select files with a click, **Ctrl**+click and **Shift**+click, or **Insert** to select and move
down. **Gray +**, **Gray −** and **Gray \*** select, deselect and invert by mask.

## Extracting

- **Extract To (Alt+E)** asks where to extract and what to do with existing files.
- **Extract without confirmation (Alt+W)** uses your saved settings.
- **Extract here, smart (Alt+H)** puts a single top-level item next to the archive, and gives
  archives with several items their own folder, so files never spill out loose.

Before writing anything, Koffer checks for signs of a dangerous archive: a decompression bomb,
paths that try to leave the destination folder, or desktop launchers posing as documents. It
asks before continuing; answering **No** writes nothing at all. It also checks free space first.

In Dolphin, right-click an archive and use the **Koffer** submenu.

**Game repacks (FreeArc).** The `.bin` parts of repacks such as FitGirl's are FreeArc archives;
Koffer opens them and shows every file. It extracts parts packed with srep, msc (game audio),
bcm, delta, dispack, lollypop, LZMA or nothing at all, using its own decoders, without running
anything from the repack. Lollypop support is new and partial: parts that use its record coders
for structured data stop with a message saying so.
Before extracting, it checks each part against the MD5 list in the repack's `MD5` folder: a part
that does not match is an unfinished or damaged download, so let your torrent program recheck it.
Some methods (lolz, magic2, xt) were never published, so no program other than the
repack's own installer can unpack them; Koffer names them and leaves those files out.

## Creating archives

Select files and press **Add (Alt+A)**. In the dialog you choose:

- the **format**: 7Z, ZIP, TAR (with GZ, BZ2, XZ or ZST), or **SFX (.sh)**, a self-extracting
  archive that runs on any Linux system with `sh` and `tar`; and new RAR archives (built-in writer).
- the **compression method**, dictionary size, solid mode and volume size;
- a **password** (and encrypted file names for 7Z);
- a **profile**: saved presets such as *Backup* or *Send by mail*. **Save as…** stores your own.

Adding to an archive you have open puts the files in the folder you are looking at.

## Working inside an archive

- **View (Alt+V)** shows a file as text, hex or image; double-click opens it in its usual app.
  If you edit it there, Koffer offers to put the changes back into the archive.
- **Delete**, **Rename (F2)** and **Add archive comment (Alt+M)** change the archive.
- **Undo (Ctrl+Z)** puts the archive back as it was before the last change. It refuses if the
  archive was changed again afterwards, so newer work is never lost.
- **Test (Alt+T)** checks the selected files, or the whole archive when nothing is selected.
- **Info (Alt+I)** shows size, ratio, method, encryption and other details.

## Tools

- **Find (F3)** searches names and, optionally, text inside files and inside archives, with
  regular expressions if you like.
- **Calculate checksums (Alt+K)** shows CRC32, SHA-256 and BLAKE3 and saves manifests that
  `sha256sum -c` and `b3sum -c` can check. **Verify checksum file** checks one.
- **Compare with folder / archive** lists files that were added, removed or changed.
- **Convert archives (Alt+Q)** re-packs into another format. Originals go to the trash only if
  you ask, and only after the new archive has been tested.
- **Protect with recovery files (PAR2)** lets **Repair** fix damaged archives later (needs
  `par2cmdline`).
- **Join volumes** joins `name.001`, `name.002`, … into one file. Opening any part of a split
  archive opens the whole set.
- **Jobs (Ctrl+J)**: long jobs run in the background and wait their turn; you can keep browsing.

## Command line

`koffer` also works without a window:

```
koffer a backup.7z ~/Documents        add files (format from the extension)
koffer x photos.zip ~/Pictures        extract (-y overwrite, -n skip, -r rename)
koffer l --json archive.tar.zst       list
koffer t archive.zip                  test
koffer d archive.zip old/notes.txt    delete entries
```

`-p PASSWORD` gives a password; otherwise you are asked in the terminal. Exit codes: 0 ok,
1 problems found, 2 failure, 3 cancelled. `koffer --help` lists everything.

## Settings and files

**Options → Settings** holds defaults for new archives, extraction and the interface:
notifications, tray progress, KWallet passwords, safety checks, backups, session restore and the
frosted window.

Koffer keeps its files here:

| What | Where |
|---|---|
| Settings | `~/.config/koffer/settings.json` |
| Job log (**Help → Show log**) | `~/.local/state/koffer/koffer.log` |
| Undo copy of the last changed archive | `~/.cache/koffer/undo/` |

If something goes wrong, **Help → Show log** shows what happened, including the messages of
the tools Koffer used.
