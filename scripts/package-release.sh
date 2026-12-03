#!/bin/sh
# Packs target/release/koffer with its desktop files, icon, completions and installer into
# dist/koffer-<version>-x86_64-linux.tar.zst (+ .sha256). Run after `cargo build --release`.
set -eu
cd "$(dirname "$0")/.."
v=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
name="koffer-$v-x86_64-linux"
rm -rf "dist/$name" "dist/$name.tar.zst" "dist/$name.tar.zst.sha256"
mkdir -p "dist/$name"
cp target/release/koffer install.sh uninstall.sh README.md CHANGELOG.md "dist/$name/"
cp -r packaging docs "dist/$name/"
if [ -d i18n ]; then cp -r i18n "dist/$name/"; fi
(cd dist && tar --zstd -cf "$name.tar.zst" "$name" && sha256sum "$name.tar.zst" > "$name.tar.zst.sha256")
rm -rf "dist/$name"
echo "dist/$name.tar.zst"
