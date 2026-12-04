#!/bin/bash
# Builds target/GameModeTest.app, the window that turns Game Mode on.
set -euo pipefail
cd "$(dirname "$0")/../.."
app=target/GameModeTest.app
mkdir -p "$app/Contents/MacOS"
cat > "$app/Contents/Info.plist" <<'P'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>dev.emir.palmsong.gamemodetest</string>
<key>CFBundleName</key><string>PalmSong Bluetooth test</string>
<key>CFBundleExecutable</key><string>gamemode</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>LSMinimumSystemVersion</key><string>14.0</string>
<key>LSApplicationCategoryType</key><string>public.app-category.music-games</string>
<key>LSSupportsGameMode</key><true/>
<key>GCSupportsGameMode</key><true/>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
P
swiftc -O tools/gamemode/main.swift -o "$app/Contents/MacOS/gamemode"
codesign --force --sign - "$app" 2>/dev/null
echo "$app"
