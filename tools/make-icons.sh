#!/usr/bin/env bash
# Rasterises assets/*.svg into the app and tray icons (needs rsvg-convert and ImageMagick;
# the sources come from tools/logo.py). Sizes of 32 px and below use the
# bold version of the icon, where the outline would fade.
set -euo pipefail
cd "$(dirname "$0")/.."
rsvg-convert -w 1024 -h 1024 assets/icon.svg -o assets/icon-1024.png
rsvg-convert -w 36 -h 36 assets/tray.svg -o src-tauri/icons/tray.png
rsvg-convert -w 36 -h 36 assets/tray-pulse.svg -o src-tauri/icons/tray-pulse.png
# Windows and Linux don't colour the icon themselves.
for name in tray-colour tray-pulse-colour; do
  rsvg-convert -w 64 -h 64 "assets/$name.svg" -o "src-tauri/icons/$name.png"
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

# Windows icon: the same split.
for size in 16 24 32; do small "$size" "$size.png"; done
for size in 48 64 256; do large "$size" "$size.png"; done
magick "$set_dir"/{16,24,32,48,64,256}.png src-tauri/icons/icon.ico
echo "icons written to src-tauri/icons"
