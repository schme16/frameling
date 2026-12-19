#!/bin/bash
# The pencil with each tip, on a hidden X display: the tool bar with the Tip choice, and a few strokes drawn with it.
# BIN= picks the build. TIP= round|square|chisel (vector) or square|round (pixel).
#
#   native/scripts/pencil-tip-shots.sh <drawing.frameling> <dark|light> <out.png> [pixel]
# With "pixel" the drawing is opened in the pixel workspace and the tip is the pixel pencil's. Writes <out>.png (the whole window) and
# <out>-bar.png (the bar and the strokes cropped).
set -u
src=$1; theme=${2:-dark}; out=${3:-pencil-tip-$theme.png}; kind=${4:-vector}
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
tip=${TIP:-round}
if [ "$kind" = pixel ]; then
  printf '{"pixelBrushShape":"%s","pixelBrushSize":%s}\n' "$tip" "${SIZE:-6}" > "$FRAMELING_CONFIG_DIR/tools.json"
  ws="--workspace pixel"
else
  printf '{"pencilTip":"%s","pencilSize":%s}\n' "$tip" "${SIZE:-14}" > "$FRAMELING_CONFIG_DIR/tools.json"
  ws=""
fi
FRAMELING_WINDOW=${W}x${H} FRAMELING_AUDIO=null WGPU_BACKEND=${WGPU_BACKEND:-vulkan} "$BIN" "$work/doc.frameling" $ws ${RUN:-} >"$work/app.log" 2>&1 & pids+=($!)
for _ in $(seq 1 120); do WIN=$(xdotool search --name 'Frameling$' 2>/dev/null | head -1 || true); [ -n "${WIN:-}" ] && break; sleep 0.25; done
[ -n "${WIN:-}" ] || { echo "no window; see $work/app.log" >&2; tail -5 "$work/app.log" >&2; exit 1; }
xdotool windowmove "$WIN" 0 0; xdotool windowsize "$WIN" $W $H; sleep 3
xdotool windowfocus --sync "$WIN" 2>/dev/null
xdotool mousemove 806 390; sleep 0.3; xdotool key p; sleep 0.6
# A thicker line shows the tip better: click along the Size slider (SIZE_AT=x,y, in the bar), pencil bar's first slider.
[ -n "${SIZE_AT:-}" ] && { xdotool mousemove ${SIZE_AT%,*} ${SIZE_AT#*,}; sleep 0.2; xdotool click 1; sleep 0.4; }
drag() { # x0 y0 then points
  xdotool mousemove "$1" "$2"; sleep 0.1; xdotool mousedown 1; shift 2
  while [ $# -gt 1 ]; do xdotool mousemove "$1" "$2"; sleep 0.04; shift 2; done
  xdotool mouseup 1; sleep 0.2
}
if [ "$kind" = pixel ]; then
  drag 640 260 700 260 760 260 820 260 900 260
  drag 640 360 700 440 760 520 820 440 900 360
  drag 700 560 700 560 701 561
  xdotool mousemove 940 480; sleep 0.3
else
  # A wavy line, a loop, a sharp zigzag and a dot: where round, square and chisel tips show their differences.
  drag 560 300 600 270 640 300 680 330 720 300 760 270 800 300 840 330 880 300
  drag 560 420 700 420 700 520 560 520 560 420 640 380
  drag 760 540 800 440 840 540 880 440 920 540
  drag 960 330 960 330 961 331
  xdotool mousemove 1010 420; sleep 0.2
fi
sleep 0.6
[ -n "${CALIBRATE:-}" ] && { import -window root "${out%.png}-calibrate.png"; exit 0; }
import -window root "$out"
convert "$out" -crop ${CROP:-1500x560+0+40} +repage "${out%.png}-bar.png" 2>/dev/null || true
