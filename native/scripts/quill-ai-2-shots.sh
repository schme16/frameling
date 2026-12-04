#!/bin/bash
# Playing with Quill, in the native app on a hidden X display of its own (never the desktop someone is using). One scene and one theme a run:
#
#   rub    stroke his head and belly for hearts, then rub the pencils on his back and he hops
#   fetch  pick his ball up, fling it, and he chases it and bats it back; the rally count builds
#   treat  toss him the colour you draw with (click it, then drag it in) and he hops over and catches it
#   hops   he gets about on his own for a minute; the stretch with the most hops (and a jump onto the desk) is cut out, close up, so the
#          squash and stretch can be seen
#   still  the same as fetch with Reduce motion on (a check, not a clip): nothing flies, bounces or floats
#
#   BIN=<built frameling> native/scripts/quill-ai-2-shots.sh <dark|light> <outDir> <rub|fetch|treat|hops|still> [seed]
#
# Needs xdotool, ffmpeg, ImageMagick and Python with Pillow. Every run uses a throwaway FRAMELING_CONFIG_DIR. The app's own trace
# (FRAMELING_PET_TRACE=2) says where he and his ball are, which is how the pointer finds them.
set -u
theme=${1:-dark}; out=${2:-brand/ab/quill-ai-2}; scene=${3:-rub}; seed=${4:-1}
root=$(cd "$(dirname "$0")/../.." && pwd)
case "$out" in /*) ;; *) out="$root/$out";; esac
mkdir -p "$out"; out=$(cd "$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-${CARGO_TARGET_DIR:-$root/native/target}/debug/frameling}
name=${NAME:-$scene}
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; [ -n "${KEEP:-}" ] && echo "kept $work" || rm -rf "$work"; }
trap cleanup EXIT
free_display() { n=${1:-430}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
D=$(free_display 430); Xvfb ":$D" -screen 0 1600x1200x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.6
export DISPLAY=:$D
python3 "$root/native/help-media/make-docs.py" "$work/docs" >/dev/null
export FRAMELING_CONFIG_DIR=$work/cfg FRAMELING_AUDIO=null FRAMELING_PET_LOOK_MS=3600000 FRAMELING_AUTOMATION_DIR=$work/saved FRAMELING_PET_SEED=$seed FRAMELING_PET_TRACE=2
mkdir -p "$FRAMELING_CONFIG_DIR" "$work/saved"
# `--theme` starts from the default settings, so the reduced-motion check reads the settings file instead.
reduce=false; themearg=(--theme "$theme"); [ "$scene" = still ] && { reduce=true; themearg=(); }
printf '{"theme":"%s","showWelcome":false,"firstDrawn":true,"reduceMotion":%s}' "$theme" "$reduce" > "$FRAMELING_CONFIG_DIR/shell.json"
# No first-mark hint either: it would call him out of the house while it is up, and that is not what these clips are about.
printf '{"workspace.follow":"never","nudge.drawn":"off","nudge.page":"off"}\n' > "$FRAMELING_CONFIG_DIR/choices.json"
printf '{"shown":99}' > "$FRAMELING_CONFIG_DIR/nudges.json"
printf '{"x":1030,"y":10,"w":420,"h":760}' > "$FRAMELING_CONFIG_DIR/quill-house.json"
# Close enough for two tricks, three colours tasted, today as the last day so there is no welcome back.
printf '{"metAt":1,"closeness":40,"days":9,"lastDay":"%s","colours":["#e5484d","#3b82f6","#22a559"],"things":[],"seen":["trick:double-hop","trick:bow"],"presents":[],"lastPresentAt":0}' "$(date +%F)" > "$FRAMELING_CONFIG_DIR/quill-pet.json"
# Two drawings on his wall and a sprite on his floor.
python3 - "$FRAMELING_CONFIG_DIR/quill-made.json" <<'PY'
import sys, json, io, base64, time
from PIL import Image, ImageDraw
def url(im):
    b = io.BytesIO(); im.save(b, "PNG"); return "data:image/png;base64," + base64.b64encode(b.getvalue()).decode()
def drawing(bg, strokes):
    im = Image.new("RGBA", (96, 72), bg); d = ImageDraw.Draw(im)
    for col, pts in strokes: d.line(pts, fill=col, width=4, joint="curve")
    return im
a = drawing("#fffaf0", [("#e5484d", [(8, 56), (30, 14), (52, 52), (70, 20), (88, 54)]), ("#3b82f6", [(8, 62), (88, 62)])])
b = drawing("#eef6ff", [("#22a559", [(10, 20), (48, 58), (86, 18)]), ("#f5a524", [(10, 54), (48, 14), (86, 56)])])
rows = [".XXXXX.", "XXXXXXX", "XO.X.OX", "XXXXXXX", "XX...XX", ".XXXXX.", ".X...X."]
s = Image.new("RGBA", (28, 28), (0, 0, 0, 0)); d = ImageDraw.Draw(s)
for y, r in enumerate(rows):
    for x, c in enumerate(r):
        if c in "XO": d.rectangle([x * 4, y * 4, x * 4 + 3, y * 4 + 3], fill="#f5a524" if c == "X" else "#2a2540")
now = time.time() * 1000
json.dump([{"id": "d-a", "name": "A zig-zag", "kind": "drawing", "picture": url(a), "madeAt": now - 1000},
           {"id": "d-b", "name": "Two crossings", "kind": "drawing", "picture": url(b), "madeAt": now - 2000},
           {"id": "s-a", "name": "A small creature", "kind": "sprite", "picture": url(s), "madeAt": now - 3000}], open(sys.argv[1], "w"))
PY

"$BIN" "$work/docs/blank-vector.frameling" ${themearg[@]} --size 1000x1000 --workspace draw --colours "#d64034" --run quillPet.open >"$work/app.log" 2>&1 & app=$!; pids+=($app)
for _ in $(seq 1 160); do WIN=$(xdotool search --name 'Frameling$' 2>/dev/null | head -1 || true); [ -n "${WIN:-}" ] && break; sleep 0.25; done
[ -n "${WIN:-}" ] || { echo "no window; see $work/app.log" >&2; tail -5 "$work/app.log" >&2; exit 1; }
xdotool windowmove "$WIN" 0 0; sleep 6
xdotool windowfocus --sync "$WIN" 2>/dev/null || true
xdotool mousemove 120 700; sleep 0.5

shot() { import -window root "$work/full.png"; convert "$work/full.png" -crop "$2" +repage ${3:+-filter point -resize $3 +repage} "$out/$1-$theme.png"; }
if [ "$scene" = treat ]; then CROP=${CROP:-420x560+1030+10}; else CROP=${CROP:-420x330+1030+10}; fi
W=${CROP%%x*}; H=${CROP#*x}; H=${H%%+*}; OFF=${CROP#*+}; X=${OFF%+*}; Y=${OFF#*+}
ffmpeg -y -loglevel error -f x11grab -framerate 24 -video_size 1600x1100 -i ":$D+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$work/raw.mp4" >/dev/null 2>&1 </dev/null & rec=$!
t0=$(date +%s); recstart=$(date +%s.%N)
SCALE=2
[ "$scene" = hops ] && CUT=${CUT:-14}
case "$scene" in
  rub|fetch|treat|still)
    python3 "$root/native/scripts/quill-ai-2-drive.py" "$work/app.log" 1030 10 "${scene/still/fetch}"
    ;;
  hops)
    sleep "${SECS:-70}"
    ;;
esac
kill -INT $rec 2>/dev/null; wait $rec 2>/dev/null
cp "$work/raw.mp4" "$work/keep-raw.mp4"
SS=0
if [ "$scene" = hops ]; then
  # The stretch with the most hops in it, and a jump up onto the desk if there is one; close up on the room.
  read SS RL RW RB < <(python3 - "$work/app.log" "$recstart" <<'PY'
import re, sys
log, start = sys.argv[1], float(sys.argv[2])
rows = []
for line in open(log, errors="replace"):
    m = re.search(r"quill-trace ([\d.]+) pos room=([-\d.]+),([-\d.]+),([-\d.]+) q=([-\d.]+),([-\d.]+) .* hop=(\w+)", line)
    if m:
        rows.append((float(m.group(1)) - start, float(m.group(6)), m.group(7) == "true", float(m.group(3)), float(m.group(4)), float(m.group(2)), float(m.group(5))))
best = (-1, 5.0)
for t0 in [r[0] for r in rows if r[0] > 4]:
    win = [r for r in rows if t0 <= r[0] < t0 + 14]
    if len(win) < 40:
        continue
    hops = sum(1 for a, b in zip(win, win[1:]) if not a[2] and b[2])
    desk = 1 if any(r[1] > 15 for r in win) else 0
    far = sum(abs(b[6] - a[6]) for a, b in zip(win, win[1:]))
    score = hops + far / 30 + 6 * desk
    if score > best[0]:
        best = (score, t0)
r = rows[-1] if rows else (0, 0, False, 184, 400, 12, 0)
print("%.1f %d %d %d" % (max(best[1] - 0.5, 0), r[5], r[4], r[3]))
PY
)
  W=$RW; H=184; X=$((1030 + RL)); Y=$((10 + RB - 184)); SCALE=3
fi
grep "quill-trace" "$work/app.log" | grep -v ' pos ' | awk -v s="$recstart" '{t=$2 - s; $1=""; $2=""; printf "%6.1fs%s\n", t, $0}' > "$out/$scene-$theme.trace" || true
ffmpeg -y -loglevel error -ss "$SS" -i "$work/raw.mp4" -c:v libx264 -preset slow -crf 22 -pix_fmt yuv420p ${CUT:+-t $CUT} -vf "crop=$W:$H:$X:$Y,scale=$((W * SCALE)):$((H * SCALE)):flags=neighbor" -movflags +faststart -an "$out/$name-$theme.mp4"
echo "done: $out/$name-$theme.mp4 ($(( $(date +%s) - t0 )) s)"
