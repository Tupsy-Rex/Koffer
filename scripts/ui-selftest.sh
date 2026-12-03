#!/bin/sh
# Drives the real QML UI offscreen via `koffer --selftest DIR`: browsing, selection, opening an
# archive, every dialog, and extract/add/test jobs. Fails on any QML runtime error.
# Needs 7z, Qt 6, Kirigami and qqc2-desktop-style. Uses throwaway config/cache folders.
set -eu
cd "$(dirname "$0")/.."
cargo build --release --quiet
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
LOG="$DIR/log.txt"
status=0
QT_QPA_PLATFORM=offscreen QT_FORCE_STDERR_LOGGING=1 XDG_CONFIG_HOME="$DIR/config" XDG_CACHE_HOME="$DIR/cache" XDG_STATE_HOME="$DIR/state" \
    timeout 90 ./target/release/koffer --selftest "$DIR" >"$LOG" 2>&1 || status=$?
grep -v 'portal' "$LOG" || true
if grep -E 'TypeError|ReferenceError|Unable to assign|is not defined|Cannot read property|Required property|Binding loop' "$LOG" >/dev/null; then
    echo "QML runtime errors found" >&2
    exit 1
fi
grep -q 'SELFTEST PASS' "$LOG" || { echo "self-test did not pass (exit $status)" >&2; exit 1; }
[ "$status" -eq 0 ] || { echo "koffer exited with $status" >&2; exit 1; }
echo "UI self-test passed"
