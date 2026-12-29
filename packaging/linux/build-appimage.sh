#!/bin/bash
# Builds dist/game-library-linux-x86_64.AppImage from target/release/game-library.
#   packaging/linux/build-appimage.sh [version]
set -euo pipefail
cd "$(dirname "$0")/../.."

VERSION="${1:-dev}"
APPDIR=target/AppDir
TOOL=target/appimagetool
OUT=dist/game-library-linux-x86_64.AppImage

rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/applications" "$APPDIR/usr/share/icons/hicolor/512x512/apps" dist
cp target/release/game-library "$APPDIR/usr/bin/"
cp packaging/linux/game-library.desktop "$APPDIR/"
cp packaging/linux/game-library.desktop "$APPDIR/usr/share/applications/"
cp assets/icon.png "$APPDIR/game-library.png"
cp assets/icon.png "$APPDIR/usr/share/icons/hicolor/512x512/apps/game-library.png"
ln -s usr/bin/game-library "$APPDIR/AppRun"

if [ ! -x "$TOOL" ]; then
  curl -fsSL -o "$TOOL" https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage
  chmod +x "$TOOL"
fi
APPIMAGE_EXTRACT_AND_RUN=1 ARCH=x86_64 VERSION="$VERSION" "$TOOL" "$APPDIR" "$OUT"
echo "✓ $OUT"
