#!/bin/sh
# Installs Koffer for the current user (no root needed). From the source tree it builds first;
# from an unpacked release tarball it installs the prebuilt ./koffer.
set -e
cd "$(dirname "$0")"
if [ -f Cargo.toml ]; then
    cargo build --release
    KOFFER_BIN=target/release/koffer
else
    KOFFER_BIN=./koffer
fi
# QRAR is now called Koffer: remove the old install so there are not two apps
DATA_OLD="${XDG_DATA_HOME:-$HOME/.local/share}"
rm -f "${XDG_BIN_HOME:-$HOME/.local/bin}/qrar" "$DATA_OLD/applications/org.qrar.QRAR.desktop" \
      "$DATA_OLD/kio/servicemenus/qrar.desktop" "$DATA_OLD/kio/servicemenus/qrar-extract.desktop" \
      "$DATA_OLD/metainfo/org.qrar.QRAR.metainfo.xml"
rm -rf "$DATA_OLD/qrar/translations"
BIN="${XDG_BIN_HOME:-$HOME/.local/bin}"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
install -Dm755 "$KOFFER_BIN" "$BIN/koffer"
install -Dm644 packaging/org.koffer.Koffer.desktop "$DATA/applications/org.koffer.Koffer.desktop"
install -Dm644 packaging/icons/org.koffer.Koffer.svg "$DATA/icons/hicolor/scalable/apps/org.koffer.Koffer.svg"
install -Dm644 packaging/org.koffer.Koffer.metainfo.xml "$DATA/metainfo/org.koffer.Koffer.metainfo.xml"
install -Dm755 packaging/koffer-servicemenu.desktop "$DATA/kio/servicemenus/koffer.desktop"
install -Dm755 packaging/koffer-extract-servicemenu.desktop "$DATA/kio/servicemenus/koffer-extract.desktop"
# compiled translations (i18n/koffer_<locale>.ts -> .qm), if any exist
LRELEASE=$(command -v lrelease6 || command -v lrelease || echo /usr/lib/qt6/bin/lrelease)
for ts in i18n/koffer_*.ts; do
    [ -e "$ts" ] || continue
    mkdir -p "$DATA/koffer/translations"
    "$LRELEASE" -silent "$ts" -qm "$DATA/koffer/translations/$(basename "${ts%.ts}").qm"
done
# shell completions for the command line (bash, fish; zsh needs one line in ~/.zshrc)
install -Dm644 packaging/completions/koffer.bash "$DATA/bash-completion/completions/koffer"
install -Dm644 packaging/completions/koffer.fish "$DATA/fish/vendor_completions.d/koffer.fish"
install -Dm644 packaging/completions/_koffer "$DATA/zsh/site-functions/_koffer"
command -v update-desktop-database >/dev/null && update-desktop-database "$DATA/applications" || true
echo "Installed koffer to $BIN. Make sure $BIN is on your PATH."
echo "zsh users: add 'fpath=($DATA/zsh/site-functions \$fpath)' before 'compinit' in ~/.zshrc for completions."
