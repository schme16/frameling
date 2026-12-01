#!/bin/bash
# Times the native app's real X11 pen path on a hidden X display, never on the desktop someone is using.
#
#   native/scripts/pen-measure.sh            (BIN=... for another build; OUT=... for where the picture goes)
#
# Under Xvfb the only pointer is the test one `xdotool` moves, so the app is told to take it for a pen
# (FRAMELING_PEN_TEST_DEVICE=XTEST): every report goes the real way (XInput2 raw event, asking the server where the pointer is, the
# queue, the frame). Only relative moves are reports the listener sees (an absolute move is a warp), so the strokes are made of
# `mousemove_relative`. A slow circle, then a fast scribble of 1,500 moves sent as fast as xdotool can, and the app's own numbers
# (`--pen-debug`: samples a second, samples a frame, listener, queue and total time, device lag, frames over 20 ms) are printed with
# the count of what was sent, which every sample of should have arrived (none doubled, none dropped).
# This cannot say anything about a real tablet: pressure and tilt come from the device, and the stand-in has neither.
set -euo pipefail

if [ -z "${FRAMELING_IN_XVFB:-}" ]; then
    export FRAMELING_IN_XVFB=1
    exec xvfb-run -a -s "-screen 0 1600x1000x24" "$0" "$@"
fi

cd "$(dirname "$0")/.."
BIN=${BIN:-target/debug/frameling}
OUT=${OUT:-target/captures}
mkdir -p "$OUT"
WORK=$(mktemp -d)
cleanup() { [ -n "${APID:-}" ] && kill "$APID" 2>/dev/null || true; rm -rf "$WORK"; }
trap cleanup EXIT

mkdir -p "$WORK/config"; printf '{"showWelcome":false}' > "$WORK/config/shell.json"
FRAMELING_PEN_TEST_DEVICE=XTEST FRAMELING_CONFIG_DIR="$WORK/config" FRAMELING_WINDOW=1400x900 "$BIN" --pen-debug > "$WORK/app.log" 2>&1 &
APID=$!
sleep 6
WIN=$(xdotool search --name Frameling | head -1)
xdotool windowmove "$WIN" 0 0

SENT=$(python3 - "$WORK" <<'PY'
import math, sys
def path(n, f):
    pts = [f(i) for i in range(n)]
    out, (px, py) = [], pts[0]
    moves = 0
    for x, y in pts[1:]:
        if (x, y) != (px, py):
            moves += 1
        out += ["mousemove_relative", "--", str(x - px), str(y - py)]
        px, py = x, y
    return pts[0], out, moves
work = sys.argv[1]
(cx, cy), circle, m1 = path(60, lambda i: (int(600 + 160 * math.cos(i / 9.5)), int(500 + 110 * math.sin(i / 9.5))))
open(work + "/circle", "w").write(" ".join(["mousemove", str(cx), str(cy), "mousedown", "1"] + circle + ["mouseup", "1"]))
(sx, sy), scribble, m2 = path(1500, lambda i: (int(560 + 250 * math.sin(i / 37.0) + 60 * math.sin(i / 5.0)), int(700 + 120 * math.cos(i / 23.0) + 40 * math.cos(i / 3.0))))
open(work + "/scribble", "w").write(" ".join(["mousemove", str(sx), str(sy), "mousedown", "1"] + scribble + ["mouseup", "1"]))
print(m1 + m2 + 4)
PY
)
sleep 0.5
xdotool $(cat "$WORK/circle")
sleep 1
xdotool $(cat "$WORK/scribble")
sleep 2.5
import -window root "$OUT/pen-measure.png"
echo "sent $SENT reports (moves that moved, and the four button presses and releases)"
grep -E "^pen:" "$WORK/app.log" | grep -v " 0 samples in all" | tail -1
echo "picture: $OUT/pen-measure.png"
