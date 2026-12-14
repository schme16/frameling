#!/bin/bash
# The layer's right-click Effects list and the double-click Layer window, on a hidden X display.
#
#   native/scripts/layer-fx-menu-ab.sh <drawing.frameling> <dark|light> <outPrefix>
# ROW=x,y is the layer row to click (default: the second row of the Layers panel); CALIBRATE=1 stops after <out>-calibrate.png.
# BIN= picks the build. Writes <out>-menu.png (Effects unfolded) and <out>-window.png.
set -u
src=$1; theme=${2:-dark}; out=${3:-layer-fx-$theme}; W=${W:-1500}; H=${H:-950}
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
printf '{"theme":"%s","look":"cosy","showWelcome":false,"firstDrawn":true,"showQuill":false}\n' "$theme" > "$FRAMELING_CONFIG_DIR/shell.json"
FRAMELING_WINDOW=${W}x${H} FRAMELING_AUDIO=null WGPU_BACKEND=${WGPU_BACKEND:-vulkan} "$BIN" "$work/doc.frameling" --workspace animate --run view.panel.layers --run effects.add.glow ${RUN:-} >"$work/app.log" 2>&1 & pids+=($!)
for _ in $(seq 1 120); do WIN=$(xdotool search --name 'Frameling$' 2>/dev/null | head -1 || true); [ -n "${WIN:-}" ] && break; sleep 0.25; done
[ -n "${WIN:-}" ] || { echo "no window; see $work/app.log" >&2; tail -5 "$work/app.log" >&2; exit 1; }
xdotool windowmove "$WIN" 0 0; xdotool windowsize "$WIN" $W $H; sleep 4
at() { echo "${1%,*} ${1#*,}"; }
# TAB=x,y is the Layers tab in the right rail (default under the Properties one); it brings the panel forward.
xdotool mousemove $(at "${TAB:-$((W - 43)),165}"); sleep 0.3; xdotool click 1; sleep 1.0
xdotool mousemove 5 400; sleep 0.8
import -window root "$out-calibrate.png"
[ -n "${CALIBRATE:-}" ] && exit 0
ROW=${ROW:-$((W - 160)),300}
# Right-click the row, unfold Effects (EFFECTS_AT is its heading), shoot.
xdotool mousemove $(at "$ROW"); sleep 0.4; xdotool mousedown 3; sleep 0.12; xdotool mouseup 3; sleep 1.0
[ -n "${EFFECTS_AT:-}" ] && { xdotool mousemove $(at "$EFFECTS_AT"); sleep 0.3; xdotool click 1; sleep 0.8; }
import -window root "$out-menu.png"
# Click an empty spot of the panel to close the menu (no window manager here, so Escape has nowhere to go).
xdotool mousemove $(at "${AWAY:-$((W - 330)),600}"); sleep 0.3; xdotool click 1; sleep 0.6
# Double-click the row off its name (the grip at ROW_GRIP), shoot the window.
GRIP=${ROW_GRIP:-$((W - 330)),300}
xdotool mousemove $(at "$GRIP"); sleep 0.3; xdotool click --repeat 2 --delay 120 1; sleep 1.2
xdotool mousemove 5 5; sleep 0.8
import -window root "$out-window.png"
