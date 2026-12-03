#!/bin/bash
# Dragging a symbol from the Library onto the canvas, on the native app on a hidden X display (never the desktop someone is using): a short
# H.264 clip (the drag, the dashed outline, the drop, the placed symbol picked on the canvas) and a picture of the moment before the drop.
# One theme a run. Needs cargo build in native/ (or BIN=), xdotool, ffmpeg, ImageMagick and Python.
#
#   native/scripts/library-drag-clip.sh <dark|light> <outDir>
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-batch8}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-${CARGO_TARGET_DIR:-$root/native/target}/release/frameling}
W=1280; H=800
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT
free_display() { n=${1:-260}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
D=$(free_display 260); Xvfb ":$D" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
export DISPLAY=:$D

python3 "$root/native/help-media/make-docs.py" "$work/docs" >/dev/null
export FRAMELING_CONFIG_DIR=$work/cfg; mkdir -p "$FRAMELING_CONFIG_DIR"
printf '{"theme":"%s","look":"cosy","showWelcome":false,"firstDrawn":true}\n' "$theme" > "$FRAMELING_CONFIG_DIR/shell.json"
printf '{"workspace.follow":"never"}\n' > "$FRAMELING_CONFIG_DIR/choices.json"
FRAMELING_WINDOW=${W}x${H} FRAMELING_AUDIO=null WGPU_BACKEND=${WGPU_BACKEND:-vulkan} "$BIN" "$work/docs/bouncing-logo.frameling" --workspace animate \
  --run view.panel.library >"$work/app.log" 2>&1 & pids+=($!)
for _ in $(seq 1 120); do WIN=$(xdotool search --name 'Frameling$' 2>/dev/null | head -1 || true); [ -n "${WIN:-}" ] && break; sleep 0.25; done
[ -n "${WIN:-}" ] || { echo "no window; see $work/app.log" >&2; tail -5 "$work/app.log" >&2; exit 1; }
xdotool windowmove "$WIN" 0 0; xdotool windowsize "$WIN" $W $H; sleep 4
xdotool windowfocus --sync "$WIN" 2>/dev/null || true
xdotool mousemove 600 420; sleep 1.2

ffmpeg -y -loglevel error -f x11grab -draw_mouse 1 -framerate 24 -video_size ${W}x${H} -i ":$D+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$work/raw.mp4" >/dev/null 2>&1 </dev/null & rec=$!
sleep 1.2
# Pick up the Star row by its name and carry it over the canvas in small steps.
FX=${FX:-1020}; FY=${FY:-186}; TX=${TX:-610}; TY=${TY:-240}
xdotool mousemove $FX $FY; sleep 0.6; xdotool mousedown 1; sleep 0.2
n=36
for i in $(seq 1 $n); do xdotool mousemove $((FX + (TX - FX) * i / n)) $((FY + (TY - FY) * i / n)); sleep 0.04; done
sleep 1.0
import -window root "$work/before-drop.png"
xdotool mouseup 1; sleep 0.5
xdotool mousemove 800 420; sleep 1.6
import -window root "$work/after-drop.png"
kill -INT $rec 2>/dev/null; wait $rec 2>/dev/null
# The canvas and the Library, where it happens.
ffmpeg -y -loglevel error -i "$work/raw.mp4" -c:v libx264 -preset slow -crf 22 -pix_fmt yuv420p -vf "crop=1044:400:160:46" -movflags +faststart -an "$out/library-drag-$theme.mp4"
convert "$work/before-drop.png" -crop 1044x400+160+46 +repage "$out/library-drag-before-drop-$theme.png"
convert "$work/after-drop.png" -crop 1044x400+160+46 +repage "$out/library-drag-after-drop-$theme.png"
echo "wrote $out/library-drag-$theme.mp4"
