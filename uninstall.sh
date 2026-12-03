#!/bin/sh
BIN="${XDG_BIN_HOME:-$HOME/.local/bin}"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
rm -f "$BIN/koffer" "$DATA/applications/org.koffer.Koffer.desktop" "$DATA/metainfo/org.koffer.Koffer.metainfo.xml" "$DATA/icons/hicolor/scalable/apps/org.koffer.Koffer.svg" "$DATA/kio/servicemenus/koffer.desktop" "$DATA/kio/servicemenus/koffer-extract.desktop"
rm -rf "$DATA/koffer/translations"
rm -f "$DATA/bash-completion/completions/koffer" "$DATA/fish/vendor_completions.d/koffer.fish" "$DATA/zsh/site-functions/_koffer"
echo "Koffer removed."
