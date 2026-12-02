#!/bin/sh
# Builds QRAR and installs it for the current user (no root needed).
set -e
cd "$(dirname "$0")"
cargo build --release
BIN="${XDG_BIN_HOME:-$HOME/.local/bin}"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
install -Dm755 target/release/qrar "$BIN/qrar"
install -Dm644 packaging/org.qrar.QRAR.desktop "$DATA/applications/org.qrar.QRAR.desktop"
install -Dm755 packaging/qrar-servicemenu.desktop "$DATA/kio/servicemenus/qrar.desktop"
install -Dm755 packaging/qrar-extract-servicemenu.desktop "$DATA/kio/servicemenus/qrar-extract.desktop"
command -v update-desktop-database >/dev/null && update-desktop-database "$DATA/applications" || true
echo "Installed qrar to $BIN. Make sure $BIN is on your PATH."
