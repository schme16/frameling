#!/bin/bash
# Picking several drawings on the timeline, on a hidden X display (never the desktop someone is using): a click and two Shift+clicks on
# the walk cycle's drawings, then Add a frame (=) puts a frame on each, and Ctrl+Z puts them back. One theme a run. BIN= picks the build.
# Needs xdotool, ffmpeg, ImageMagick.
#
#   native/scripts/frames-pick-clip.sh <dark|light> <outDir>
set -u
theme=${1:-dark}; out=${2:-brand/ab/frames-pick}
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
FRAMELING_WINDOW=${W}x${H} FRAMELING_AUDIO=null "$BIN" "$work/docs/walk-cycle.frameling" --workspace animate >"$work/app.log" 2>&1 & pids+=($!)
for _ in $(seq 1 120); do WIN=$(xdotool search --onlyvisible --name 'Frameling$' 2>/dev/null | head -1 || true); [ -n "${WIN:-}" ] && break; sleep 0.25; done
[ -n "${WIN:-}" ] || { echo "no window; see $work/app.log" >&2; exit 1; }
xdotool windowmove "$WIN" 0 0; xdotool windowsize "$WIN" $W $H; sleep 3
xdotool windowfocus --sync "$WIN" 2>/dev/null
ffmpeg -y -loglevel error -f x11grab -draw_mouse 1 -framerate 30 -video_size ${W}x${H} -i ":$D+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$work/raw.mp4" >/dev/null 2>&1 </dev/null & rec=$!
sleep 1.0
glide() { local x0=$1 y0=$2 x1=$3 y1=$4 n=$5; for i in $(seq 1 $n); do xdotool mousemove $((x0 + (x1 - x0) * i / n)) $((y0 + (y1 - y0) * i / n)); sleep 0.03; done; }
# The Walker row is at y 608; its drawings' keys at x 447, 535 and 623 (frames 3, 7 and 11).
glide 700 300 447 608 14; sleep 0.3; xdotool click 1; sleep 0.8
xdotool keydown shift; sleep 0.2
glide 447 608 535 608 10; sleep 0.2; xdotool click 1; sleep 0.6
glide 535 608 623 608 10; sleep 0.2; xdotool click 1; sleep 0.3
xdotool keyup shift; sleep 0.3; glide 623 608 700 760 8; sleep 0.8
import -window root "$work/picked.png"
xdotool key equal; sleep 1.5
import -window root "$work/added.png"
xdotool key equal; sleep 1.5
import -window root "$work/added2.png"
xdotool key ctrl+z; sleep 0.8; xdotool key ctrl+z; sleep 1.5
import -window root "$work/undone.png"
kill -INT $rec 2>/dev/null; wait $rec 2>/dev/null
ffmpeg -y -loglevel error -i "$work/raw.mp4" -c:v libx264 -preset slow -crf 22 -pix_fmt yuv420p -vf "crop=${CROP:-800:300:150:450}" -movflags +faststart -an "$out/frames-pick-$theme.mp4"
for f in picked added added2 undone; do convert "$work/$f.png" -crop ${CROPI:-800x300+150+450} +repage "$out/$f-$theme.png"; done
cp "$work/app.log" "$out/app-$theme.log"
echo "wrote $out/frames-pick-$theme.mp4"
