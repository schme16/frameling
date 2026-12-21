#!/bin/bash
# Drawing a tileset tile, right-click the copy to its left and open "Show another tile", on a hidden X display: the menu (<out>-menu.png),
# then the second tile in the list picked (<out>-picked.png). BIN= picks the build (a before and an after for a comparison).
#
#   native/scripts/tile-neighbour-tiles-ab.sh <drawing.frameling> <dark|light> <outPrefix>
# CALIBRATE=1 stops after the tile is open (<out>-calibrate.png). SLOT=x,y is the copy to right-click; MENU=x,y "Show another tile";
# PICK=x,y the row to pick in the list; TILE=x,y the tile to open in the Tileset panel. RUN= more start-up flags, like
# "--run tiles.nextTile --run tiles.edit" to open a tile.
set -u
src=$1; theme=${2:-dark}; out=${3:-tile-neighbour-tiles-$theme}
root=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/debug/frameling}
W=1500; H=950
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT
free_display() { n=${1:-300}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
D=$(free_display 300); Xvfb ":$D" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
export DISPLAY=:$D
mkdir -p "$work/cfg"
cp "$src" "$work/doc.frameling"
export FRAMELING_CONFIG_DIR=$work/cfg
printf '{"theme":"%s","look":"cosy","showWelcome":false,"firstDrawn":true}\n' "$theme" > "$FRAMELING_CONFIG_DIR/shell.json"
FRAMELING_WINDOW=${W}x${H} FRAMELING_AUDIO=null WGPU_BACKEND=${WGPU_BACKEND:-vulkan} "$BIN" "$work/doc.frameling" --workspace pixel ${RUN:-} >"$work/app.log" 2>&1 & pids+=($!)
for _ in $(seq 1 120); do WIN=$(xdotool search --name 'Frameling$' 2>/dev/null | head -1 || true); [ -n "${WIN:-}" ] && break; sleep 0.25; done
[ -n "${WIN:-}" ] || { echo "no window; see $work/app.log" >&2; tail -5 "$work/app.log" >&2; exit 1; }
xdotool windowmove "$WIN" 0 0; xdotool windowsize "$WIN" $W $H; sleep 3
xdotool windowfocus --sync "$WIN" 2>/dev/null
at() { echo "${1%,*} ${1#*,}"; }
if [ -n "${TILE:-}" ]; then xdotool mousemove $(at "$TILE") click --repeat 2 --delay 120 1; sleep 1.5; fi
xdotool mousemove 5 5; sleep 0.8
[ -n "${CALIBRATE:-}" ] && { import -window root "$out-calibrate.png"; exit 0; }
xdotool mousemove $(at "$SLOT"); sleep 0.5; xdotool click 3; sleep 0.8
xdotool mousemove $(at "$MENU"); sleep 1.0
import -window root "$out-menu.png"
if [ -n "${PICK:-}" ]; then
  xdotool mousemove $(at "$PICK"); sleep 0.5; xdotool click 1; sleep 1.0
  xdotool mousemove 5 5; sleep 0.8
  import -window root "$out-picked.png"
fi
