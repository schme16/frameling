#!/bin/bash
# One stroke held down across a sprite sheet (top left, along the top over the next boards, then down the right side), on a hidden X
# display: a picture before the pen lifts and one after. BIN= picks the build (a before and an after for a comparison).
#
#   native/scripts/sheet-gap-ab.sh <dark|light> <outPrefix>      writes <outPrefix>-held.png and <outPrefix>-done.png
set -u
theme=${1:-dark}; out=${2:-sheet-gap-$theme}
root=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/debug/frameling}
W=1500; H=700
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT
free_display() { n=${1:-280}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
D=$(free_display 280); Xvfb ":$D" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
export DISPLAY=:$D
mkdir -p "$work/cfg"
python3 "$(dirname "$0")/sheet-gap-doc.py" "$work/sheet.frameling"
export FRAMELING_CONFIG_DIR=$work/cfg
printf '{"theme":"%s","look":"cosy","showWelcome":false,"firstDrawn":true}\n' "$theme" > "$FRAMELING_CONFIG_DIR/shell.json"
FRAMELING_WINDOW=${W}x${H} FRAMELING_AUDIO=null WGPU_BACKEND=${WGPU_BACKEND:-vulkan} "$BIN" "$work/sheet.frameling" --workspace pixel >"$work/app.log" 2>&1 & pids+=($!)
for _ in $(seq 1 120); do WIN=$(xdotool search --name 'Frameling$' 2>/dev/null | head -1 || true); [ -n "${WIN:-}" ] && break; sleep 0.25; done
[ -n "${WIN:-}" ] || { echo "no window; see $work/app.log" >&2; cat "$work/app.log" | tail -5 >&2; exit 1; }
xdotool windowmove "$WIN" 0 0; xdotool windowsize "$WIN" $W $H; sleep 3
xdotool windowfocus --sync "$WIN" 2>/dev/null
xdotool key ctrl+alt+0; sleep 1.2
xdotool key p; sleep 0.3; xdotool mousemove 216 313 click 1; sleep 0.4; xdotool mousemove 700 300; sleep 0.8
[ -n "${CALIBRATE:-}" ] && { import -window root "$out-calibrate.png"; exit 0; }
# Where the three boards sit on the screen (set by looking at the calibration picture).
X0=${X0:-505}; X1=${X1:-1105}; Y0=${Y0:-182}; Y1=${Y1:-350}
xdotool mousemove $X0 $Y0; sleep 0.4; xdotool mousedown 1
steps=70
for i in $(seq 1 $steps); do xdotool mousemove $((X0 + (X1 - X0) * i / steps)) $Y0; sleep 0.03; done
for i in $(seq 1 25); do xdotool mousemove $X1 $((Y0 + (Y1 - Y0) * i / 25)); sleep 0.03; done
sleep 0.6; import -window root "$out-held.png"
xdotool mouseup 1; sleep 1.0; xdotool mousemove 700 640; sleep 0.8
import -window root "$out-done.png"
echo "wrote $out-held.png $out-done.png"
