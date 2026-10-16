#!/usr/bin/env bash
# Rasterises assets/*.svg into the app and tray icons (needs rsvg-convert).
set -euo pipefail
cd "$(dirname "$0")/.."
rsvg-convert -w 1024 -h 1024 assets/icon.svg -o assets/icon-1024.png
rsvg-convert -w 36 -h 36 assets/tray.svg -o src-tauri/icons/tray.png
rsvg-convert -w 36 -h 36 assets/tray-pulse.svg -o src-tauri/icons/tray-pulse.png
pnpm tauri icon assets/icon-1024.png -o src-tauri/icons >/dev/null
rm -rf src-tauri/icons/android src-tauri/icons/ios src-tauri/icons/Square*Logo.png src-tauri/icons/StoreLogo.png src-tauri/icons/64x64.png
echo "icons written to src-tauri/icons"
