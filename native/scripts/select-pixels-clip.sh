#!/bin/bash
# The pixel Select picking from any layer, in the native app on a hidden X display (never the desktop someone is using): clicks on things
# drawn on different pixel layers pick their pixels and the layer list follows, and a click on a floor tile goes to the tile map. Works on a
# copy of the drawing given. One theme a run. BIN= picks the build. Needs xdotool, ffmpeg, ImageMagick.
#
#   native/scripts/select-pixels-clip.sh <dark|light> <outDir> <drawing.frameling> [shotOnly]
set -u
theme=${1:-dark}; out=${2:-brand/ab/select-pixels}; src=$3; shot_only=${4:-}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-${CARGO_TARGET_DIR:-$root/native/target}/debug/frameling}
W=1500; H=950
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT
free_display() { n=${1:-330}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
D=$(free_display 330); Xvfb ":$D" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
export DISPLAY=:$D
mkdir -p "$work/cfg"; cp "$src" "$work/scene.frameling"
export FRAMELING_CONFIG_DIR=$work/cfg
printf '{"theme":"%s","look":"cosy","showWelcome":false,"firstDrawn":true}\n' "$theme" > "$FRAMELING_CONFIG_DIR/shell.json"
printf '{"workspace.follow":"never","select.pixelPick":"layer"}\n' > "$FRAMELING_CONFIG_DIR/choices.json"
FRAMELING_WINDOW=${W}x${H} FRAMELING_AUDIO=null WGPU_BACKEND=${WGPU_BACKEND:-vulkan} "$BIN" "$work/scene.frameling" --workspace draw >"$work/app.log" 2>&1 & pids+=($!)
for _ in $(seq 1 120); do WIN=$(xdotool search --name 'Frameling$' 2>/dev/null | head -1 || true); [ -n "${WIN:-}" ] && break; sleep 0.25; done
[ -n "${WIN:-}" ] || { echo "no window; see $work/app.log" >&2; exit 1; }
xdotool windowmove "$WIN" 0 0; xdotool windowsize "$WIN" $W $H; sleep 3
xdotool windowfocus --sync "$WIN" 2>/dev/null
xdotool mousemove 1458 165; sleep 0.3; xdotool click 1; sleep 1.0
xdotool mousemove 700 800; sleep 0.3; xdotool key v; sleep 0.8
if [ -n "$shot_only" ]; then import -window root "$out/start-$theme.png"; echo "wrote $out/start-$theme.png"; exit 0; fi
ffmpeg -y -loglevel error -f x11grab -draw_mouse 1 -framerate 30 -video_size ${W}x${H} -i ":$D+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$work/raw.mp4" >/dev/null 2>&1 </dev/null & rec=$!
sleep 1.0
glide() { local x0=$1 y0=$2 x1=$3 y1=$4 n=$5; for i in $(seq 1 $n); do xdotool mousemove $((x0 + (x1 - x0) * i / n)) $((y0 + (y1 - y0) * i / n)); sleep 0.025; done; }
px=700; py=800
for spot in $SPOTS; do
  x=${spot%,*}; y=${spot#*,}
  glide $px $py $x $y 18; sleep 0.4; xdotool click 1; sleep 1.4
  import -window root "$work/at-$x-$y.png"
  px=$x; py=$y
done
kill -INT $rec 2>/dev/null; wait $rec 2>/dev/null
ffmpeg -y -loglevel error -i "$work/raw.mp4" -c:v libx264 -preset slow -crf 22 -pix_fmt yuv420p -vf "crop=${CROP:-1500:950:0:0}" -movflags +faststart -an "$out/select-pixels-$theme.mp4"
cp "$work"/at-*.png "$out/" 2>/dev/null
echo "wrote $out/select-pixels-$theme.mp4"
