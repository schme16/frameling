#!/bin/bash
# Quill's own mind, in the native app on a hidden X display of its own (never the desktop someone is using). Two scenes, one theme a run:
#
#   own   he is left alone for a couple of minutes and gets on with his day (window, cushion, desk, toy). The app prints what he picks
#         (FRAMELING_PET_TRACE=1), so the clip can be cut to the stretch that shows it.
#   draw  the same timeline whichever build is running, so before and after can sit side by side: quiet, then you draw (strokes without a
#         break), then you stop and leave him to it.
#
#   BIN=<built frameling> native/scripts/quill-ai-1-shots.sh <dark|light> <outDir> <own|draw> [seed]
#
# Needs xdotool, ffmpeg, ImageMagick and Python with Pillow. Every run uses a throwaway FRAMELING_CONFIG_DIR.
set -u
theme=${1:-dark}; out=${2:-brand/ab/quill-ai-1}; scene=${3:-own}; seed=${4:-1}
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
export FRAMELING_CONFIG_DIR=$work/cfg FRAMELING_AUDIO=null FRAMELING_PET_LOOK_MS=3600000 FRAMELING_AUTOMATION_DIR=$work/saved FRAMELING_PET_SEED=$seed FRAMELING_PET_TRACE=1
mkdir -p "$FRAMELING_CONFIG_DIR" "$work/saved"
printf '{"theme":"%s","showWelcome":false,"firstDrawn":true}' "$theme" > "$FRAMELING_CONFIG_DIR/shell.json"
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

"$BIN" "$work/docs/blank-vector.frameling" --theme "$theme" --size 1000x1000 --workspace draw --run quillPet.open >"$work/app.log" 2>&1 & app=$!; pids+=($app)
for _ in $(seq 1 160); do WIN=$(xdotool search --name 'Frameling$' 2>/dev/null | head -1 || true); [ -n "${WIN:-}" ] && break; sleep 0.25; done
[ -n "${WIN:-}" ] || { echo "no window; see $work/app.log" >&2; tail -5 "$work/app.log" >&2; exit 1; }
xdotool windowmove "$WIN" 0 0; sleep 6
xdotool windowfocus --sync "$WIN" 2>/dev/null || true
xdotool mousemove 120 700; sleep 0.5

shot() { import -window root "$work/full.png"; convert "$work/full.png" -crop "$2" +repage ${3:+-filter point -resize $3 +repage} "$out/$1-$theme.png"; }
# A scribble that goes on for about two seconds, then a short breath: you drawing without a break.
scribble() { # y
  local y=$1
  xdotool mousemove 230 "$y"; sleep 0.1; xdotool mousedown 1; sleep 0.1
  for i in 1 2 3 4 5 6 7 8 9 10 11 12; do
    xdotool mousemove $((230 + (i % 2) * 150 + i * 6)) $((y + (i % 3) * 7)); sleep 0.12
  done
  xdotool mouseup 1; sleep 0.5
}
CROP=${CROP:-420x330+1030+10}
W=${CROP%%x*}; H=${CROP#*x}; H=${H%%+*}; OFF=${CROP#*+}; X=${OFF%+*}; Y=${OFF#*+}
ffmpeg -y -loglevel error -f x11grab -framerate 24 -video_size 1600x1100 -i ":$D+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$work/raw.mp4" >/dev/null 2>&1 </dev/null & rec=$!
t0=$(date +%s); recstart=$(date +%s.%N)
case "$scene" in
  own)
    sleep "${SECS:-160}"
    ;;
  draw)
    sleep 15
    end=$(( $(date +%s) + 35 )); y=330
    while [ "$(date +%s)" -lt "$end" ]; do scribble "$y"; y=$((y + 9)); [ "$y" -gt 520 ] && y=330; done
    sleep 55
    ;;
esac
kill -INT $rec 2>/dev/null; wait $rec 2>/dev/null
cp "$work/raw.mp4" "$work/keep-raw.mp4"
grep "quill-trace" "$work/app.log" | awk -v s="$recstart" '{t=$2 - s; $1=""; $2=""; printf "%6.1fs%s\n", t, $0}' > "$out/$name-$theme.trace" || true
ffmpeg -y -loglevel error -i "$work/raw.mp4" -c:v libx264 -preset slow -crf 22 -pix_fmt yuv420p ${CUT:+-t $CUT} -vf "crop=$W:$H:$X:$Y,scale=$((W * 2)):$((H * 2)):flags=neighbor" -movflags +faststart -an "$out/$name-$theme.mp4"
echo "done: $out/$name-$theme.mp4 ($(( $(date +%s) - t0 )) s)"
