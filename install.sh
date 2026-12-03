#!/bin/sh
# Builds QRAR and installs it for the current user (no root needed).
set -e
cd "$(dirname "$0")"
cargo build --release
BIN="${XDG_BIN_HOME:-$HOME/.local/bin}"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
install -Dm755 target/release/qrar "$BIN/qrar"
install -Dm644 packaging/org.qrar.QRAR.desktop "$DATA/applications/org.qrar.QRAR.desktop"
install -Dm644 packaging/org.qrar.QRAR.metainfo.xml "$DATA/metainfo/org.qrar.QRAR.metainfo.xml"
install -Dm755 packaging/qrar-servicemenu.desktop "$DATA/kio/servicemenus/qrar.desktop"
install -Dm755 packaging/qrar-extract-servicemenu.desktop "$DATA/kio/servicemenus/qrar-extract.desktop"
# compiled translations (i18n/qrar_<locale>.ts -> .qm), if any exist
LRELEASE=$(command -v lrelease6 || command -v lrelease || echo /usr/lib/qt6/bin/lrelease)
for ts in i18n/qrar_*.ts; do
    [ -e "$ts" ] || continue
    mkdir -p "$DATA/qrar/translations"
    "$LRELEASE" -silent "$ts" -qm "$DATA/qrar/translations/$(basename "${ts%.ts}").qm"
done
command -v update-desktop-database >/dev/null && update-desktop-database "$DATA/applications" || true
echo "Installed qrar to $BIN. Make sure $BIN is on your PATH."
