#!/usr/bin/env bash
# Rename the app in one go.
#
#   tools/rename.sh "Display Name" com.example.bundleid
#
# Changes the product name, window titles, menu-bar tooltip, npm package and
# Rust package name (a slug of the display name) and the bundle identifier.
# Crate names inside the workspace (dualsense, engine, doctor) are generic and
# stay as they are. Settings, library and caches live under the bundle id, so
# a new id starts with fresh app data (copy ~/Library/Application Support/<old
# id> to the new id to keep them).
set -euo pipefail
cd "$(dirname "$0")/.."

if [[ $# -ne 2 ]]; then
  echo "usage: tools/rename.sh \"Display Name\" com.example.bundleid" >&2
  exit 1
fi
NEW_NAME="$1"
NEW_ID="$2"
OLD_NAME="PalmSong"
OLD_SLUG="palmsong"
OLD_ID="dev.emir.palmsong"
SLUG=$(echo "$NEW_NAME" | tr '[:upper:]' '[:lower:]' | sed -E 's/[^a-z0-9]+/-/g; s/^-+|-+$//g')
if [[ -z "$SLUG" ]]; then
  echo "name must contain letters or digits" >&2
  exit 1
fi

replace() { # file old new
  [[ -f "$1" ]] || return 0
  python3 - "$1" "$2" "$3" <<'PY'
import sys
p, old, new = sys.argv[1:]
s = open(p, encoding="utf-8").read()
open(p, "w", encoding="utf-8").write(s.replace(old, new))
PY
}

# Bundle identifier first (it contains no display-name text).
replace src-tauri/tauri.conf.json "$OLD_ID" "$NEW_ID"
# Display name: config, window titles, tray tooltip, HTML title, docs.
replace src-tauri/tauri.conf.json "\"productName\": \"$OLD_NAME\"" "\"productName\": \"$NEW_NAME\""
replace src-tauri/tauri.conf.json "\"title\": \"$OLD_NAME\"" "\"title\": \"$NEW_NAME\""
replace src-tauri/src/tray.rs ".tooltip(\"$OLD_NAME\")" ".tooltip(\"$NEW_NAME\")"
replace index.html "<title>$OLD_NAME</title>" "<title>$NEW_NAME</title>"
for f in README.md TESTING.md docs/ARCHITECTURE.md; do
  replace "$f" "$OLD_NAME" "$NEW_NAME"
  replace "$f" "$OLD_ID" "$NEW_ID"
done
# Package names (slug).
replace package.json "\"name\": \"$OLD_SLUG\"" "\"name\": \"$SLUG\""
replace src-tauri/Cargo.toml "name = \"$OLD_SLUG\"" "name = \"$SLUG\""

echo "Renamed to \"$NEW_NAME\" ($SLUG, $NEW_ID)."
echo "Remaining mentions of the old name:"
grep -rn --exclude-dir={node_modules,target,dist,.git,testdata} -e "$OLD_NAME" -e "$OLD_ID" . | grep -v -e "tools/rename.sh" -e "docs/PROGRESS.md" -e "docs/DECISIONS.md" || echo "  none"
echo "Next: cargo build -p $SLUG, then pnpm tauri build."
