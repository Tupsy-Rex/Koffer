#!/bin/sh
# Drives the real QML UI offscreen via `koffer --selftest DIR`: browsing, selection, opening an
# archive, every dialog, and extract/add/test jobs. Fails on any QML runtime error.
# Needs 7z, Qt 6, Kirigami and qqc2-desktop-style. Uses throwaway config/cache folders.
set -eu
# dragging out of archives is a D-Bus round trip: give headless runs (CI) a session bus of their own
if [ -z "${DBUS_SESSION_BUS_ADDRESS:-}" ] && [ -z "${KOFFER_SELFTEST_BUS:-}" ] && command -v dbus-run-session >/dev/null; then
    KOFFER_SELFTEST_BUS=1 exec dbus-run-session -- "$0" "$@"
fi
cd "$(dirname "$0")/.."
# KOFFER_BIN tests an already built binary or package instead
if [ -z "${KOFFER_BIN:-}" ]; then
    cargo build --release --quiet
    KOFFER_BIN=./target/release/koffer
fi
DIR=$(mktemp -d "${TMPDIR:-/tmp}/koffer-selftest.XXXXXX")
trap 'rm -rf "$DIR"' EXIT
mkdir -p "$DIR/docs/sub" "$DIR/config" "$DIR/cache"
printf 'hello\n' > "$DIR/docs/readme.txt"
printf 'world\n' > "$DIR/docs/sub/notes.md"
head -c 4096 /dev/zero > "$DIR/docs/data.bin"
(cd "$DIR" && 7z a -bso0 -bsp0 demo.7z docs)
# an archive the safety check must stop: a desktop launcher disguised as a PDF
mkdir -p "$DIR/riskysrc"
printf '[Desktop Entry]\nType=Application\nExec=true\n' > "$DIR/riskysrc/Invoice.pdf.desktop"
(cd "$DIR/riskysrc" && 7z a -bso0 -bsp0 ../risky.zip Invoice.pdf.desktop)
rm -rf "$DIR/riskysrc"
# a document that is a ZIP inside, for "Open inside" (Ctrl+PgDn)
python3 -c 'import sys, zipfile; z = zipfile.ZipFile(sys.argv[1], "w"); z.writestr("mimetype", "application/vnd.oasis.opendocument.text"); z.writestr("content.xml", "<doc/>"); z.close()' "$DIR/report.odt"
# pictures for the thumbnails of the Icons view: a PNG in a folder and the same one in a ZIP
mkdir -p "$DIR/pics"
python3 -c 'import sys, zlib, struct
def chunk(t, d): return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
w, h = 40, 30
raw = b"".join(b"\0" + b"".join(bytes([x * 6 % 256, y * 8 % 256, 160]) for x in range(w)) for y in range(h))
png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")
open(sys.argv[1], "wb").write(png)' "$DIR/pics/dot.png"
(cd "$DIR/pics" && 7z a -bso0 -bsp0 -tzip ../pics.zip dot.png)
LOG="$DIR/log.txt"
status=0
# no display variables: the run must not touch the desktop's clipboard
env -u WAYLAND_DISPLAY -u DISPLAY QT_QPA_PLATFORM=offscreen QT_FORCE_STDERR_LOGGING=1 XDG_CONFIG_HOME="$DIR/config" XDG_CACHE_HOME="$DIR/cache" XDG_STATE_HOME="$DIR/state" \
    timeout 90 "$KOFFER_BIN" --selftest "$DIR" >"$LOG" 2>&1 || status=$?
grep -v 'portal' "$LOG" || true
# a plugin that could not be loaded means a package is missing libraries
if [ -n "${KOFFER_PACKAGE:-}" ] && grep -E 'Failed to find a Kirigami platform plugin|Could not find any platform plugin' "$LOG" >/dev/null; then
    echo "KDE plugin missing from the package" >&2
    exit 1
fi
# errors inside KDE's own style files (older releases log some) are not ours
if grep -v '^qrc:/qt/qml/org/kde/desktop/' "$LOG" | grep -E 'TypeError|ReferenceError|Unable to assign|is not defined|Cannot read property|Required property|Binding loop' >/dev/null; then
    echo "QML runtime errors found" >&2
    exit 1
fi
grep -q 'SELFTEST PASS' "$LOG" || { echo "self-test did not pass (exit $status)" >&2; exit 1; }
[ "$status" -eq 0 ] || { echo "koffer exited with $status" >&2; exit 1; }
# the folder dragged out of demo.7z/docs was dropped on $DIR
[ "$(cat "$DIR/sub/notes.md" 2>/dev/null)" = world ] || { echo "drag-out drop did not extract sub/notes.md" >&2; exit 1; }
# session restore round trip: a saved session with a folder tab and an archive tab is reopened
# on a plain launch, and saved back unchanged when the app quits normally
mkdir -p "$DIR/rconf/koffer"
printf '{"restoreSession": true, "session": ["%s", "%s/demo.7z"], "sessionActive": 1}' "$DIR" "$DIR" > "$DIR/rconf/koffer/settings.json"
QT_QPA_PLATFORM=offscreen KOFFER_EXIT_AFTER_MS=4000 XDG_CONFIG_HOME="$DIR/rconf" XDG_CACHE_HOME="$DIR/cache" XDG_STATE_HOME="$DIR/state" \
    timeout 60 "$KOFFER_BIN" >/dev/null 2>&1 || true
python3 - "$DIR" <<'PY' || exit 1
import json, sys
d = sys.argv[1]
s = json.load(open(f"{d}/rconf/koffer/settings.json"))
want = [d, f"{d}/demo.7z"]
if s.get("session") != want or s.get("sessionActive") != 1:
    sys.exit(f"session restore round trip failed: {s.get('session')} active {s.get('sessionActive')}")
print("session restore round trip ok")
PY
# RAR round trip through the binary under test: it must write RAR and read it back (a package
# whose 7-Zip lacks the RAR decoder fails here)
mkdir -p "$DIR/rar/in" "$DIR/rar/out"
cp qml/*.qml "$DIR/rar/in/"
(cd "$DIR/rar" && run=$KOFFER_BIN && case $run in ./*) run="$OLDPWD/${run#./}" ;; esac &&
    "$run" a -q t.rar in && "$run" t t.rar >/dev/null && "$run" x -q -y t.rar out) || { echo "RAR round trip failed" >&2; exit 1; }
diff -r "$DIR/rar/in" "$DIR/rar/out/in" >/dev/null || { echo "RAR round trip: files differ" >&2; exit 1; }
echo "rar round trip ok"
echo "UI self-test passed"
