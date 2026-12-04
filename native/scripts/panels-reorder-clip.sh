#!/bin/bash
# Reordering panels in the native app, on a hidden X display (never the desktop someone is using): a short H.264 clip of dragging the
# sections of Properties into another order (the others close up and a ghost shows the gap), pulling one out into a window of its own,
# dragging a second panel into that window and reordering them there. One theme a run.
# Needs cargo build in native/ (or BIN=), xdotool, ffmpeg and ImageMagick.
#
#   native/scripts/panels-reorder-clip.sh <dark|light> <outDir>      PROBE=name takes one picture of the start and stops
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-panels-reorder}
root=$(cd "$(dirname "$0")/../.." && pwd)
case "$out" in /*) ;; *) out=$root/$out ;; esac
mkdir -p "$out"; out=$(cd "$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/debug/frameling}
W=1500; H=950
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT
free_display() { n=${1:-250}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
D=$(free_display 250); Xvfb ":$D" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
export DISPLAY=:$D
export FRAMELING_CONFIG_DIR=$work/cfg; mkdir -p "$FRAMELING_CONFIG_DIR"
printf '{"theme":"%s","look":"cosy","showWelcome":false,"firstDrawn":true}\n' "$theme" > "$FRAMELING_CONFIG_DIR/shell.json"
FRAMELING_WINDOW=${W}x${H} FRAMELING_AUDIO=null WGPU_BACKEND=${WGPU_BACKEND:-vulkan} "$BIN" "$root/native/fixtures/pan-fill-gap.frameling" >"$work/app.log" 2>&1 & pids+=($!)
for _ in $(seq 1 120); do WIN=$(xdotool search --name 'Frameling$' 2>/dev/null | head -1 || true); [ -n "${WIN:-}" ] && break; sleep 0.25; done
[ -n "${WIN:-}" ] || { echo "no window; see $work/app.log" >&2; tail -5 "$work/app.log" >&2; exit 1; }
xdotool windowmove "$WIN" 0 0; xdotool windowsize "$WIN" $W $H; sleep 3
xdotool mousemove 700 600; sleep 0.5
[ -n "${PROBE:-}" ] && { import -window root "$PROBE"; exit 0; }

# Fold the first three sections so each is a header, then it is easy to see them move.
click() { xdotool mousemove "$1" "$2"; sleep 0.2; xdotool click 1; sleep 0.3; }
click 1169 106; click 1169 144; click 1169 182
xdotool mousemove 700 600; sleep 0.8

# A drag of the pointer by hand, in small steps, held at the end for `hold` seconds, then let go.
drag() { # fromX fromY toX toY hold
  local fx=$1 fy=$2 tx=$3 ty=$4 hold=${5:-0.8} n=26
  xdotool mousemove "$fx" "$fy"; sleep 0.5; xdotool mousedown 1; sleep 0.15
  for i in $(seq 1 $n); do xdotool mousemove $((fx + (tx - fx) * i / n)) $((fy + (ty - fy) * i / n)); sleep 0.045; done
  sleep "$hold"; xdotool mouseup 1; sleep 0.9
}
ffmpeg -y -loglevel error -f x11grab -draw_mouse 0 -framerate 24 -video_size ${W}x${H} -i ":$D+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$work/raw.mp4" >/dev/null 2>&1 </dev/null & rec=$!
sleep 1.2
drag 1250 144 1250 98          # Palette up above Colours
drag 1250 106 1250 218         # and down below Tool options
drag 1250 220 700 300 1.0      # Tileset out into a window of its own
drag 1250 144 760 330 1.0      # a second panel into that window
drag 816 308 690 308 1.0      # and put it before the first one, in the window

sleep 0.8
kill -INT $rec 2>/dev/null; wait $rec 2>/dev/null
# The part that matters: the right side and the canvas.
ffmpeg -y -loglevel error -i "$work/raw.mp4" -c:v libx264 -preset slow -crf 22 -pix_fmt yuv420p -vf "crop=900:900:600:44" -movflags +faststart -an "$out/panels-reorder-$theme.mp4"
echo "wrote $out/panels-reorder-$theme.mp4"
