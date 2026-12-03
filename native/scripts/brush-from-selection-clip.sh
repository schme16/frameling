#!/bin/bash
# Brush from selection in the native app, on a hidden X display (never the desktop someone is using): a short H.264 clip of drawing a little
# shape, picking round it, turning it into a brush (Ctrl+Alt+B) and stamping it with clicks and a drag. One theme a run.
# Needs xdotool, ffmpeg and ImageMagick.
#
#   native/scripts/brush-from-selection-clip.sh <dark|light> <outFile.mp4>
set -u
theme=${1:-dark}; out=${2:-brush-from-selection-$theme.mp4}
root=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/debug/frameling}
W=1500; H=950
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT
free_display() { n=${1:-290}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
D=$(free_display 290); Xvfb ":$D" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
export DISPLAY=:$D
mkdir -p "$work/blank" "$work/cfg"
cat > "$work/blank/doc.json" <<JSON
{"format":"frameling","version":5,"lineage":true,"id":"d_blank","name":"Untitled","width":256,"height":256,"fps":12,"length":4,"background":"#ffffff","layers":[{"id":"l1","name":"Pixels","kind":"pixel","pixelSize":8,"visible":true,"locked":false,"opacity":1,"cels":[]}],"drawings":{},"clips":[],"markers":[],"swatches":[]}
JSON
printf '{"format":"frameling","version":5,"app":"clip","created":"2026-12-01T00:00:00.000Z","name":"Blank"}' > "$work/blank/manifest.json"
(cd "$work/blank" && zip -q ../blank.frameling manifest.json doc.json)
export FRAMELING_CONFIG_DIR=$work/cfg
printf '{"theme":"%s","look":"cosy","showWelcome":false,"firstDrawn":true}\n' "$theme" > "$FRAMELING_CONFIG_DIR/shell.json"
FRAMELING_WINDOW=${W}x${H} FRAMELING_AUDIO=null WGPU_BACKEND=${WGPU_BACKEND:-vulkan} "$BIN" "$work/blank.frameling" --workspace pixel >"$work/app.log" 2>&1 & pids+=($!)
for _ in $(seq 1 120); do WIN=$(xdotool search --name 'Frameling$' 2>/dev/null | head -1 || true); [ -n "${WIN:-}" ] && break; sleep 0.25; done
[ -n "${WIN:-}" ] || { echo "no window; see $work/app.log" >&2; exit 1; }
xdotool windowmove "$WIN" 0 0; xdotool windowsize "$WIN" $W $H; sleep 3
xdotool windowfocus --sync "$WIN" 2>/dev/null; xdotool mousemove 700 400; sleep 0.8
ffmpeg -y -loglevel error -f x11grab -draw_mouse 0 -framerate 24 -video_size ${W}x${H} -i ":$D+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$work/raw.mp4" >/dev/null 2>&1 </dev/null & rec=$!
sleep 1.0
# The page, 32 art pixels across, as found on this screen in the Pixel workspace; a cell is about 14 screen pixels.
X0=583; Y0=153; CELL=13.97
at() { echo $(python3 -c "print(int(round($X0 + ($1 + 0.5) * $CELL)), int(round($Y0 + ($2 + 0.5) * $CELL)))"); }
move_to() { read x y <<<"$(at $1 $2)"; xdotool mousemove "$x" "$y"; sleep 0.3; }
drag() { # col,row col,row ...
  local first=1
  for c in "$@"; do
    col=${c%,*}; row=${c#*,}; read x y <<<"$(at $col $row)"
    if [ $first = 1 ]; then xdotool mousemove "$x" "$y"; sleep 0.35; xdotool mousedown 1; first=0
    else
      read px py <<<"$(xdotool getmouselocation | sed 's/x:\([0-9]*\) y:\([0-9]*\).*/\1 \2/')"
      for i in $(seq 1 8); do xdotool mousemove $((px + (x - px) * i / 8)) $((py + (y - py) * i / 8)); sleep 0.04; done
    fi
  done
  sleep 0.3; xdotool mouseup 1; sleep 0.6
}
click() { move_to "$1" "$2"; xdotool click 1; sleep 0.9; }
key() { xdotool key --clearmodifiers "$@"; sleep 0.7; }
key p
drag 5,5 9,5 9,9
drag 5,7 7,7
key v
drag 4,4 11,11
sleep 0.8
key ctrl+alt+b
sleep 1.2
click 14 20
click 22 20
drag 10,26 28,26
move_to 16 12
sleep 1.0
kill -INT $rec 2>/dev/null; wait $rec 2>/dev/null
ffmpeg -y -loglevel error -i "$work/raw.mp4" -c:v libx264 -preset slow -crf 22 -pix_fmt yuv420p -vf "crop=560:520:520:130" -movflags +faststart -an "$out"
echo "wrote $out"
