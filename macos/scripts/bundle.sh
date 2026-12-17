#!/bin/bash
# Build Resource Monitor.app (universal: Apple silicon + Intel) and, with --dmg, the DMG.
#   scripts/bundle.sh [--dmg] [--skip-build]
# Output: macos/build/Resource Monitor.app, macos/build/ResourceMonitor-mac.dmg,
#         macos/build/ResourceMonitor-mac.zip (what the in-app updater downloads).
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT="$(cd .. && pwd)"
DMG=0; BUILD=1
for a in "$@"; do
  case "$a" in
    --dmg) DMG=1 ;;
    --skip-build) BUILD=0 ;;
  esac
done

# One version for both apps: Cargo.toml's.
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -1)"
[ -n "$VERSION" ] || { echo "no version in Cargo.toml"; exit 1; }
BUILD_NUM="$(git -C "$ROOT" rev-list --count HEAD 2>/dev/null || echo 1)"

if [ $BUILD = 1 ]; then
  swift build -c release --arch arm64 --arch x86_64
fi
BIN=".build/apple/Products/Release/ResourceMonitor"
[ -f "$BIN" ] || BIN=".build/release/ResourceMonitor"

OUT="build"; APP="$OUT/Resource Monitor.app"
rm -rf "$APP"; mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources/Fonts"
cp "$BIN" "$APP/Contents/MacOS/ResourceMonitor"
strip -x "$APP/Contents/MacOS/ResourceMonitor" 2>/dev/null || true

# Bundled fonts: the same families the Windows looks use (OFL; licences ship alongside).
cp "$ROOT"/res/fonts/*.ttf "$ROOT"/res/fonts/OFL-*.txt "$APP/Contents/Resources/Fonts/"
cp "$ROOT"/res/gods-eye/gods-eye-view.html "$APP/Contents/Resources/"

# Metal shaders, compiled to a library when the toolchain has the Metal compiler,
# else shipped as source and compiled at first use.
if ls Sources/ResourceMonitor/Shaders/*.metal >/dev/null 2>&1; then
  if xcrun -f metal >/dev/null 2>&1; then
    mkdir -p "$OUT/metal"
    for f in Sources/ResourceMonitor/Shaders/*.metal; do
      xcrun metal -O3 -mmacosx-version-min=13.0 -c "$f" -o "$OUT/metal/$(basename "$f" .metal).air"
    done
    xcrun metallib "$OUT"/metal/*.air -o "$APP/Contents/Resources/default.metallib"
  else
    cat Sources/ResourceMonitor/Shaders/*.metal > "$APP/Contents/Resources/Shaders.metal"
  fi
fi

# App icon from the brand logo (dark variant), every size macOS asks for.
ICONSET="$OUT/AppIcon.iconset"; rm -rf "$ICONSET"; mkdir -p "$ICONSET"
SRC="$ROOT/docs/brand/logo-dark-1024.png"
for s in 16 32 128 256 512; do
  sips -z $s $s "$SRC" --out "$ICONSET/icon_${s}x${s}.png" >/dev/null
  d=$((s*2)); sips -z $d $d "$SRC" --out "$ICONSET/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/AppIcon.icns"

sed -e "s/__VERSION__/$VERSION/g" -e "s/__BUILD__/$BUILD_NUM/g" Resources/Info.plist > "$APP/Contents/Info.plist"
printf 'APPL????' > "$APP/Contents/PkgInfo"

# Ad-hoc signature (Apple silicon refuses unsigned code). A Developer ID identity in
# MAC_SIGN_ID signs + enables notarization (scripts/notarize.sh).
SIGN_ID="${MAC_SIGN_ID:--}"
codesign --force --deep --options runtime --timestamp=none \
  --entitlements Resources/ResourceMonitor.entitlements -s "$SIGN_ID" "$APP"
codesign --verify --strict --verbose=2 "$APP"
echo "built $APP ($VERSION, build $BUILD_NUM)"
du -sh "$APP" "$APP/Contents/MacOS/ResourceMonitor"
lipo -info "$APP/Contents/MacOS/ResourceMonitor"

# Zip for the updater (ditto keeps the signature and symlinks intact).
rm -f "$OUT/ResourceMonitor-mac.zip"
ditto -c -k --sequesterRsrc --keepParent "$APP" "$OUT/ResourceMonitor-mac.zip"

if [ $DMG = 1 ]; then
  STAGE="$OUT/dmg"; rm -rf "$STAGE"; mkdir -p "$STAGE"
  cp -R "$APP" "$STAGE/"
  ln -s /Applications "$STAGE/Applications"
  rm -f "$OUT/ResourceMonitor-mac.dmg"
  hdiutil create -volname "Resource Monitor" -srcfolder "$STAGE" -fs HFS+ -format ULFO -ov "$OUT/ResourceMonitor-mac.dmg" >/dev/null
  codesign -s "$SIGN_ID" "$OUT/ResourceMonitor-mac.dmg" || true
  du -sh "$OUT/ResourceMonitor-mac.dmg"
fi
