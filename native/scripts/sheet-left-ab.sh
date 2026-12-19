#!/bin/bash
# A tool held down across a sprite sheet (three boards side by side), on a hidden X display: a picture before the pen lifts and one after.
# BIN= picks the build (a before and an after for a comparison). Scenes:
#   eraser   a pencil line is drawn across first (<out>-line.png), then rubbed out with the eraser as far as the middle of the second board
#            (the held picture is the eraser's preview, before the pen lifts)
#   spray    the spray along the top
#   rect     a rectangle dragged from the first board to the last
#   gradient a gradient dragged from the first board to the last
#   select   a selection box dragged from the first board onto the next
#
#   native/scripts/sheet-left-ab.sh <scene> <dark|light> <outPrefix>      writes <outPrefix>-held.png and <outPrefix>-done.png
set -u
scene=${1:-eraser}; theme=${2:-dark}; out=${3:-sheet-left-$scene-$theme}
root=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/debug/frameling}
W=1500; H=700
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT
free_display() { n=${1:-300}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
D=$(free_display 300); Xvfb ":$D" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
export DISPLAY=:$D
mkdir -p "$work/cfg"
python3 "$(dirname "$0")/sheet-gap-doc.py" "$work/sheet.frameling"
export FRAMELING_CONFIG_DIR=$work/cfg
printf '{"theme":"%s","look":"cosy","showWelcome":false,"firstDrawn":true}\n' "$theme" > "$FRAMELING_CONFIG_DIR/shell.json"
FRAMELING_WINDOW=${W}x${H} FRAMELING_AUDIO=null WGPU_BACKEND=${WGPU_BACKEND:-vulkan} "$BIN" "$work/sheet.frameling" --workspace pixel >"$work/app.log" 2>&1 & pids+=($!)
for _ in $(seq 1 120); do WIN=$(xdotool search --name 'Frameling$' 2>/dev/null | head -1 || true); [ -n "${WIN:-}" ] && break; sleep 0.25; done
[ -n "${WIN:-}" ] || { echo "no window; see $work/app.log" >&2; tail -5 "$work/app.log" >&2; exit 1; }
xdotool windowmove "$WIN" 0 0; xdotool windowsize "$WIN" $W $H; sleep 3
xdotool windowfocus --sync "$WIN" 2>/dev/null
xdotool key ctrl+alt+0; sleep 1.2
xdotool key p; sleep 0.3; xdotool mousemove 216 313 click 1; sleep 0.4; xdotool mousemove 700 300; sleep 0.8
[ -n "${CALIBRATE:-}" ] && { import -window root "$out-calibrate.png"; exit 0; }
# Where the three boards sit on the screen (set by looking at the calibration picture).
X0=${X0:-505}; X1=${X1:-1105}; Y0=${Y0:-182}; Y1=${Y1:-350}
drag() { # x0 y0 x1 y1 steps : press, drag, leave the pen down
  xdotool mousemove $1 $2; sleep 0.3; xdotool mousedown 1
  for i in $(seq 1 $5); do xdotool mousemove $(($1 + ($3 - $1) * i / $5)) $(($2 + ($4 - $2) * i / $5)); sleep 0.03; done
}
pick() { xdotool key "$1"; sleep 0.3; }
case $scene in
  eraser)
    pick p; drag $X0 $Y0 $X1 $Y0 70; xdotool mouseup 1; sleep 0.6
    xdotool mousemove 700 640; sleep 0.5; import -window root "$out-line.png"
    pick e; drag $X0 $Y0 $((X0 + (X1 - X0) * 6 / 10)) $Y0 42 ;;
  spray)
    xdotool key ctrl+k; sleep 0.5; xdotool type --delay 40 "spray"; sleep 0.6; xdotool key Return; sleep 0.6
    xdotool mousemove 700 640; sleep 0.3
    drag $X0 $Y0 $X1 $Y0 70 ;;
  rect)
    pick r; drag $X0 $Y0 $X1 $Y1 40 ;;
  gradient)
    pick f; drag $X0 $((Y0 + 20)) $X1 $((Y0 + 20)) 60 ;;
  select)
    pick v; drag $X0 $Y0 $((X0 + 300)) $Y1 30 ;;
esac
sleep 0.6; import -window root "$out-held.png"
xdotool mouseup 1; sleep 1.0; xdotool mousemove 700 640; sleep 0.8
import -window root "$out-done.png"
echo "wrote $out-held.png $out-done.png"
