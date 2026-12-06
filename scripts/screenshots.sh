#!/bin/sh
# Makes the README / AppStream screenshots: builds a small demo folder, then drives the real UI
# offscreen with `koffer --screenshots DEMO_DIR OUT_DIR`. Output: docs/screenshots/*.png
# Needs 7z, ImageMagick (magick), Qt 6, Kirigami, qqc2-desktop-style and Breeze icons.
# Usage: scripts/screenshots.sh [OUT_DIR]
set -eu
cd "$(dirname "$0")/.."
OUT=$(realpath -m "${1:-docs/screenshots}")
cargo build --release --quiet
DIR=$(mktemp -d "${TMPDIR:-/tmp}/koffer-shots.XXXXXX")
# the demo folder's path is visible in the screenshots, so it gets a short, tidy one
DEMO=/tmp/Demo
if [ -e "$DEMO" ]; then echo "$DEMO exists already; move it away first" >&2; rm -rf "$DIR"; exit 1; fi
trap 'rm -rf "$DIR" "$DEMO"' EXIT
mkdir -p "$DEMO" "$DIR/config" "$DIR/cache" "$DIR/state" "$OUT"

# ---- demo content: neutral, made up on the spot ----
mkdir -p "$DEMO/Photos" "$DEMO/Documents" "$DEMO/Music"
i=0
for name in "Beach at dawn" "Mountain lake" "City lights" "Forest path" "Snowy village" "Harbour"; do
    i=$((i + 1))
    magick -size 1600x1067 "plasma:fractal" -seed "$i" -blur 0x2 -quality 82 "$DEMO/Photos/$name.jpg" 2>/dev/null \
        || magick -size 1600x1067 "gradient:#3daee9-#1d2a3a" -quality 82 "$DEMO/Photos/$name.jpg"
done
cat > "$DEMO/Documents/Meeting notes.md" <<'EOF'
# Planning meeting

- Ship the archive manager preview next week
- Collect feedback on the Extract dialog
- Check the new speed display on slow USB drives
EOF
printf 'Item,Cost\nTrain tickets,84.50\nHotel,312.00\nMuseum,24.00\n' > "$DEMO/Documents/Trip budget.csv"
head -c 380000 /dev/urandom > "$DEMO/Documents/Scanned letter.pdf"
for t in "01 Morning" "02 Rain on the roof" "03 Night drive"; do head -c 4200000 /dev/urandom > "$DEMO/Music/$t.ogg"; done
printf 'Welcome! These files are only here for the screenshots.\n' > "$DEMO/Read me.txt"

# an archive with a small project in it, opened in the second screenshot
P="$DIR/project"
mkdir -p "$P/src/ui" "$P/docs" "$P/assets"
cat > "$P/README.md" <<'EOF'
# Weather Station

A tiny program that reads a temperature sensor and draws a chart of the last 24 hours.

## Build

    cargo build --release

## Run

    weather-station --port /dev/ttyUSB0
EOF
printf '[package]\nname = "weather-station"\nversion = "0.3.0"\nedition = "2021"\n' > "$P/Cargo.toml"
printf 'fn main() {\n    let reading = sensor::read();\n    chart::draw(&reading);\n}\n' > "$P/src/main.rs"
printf 'pub fn read() -> f32 {\n    21.5\n}\n' > "$P/src/sensor.rs"
printf 'pub fn draw(_t: &f32) {}\n' > "$P/src/ui/chart.rs"
printf '# Wiring\n\nConnect the sensor to GPIO 4.\n' > "$P/docs/wiring.md"
magick -size 256x256 "gradient:#f67400-#fdbc4b" "$P/assets/icon.png"
(cd "$P" && 7z a -bso0 -bsp0 -mx=5 "$DEMO/project-backup.7z" README.md Cargo.toml src docs assets)
(cd "$DEMO" && 7z a -bso0 -bsp0 -tzip "Holiday photos.zip" Photos >/dev/null)
(cd "$DEMO" && tar -cf - Documents | zstd -q -o "Documents.tar.zst")

LOG="$DIR/log.txt"
status=0
QT_QPA_PLATFORM=offscreen QT_FORCE_STDERR_LOGGING=1 LANG=en_US.UTF-8 LC_ALL=en_US.UTF-8 \
    XDG_CONFIG_HOME="$DIR/config" XDG_CACHE_HOME="$DIR/cache" XDG_STATE_HOME="$DIR/state" \
    timeout 90 ./target/release/koffer --screenshots "$DEMO" "$OUT" >"$LOG" 2>&1 || status=$?
grep -E 'saved|FAIL|SCREENSHOTS|Error|error' "$LOG" | grep -v portal || true
grep -q 'SCREENSHOTS DONE' "$LOG" || { echo "screenshots failed (exit $status); log:" >&2; grep -v portal "$LOG" | tail -20 >&2; exit 1; }
echo "Screenshots written to $OUT"
