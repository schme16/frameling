#!/bin/bash
# The tool wheel in the native app, on a hidden X display (never the desktop): a picture of it open with the pointer heading for a place,
# or a short H.264 clip of it opening and a tool being picked. One theme a run. BIN= picks the build.
#
#   native/scripts/wheel-shots.sh <still|pick|clip> <dark|light> <out.png|out.mp4>
# Env: DOC (a .frameling to open), HOVER="dx dy" (where the pointer flicks, in pixels from where it opened), CALM=1 (Reduce motion on),
#      SLOW=6 (a debug build runs the wheel's motion six times slower, to film or judge it; the waits stretch to match),
#      AIM2="-70 50" (mode clip: where the second flick goes, from where it opened),
#      OPEN_WAIT=0.1 (mode "opening": a picture that long after the key goes down, real seconds, key still held),
#      PICK_WAIT=0.1 (mode "pick": a picture that long after the let-go, real seconds).
set -u
mode=${1:-still}; theme=${2:-dark}; out=${3:-wheel-$theme.png}
BIN=${BIN:-$(cd "$(dirname "$0")/../.." && pwd)/native/target/debug/frameling}
DOC=${DOC:-}
HOVER=${HOVER:-"62 -36"}
W=1280; H=800
work=$(mktemp -d); pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT
free_display() { n=${1:-300}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
D=$(free_display $((300 + RANDOM % 200))); Xvfb ":$D" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.6
export DISPLAY=:$D
mkdir -p "$work/cfg"
export FRAMELING_CONFIG_DIR=$work/cfg
SLOW=${SLOW:-1}
# Long enough for the wheel's open or goodbye to play out at that speed.
mw=$(awk "BEGIN{print 0.35*$SLOW}")
[ "$SLOW" != 1 ] && export FRAMELING_WHEEL_SLOW=$SLOW
calm=false; [ "${CALM:-0}" = 1 ] && calm=true
printf '{"theme":"%s","look":"cosy","showWelcome":false,"firstDrawn":true,"reduceMotion":%s}\n' "$theme" $calm > "$FRAMELING_CONFIG_DIR/shell.json"
printf '{"workspace.follow":"never"}\n' > "$FRAMELING_CONFIG_DIR/choices.json"
FRAMELING_WINDOW=${W}x${H} FRAMELING_AUDIO=null WGPU_BACKEND=${WGPU_BACKEND:-vulkan} "$BIN" ${DOC:+"$DOC"} --size ${W}x${H} --workspace draw >"$work/app.log" 2>&1 & pids+=($!)
for _ in $(seq 1 160); do WIN=$(xdotool search --name 'Frameling$' 2>/dev/null | head -1 || true); [ -n "${WIN:-}" ] && break; sleep 0.25; done
[ -n "${WIN:-}" ] || { echo "no window; see $work/app.log" >&2; cat "$work/app.log" | tail -5 >&2; exit 1; }
xdotool windowmove "$WIN" 0 0; xdotool windowsize "$WIN" $W $H; sleep 3
xdotool windowfocus --sync "$WIN" 2>/dev/null
CX=${CX:-500}; CY=${CY:-380}
xdotool mousemove $CX $CY; sleep 0.8
rec=""
if [ "$mode" = clip ]; then
  ffmpeg -y -loglevel error -f x11grab -draw_mouse 0 -framerate 30 -video_size ${W}x${H} -i ":$D+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$work/raw.mp4" >/dev/null 2>&1 </dev/null & rec=$!
  sleep 0.8
fi
set -- $HOVER; HX=$1; HY=$2
set -- ${AIM2:-"-70 50"}; AX=$1; AY=$2
xdotool keydown grave
if [ "$mode" = opening ]; then
  sleep ${OPEN_WAIT:-0.1}
  import -window root "$work/full.png"
  xdotool keyup grave; sleep 0.3
  convert "$work/full.png" -crop 640x600+$((CX - 320))+$((CY - 300)) +repage "$out"
  echo "wrote $out"; exit 0
fi
if [ "$mode" = clip ]; then sleep $(awk "BEGIN{print 0.5+$mw}"); else sleep $(awk "BEGIN{print 0.4+$mw}"); fi
# The flick: a few small steps toward the place.
for i in 1 2 3 4 5 6; do xdotool mousemove $((CX + HX * i / 6)) $((CY + HY * i / 6)); sleep 0.03; done
sleep 0.7
if [ "$mode" = pick ]; then
  # Let go: the rest fan in and the picked one flies to the middle. PICK_WAIT is how long after the let-go the picture is taken.
  xdotool keyup grave; sleep ${PICK_WAIT:-0.3}
  import -window root "$work/full.png"
  convert "$work/full.png" -crop 640x600+$((CX - 320))+$((CY - 300)) +repage "$out"
elif [ "$mode" = still ]; then
  import -window root "$work/full.png"
  xdotool keyup grave; sleep 0.3
  convert "$work/full.png" -crop 640x600+$((CX - 320))+$((CY - 300)) +repage "$out"
else
  sleep 0.6
  # A second flick, to another place, so the swell is seen moving on.
  for i in 1 2 3 4 5 6; do xdotool mousemove $((CX + HX + (AX - HX) * i / 6)) $((CY + HY + (AY - HY) * i / 6)); sleep 0.03; done
  sleep 0.7
  xdotool keyup grave; sleep $(awk "BEGIN{print 0.7+$mw}")
  kill -INT $rec 2>/dev/null; wait $rec 2>/dev/null
  ffmpeg -y -loglevel error -i "$work/raw.mp4" -c:v libx264 -preset slow -crf 22 -pix_fmt yuv420p -vf "crop=640:600:$((CX - 320)):$((CY - 300))" -movflags +faststart -an "$out"
fi
echo "wrote $out"
