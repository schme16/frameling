#!/bin/bash
# The tool wheel in the native app, on a hidden X display (never the desktop someone is using): a short H.264 clip of the ring opening
# (hold the backtick key), a flick that takes the Eraser, then a tap of the key and a click on the Pencil. One theme a run.
# BIN= picks the build. Needs xdotool, ffmpeg, python3 with Pillow (make-docs.py).
#
#   native/scripts/tool-wheel-clip.sh <dark|light> <outFile.mp4>
set -u
theme=${1:-dark}; out=${2:-tool-wheel-$theme.mp4}
root=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/debug/frameling}
W=1500; H=950
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT
free_display() { n=${1:-280}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
D=$(free_display 280); Xvfb ":$D" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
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
CX=${CX:-700}; CY=${CY:-480}
xdotool key b; xdotool mousemove $CX $CY; sleep 1.0
ffmpeg -y -loglevel error -f x11grab -draw_mouse 1 -framerate 24 -video_size ${W}x${H} -i ":$D+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$work/raw.mp4" >/dev/null 2>&1 </dev/null & rec=$!
sleep 1.0
# Hold the key: the ring opens round the pointer.
xdotool keydown grave; sleep 1.4
# Flick up and to the right, toward the third place (Eraser), in small steps, and hold there so the place is lit.
for i in $(seq 1 8); do xdotool mousemove $((CX + 10 * i)) $((CY - 6 * i)); sleep 0.03; done
sleep 1.2
xdotool keyup grave; sleep 1.6
# Tap the key: the ring stays open. Aim at the Pencil (upper right, near the top) and click it.
xdotool mousemove $CX $CY; sleep 0.4
xdotool key grave; sleep 1.2
for i in $(seq 1 10); do xdotool mousemove $((CX + 75 * i / 10)) $((CY - 130 * i / 10)); sleep 0.05; done
sleep 0.9
xdotool click 1; sleep 1.8
kill -INT $rec 2>/dev/null; wait $rec 2>/dev/null
ffmpeg -y -loglevel error -i "$work/raw.mp4" -c:v libx264 -preset slow -crf 22 -pix_fmt yuv420p -vf "scale=1280:-2" -movflags +faststart -an "$out"
echo "wrote $out"
