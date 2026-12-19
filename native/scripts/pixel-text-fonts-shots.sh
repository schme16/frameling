#!/bin/bash
# Pixel text kept as words, in several fonts, on a hidden X display: the page as it opens, then the same words clicked with the Text
# tool (they open for typing, their font on the bar). BIN= picks the build. CLICK=x,y is where the Text tool clicks (window pixels).
#
#   native/scripts/pixel-text-fonts-shots.sh <drawing.frameling> <dark|light> <out-prefix>
# Writes <out-prefix>-page.png, <out-prefix>-editing.png and <out-prefix>-more.png (the bar's More list open), all the whole window.
set -u
src=$1; theme=${2:-dark}; out=${3:-pixel-text-$theme}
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
FRAMELING_WINDOW=${W}x${H} FRAMELING_AUDIO=null WGPU_BACKEND=${WGPU_BACKEND:-vulkan} "$BIN" "$work/doc.frameling" --workspace pixel >"$work/app.log" 2>&1 & pids+=($!)
for _ in $(seq 1 120); do WIN=$(xdotool search --name 'Frameling$' 2>/dev/null | head -1 || true); [ -n "${WIN:-}" ] && break; sleep 0.25; done
[ -n "${WIN:-}" ] || { echo "no window; see $work/app.log" >&2; tail -5 "$work/app.log" >&2; exit 1; }
xdotool windowmove "$WIN" 0 0; xdotool windowsize "$WIN" $W $H; sleep 3
xdotool windowfocus --sync "$WIN" 2>/dev/null
xdotool mousemove 806 390; sleep 0.3; xdotool key t; sleep 0.8
import -window root "$out-page.png"
c=${CLICK:-700,330}
xdotool mousemove ${c%,*} ${c#*,}; sleep 0.2; xdotool click 1; sleep 0.3
xdotool key End; sleep 0.2; xdotool type --delay 80 ' and more'; sleep 0.8
import -window root "$out-editing.png"
# The bar's More list, with the font and size of the words being typed.
m=${MORE_AT:-1140,102}; xdotool mousemove ${m%,*} ${m#*,}; sleep 0.2; xdotool click 1; sleep 0.8
import -window root "$out-more.png"
