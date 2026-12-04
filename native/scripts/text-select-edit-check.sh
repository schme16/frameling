#!/bin/bash
# Double-clicking text with the Select tool to type into it, in the native app on a hidden X display (xdotool sends real clicks and
# keys): pick the text layer, Select tool, double-click a line of text, type, Esc. Writes before.png, typing.png and after.png into
# <outDir>. Never touches the desktop. (The native app has no look-through-camera switch in the editor yet, so a camera in the file is
# only on show while playing: typing through it can't be tried here.)
#
#   native/scripts/text-select-edit-check.sh <doc.frameling> <outDir> [x y]   (x y: where to double-click, in window pixels)
set -u
doc=$1; out=$2; cx=${3:-}; cy=${4:-}
root=$(cd "$(dirname "$0")/../.." && pwd)
BIN=${BIN:-$root/native/target/debug/frameling}
mkdir -p "$out"; work=$(mktemp -d)
W=1400; H=900
n=190; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done
Xvfb ":$n" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & xp=$!
trap 'kill $ap 2>/dev/null; kill $xp 2>/dev/null; rm -rf "$work"' EXIT
sleep 0.5
mkdir -p "$work/config"; printf '{"showWelcome":false}' > "$work/config/shell.json"
DISPLAY=:$n FRAMELING_CONFIG_DIR="$work/config" "$BIN" "$doc" --size ${W}x${H} --theme dark >/dev/null 2>&1 & ap=$!
sleep 9
w=$(DISPLAY=:$n xdotool search --onlyvisible --name 'Frameling' 2>/dev/null | head -1)
DISPLAY=:$n xdotool windowmove "$w" 0 0; DISPLAY=:$n xdotool windowfocus --sync "$w"; sleep 1
DISPLAY=:$n import -window root "$out/before.png"
if [ -n "$cx" ]; then
    DISPLAY=:$n xdotool mousemove 195 817 click 1; sleep 0.4
    DISPLAY=:$n xdotool key v; sleep 0.3
    DISPLAY=:$n xdotool mousemove $cx $cy click 1; sleep 0.15; DISPLAY=:$n xdotool click 1; sleep 0.8
    DISPLAY=:$n xdotool type --delay 80 "XYZ"; sleep 0.8
    DISPLAY=:$n import -window root "$out/typing.png"
    DISPLAY=:$n xdotool key Escape; sleep 0.8
    DISPLAY=:$n import -window root "$out/after.png"
fi
