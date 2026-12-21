#!/bin/bash
# Picking several layers in the native app, on a hidden X display (never the desktop someone is using): Ctrl+click two layers, hide and
# show them with one eye, drag them together, then merge them from the right-click menu. One theme a run. BIN= picks the build.
# Needs xdotool, ffmpeg, ImageMagick.
#
#   native/scripts/layers-pick-clip.sh <dark|light> <outDir>
set -u
theme=${1:-dark}; out=${2:-brand/ab/layers-pick}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-${CARGO_TARGET_DIR:-$root/native/target}/debug/frameling}
W=1280; H=800
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT
free_display() { n=${1:-340}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
D=$(free_display 340); Xvfb ":$D" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
export DISPLAY=:$D
mkdir -p "$work/cfg"
python3 "$root/native/help-media/make-docs.py" "$work/docs" >/dev/null || exit 1
export FRAMELING_CONFIG_DIR=$work/cfg
printf '{"theme":"%s","look":"cosy","showWelcome":false,"firstDrawn":true}\n' "$theme" > "$FRAMELING_CONFIG_DIR/shell.json"
FRAMELING_WINDOW=${W}x${H} FRAMELING_AUDIO=null "$BIN" "$work/docs/explosion-fx.frameling" --workspace animate >"$work/app.log" 2>&1 & pids+=($!)
for _ in $(seq 1 120); do WIN=$(xdotool search --onlyvisible --name 'Frameling$' 2>/dev/null | head -1 || true); [ -n "${WIN:-}" ] && break; sleep 0.25; done
[ -n "${WIN:-}" ] || { echo "no window; see $work/app.log" >&2; exit 1; }
xdotool windowmove "$WIN" 0 0; xdotool windowsize "$WIN" $W $H; sleep 3
xdotool windowfocus --sync "$WIN" 2>/dev/null
# The Layers panel, from the rail.
xdotool mousemove 1238 168; sleep 0.2; xdotool click 1; sleep 1.2
ffmpeg -y -loglevel error -f x11grab -draw_mouse 1 -framerate 30 -video_size ${W}x${H} -i ":$D+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$work/raw.mp4" >/dev/null 2>&1 </dev/null & rec=$!
sleep 1.0
glide() { local x0=$1 y0=$2 x1=$3 y1=$4 n=$5; for i in $(seq 1 $n); do xdotool mousemove $((x0 + (x1 - x0) * i / n)) $((y0 + (y1 - y0) * i / n)); sleep 0.03; done; }
# Rows: Sparks 181, Flash 217, Fireball 253, Smoke 289. Names at x 1000, eyes at x 1101.
glide 900 400 1000 181 12; sleep 0.3; xdotool click 1; sleep 0.8
glide 1000 181 1000 253 10; sleep 0.3; xdotool keydown ctrl; sleep 0.3; xdotool click 1; sleep 0.3; xdotool keyup ctrl; sleep 1.0
import -window root "$work/picked.png"
glide 1000 253 1101 253 8; sleep 0.3; xdotool click 1; sleep 1.2
import -window root "$work/hidden.png"
xdotool click 1; sleep 1.0
# Drag Sparks (and Fireball with it) below Smoke.
glide 1101 253 1000 181 8; sleep 0.3; xdotool mousedown 1; sleep 0.2; glide 1000 181 1000 300 20; sleep 0.5; xdotool mouseup 1; sleep 1.2
import -window root "$work/dragged.png"
# Merge from the right-click menu: the picked rows are now the bottom two (Fireball 253? find by the lit rows), right-click the top lit one.
xdotool mousemove 1000 253; sleep 0.3; xdotool click 3; sleep 1.0
import -window root "$work/menu.png"
glide 1000 253 1040 296 8; sleep 0.4; xdotool click 1; sleep 1.8
import -window root "$work/merged.png"
kill -INT $rec 2>/dev/null; wait $rec 2>/dev/null
ffmpeg -y -loglevel error -i "$work/raw.mp4" -c:v libx264 -preset slow -crf 22 -pix_fmt yuv420p -vf "crop=${CROP:-640:520:580:44}" -movflags +faststart -an "$out/layers-pick-$theme.mp4"
for f in picked hidden dragged menu merged; do convert "$work/$f.png" -crop ${CROPI:-640x520+580+44} +repage "$out/$f-$theme.png"; done
cp "$work/app.log" "$out/app-$theme.log"
echo "wrote $out/layers-pick-$theme.mp4"
