#!/bin/bash
# Dragging a colour from the Colours panel onto the open colour wheel, in the native app on a hidden X display (never the desktop someone
# is using): the colour blooms into a blob, previews each place it passes over, springs into the one it is dropped on, and a second drag
# let go on empty page shrinks away. One theme a run. BIN= picks the build. Needs xdotool, ffmpeg, ImageMagick, python3 with Pillow.
#
#   native/scripts/wheel-bloop-clip.sh <dark|light> <outDir>
set -u
theme=${1:-dark}; out=${2:-brand/ab/wheel-bloop}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-${CARGO_TARGET_DIR:-$root/native/target}/debug/frameling}
W=1500; H=950
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT
free_display() { n=${1:-320}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
D=$(free_display 320); Xvfb ":$D" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
export DISPLAY=:$D
mkdir -p "$work/cfg"
python3 "$root/native/help-media/make-docs.py" "$work/docs" >/dev/null || exit 1
export FRAMELING_CONFIG_DIR=$work/cfg
printf '{"theme":"%s","look":"cosy","showWelcome":false,"firstDrawn":true}\n' "$theme" > "$FRAMELING_CONFIG_DIR/shell.json"
printf '{"workspace.follow":"never"}\n' > "$FRAMELING_CONFIG_DIR/choices.json"
FRAMELING_WINDOW=${W}x${H} FRAMELING_AUDIO=null WGPU_BACKEND=${WGPU_BACKEND:-vulkan} "$BIN" "$work/docs/blank-vector.frameling" --workspace draw >"$work/app.log" 2>&1 & pids+=($!)
for _ in $(seq 1 120); do WIN=$(xdotool search --name 'Frameling$' 2>/dev/null | head -1 || true); [ -n "${WIN:-}" ] && break; sleep 0.25; done
[ -n "${WIN:-}" ] || { echo "no window; see $work/app.log" >&2; exit 1; }
xdotool windowmove "$WIN" 0 0; xdotool windowsize "$WIN" $W $H; sleep 3
xdotool windowfocus --sync "$WIN" 2>/dev/null
CX=${CX:-700}; CY=${CY:-448}
# Open the wheel (tap the keys: it stays open) round the middle of the page.
xdotool mousemove $CX $CY; sleep 0.6; xdotool key shift+grave; sleep 1.2
ffmpeg -y -loglevel error -f x11grab -draw_mouse 1 -framerate 30 -video_size ${W}x${H} -i ":$D+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$work/raw.mp4" >/dev/null 2>&1 </dev/null & rec=$!
sleep 1.0
glide() { local x0=$1 y0=$2 x1=$3 y1=$4 n=$5; for i in $(seq 1 $n); do xdotool mousemove $((x0 + (x1 - x0) * i / n)) $((y0 + (y1 - y0) * i / n)); sleep 0.025; done; }
# A swatch (the pink one) out of the Colours panel, over the orange place, then the pink place, and dropped on the top place.
SX=${SX:-1305}; SY=${SY:-645}
xdotool mousemove $SX $SY; sleep 0.4; xdotool mousedown 1; sleep 0.15
glide $SX $SY 1200 600 10
glide 1200 600 960 470 14
glide 960 470 836 449 14; sleep 0.9
glide 836 449 818 516 8; sleep 0.9
glide 818 516 700 312 14; sleep 0.8
import -window root "$work/before-drop.png"
xdotool mouseup 1; sleep 1.2
import -window root "$work/after-drop.png"
# A second drag, let go on empty page: it shrinks away.
xdotool mousemove 1177 $SY; sleep 0.4; xdotool mousedown 1; sleep 0.15
glide 1177 $SY 1050 560 10
glide 1050 560 980 250 14; sleep 0.5
xdotool mouseup 1; sleep 1.2
kill -INT $rec 2>/dev/null; wait $rec 2>/dev/null
ffmpeg -y -loglevel error -i "$work/raw.mp4" -c:v libx264 -preset slow -crf 22 -pix_fmt yuv420p -vf "crop=1000:620:350:140" -movflags +faststart -an "$out/wheel-bloop-$theme.mp4"
convert "$work/before-drop.png" -crop 1000x620+350+140 +repage "$out/wheel-bloop-hover-$theme.png"
convert "$work/after-drop.png" -crop 1000x620+350+140 +repage "$out/wheel-bloop-dropped-$theme.png"
echo "wrote $out/wheel-bloop-$theme.mp4"
