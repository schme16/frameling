#!/bin/bash
# The same tools used in the Electron app and in the native one, side by side: a short H.264 clip and a picture of the finished page,
# in one theme. Each app runs on a hidden X display of its own (never the desktop someone is using) and is drawn on by the X test
# extension (xdotool), the real way a pointer reaches a window. The strokes are the same in document pixels in both; each app's page
# is found on its screen from a picture, so the pointer lands where the page is. Needs `npm run build` in the repo, `cargo build
# --release -p fl-app` in native/, xdotool, ffmpeg, ImageMagick and Python with PIL.
#
#   native/scripts/tools-ab.sh <dark|light> <outDir> <shapes|select|fill|eyedrop|cut|options-rect|options-star|options-fill|options-eye>
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-tools-2}; scene=${3:-shapes}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/release/frameling}
W=1400; H=900
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT

free_display() { n=${1:-190}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
DA=$(free_display 190); Xvfb ":$DA" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
DB=$(free_display $((DA + 1))); Xvfb ":$DB" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5

# A blank page for the native app: a zip of a manifest and a document with one empty vector layer, as 1280 by 720 as Electron's.
mkdir -p "$work/blank"
cat > "$work/blank/doc.json" <<JSON
{"format":"frameling","version":5,"lineage":true,"id":"d_blank","name":"Untitled","width":1280,"height":720,"fps":12,"length":24,"background":"#ffffff","layers":[{"id":"l1","name":"Layer 1","kind":"vector","visible":true,"locked":false,"opacity":1,"cels":[]}],"drawings":{},"clips":[],"markers":[],"swatches":[]}
JSON
printf '{"format":"frameling","version":5,"app":"draw-ab","created":"2026-12-01T00:00:00.000Z","name":"Blank"}' > "$work/blank/manifest.json"
(cd "$work/blank" && zip -q ../blank.frameling manifest.json doc.json)

# Electron: its window on display A, a new drawing, the brush.
cat > "$work/steps.json" <<JSON
[
 {"eval": "__frameling.dock.applyWorkspace('draw'); __frameling.blank(true); true"},
 {"wait": 1200},
 {"eval": "if (window.__shotTheme) __frameling.prefs.set({ theme: window.__shotTheme }); true"},
 {"wait": 90000}
]
JSON
(cd "$root" && DISPLAY=:$DA SHOT_SHOW=1 SHOT_W=$W SHOT_H=$H timeout 100 npx electron scripts/shoot.cjs "$work/electron" "ab:cosy:$theme:$work/steps.json" >/dev/null 2>&1) & pids+=($!)
# Native: display B. The pointer is a mouse in both apps (the stand-in pen of pen-measure.sh would draw even-width lines, as a pen with
# no pressure does, where Electron's mouse lines thin with speed), so the two are drawn the same way.
(cd "$root/native" && DISPLAY=:$DB FRAMELING_CONFIG_DIR="$work/config" timeout 100 "$BIN" "$work/blank.frameling" --size ${W}x${H} --theme "$theme" >/dev/null 2>&1) & pids+=($!)
sleep 9
DISPLAY=:$DA import -window root "$work/a-before.png"
DISPLAY=:$DB import -window root "$work/b-before.png"

# Where each app's page is on its screen (the white rectangle, found in the dark picture and kept for the light one: the layout is the same).
cache="$root/native/target/draw-ab-pages.json"
if [ "$theme" = dark ] || [ ! -f "$cache" ]; then
python3 - "$work" "$cache" <<'PY'
import json, sys
from PIL import Image
work, cache = sys.argv[1:3]
def page(path):
    im = Image.open(path).convert("RGB"); w, h = im.size; px = im.load()
    best = None
    # The biggest run of pure white along the middle row and column, which the page is.
    y = h // 2
    xs = [x for x in range(w) if px[x, y] == (255, 255, 255)]
    x = xs[len(xs) // 2]
    ys = [yy for yy in range(h) if px[x, yy] == (255, 255, 255)]
    xs = [xx for xx in range(w) if px[xx, ys[len(ys) // 2]] == (255, 255, 255)]
    return [min(xs), min(ys), max(xs), max(ys)]
json.dump({"a": page(work + "/a-before.png"), "b": page(work + "/b-before.png")}, open(cache, "w"))
PY
fi

python3 - "$work" "$cache" "$scene" <<'PY'
import json, math, sys
work, cache, scene = sys.argv[1:4]
pages = json.load(open(cache))
# What is done, in document pixels (the page is 1280 by 720 in both apps): keys, drags (with the keys held), clicks and pauses.
def line(a, b, n=14): return [(a[0] + (b[0] - a[0]) * i / n, a[1] + (b[1] - a[1]) * i / n) for i in range(n + 1)]
def loop(c, r, n=40): return [(c[0] + r * math.cos(i / n * 2 * math.pi), c[1] + r * math.sin(i / n * 2 * math.pi)) for i in range(n + 1)]
S = []
def key(k): S.append(("key", k))
def drag(pts, mods=()): S.append(("drag", pts, mods))
def click(p, mods=()): S.append(("drag", [p, p], mods))
def pause(t): S.append(("sleep", t))
if scene == "shapes":
    key("r"); drag(line((140, 120), (420, 300)))
    key("o"); drag(line((520, 120), (800, 300), 14))
    key("l"); drag(line((900, 140), (1160, 280)), ("shift",))
    key("u"); drag(line((180, 420), (400, 620)))
    key("shift+u"); drag(line((520, 420), (780, 640)))
    key("r"); drag(line((880, 440), (1150, 620)), ("shift", "alt"))
elif scene == "select":
    key("r"); drag(line((200, 160), (460, 320)))
    key("o"); drag(line((640, 160), (900, 320)))
    key("v"); click((330, 240)); click((770, 240), ("shift",))
    pause(0.6)
    drag(line((330, 240), (360, 460), 18))
    pause(0.4)
    click((1100, 650))
    click((770, 460))
    click((330, 460), ("shift",))
    pause(0.3)
    # the corner handle of the box round both, pulled out (Shift keeps it in proportion)
    drag(line((932, 542), (1060, 650)), ("shift",))
    pause(0.4)
elif scene == "fill":
    key("p")
    drag(loop((360, 300), 150)); drag(loop((800, 300), 120)); drag(line((200, 560), (1100, 560), 30))
    key("g")
    click((360, 300)); pause(0.4); click((800, 300)); pause(0.4)
elif scene == "eyedrop":
    # Draw a gold rectangle and a circle, pick the gold with the eyedropper, and draw a brush line with it.
    key("r"); drag(line((200, 160), (560, 380)))
    key("o"); drag(line((700, 200), (980, 420), 14))
    key("i"); click((300, 260)); pause(0.5)
    key("b"); drag(line((200, 520), (1000, 560), 30))
    pause(0.4)
elif scene == "cut":
    # On a merge layer a box over part of a shape picks just that part, and moving it cuts it out.
    key("j"); pause(0.5)
    key("r"); drag(line((260, 200), (600, 400)))
    key("o"); drag(line((480, 280), (820, 520), 14))
    key("v"); drag(line((200, 150), (430, 320))); pause(0.6)
    drag(line((330, 250), (200, 560), 18)); pause(0.5)
elif scene == "options-rect":
    key("r"); pause(0.8)
elif scene == "options-star":
    key("shift+u"); pause(0.8)
elif scene == "options-fill":
    key("g"); pause(0.8)
elif scene == "options-eye":
    key("i"); pause(0.8)
import os
S = S[:int(os.environ.get("STEPS", "999"))]
for key_ in ("a", "b"):
    x0, y0, x1, y1 = pages[key_]
    sc = (x1 - x0 + 1) / 1280.0
    out = []
    px = py = None
    for st in S:
        if st[0] == "key":
            out += ["key", st[1], "sleep", "0.35"]
        elif st[0] == "sleep":
            out += ["sleep", str(st[1])]
        else:
            pts = [(int(round(x0 + x * sc)), int(round(y0 + y * sc))) for x, y in st[1]]
            out += ["mousemove", str(pts[0][0]), str(pts[0][1]), "sleep", "0.15"]
            for m in st[2]: out += ["keydown", m, "sleep", "0.3"]
            out += ["mousedown", "1", "sleep", "0.08"]
            px, py = pts[0]
            for x, y in pts[1:]:
                out += ["mousemove_relative", "--", str(x - px), str(y - py), "sleep", "0.03"]
                px, py = x, y
            out += ["sleep", "0.08", "mouseup", "1"]
            for m in st[2]: out += ["keyup", m]
            out += ["sleep", "0.3"]
    open(f"{work}/moves-{key_}", "w").write(" ".join(out))
PY

# (A background job ignores Ctrl+C in a script, so it is stopped with TERM, which ffmpeg answers by finishing the file.)
rec() { ffmpeg -y -loglevel error -f x11grab -framerate 30 -video_size ${W}x${H} -i ":$1+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$2" >/dev/null 2>&1 </dev/null & echo $!; }
RA=$(rec $DA "$work/a.mp4"); RB=$(rec $DB "$work/b.mp4")
# No window manager gives either window the keyboard, so each is given it (keys then go to the tool shortcuts).
for d in $DA $DB; do DISPLAY=:$d xdotool windowfocus $(DISPLAY=:$d xdotool search --onlyvisible --name . | head -n1) 2>/dev/null; done
sleep 1.2
DISPLAY=:$DA xdotool $(cat "$work/moves-a") & XA=$!
DISPLAY=:$DB xdotool $(cat "$work/moves-b") & XB=$!
wait $XA $XB
sleep 1.2
DISPLAY=:$DA import -window root "$out/$scene-$theme-electron.png"
DISPLAY=:$DB import -window root "$out/$scene-$theme-native.png"
kill -TERM $RA $RB 2>/dev/null; while kill -0 $RA 2>/dev/null || kill -0 $RB 2>/dev/null; do sleep 0.2; done
convert "$out/$scene-$theme-electron.png" "$out/$scene-$theme-native.png" +append "$out/$scene-$theme-side-by-side.png"
# Both clips side by side, Electron on the left, even sizes, H.264.
ffmpeg -y -loglevel error -i "$work/a.mp4" -i "$work/b.mp4" -filter_complex "[0:v][1:v]hstack=inputs=2,format=yuv420p" -c:v libx264 -preset slow -crf 22 -movflags +faststart -an "$out/$scene-$theme-side-by-side.mp4"
ls -l "$out"/$scene-$theme-*
