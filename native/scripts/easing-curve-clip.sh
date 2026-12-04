#!/bin/bash
# The easing curve editor in the Symbol and motion panel, on the native app on a hidden X display (never the desktop someone is using):
# a picture of the panel and a short H.264 clip of dragging a handle and the in-between playing with the new curve. One theme a run.
# Needs cargo build in native/ (or BIN=), xdotool, ffmpeg, ImageMagick and Python.
#
#   native/scripts/easing-curve-clip.sh <dark|light> <outDir>
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-easing-curve}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/debug/frameling}
W=1280; H=800
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT
free_display() { n=${1:-240}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
D=$(free_display 240); Xvfb ":$D" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
export DISPLAY=:$D

python3 "$root/native/help-media/make-docs.py" "$work/docs" >/dev/null
export FRAMELING_CONFIG_DIR=$work/cfg; mkdir -p "$FRAMELING_CONFIG_DIR"
printf '{"theme":"%s","look":"cosy","showWelcome":false,"firstDrawn":true}\n' "$theme" > "$FRAMELING_CONFIG_DIR/shell.json"
printf '{"workspace.follow":"never"}\n' > "$FRAMELING_CONFIG_DIR/choices.json"
: > "$work/feed.txt"
FRAMELING_WINDOW=${W}x${H} FRAMELING_AUDIO=null WGPU_BACKEND=${WGPU_BACKEND:-vulkan} "$BIN" "$work/docs/bouncing-logo.frameling" --workspace animate \
  --run view.panel.symbol-props --run tween.ease.easeInOut --cmd-file "$work/feed.txt" >"$work/app.log" 2>&1 & pids+=($!)
for _ in $(seq 1 120); do WIN=$(xdotool search --name 'Frameling$' 2>/dev/null | head -1 || true); [ -n "${WIN:-}" ] && break; sleep 0.25; done
[ -n "${WIN:-}" ] || { echo "no window; see $work/app.log" >&2; tail -5 "$work/app.log" >&2; exit 1; }
xdotool windowmove "$WIN" 0 0; xdotool windowsize "$WIN" $W $H; sleep 4
focus() { xdotool windowfocus --sync "$WIN" 2>/dev/null || true; }
feed() { echo "$*" >> "$work/feed.txt"; }
# Bring the Symbol and motion panel into view: wheel up over the right-hand column, then the pointer out of the way.
xdotool mousemove 1060 300; sleep 0.3
for _ in 1 2 3 4 5 6; do xdotool click 4; sleep 0.1; done
xdotool mousemove 600 420; sleep 1.2
[ -n "${PROBE:-}" ] && { import -window root "$PROBE"; exit 0; }

# A drag of the pointer by hand, in small steps so the graph follows.
drag() { # fromX fromY toX toY
  local fx=$1 fy=$2 tx=$3 ty=$4 n=24
  xdotool mousemove "$fx" "$fy"; sleep 0.4; xdotool mousedown 1
  for i in $(seq 1 $n); do xdotool mousemove $((fx + (tx - fx) * i / n)) $((fy + (ty - fy) * i / n)); sleep 0.04; done
  sleep 0.3; xdotool mouseup 1; sleep 0.6
}
ffmpeg -y -loglevel error -f x11grab -draw_mouse 0 -framerate 24 -video_size ${W}x${H} -i ":$D+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$work/raw.mp4" >/dev/null 2>&1 </dev/null & rec=$!
sleep 1.5
# Pull the start handle up and in, so it leaves in a rush, then lift the end handle so it overshoots.
drag 1044 670 988 590
drag 1077 575 1110 538
xdotool mousemove 600 420; sleep 0.6
import -window root "$work/panel.png"
# Play it: the logo drops with the new curve.
echo "frame 1" >> "$work/feed.txt"; sleep 0.4
echo "run timeline.play" >> "$work/feed.txt"; sleep 4.5
kill -INT $rec 2>/dev/null; wait $rec 2>/dev/null
ffmpeg -y -loglevel error -i "$work/raw.mp4" -c:v libx264 -preset slow -crf 22 -pix_fmt yuv420p -vf "crop=${W}:$((H - 46)):0:46" -movflags +faststart -an "$out/easing-curve-$theme.mp4"
convert "$work/panel.png" -crop 272x510+932+284 +repage "$out/native-panel-$theme.png"
echo "wrote $out/easing-curve-$theme.mp4 and native-panel-$theme.png"
