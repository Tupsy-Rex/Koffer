#!/bin/sh
BIN="${XDG_BIN_HOME:-$HOME/.local/bin}"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
rm -f "$BIN/qrar" "$DATA/applications/org.qrar.QRAR.desktop" "$DATA/metainfo/org.qrar.QRAR.metainfo.xml" "$DATA/kio/servicemenus/qrar.desktop" "$DATA/kio/servicemenus/qrar-extract.desktop"
rm -rf "$DATA/qrar/translations"
echo "QRAR removed."
