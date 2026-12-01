#!/bin/bash
# Pictures of the native dock on a hidden X display, never on the desktop someone is using.
#
#   native/scripts/dock-shots.sh NAME [FILE]
#
# NAME is a layout for the shell to set up (FRAMELING_DOCK_DEMO, e.g. split, float, drag, split+drag). Environment:
#   PREFS_JSON='{"rightSide":"tabs"}'  more settings to start with (the Electron app's field names)
#   THEME=dark|light  LOOK=cosy|crisp  SIZE=WxH of the main window (default 1400x900)  OUT=folder (default target/captures)
#   SCREENS=2   two monitors side by side (the display is twice as wide, split into two with RandR), the main window on the left one
#   FLOAT_AT=x,y   where a floating window goes on the desktop
set -euo pipefail

if [ -z "${FRAMELING_IN_XVFB:-}" ]; then
    export FRAMELING_IN_XVFB=1
    W=${SIZE:-1400x900}; W=${W%x*}; H=${SIZE:-1400x900}; H=${H#*x}
    TOTAL=$W; [ "${SCREENS:-1}" = 2 ] && TOTAL=$((W * 2))
    exec xvfb-run -a -s "-screen 0 ${TOTAL}x${H}x24" "$0" "$@"
fi

NAME=$1; shift
FILE=${1:-../test/fixtures/pan-fill-gap.frameling}
SIZE=${SIZE:-1400x900}
MW=${SIZE%x*}; MH=${SIZE#*x}
cd "$(dirname "$0")/.."
OUT=${OUT:-target/captures}
mkdir -p "$OUT"
export FRAMELING_CONFIG_DIR=${FRAMELING_CONFIG_DIR:-$(mktemp -d)}
# The theme and look are set in the settings file; what else it holds (the dock's layout) is left as it is.
python3 - "$FRAMELING_CONFIG_DIR/shell.json" "${THEME:-dark}" "${LOOK:-cosy}" "${PREFS_JSON:-{\}}" <<'PY'
import json, os, sys
path, theme, look, more = sys.argv[1:5]
d = json.load(open(path)) if os.path.exists(path) else {}
d.update(theme=theme, look=look, showWelcome=False)
d.update(json.loads(more))
json.dump(d, open(path, "w"))
PY
export FRAMELING_WINDOW=$SIZE FRAMELING_DOCK_DEMO=$NAME
[ -n "${FLOAT_AT:-}" ] && export FRAMELING_FLOAT_AT=$FLOAT_AT
if [ "${SCREENS:-1}" = 2 ]; then
    xrandr --setmonitor left "${MW}/370x${MH}/230+0+0" none
    xrandr --setmonitor right "${MW}/370x${MH}/230+${MW}+0" none
fi

APP=""
trap '[ -n "$APP" ] && kill "$APP" 2>/dev/null || true' EXIT
for attempt in 1 2 3; do
    WGPU_BACKEND=vulkan "${BIN:-./target/debug/frameling}" "$FILE" > "$OUT/$NAME.log" 2>&1 &
    APP=$!
    WIN=""
    for _ in $(seq 1 80); do
        WIN=$(xdotool search --name 'Frameling$' 2>/dev/null | head -1 || true)
        [ -n "$WIN" ] && break
        sleep 0.25
    done
    [ -n "$WIN" ] || { echo "the window never appeared; see $OUT/$NAME.log" >&2; exit 1; }
    xdotool windowmove "$WIN" 0 0
    xdotool windowsize "$WIN" "$MW" "$MH"
    sleep 2
    # A window with nothing drawn yet is all black: try again.
    if [ "$(import -window root -crop ${MW}x${MH}+0+0 -colorspace gray -format '%[fx:maxima]' info: 2>/dev/null)" != 0 ]; then break; fi
    kill "$APP" 2>/dev/null; wait "$APP" 2>/dev/null || true; APP=""
done
# With no window manager, a window made later is not always on top: bring the dock's own windows forward.
for w in $(xdotool search --class frameling 2>/dev/null); do
    [ "$w" != "$WIN" ] && xdotool windowraise "$w" 2>/dev/null || true
done
sleep ${SETTLE:-1.5}
# STEPS=file: more to do first (it can use \$WIN, move the pointer with xdotool and take pictures with import).
[ -n "${STEPS:-}" ] && source "$STEPS"
import -window root "$OUT/$NAME.png"
