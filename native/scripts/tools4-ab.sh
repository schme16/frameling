#!/bin/bash
# The same tools used in the Electron app and in the native one, side by side: a short H.264 clip and a picture of the finished page,
# in one theme. Each app runs on a hidden X display of its own (never the desktop someone is using) and is drawn on by the X test
# extension (xdotool), the real way a pointer reaches a window. The strokes are the same in document pixels in both; each app's page
# is found on its screen from a picture, so the pointer lands where the page is. Needs `npm run build` in the repo, `cargo build
# --release -p fl-app` in native/, xdotool, ffmpeg, ImageMagick and Python with PIL.
#
#   native/scripts/tools4-ab.sh <dark|light> <outDir> <move|restyle|mirror|magnetic>
#
# move: 280 of 4,000 strokes picked with a box and dragged about. restyle: shapes picked, then Line: dashed, an arrow head and a width from
# the command palette (Ctrl+K). mirror: Shift+M for each way round, with the brush and the shapes. magnetic: Shift+E, a trace round two shapes.
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-tools-4}; scene=${3:-move}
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

# The page for the move scene: 280 strokes in a cluster at the top left with the thick one to take hold of, and 3,720 more well away from it
# (none crosses the box, so no question is asked on either side about whole shapes or bits).
python3 - "$work" <<'PY'
import json, math, os, random, sys, zipfile
work = sys.argv[1]
random.seed(7)
brush = {"size": 3, "thinning": 0.6, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0, "taperEnd": 0, "capStart": True, "capEnd": True}
shapes = []
def stroke(i, x, y):
    a = random.uniform(0, 6.28)
    pts = [{"x": x + 6 * k * math.cos(a + 0.15 * k), "y": y + 6 * k * math.sin(a + 0.15 * k), "p": 0.5} for k in range(10)]
    return {"id": f"s{i}", "type": "stroke", "points": pts, "brush": dict(brush), "color": "#%02x%02x%02x" % (random.randint(0, 200), random.randint(0, 200), random.randint(0, 200)), "opacity": 1}
for i in range(280):
    shapes.append(stroke(i, random.uniform(80, 380), random.uniform(70, 230)))
i = 280
while len(shapes) < 4000:
    x, y = random.uniform(20, 1260), random.uniform(20, 700)
    if x >= 560 or y >= 420:
        shapes.append(stroke(i, x, y)); i += 1
shapes.append({"id": "anchor", "type": "stroke", "points": [{"x": 120, "y": 100, "p": 0.5}, {"x": 260, "y": 100, "p": 0.5}], "brush": dict(brush, size=40), "color": "#1d1b26", "opacity": 1})
doc = {"format": "frameling", "version": 5, "lineage": True, "id": "d_move", "name": "Move", "width": 1280, "height": 720, "fps": 12, "length": 24, "background": "#ffffff",
       "layers": [{"id": "l1", "name": "Layer 1", "kind": "vector", "visible": True, "locked": False, "opacity": 1, "cels": [{"id": "c1", "start": 0, "length": 24, "drawingId": "d1"}]}],
       "drawings": {"d1": {"id": "d1", "kind": "vector", "shapes": shapes}}, "clips": [], "markers": [], "swatches": []}
with zipfile.ZipFile(os.path.join(work, "move.frameling"), "w") as z:
    z.writestr("manifest.json", json.dumps({"format": "frameling", "version": 5, "app": "tools4-ab", "created": "2026-12-01T00:00:00.000Z", "name": "Move"}))
    z.writestr("doc.json", json.dumps(doc))
PY

# A blank page for the native app: a zip of a manifest and a document with one empty vector layer, as 1280 by 720 as Electron's.
mkdir -p "$work/blank"
cat > "$work/blank/doc.json" <<JSON
{"format":"frameling","version":5,"lineage":true,"id":"d_blank","name":"Untitled","width":1280,"height":720,"fps":12,"length":24,"background":"#ffffff","layers":[{"id":"l1","name":"Layer 1","kind":"vector","visible":true,"locked":false,"opacity":1,"cels":[]}],"drawings":{},"clips":[],"markers":[],"swatches":[]}
JSON
printf '{"format":"frameling","version":5,"app":"draw-ab","created":"2026-12-01T00:00:00.000Z","name":"Blank"}' > "$work/blank/manifest.json"
(cd "$work/blank" && zip -q ../blank.frameling manifest.json doc.json)

