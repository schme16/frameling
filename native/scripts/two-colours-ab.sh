#!/bin/bash
# The two colour boxes and a new shape, before and after (A and B instead of fill and stroke), on a hidden X display.
#
#   native/scripts/two-colours-ab.sh <dark|light> <outPrefix>   writes <outPrefix>-shape.png (the window after a rectangle is dragged out; crop the
#                                                                Colours panel and the page from it). BIN= picks the build, DOC= the drawing,
#                                                                SWAP=x also swaps the colours and drags a second rectangle (<outPrefix>-swapped.png).
set -u
theme=${1:-dark}; out=${2:-two-colours-$theme}
root=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/debug/frameling}
W=${W:-1400}; H=${H:-900}
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT
free_display() { n=${1:-300}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
D=$(free_display 300); Xvfb ":$D" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
export DISPLAY=:$D
mkdir -p "$work/cfg"
export FRAMELING_CONFIG_DIR=$work/cfg
printf '{"theme":"%s","look":"cosy","showWelcome":false,"firstDrawn":true}\n' "$theme" > "$FRAMELING_CONFIG_DIR/shell.json"
FRAMELING_WINDOW=${W}x${H} FRAMELING_AUDIO=null WGPU_BACKEND=${WGPU_BACKEND:-vulkan} "$BIN" ${DOC:-} >"$work/app.log" 2>&1 & pids+=($!)
for _ in $(seq 1 120); do WIN=$(xdotool search --name 'Frameling$' 2>/dev/null | head -1 || true); [ -n "${WIN:-}" ] && break; sleep 0.25; done
[ -n "${WIN:-}" ] || { echo "no window; see $work/app.log" >&2; tail -5 "$work/app.log" >&2; exit 1; }
xdotool windowmove "$WIN" 0 0; xdotool windowsize "$WIN" $W $H; sleep 3
xdotool windowfocus --sync "$WIN" 2>/dev/null
# The Colours panel, then the rectangle tool, then a drag on the page.
xdotool key r; sleep 0.4
import -window root "$out-calibrate.png"
[ -n "${CALIBRATE:-}" ] && exit 0
# Where the page sits (set by looking at the calibration picture).
X0=${X0:-500}; Y0=${Y0:-300}; X1=${X1:-760}; Y1=${Y1:-480}
xdotool mousemove $X0 $Y0; sleep 0.3; xdotool mousedown 1
for i in $(seq 1 20); do xdotool mousemove $((X0 + (X1 - X0) * i / 20)) $((Y0 + (Y1 - Y0) * i / 20)); sleep 0.03; done
xdotool mouseup 1; sleep 0.5; xdotool mousemove 20 20; sleep 0.8
import -window root "$out-shape.png"
# SWAP=<key>: press the swap key (X now, Shift+X before) and drag a second rectangle, to see the colours trade places.
if [ -n "${SWAP:-}" ]; then
  xdotool key "$SWAP"; sleep 0.5
  xdotool mousemove 800 300; sleep 0.3; xdotool mousedown 1
  for i in $(seq 1 20); do xdotool mousemove $((800 + 160 * i / 20)) $((300 + 180 * i / 20)); sleep 0.03; done
  xdotool mouseup 1; sleep 0.5; xdotool mousemove 20 20; sleep 0.8
  import -window root "$out-swapped.png"
fi
echo "wrote $out-shape.png"
