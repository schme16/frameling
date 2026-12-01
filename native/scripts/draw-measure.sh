#!/bin/bash
# Times drawing in the native app on a hidden X display, never on the desktop someone is using: the pen path (the stand-in test pen
# `FRAMELING_PEN_TEST_DEVICE=XTEST`, see pen-measure.sh) into the brush, with the line shown live as it grows.
#
#   native/scripts/draw-measure.sh        (BIN=... for another build, DOC=... for the file drawn on, OUT=... for the picture)
#
# A slow circle (125 reports a second), then a fast scribble of 1,500 moves (250 a second). When each stroke is lifted the app (run with
# `--stats`) prints: the time from a pen sample reaching the queue to the live picture of the line being on the card (average and
# worst over the stroke), what one live picture costs to build and to draw, and how many frames went over the 20 ms a frame is
# allowed. No GPU is in the room under Xvfb, so the card is the software one: the numbers are the code's, a real card is faster.
set -euo pipefail

if [ -z "${FRAMELING_IN_XVFB:-}" ]; then
    export FRAMELING_IN_XVFB=1
    exec xvfb-run -a -s "-screen 0 1600x1000x24" "$0" "$@"
fi

cd "$(dirname "$0")/.."
BIN=${BIN:-target/release/frameling}
OUT=${OUT:-target/captures}
DOC=${DOC:-}
mkdir -p "$OUT"
WORK=$(mktemp -d)
cleanup() { [ -n "${APID:-}" ] && kill "$APID" 2>/dev/null || true; rm -rf "$WORK"; }
trap cleanup EXIT

mkdir -p "$WORK/config"; printf '{"showWelcome":false}' > "$WORK/config/shell.json"
FRAMELING_PEN_TEST_DEVICE=XTEST FRAMELING_CONFIG_DIR="$WORK/config" FRAMELING_WINDOW=1400x900 "$BIN" --stats $DOC > "$WORK/app.log" 2>&1 &
APID=$!
sleep 6
WIN=$(xdotool search --name Frameling | head -1)
xdotool windowmove "$WIN" 0 0

python3 - "$WORK" <<'PY'
import math, sys
def path(n, f, gap):
    pts = [f(i) for i in range(n)]
    out, (px, py) = [], pts[0]
    for x, y in pts[1:]:
        out += ["mousemove_relative", "--", str(x - px), str(y - py), "sleep", gap]
        px, py = x, y
    return pts[0], out
work = sys.argv[1]
# Paced like a pen: 125 reports a second for the circle, 250 for the scribble.
(cx, cy), circle = path(60, lambda i: (int(500 + 300 * math.cos(i / 9.5)), int(330 + 150 * math.sin(i / 9.5))), "0.008")
open(work + "/circle", "w").write(" ".join(["mousemove", str(cx), str(cy), "mousedown", "1"] + circle + ["mouseup", "1"]))
(sx, sy), scribble = path(1500, lambda i: (int(300 + 250 * math.sin(i / 37.0) + 60 * math.sin(i / 5.0)), int(330 + 120 * math.cos(i / 23.0) + 40 * math.cos(i / 3.0))), "0.004")
open(work + "/scribble", "w").write(" ".join(["mousemove", str(sx), str(sy), "mousedown", "1"] + scribble + ["mouseup", "1"]))
PY
sleep 0.5
xdotool $(cat "$WORK/circle")
sleep 1.5
xdotool $(cat "$WORK/scribble")
sleep 2.5
import -window root "$OUT/draw-measure.png"
grep -E "^draw:" "$WORK/app.log" || { echo "no draw lines; the log:"; tail -5 "$WORK/app.log"; }
echo "picture: $OUT/draw-measure.png"