mkdir -p "$work/config"; printf '{"showWelcome":false}' > "$work/config/shell.json"; echo '{"select.vectorScope":"whole"}' > "$work/config/choices.json"
# Electron: its window on display A, a new drawing, the brush.
cat > "$work/steps.json" <<JSON
[
 {"eval": "localStorage.setItem('frameling.choices.v1', JSON.stringify({'select.vectorScope': 'whole'})); location.reload(); true"},
 {"wait": 3500},
 {"eval": "__frameling.dock.applyWorkspace('draw'); __frameling.blank(true); true"},
 {"wait": 1200},
 {"eval": "if ('$scene' === 'move') __framelingIo.openPath('$work/move.frameling'); true"},
 {"wait": 3000},
 {"eval": "if (window.__shotTheme) __frameling.prefs.set({ theme: window.__shotTheme }); true"},
 {"wait": 90000}
]
JSON
(cd "$root" && DISPLAY=:$DA SHOT_SHOW=1 SHOT_W=$W SHOT_H=$H timeout 100 npx electron scripts/shoot.cjs "$work/electron" "ab:cosy:$theme:$work/steps.json" >/dev/null 2>&1) & pids+=($!)
# Native: display B. The pointer is a mouse in both apps (the stand-in pen of pen-measure.sh would draw even-width lines, as a pen with
# no pressure does, where Electron's mouse lines thin with speed), so the two are drawn the same way.
doc="$work/blank.frameling"; [ "$scene" = move ] && doc="$work/move.frameling"
(cd "$root/native" && DISPLAY=:$DB FRAMELING_CONFIG_DIR="$work/config" timeout 100 "$BIN" "$doc" --size ${W}x${H} --theme "$theme" >/dev/null 2>&1) & pids+=($!)
sleep 9
DISPLAY=:$DA import -window root "$work/a-before.png"
DISPLAY=:$DB import -window root "$work/b-before.png"

# Where each app's page is on its screen (the white rectangle, found in the dark picture and kept for the light one: the layout is the same).
cache="$root/native/target/tools4-ab-pages.json"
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
def palette(text):
    S.append(("key", "ctrl+k")); S.append(("sleep", 0.6)); S.append(("type", text)); S.append(("sleep", 0.5)); S.append(("key", "Return")); S.append(("sleep", 0.9))
if scene == "move":
    # A box round the cluster, then the picked strokes taken by the thick one and carried across the page and back.
    key("v"); drag(line((4, 4), (470, 320), 14)); pause(0.8)
    drag(line((190, 100), (760, 360), 40)); pause(0.5)
    drag(line((760, 360), (300, 200), 40)); pause(0.5)
elif scene == "restyle":
    key("r"); drag(line((140, 120), (420, 300)))
    key("o"); drag(line((520, 120), (800, 300)))
    key("l"); drag(line((900, 160), (1160, 280)))
    key("v"); key("ctrl+a"); pause(0.8)
    palette("line dashed")
    palette("arrow head at the end")
    palette("line width fat")
    pause(0.5)
    palette("line dotted")
    pause(0.6)
elif scene == "mirror":
    key("b"); key("shift+m"); pause(0.7)
    drag([(200 + i * 20, 200 + 70 * math.sin(i / 3.0)) for i in range(0, 24)])
    key("shift+m"); pause(0.7)
    drag([(700 + i * 20, 160 + 40 * math.sin(i / 2.0)) for i in range(0, 20)])
    key("shift+m"); pause(0.7)
    drag([(160 + i * 12, 420 + 50 * math.sin(i / 2.5)) for i in range(0, 20)])
    key("r"); drag(line((260, 520), (380, 600)))
    pause(0.6)
elif scene == "magnetic":
    key("r"); drag(line((200, 160), (560, 380)))
    key("o"); drag(line((700, 200), (1000, 420), 14))
    key("shift+e"); pause(0.5)
    drag([(186, 146), (260, 148), (340, 150), (430, 150), (520, 150), (574, 152)])
    click((576, 270)); click((572, 392)); click((420, 394)); click((190, 392)); click((186, 270)); click((196, 152)); pause(1.0)
    # (Native asks whole shape or the bit the first time, as Electron would have with no answer kept; its sheet is answered with the usual one.)
    S.append(("native_click", (865, 634))); pause(0.8)
    drag([(690, 190), (760, 188), (860, 192), (960, 200), (1010, 240)], ("shift",))
    click((1012, 330)); click((960, 420)); click((850, 432)); click((720, 410)); click((690, 300)); click((694, 194)); pause(0.8)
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
        elif st[0] == "native_click":
            if key_ == "b": out += ["mousemove", str(st[1][0]), str(st[1][1]), "sleep", "0.2", "click", "1"]
            out += ["sleep", "0.3"]
        elif st[0] == "sleep":
            out += ["sleep", str(st[1])]
        elif st[0] == "type":
            # (xdotool's type takes every word after it as text, so a phrase goes a key at a time.)
            for ch in st[1]:
                out += ["key", "space" if ch == " " else ch, "sleep", "0.05"]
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
