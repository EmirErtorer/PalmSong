#!/usr/bin/env bash
# Rasterises assets/*.svg into the app and tray icons (needs rsvg-convert;
# the sources come from tools/logo.py). Sizes of 32 px and below use the
# bold version of the icon, where the outline would fade.
set -euo pipefail
cd "$(dirname "$0")/.."
rsvg-convert -w 1024 -h 1024 assets/icon.svg -o assets/icon-1024.png
rsvg-convert -w 36 -h 36 assets/tray.svg -o src-tauri/icons/tray.png
rsvg-convert -w 36 -h 36 assets/tray-pulse.svg -o src-tauri/icons/tray-pulse.png
# Windows and Linux don't colour the icon themselves (the mask inside the pulse stays black).
for name in tray tray-pulse; do
  sed -E '/<mask|<\/mask/!s/#000/#f0447a/g; s/<svg /<svg fill="#f0447a" /' "assets/$name.svg" | rsvg-convert -w 64 -h 64 -o "src-tauri/icons/$name-colour.png"
done
pnpm tauri icon assets/icon-1024.png -o src-tauri/icons >/dev/null
rm -rf src-tauri/icons/android src-tauri/icons/ios src-tauri/icons/Square*Logo.png src-tauri/icons/StoreLogo.png src-tauri/icons/64x64.png

# macOS icon set: bold for 16 and 32 px (and their 2x), outline above.
set_dir="$(mktemp -d)/icon.iconset"
mkdir -p "$set_dir"
small() { rsvg-convert -w "$1" -h "$1" assets/icon-small.svg -o "$set_dir/$2"; }
large() { rsvg-convert -w "$1" -h "$1" assets/icon.svg -o "$set_dir/$2"; }
small 16 icon_16x16.png
small 32 icon_16x16@2x.png
small 32 icon_32x32.png
small 64 icon_32x32@2x.png
large 128 icon_128x128.png
large 256 icon_128x128@2x.png
large 256 icon_256x256.png
large 512 icon_256x256@2x.png
large 512 icon_512x512.png
large 1024 icon_512x512@2x.png
iconutil -c icns "$set_dir" -o src-tauri/icons/icon.icns
rsvg-convert -w 32 -h 32 assets/icon-small.svg -o src-tauri/icons/32x32.png
echo "icons written to src-tauri/icons"
