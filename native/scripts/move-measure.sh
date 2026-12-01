#!/bin/bash
# Times moving a selection in the native app on a hidden X display (never the desktop someone is using): a made-up page of many
# strokes (STROKES, default 4000), all picked with Select all, then dragged about with the mouse a few times. The app (run with
# `--stats`) prints, when each drag is let go, the median and 95th percentile of the frames' work through it and the longest one.
#
#   native/scripts/move-measure.sh        (BIN=... for another build, STROKES=... for how many lines, MOVES=... for how many drags,
#   MODE=one|marquee|all for what is moved)
set -euo pipefail

if [ -z "${FRAMELING_IN_XVFB:-}" ]; then
    export FRAMELING_IN_XVFB=1
    exec xvfb-run -a -s "-screen 0 1600x1000x24" "$0" "$@"
fi

cd "$(dirname "$0")/.."
BIN=${BIN:-target/release/frameling}
STROKES=${STROKES:-4000}
MOVES=${MOVES:-4}
MODE=${MODE:-one}
OUT=${OUT:-target/captures}
mkdir -p "$OUT"
WORK=$(mktemp -d)
cleanup() { [ -n "${APID:-}" ] && kill "$APID" 2>/dev/null || true; rm -rf "$WORK"; }
trap cleanup EXIT

python3 - "$WORK" "$STROKES" <<'PY'
import json, math, os, random, sys, zipfile
work, n = sys.argv[1], int(sys.argv[2])
random.seed(7)
brush = {"size": 3, "thinning": 0.6, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0, "taperEnd": 0, "capStart": True, "capEnd": True}
shapes = []
for i in range(n):
    x, y = random.uniform(20, 1260), random.uniform(20, 700)
    a = random.uniform(0, 6.28)
    pts = [{"x": x + 6 * k * math.cos(a + 0.15 * k), "y": y + 6 * k * math.sin(a + 0.15 * k), "p": 0.5} for k in range(10)]
    shapes.append({"id": f"s{i}", "type": "stroke", "points": pts, "brush": dict(brush), "color": "#%02x%02x%02x" % (random.randint(0, 200), random.randint(0, 200), random.randint(0, 200)), "opacity": 1})
# A thick one at the top left to take hold of.
shapes.append({"id": "anchor", "type": "stroke", "points": [{"x": 120, "y": 100, "p": 0.5}, {"x": 260, "y": 100, "p": 0.5}], "brush": dict(brush, size=40), "color": "#1d1b26", "opacity": 1})
doc = {"format": "frameling", "version": 5, "lineage": True, "id": "d_move", "name": "Move", "width": 1280, "height": 720, "fps": 12, "length": 24, "background": "#ffffff",
       "layers": [{"id": "l1", "name": "Layer 1", "kind": "vector", "visible": True, "locked": False, "opacity": 1, "cels": [{"id": "c1", "start": 0, "length": 24, "drawingId": "d1"}]}],
       "drawings": {"d1": {"id": "d1", "kind": "vector", "shapes": shapes}}, "clips": [], "markers": [], "swatches": []}
with zipfile.ZipFile(os.path.join(work, "move.frameling"), "w") as z:
    z.writestr("manifest.json", json.dumps({"format": "frameling", "version": 5, "app": "move-measure", "created": "2026-12-01T00:00:00.000Z", "name": "Move"}))
    z.writestr("doc.json", json.dumps(doc))
PY

