#!/bin/bash
# The tool bar with its More dropdown open, on a hidden X display: a tool key pressed, then More clicked, at a chosen window width.
# BIN= picks the build (a before and an after for a comparison).
#
#   native/scripts/bar-fit-ab.sh <drawing.frameling> <dark|light> <outPrefix> <toolKeys> <width>
# toolKeys is what to press to pick the tool (xdotool syntax, e.g. "b" or "shift+t"). MORE=x,y is where the More button is (default: the
# bar's right end); CALIBRATE=1 stops before opening More (<out>-calibrate.png). Writes <out>-closed.png and <out>-open.png.
set -u
src=$1; theme=${2:-dark}; out=${3:-bar-fit-$theme}; keys=${4:-b}; W=${5:-1500}; H=950
root=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/debug/frameling}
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
FRAMELING_WINDOW=${W}x${H} FRAMELING_AUDIO=null WGPU_BACKEND=${WGPU_BACKEND:-vulkan} "$BIN" "$work/doc.frameling" ${RUN:-} >"$work/app.log" 2>&1 & pids+=($!)
for _ in $(seq 1 120); do WIN=$(xdotool search --name 'Frameling$' 2>/dev/null | head -1 || true); [ -n "${WIN:-}" ] && break; sleep 0.25; done
[ -n "${WIN:-}" ] || { echo "no window; see $work/app.log" >&2; tail -5 "$work/app.log" >&2; exit 1; }
xdotool windowmove "$WIN" 0 0; xdotool windowsize "$WIN" $W $H; sleep 3
xdotool windowfocus --sync "$WIN" 2>/dev/null
# Click the page first so the keys go to the canvas, then pick the tool.
xdotool mousemove $((W / 2)) $((H / 2)); sleep 0.3
xdotool key --clearmodifiers $keys; sleep 0.8
xdotool mousemove 5 400; sleep 0.8
import -window root "$out-closed.png"
[ -n "${CALIBRATE:-}" ] && exit 0
at() { echo "${1%,*} ${1#*,}"; }
MORE=${MORE:-$((W - 90)),${BAR_Y:-100}}
xdotool mousemove $(at "$MORE"); sleep 0.4; xdotool click 1; sleep 1.0
xdotool mousemove $((W / 2)) $((H - 20)); sleep 0.6
import -window root "$out-open.png"
