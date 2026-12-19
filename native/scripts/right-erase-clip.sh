#!/bin/bash
# With the pencil on a pixel layer, on a hidden X display, filmed: a line drawn with the left button, a right drag across it (rubs out),
# then a quick right-click (the right-click menu). BIN= picks the build (a before and an after for a comparison).
#
#   native/scripts/right-erase-clip.sh <drawing.frameling> <dark|light> <out.mp4>
# RUN= start-up flags that open something with a pixel layer (a tile: "--run tiles.nextTile --run tiles.edit"). CROP=WxH+X+Y for the clip.
set -u
src=$1; theme=${2:-dark}; out=${3:-right-erase-$theme.mp4}
root=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/debug/frameling}
W=1500; H=950
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT
free_display() { n=${1:-300}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
D=$(free_display 300); Xvfb ":$D" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
export DISPLAY=:$D
mkdir -p "$work/cfg"
cp "$src" "$work/doc.frameling"
export FRAMELING_CONFIG_DIR=$work/cfg
printf '{"theme":"%s","look":"cosy","showWelcome":false,"firstDrawn":true}\n' "$theme" > "$FRAMELING_CONFIG_DIR/shell.json"
FRAMELING_WINDOW=${W}x${H} FRAMELING_AUDIO=null WGPU_BACKEND=${WGPU_BACKEND:-vulkan} "$BIN" "$work/doc.frameling" --workspace pixel ${RUN:-} >"$work/app.log" 2>&1 & pids+=($!)
for _ in $(seq 1 120); do WIN=$(xdotool search --name 'Frameling$' 2>/dev/null | head -1 || true); [ -n "${WIN:-}" ] && break; sleep 0.25; done
[ -n "${WIN:-}" ] || { echo "no window; see $work/app.log" >&2; tail -5 "$work/app.log" >&2; exit 1; }
xdotool windowmove "$WIN" 0 0; xdotool windowsize "$WIN" $W $H; sleep 3
xdotool windowfocus --sync "$WIN" 2>/dev/null
xdotool mousemove 806 390; sleep 0.3; xdotool key p; sleep 0.5
[ -n "${CALIBRATE:-}" ] && { import -window root "${out%.mp4}-calibrate.png"; exit 0; }
ffmpeg -loglevel error -y -f x11grab -framerate 30 -video_size ${W}x${H} -i ":$D" -t 9 "$work/raw.mkv" & ff=$!
sleep 0.5
drag() { # button x0 y0 x1 y1 steps
  xdotool mousemove $2 $3; sleep 0.2; xdotool mousedown $1
  for i in $(seq 1 $6); do xdotool mousemove $(($2 + ($4 - $2) * i / $6)) $(($3 + ($5 - $3) * i / $6)); sleep 0.03; done
  sleep 0.15; xdotool mouseup $1; sleep 0.6
}
drag 1 560 330 1060 330 40
drag 3 700 330 900 330 30
xdotool mousemove 800 480; sleep 0.4; xdotool click 3; sleep 2.0
xdotool key Escape; sleep 1.5
wait $ff
c=${CROP:-360x240+640+290}; IFS='x+' read -r cw ch cx cy <<< "$c"
ffmpeg -loglevel error -y -i "$work/raw.mkv" -vf "crop=$cw:$ch:$cx:$cy,scale=trunc(iw*2/2)*2:trunc(ih*2/2)*2" -c:v libx264 -pix_fmt yuv420p -crf 20 "$out"
