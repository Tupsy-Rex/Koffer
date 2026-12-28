#!/bin/sh
# Builds dist/Koffer-<version>-x86_64.AppImage (+ .zsync for delta updates) from
# target/release/koffer. Meant for Debian 13 (see .github/workflows/release.yml): the older the
# build system, the more distributions the AppImage runs on. Needs linuxdeploy and its qt
# plugin on PATH, plus 7zip, par2 and zsync.
set -eu
cd "$(dirname "$0")/.."
v=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
APPDIR="$PWD/dist/AppDir"
rm -rf "$APPDIR" dist/Koffer-*.AppImage dist/Koffer-*.zsync
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/lib/7zip" "$APPDIR/apprun-hooks"

# Koffer runs 7-Zip and par2 as programs; 7z looks for 7z.so next to itself
cp /usr/lib/7zip/7z /usr/lib/7zip/7z.so "$APPDIR/usr/lib/7zip/"
printf '#!/bin/sh\nexec "$(dirname "$(readlink -f "$0")")/../lib/7zip/7z" "$@"\n' > "$APPDIR/usr/bin/7z"
chmod 755 "$APPDIR/usr/bin/7z"
cp "$(command -v par2)" "$APPDIR/usr/bin/par2"
echo 'export PATH="$APPDIR/usr/bin:$PATH"' > "$APPDIR/apprun-hooks/koffer-path.sh"
# licenses of the bundled programs and of Koffer
install -Dm644 /usr/share/doc/7zip/copyright "$APPDIR/usr/share/doc/7zip/copyright"
install -Dm644 /usr/share/doc/par2/copyright "$APPDIR/usr/share/doc/par2/copyright"
install -Dm644 LICENSE "$APPDIR/usr/share/doc/koffer/LICENSE"
install -Dm644 packaging/org.koffer.Koffer.metainfo.xml -t "$APPDIR/usr/share/metainfo/"

export QMAKE="${QMAKE:-/usr/lib/qt6/bin/qmake}"
# the KDE style is picked at run time and QtTest drives the self-test: no .qml file in qml/
# imports them in a way the plugin sees, so list both
SCAN="$PWD/dist/qmlscan"
rm -rf "$SCAN" && mkdir -p "$SCAN" && cp qml/*.qml "$SCAN/"
printf 'import QtQuick\nimport org.kde.desktop\nimport QtTest\nItem {}\n' > "$SCAN/StyleImport.qml"
export QML_SOURCES_PATHS="$SCAN"
export EXTRA_PLATFORM_PLUGINS="libqwayland-generic.so;libqwayland-egl.so;libqoffscreen.so"
export EXTRA_QT_MODULES="waylandcompositor;svg"
# read by AppImageUpdate, Gear Lever and friends
export LDAI_UPDATE_INFORMATION="gh-releases-zsync|Tupsy-Rex|Koffer|latest|Koffer-*-x86_64.AppImage.zsync"
export LDAI_OUTPUT="Koffer-$v-x86_64.AppImage"
(cd dist && linuxdeploy --appdir "$APPDIR" --plugin qt --output appimage \
    --executable ../target/release/koffer \
    --desktop-file ../packaging/org.koffer.Koffer.desktop \
    --icon-file ../packaging/icons/org.koffer.Koffer.svg)
rm -rf "$APPDIR" "$SCAN"
ls -l dist/Koffer-*
