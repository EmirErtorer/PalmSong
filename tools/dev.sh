#!/usr/bin/env bash
# Drive the running debug app (pnpm tauri dev) through its dev bridge.
#   tools/dev.sh eval 'return document.title'      run JS in the main window
#   tools/dev.sh eval -w panel '...'               ...in the menu-bar panel
#   tools/dev.sh shot out.png                      screenshot of the main window
#   tools/dev.sh show                              show and focus the main window
#   tools/dev.sh close                             close it, like the red button
set -euo pipefail
PORT=${PALMSONG_BRIDGE:-47811}
cmd="${1:-}"; shift || true
win=main
if [[ "${1:-}" == "-w" ]]; then win="$2"; shift 2; fi
case "$cmd" in
  eval) curl -s --max-time 25 -X POST --data-binary "${1:-$(cat)}" "http://127.0.0.1:$PORT/eval?w=$win"; echo ;;
  shot) curl -s "http://127.0.0.1:$PORT/shot?w=$win&out=$(cd "$(dirname "${1:-shot.png}")" && pwd)/$(basename "${1:-shot.png}")"; echo ;;
  show) curl -s "http://127.0.0.1:$PORT/show?w=$win"; echo ;;
  close) curl -s "http://127.0.0.1:$PORT/close?w=$win"; echo ;;
  *) echo "usage: tools/dev.sh eval|shot|show|close ..." >&2; exit 1 ;;
esac