# The questions the tools ask are answered beforehand (the whole shape, and a new drawing on a held frame).
mkdir -p "$WORK/config"
echo '{"select.vectorScope":"whole","draw.heldFrame":"new-key","draw.sharedDrawing":"copy"}' > "$WORK/config/choices.json"
FRAMELING_CONFIG_DIR="$WORK/config" FRAMELING_WINDOW=1400x900 "$BIN" --stats "$WORK/move.frameling" > "$WORK/app.log" 2>&1 &
APID=$!
sleep 7
WIN=$(xdotool search --name Frameling | head -1)
xdotool windowmove "$WIN" 0 0
# No window manager gives the window the keyboard, so it is given it (keys then go to the tool shortcuts).
xdotool windowfocus "$WIN" 2>/dev/null || true
sleep 1
import -window root "$WORK/shot.png"
# Where the page is: the white rectangle on the screen (the strokes are coloured, the page is the largest white area).
read -r PX PY PW PH < <(python3 - "$WORK/shot.png" <<'PY'
import sys
from PIL import Image
im = Image.open(sys.argv[1]).convert("RGB"); w, h = im.size; px = im.load()
xs, ys = [], []
for y in range(0, h, 2):
    for x in range(0, w, 2):
        if px[x, y] == (255, 255, 255):
            xs.append(x); ys.append(y)
print(min(xs), min(ys), max(xs) - min(xs), max(ys) - min(ys))
PY
)
SC=$(python3 -c "print($PW / 1280.0)")
AX=$(python3 -c "print(int($PX + 190 * $SC))"); AY=$(python3 -c "print(int($PY + 100 * $SC))")
echo "page at $PX,$PY, ${PW}x${PH} px, taken hold of at $AX,$AY"
xdotool mousemove "$AX" "$AY"; sleep 0.3
# Select tool (V), then what is moved: MODE=one is just the thick line (a click on it), MODE=marquee a box round it that takes about
# STROKES x 6% more with it, MODE=all every line.
xdotool key v; sleep 0.3
pick() {
    case "$MODE" in
        all) xdotool key ctrl+a ;;
        marquee) xdotool mousemove $((PX - 20)) $((PY - 20)) sleep 0.2 mousedown 1 sleep 0.1 mousemove_relative -- 60 40 sleep 0.05 mousemove $(python3 -c "print(int($PX + 300 * $SC), int($PY + 200 * $SC))") sleep 0.2 mouseup 1
 ;;
        *) xdotool mousemove "$AX" "$AY" sleep 0.2 click 1 ;;
    esac
    sleep 0.8
}
pick
# PERF=1 records where the time goes (perf), kept in OUT.
if [ -n "${PERF:-}" ]; then perf record -F 700 -g -o "$WORK/perf.data" -p "$APID" >/dev/null 2>&1 & PERFPID=$!; fi
for m in $(seq 1 "$MOVES"); do
    steps=""
    for i in $(seq 1 80); do
        dx=$(python3 -c "import math; print(int(6*math.cos($i/10.0+$m)))"); dy=$(python3 -c "import math; print(int(6*math.sin($i/10.0+$m)))")
        steps="$steps mousemove_relative -- $dx $dy sleep 0.012"
    done
    xdotool mousemove "$AX" "$AY" sleep 0.2 mousedown 1 sleep 0.1 $steps mouseup 1
    sleep 1.5
    xdotool key ctrl+z; sleep 1
    pick
done
if [ -n "${PERFPID:-}" ]; then kill -INT "$PERFPID"; sleep 2; perf report -i "$WORK/perf.data" --no-children --stdio -g none --percent-limit 1.2 2>/dev/null | grep -v "^#" | grep -v "^$" | head -40 > "$OUT/move-perf.txt"; fi
import -window root "$OUT/move-measure.png"; cp "$WORK/app.log" "$OUT/move-measure.log"
# Each drag is a long one (a click has few frames). The frames of every drag pooled: the median, 95th percentile and longest frame, and
# how many went over the 20 ms a frame is allowed.
python3 - "$WORK/app.log" <<'PY'
import sys
runs = [l.split()[1:] for l in open(sys.argv[1]) if l.startswith("frames:")]
runs = [[float(x) for x in r] for r in runs if len(r) >= 10]
every = sorted(x for r in runs for x in r)
if not every:
    print("no drags were measured"); sys.exit(1)
at = lambda p: every[min(len(every) - 1, max(0, int(-(-p * len(every) // 1)) - 1))]
print(f"move: {len(runs)} drags, {len(every)} frames: median {at(0.5):.1f} ms, 95th percentile {at(0.95):.1f} ms, longest {every[-1]:.1f} ms, {sum(1 for x in every if x > 20)} over 20 ms; first frame of each drag: " + " ".join(f"{r[1]:.1f}" for r in runs))
PY
