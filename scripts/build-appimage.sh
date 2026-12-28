#!/bin/sh
# Builds dist/Koffer-<version>-x86_64.AppImage (+ .zsync for delta updates) from
# target/release/koffer. Meant for Debian 13 (see .github/workflows/release.yml): the older the
# build system, the more distributions the AppImage runs on. Needs linuxdeploy and its qt
# plugin on PATH, plus a C++ compiler, git, par2 and zsync.
set -eu
cd "$(dirname "$0")/.."
v=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
APPDIR="$PWD/dist/AppDir"
rm -rf "$APPDIR" dist/Koffer-*.AppImage dist/Koffer-*.zsync
mkdir -p "$APPDIR/usr/bin" "$APPDIR/apprun-hooks"

# Koffer runs 7-Zip and par2 as programs. 7-Zip is built from the same source as in the Flatpak:
# Debian's package has the RAR decoder removed.
SEVEN="$PWD/dist/7zip"
rm -rf "$SEVEN"
git -c advice.detachedHead=false clone -q --depth 1 --branch 26.06 https://github.com/ip7z/7zip.git "$SEVEN"
[ "$(git -C "$SEVEN" rev-parse HEAD)" = d3296e39e1f1f92c7b41c0c3848e65640428d42d ] || { echo "unexpected 7-Zip source" >&2; exit 1; }
make -C "$SEVEN/CPP/7zip/Bundles/Alone2" -f makefile.gcc -j"$(nproc)" CFLAGS_WARN_WALL=-Wall >/dev/null
cp "$SEVEN/CPP/7zip/Bundles/Alone2/_o/7zz" "$APPDIR/usr/bin/7z"
cp "$(command -v par2)" "$APPDIR/usr/bin/par2"
# KDE plugins Qt loads at run time: the desktop style's colours and the window system
QTPLUGINS=$("${QMAKE:-/usr/lib/qt6/bin/qmake}" -query QT_INSTALL_PLUGINS)
mkdir -p "$APPDIR/usr/plugins/kf6"
cp -r "$QTPLUGINS/kf6/kirigami" "$QTPLUGINS/kf6/kwindowsystem" "$APPDIR/usr/plugins/kf6/"
echo 'export PATH="$APPDIR/usr/bin:$PATH"' > "$APPDIR/apprun-hooks/koffer-path.sh"
# licenses of the bundled programs and of Koffer
install -Dm644 "$SEVEN/DOC/License.txt" "$SEVEN/DOC/unRarLicense.txt" -t "$APPDIR/usr/share/doc/7zip/"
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
# linuxdeploy does not look into subfolders: name every plugin so its libraries come along
set --
for so in $(find "$APPDIR/usr/plugins/kf6" -name '*.so'); do set -- "$@" --deploy-deps-only "$so"; done
(cd dist && linuxdeploy --appdir "$APPDIR" "$@" --plugin qt --output appimage \
    --executable ../target/release/koffer \
    --desktop-file ../packaging/org.koffer.Koffer.desktop \
    --icon-file ../packaging/icons/org.koffer.Koffer.svg)
rm -rf "$APPDIR" "$SCAN" "$SEVEN"
ls -l dist/Koffer-*
