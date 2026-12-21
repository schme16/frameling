#!/bin/bash
# Files dropped on the window, on a hidden X display (never the desktop someone is using): three drawings at once with a broken one in
# the middle, then a layer dragged from the timeline's layer list onto another drawing's tab. One theme a run. BIN= picks the build.
# Needs xdotool, ffmpeg, ImageMagick, python3-xlib.
#
#   native/scripts/drop-several-clip.sh <dark|light> <outDir> [name]
set -u
theme=${1:-dark}; out=${2:-brand/ab/drop-several}; name=${3:-after}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$out"; out=$(cd "$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-${CARGO_TARGET_DIR:-$root/native/target}/debug/frameling}
W=1280; H=800
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT
# The server picks its own free number, so two runs at once never share a display.
Xvfb -displayfd 3 -screen 0 ${W}x${H}x24 -nolisten tcp 3>"$work/display" >/dev/null 2>&1 & pids+=($!)
for _ in $(seq 1 50); do [ -s "$work/display" ] && break; sleep 0.1; done
D=$(cat "$work/display")
export DISPLAY=:$D PULSE_SINK=claude_silent
unset WAYLAND_DISPLAY
export FRAMELING_CONFIG_DIR=$work/cfg; mkdir -p "$work/cfg"
python3 "$root/native/help-media/make-docs.py" "$work/docs" >/dev/null || exit 1
echo "this is not a drawing" > "$work/docs/broken.frameling"
printf '{"theme":"%s","look":"cosy","showWelcome":false,"firstDrawn":true}\n' "$theme" > "$FRAMELING_CONFIG_DIR/shell.json"
FRAMELING_WINDOW=${W}x${H} FRAMELING_AUDIO=null "$BIN" "$work/docs/bouncing-ball.frameling" --workspace animate >"$work/app.log" 2>&1 & pids+=($!)
for _ in $(seq 1 120); do WIN=$(xdotool search --onlyvisible --name 'Frameling$' 2>/dev/null | head -1 || true); [ -n "${WIN:-}" ] && break; sleep 0.25; done
[ -n "${WIN:-}" ] || { echo "no window" >&2; cat "$work/app.log" >&2; exit 1; }
xdotool windowmove "$WIN" 0 0; xdotool windowsize "$WIN" $W $H; sleep 3
xdotool windowfocus --sync "$WIN" 2>/dev/null; sleep 1
ffmpeg -y -loglevel error -f x11grab -draw_mouse 1 -framerate 30 -video_size ${W}x${H} -i ":$D+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$work/raw.mp4" >/dev/null 2>&1 </dev/null & rec=$!
sleep 1
shot() { import -window root "$out/$1-$name-$theme.png"; }
glide() { local x0=$1 y0=$2 x1=$3 y1=$4 n=$5; for i in $(seq 1 $n); do xdotool mousemove $((x0 + (x1 - x0) * i / n)) $((y0 + (y1 - y0) * i / n)); sleep 0.03; done; }
xdotool mousemove 600 350
python3 "$root/native/scripts/xdnd-drop.py" "$WIN" 600 350 "$work/docs/explosion-fx.frameling" "$work/docs/broken.frameling" "$work/docs/walk-cycle.frameling"
sleep 3; shot drop3s
sleep "${WAIT:-5}"; shot dropped
# The Walker row in the timeline, dragged onto explosion-fx's tab. DRAG=0 leaves it out.
LX=${LX:-225}; LY=${LY:-608}
if [ "${DRAG:-1}" = 1 ]; then
  glide 700 300 "$LX" "$LY" 12; sleep 0.4; xdotool mousedown 1; sleep 0.2
  glide "$LX" "$LY" $((LX + 10)) $((LY - 30)) 6; glide $((LX + 10)) $((LY - 30)) "${TX:-255}" "${TY:-64}" 30; sleep 0.8; shot over
  xdotool mouseup 1; sleep 2; shot copied
fi
kill -INT $rec 2>/dev/null; wait $rec 2>/dev/null
ffmpeg -y -loglevel error -i "$work/raw.mp4" -c:v libx264 -preset slow -crf 22 -pix_fmt yuv420p -vf "scale=960:-2" -movflags +faststart -an "$out/drop-several-$name-$theme.mp4"
cp "$work/app.log" "$out/app-$name-$theme.log"
