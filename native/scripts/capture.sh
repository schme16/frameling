#!/bin/bash
# Screenshots of the native Frameling on a hidden X display, never on the desktop someone is using.
#
#   native/scripts/capture.sh <steps.sh>
#
# Starts Xvfb (SIZE=WxH, default 1400x900), runs the debug build on it with a fresh settings folder, then sources <steps.sh>
# with these helpers:
#   move X Y        put the pointer at window coordinates (the window sits at 0,0)
#   click X Y       move there and click (left button)
#   key KEYS        xdotool key syntax, e.g. key ctrl+k
#   type TEXT       type text
#   pause SECONDS   let frames settle
#   shot NAME       PNG of the whole screen -> $OUT/NAME.png
# Output goes to $OUT (default native/target/captures). BIN=... captures another build. Pass FRAMELING_THEME=dark|light and
# FRAMELING_LOOK=cosy|crisp to start in that look (they are written into the fresh settings file).
set -euo pipefail

SIZE=${SIZE:-1400x900}
if [ -z "${FRAMELING_IN_XVFB:-}" ]; then
    export FRAMELING_IN_XVFB=1 SIZE
    exec xvfb-run -a -s "-screen 0 ${SIZE}x24" "$0" "$@"
fi

STEPS=$(realpath "$1"); shift
cd "$(dirname "$0")/.."
OUT=${OUT:-target/captures}
mkdir -p "$OUT"

export FRAMELING_CONFIG_DIR=${FRAMELING_CONFIG_DIR:-$(mktemp -d)}
mkdir -p "$FRAMELING_CONFIG_DIR"
printf '{"theme":"%s","look":"%s","keymapSet":"%s","showWelcome":false}\n' "${FRAMELING_THEME:-dark}" "${FRAMELING_LOOK:-cosy}" "${FRAMELING_KEYS:-frameling}" > "$FRAMELING_CONFIG_DIR/shell.json"
# SHELL_EXTRA='"darkTheme":"strawberry-night"' adds more settings to that file.
[ -n "${SHELL_EXTRA:-}" ] && sed -i "s|^{|{${SHELL_EXTRA},|" "$FRAMELING_CONFIG_DIR/shell.json"
export FRAMELING_WINDOW=${SIZE}

black() { [ "$(import -window root -colorspace gray -format '%[fx:maxima]' info: 2>/dev/null)" = 0 ]; }

APP=""
cleanup() { [ -n "$APP" ] && kill "$APP" 2>/dev/null || true; }
trap cleanup EXIT

for attempt in 1 2; do
    WGPU_BACKEND=${WGPU_BACKEND:-vulkan} "${BIN:-./target/debug/frameling}" "$@" > "$OUT/frameling.log" 2>&1 &
    APP=$!
    WIN=""
    for _ in $(seq 1 80); do
        WIN=$(xdotool search --name 'Frameling$' 2>/dev/null | head -1 || true)
        [ -n "$WIN" ] && break
        sleep 0.25
    done
    [ -n "$WIN" ] || { echo "Frameling's window never appeared; see $OUT/frameling.log" >&2; exit 1; }
    xdotool windowmove "$WIN" 0 0
    xdotool windowsize "$WIN" "${SIZE%x*}" "${SIZE#*x}"
    for _ in $(seq 1 40); do black || break; sleep 0.25; done
    black || break
    kill "$APP" 2>/dev/null; wait "$APP" 2>/dev/null || true; APP=""
    [ "$attempt" = 2 ] && { echo "The window stayed black on $DISPLAY; see $OUT/frameling.log" >&2; exit 1; }
    echo "The window stayed black; starting it again" >&2
    sleep 1
done
sleep ${SETTLE:-1.5}

focus() { xdotool windowfocus --sync "$WIN" 2>/dev/null || true; }
move() { xdotool mousemove "$1" "$2"; sleep 0.15; }
click() { move "$1" "$2"; xdotool click 1; sleep 0.25; }
key() { focus; xdotool key --clearmodifiers "$@"; sleep 0.35; }
type() { focus; xdotool type --delay 40 "$1"; sleep 0.4; }
pause() { sleep "$1"; }
shot() { import -window root "$OUT/$1.png"; }

source "$STEPS"
