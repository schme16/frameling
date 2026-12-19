#!/bin/bash
# Copying between open drawings, on a hidden X display (never the desktop someone is using): two drawings open as tabs, a layer row
# dragged onto the other drawing's tab, then shapes dragged with Select onto a tab. One theme a run. BIN= picks the build.
# Needs xdotool, ffmpeg, ImageMagick.
#
#   native/scripts/send-tab-clip.sh <dark|light> <outDir>
set -u
theme=${1:-dark}; out=${2:-brand/ab/send-tab}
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
: > "$work/cmd"
FRAMELING_WINDOW=${W}x${H} FRAMELING_AUDIO=null "$BIN" "$work/docs/explosion-fx.frameling" --workspace animate --cmd-file "$work/cmd" >"$work/app.log" 2>&1 & pids+=($!)
for _ in $(seq 1 120); do WIN=$(xdotool search --onlyvisible --name 'Frameling$' 2>/dev/null | head -1 || true); [ -n "${WIN:-}" ] && break; sleep 0.25; done
[ -n "${WIN:-}" ] || { echo "no window; see $work/app.log" >&2; exit 1; }
xdotool windowmove "$WIN" 0 0; xdotool windowsize "$WIN" $W $H; sleep 3
xdotool windowfocus --sync "$WIN" 2>/dev/null
sleep 1
echo "open $work/docs/walk-cycle.frameling" >> "$work/cmd"; sleep 3
# The Layers panel, from the rail.
xdotool mousemove 1238 168; sleep 0.2; xdotool click 1; sleep 1.2
import -window root "$work/start.png"
ffmpeg -y -loglevel error -f x11grab -draw_mouse 1 -framerate 30 -video_size ${W}x${H} -i ":$D+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$work/raw.mp4" >/dev/null 2>&1 </dev/null & rec=$!
sleep 1.0
glide() { local x0=$1 y0=$2 x1=$3 y1=$4 n=$5; for i in $(seq 1 $n); do xdotool mousemove $((x0 + (x1 - x0) * i / n)) $((y0 + (y1 - y0) * i / n)); sleep 0.03; done; }
# The Walker layer row, dragged onto the first tab (explosion-fx).
LX=${LX:-1000}; LY=${LY:-181}; TX=${TX:-110}; TY=${TY:-64}
glide 700 300 $LX $LY 12; sleep 0.4; xdotool mousedown 1; sleep 0.2
glide $LX $LY $((LX - 40)) $((LY + 10)) 6; glide $((LX - 40)) $((LY + 10)) $TX $TY 30; sleep 0.8
import -window root "$work/over.png"
xdotool mouseup 1; sleep 2.0
import -window root "$work/dropped.png"
# Shapes dragged with Select onto the walk cycle's tab.
xdotool key v; sleep 0.5
SX=${SX:-430}; SY=${SY:-330}; T2X=${T2X:-310}
glide 900 400 $SX $SY 12; sleep 0.3; xdotool click 1; sleep 0.6
xdotool mousedown 1; sleep 0.2; glide $SX $SY $((SX + 20)) $((SY - 20)) 6; glide $((SX + 20)) $((SY - 20)) $T2X $TY 30; sleep 0.8
import -window root "$work/over2.png"
xdotool mouseup 1; sleep 2.0
import -window root "$work/dropped2.png"
kill -INT $rec 2>/dev/null; wait $rec 2>/dev/null
ffmpeg -y -loglevel error -i "$work/raw.mp4" -c:v libx264 -preset slow -crf 22 -pix_fmt yuv420p -vf "scale=960:-2" -movflags +faststart -an "$out/send-tab-$theme.mp4"
for f in start over dropped over2 dropped2; do cp "$work/$f.png" "$out/$f-$theme.png"; done
cp "$work/app.log" "$out/app-$theme.log"
echo "wrote $out/send-tab-$theme.mp4"
