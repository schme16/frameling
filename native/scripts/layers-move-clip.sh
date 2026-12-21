#!/bin/bash
# Moving several picked layers together on the canvas, on a hidden X display (never the desktop someone is using): Ctrl+click two layers,
# press Q, drag them, nudge them with the arrow keys, then Undo. One theme a run. BIN= picks the build, X= and Y= where the drag starts.
# Needs xdotool, ffmpeg, ImageMagick.
#
#   native/scripts/layers-move-clip.sh <dark|light> <outDir>
set -u
theme=${1:-dark}; out=${2:-brand/ab/layers-move}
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
printf '{"workspace.follow":"never","draw.heldFrame":"edit-held"}\n' > "$FRAMELING_CONFIG_DIR/choices.json"
FRAMELING_WINDOW=${W}x${H} FRAMELING_AUDIO=null "$BIN" "$work/docs/explosion-fx.frameling" --workspace animate >"$work/app.log" 2>&1 & pids+=($!)
for _ in $(seq 1 120); do WIN=$(xdotool search --onlyvisible --name 'Frameling$' 2>/dev/null | head -1 || true); [ -n "${WIN:-}" ] && break; sleep 0.25; done
[ -n "${WIN:-}" ] || { echo "no window; see $work/app.log" >&2; exit 1; }
xdotool windowmove "$WIN" 0 0; xdotool windowsize "$WIN" $W $H; sleep 3
xdotool windowfocus --sync "$WIN" 2>/dev/null
# A frame where the layers all have something on them, then the Layers panel, from the rail.
xdotool mousemove ${RX:-615} 552; sleep 0.2; xdotool click 1; sleep 0.6
xdotool mousemove 1238 168; sleep 0.2; xdotool click 1; sleep 1.2
ffmpeg -y -loglevel error -f x11grab -draw_mouse 1 -framerate 30 -video_size ${W}x${H} -i ":$D+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$work/raw.mp4" >/dev/null 2>&1 </dev/null & rec=$!
sleep 1.0
glide() { local x0=$1 y0=$2 x1=$3 y1=$4 n=$5; for i in $(seq 1 $n); do xdotool mousemove $((x0 + (x1 - x0) * i / n)) $((y0 + (y1 - y0) * i / n)); sleep 0.03; done; }
# Rows: Sparks 181, Flash 217, Fireball 253, Smoke 289. Names at x 1000, eyes at x 1101.
# Rows: Sparks 181, Flash 217, Fireball 253, Smoke 289.
glide 900 400 1000 181 12; sleep 0.3; xdotool click 1; sleep 0.8
glide 1000 181 1000 253 10; sleep 0.3; xdotool keydown ctrl; sleep 0.3; xdotool click 1; sleep 0.3; xdotool keyup ctrl; sleep 0.8
# Transform: one box round both. Drag in it.
xdotool key q; sleep 1.2
import -window root "$work/box.png"
X=${X:-548}; Y=${Y:-312}
glide 1000 253 $X $Y 16; sleep 0.4; xdotool mousedown 1; sleep 0.2; glide $X $Y $((X + 50)) $((Y + 46)) 30; sleep 0.5
import -window root "$work/dragging.png"
xdotool mouseup 1; sleep 1.2
import -window root "$work/moved.png"
for _ in 1 2 3; do xdotool key shift+Left; sleep 0.35; done; sleep 0.8
import -window root "$work/nudged.png"
xdotool key ctrl+z; sleep 1.0
import -window root "$work/undone1.png"
xdotool key ctrl+z; sleep 1.2
import -window root "$work/undone.png"
kill -INT $rec 2>/dev/null; wait $rec 2>/dev/null
ffmpeg -y -loglevel error -i "$work/raw.mp4" -c:v libx264 -preset slow -crf 22 -pix_fmt yuv420p -vf "crop=${CROP:-1280:560:0:0}" -movflags +faststart -an "$out/layers-move-$theme.mp4"
for f in box dragging moved nudged undone1 undone; do convert "$work/$f.png" -crop ${CROPI:-1280x560+0+0} +repage "$out/$f-$theme.png"; done
cp "$work/app.log" "$out/app-$theme.log"
echo "wrote $out/layers-move-$theme.mp4"
