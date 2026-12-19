#!/bin/bash
# Moving a shape that sits under others, on a hidden X display (never the desktop someone is using): the walker's body dragged with
# Select while its arm is drawn over it. BIN= picks the build (an old one for the before). One theme a run.
# Needs xdotool, ffmpeg, ImageMagick.
#
#   native/scripts/move-in-place-clip.sh <dark|light> <outDir> [name]
set -u
theme=${1:-dark}; out=${2:-brand/ab/move-in-place}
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
FRAMELING_WINDOW=${W}x${H} FRAMELING_AUDIO=null "$BIN" "${DOC:-$work/docs/walk-cycle.frameling}" --workspace animate >"$work/app.log" 2>&1 & pids+=($!)
for _ in $(seq 1 120); do WIN=$(xdotool search --onlyvisible --name 'Frameling$' 2>/dev/null | head -1 || true); [ -n "${WIN:-}" ] && break; sleep 0.25; done
[ -n "${WIN:-}" ] || { echo "no window; see $work/app.log" >&2; exit 1; }
xdotool windowmove "$WIN" 0 0; xdotool windowsize "$WIN" $W $H; sleep 3
xdotool windowfocus --sync "$WIN" 2>/dev/null
ffmpeg -y -loglevel error -f x11grab -draw_mouse 1 -framerate 30 -video_size ${W}x${H} -i ":$D+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$work/raw.mp4" >/dev/null 2>&1 </dev/null & rec=$!
name=${3:-after}
sleep 0.8
glide() { local x0=$1 y0=$2 x1=$3 y1=$4 n=$5; for i in $(seq 1 $n); do xdotool mousemove $((x0 + (x1 - x0) * i / n)) $((y0 + (y1 - y0) * i / n)); sleep 0.04; done; }
xdotool key v; sleep 0.5
SX=${SX:-536}; SY=${SY:-300}; DX=${DX:-26}
glide 800 400 $SX $SY 10; sleep 0.3; xdotool click 1; sleep 0.6
xdotool mousedown 1; sleep 0.2
glide $SX $SY $((SX + DX)) $((SY + 6)) 20; sleep 0.8
import -window root "$work/held.png"
glide $((SX + DX)) $((SY + 6)) $((SX + DX / 3)) $((SY + 6)) 24; sleep 0.4
xdotool mouseup 1; sleep 0.8
kill -INT $rec 2>/dev/null; wait $rec 2>/dev/null
ffmpeg -y -loglevel error -i "$work/raw.mp4" -c:v libx264 -preset slow -crf 22 -pix_fmt yuv420p -vf "crop=${CROP:-440:400:330:110}" -movflags +faststart -an "$out/$name-$theme.mp4"
cp "$work/held.png" "$out/$name-full-$theme.png"; convert "$work/held.png" -crop ${CROPI:-440x400+330+110} +repage "$out/$name-held-$theme.png"
cp "$work/app.log" "$out/app-$name-$theme.log"
echo "wrote $out/$name-$theme.mp4"
