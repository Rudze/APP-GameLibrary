#!/bin/bash
# Builds "Game Library.app" (macOS), signs it ad hoc and installs it.
#   ./build.sh               → build + install in /Applications + launch
#   ./build.sh --no-install  → build only (bundle in ~/Library/Caches/GameLibrary-build)
set -euo pipefail
cd "$(dirname "$0")"
[ -f "$HOME/.cargo/env" ] && source "$HOME/.cargo/env"
# SDL3 is compiled from source: needs cmake (ex: pip install cmake).
export PATH="$HOME/.local/bin:$PATH"
export CMAKE_POLICY_VERSION_MINIMUM=3.5

APP_NAME="Game Library"
BIN=game-library
# Bundle assembled outside Documents: iCloud sync adds Finder attributes that codesign refuses.
STAGE="$HOME/Library/Caches/GameLibrary-build"
APP="$STAGE/$APP_NAME.app"
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

echo "▸ Build (release) $VERSION"
cargo build --release

echo "▸ Bundle"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "target/release/$BIN" "$APP/Contents/MacOS/$BIN"
cp assets/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
cat > "$APP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>$APP_NAME</string>
  <key>CFBundleDisplayName</key><string>$APP_NAME</string>
  <key>CFBundleIdentifier</key><string>com.rudze.gamelibrary</string>
  <key>CFBundleExecutable</key><string>$BIN</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.games</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
EOF
xattr -cr "$APP"
codesign --force --deep --sign - "$APP"

if [ "${1:-}" = "--no-install" ]; then
  echo "✓ $APP"
  exit 0
fi

echo "▸ Install"
pkill -x "$BIN" 2>/dev/null || true
rm -rf "/Applications/$APP_NAME.app"
cp -R "$APP" "/Applications/"
open "/Applications/$APP_NAME.app"
echo "✓ /Applications/$APP_NAME.app"
