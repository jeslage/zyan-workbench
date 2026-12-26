#!/bin/sh
# Builds release/zyan.app, an unsigned release/zyan-<version>-arm64.dmg (ad-hoc signed, so right-click > Open the first time) and
# the matching .zip, which is what the in-app updater downloads.
set -eu

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
"$ROOT/scripts/fetch-ffmpeg.sh"
cargo build --release -p zyan

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' crates/app/Cargo.toml | head -1)"
APP="$ROOT/release/zyan.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/zyan "$APP/Contents/MacOS/zyan"
# ffmpeg.rs looks for `ffmpeg` next to the executable
cp binaries/ffmpeg-aarch64-apple-darwin "$APP/Contents/MacOS/ffmpeg"
cp assets/icon.icns "$APP/Contents/Resources/icon.icns"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>zyan</string>
    <key>CFBundleDisplayName</key><string>zyan</string>
    <key>CFBundleIdentifier</key><string>com.convoyinteractive.zyan</string>
    <key>CFBundleExecutable</key><string>zyan</string>
    <key>CFBundleIconFile</key><string>icon</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$VERSION</string>
    <key>CFBundleVersion</key><string>$VERSION</string>
    <key>LSMinimumSystemVersion</key><string>15.0</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
</dict>
</plist>
PLIST
codesign --force --deep --sign - "$APP"

DMG="$ROOT/release/zyan-$VERSION-arm64.dmg"
STAGE="$(mktemp -d)"
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
rm -f "$DMG"
hdiutil create -quiet -volname zyan -srcfolder "$STAGE" -ov -format UDZO "$DMG"
rm -rf "$STAGE"
ZIP="$ROOT/release/zyan-$VERSION-arm64.zip"
rm -f "$ZIP"
ditto -c -k --keepParent "$APP" "$ZIP"
echo "Built $APP, $DMG and $ZIP"
