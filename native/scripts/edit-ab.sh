#!/bin/bash
# Undo and Redo in the Electron app and in the native one, side by side: a short H.264 clip (Electron left, native right) of drawing,
# Ctrl+Z, Ctrl+Shift+Z and the Edit menu, in one theme. Each app runs on a hidden X display of its own, and is driven by xdotool, the
# real way a key and a pointer reach a window. Needs `npm run build` in the repo, `cargo build --release -p fl-app` in native/ (or BIN=),
# xdotool, ffmpeg, ImageMagick and Python with PIL.
#
#   native/scripts/edit-ab.sh <dark|light> <outDir>
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-edit-basics}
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

mkdir -p "$work/blank"
cat > "$work/blank/doc.json" <<JSON
{"format":"frameling","version":5,"lineage":true,"id":"d_blank","name":"Untitled","width":1280,"height":720,"fps":12,"length":24,"background":"#ffffff","layers":[{"id":"l1","name":"Layer 1","kind":"vector","visible":true,"locked":false,"opacity":1,"cels":[]}],"drawings":{},"clips":[],"markers":[],"swatches":[]}
JSON
printf '{"format":"frameling","version":5,"app":"edit-ab","created":"2026-12-01T00:00:00.000Z","name":"Blank"}' > "$work/blank/manifest.json"
(cd "$work/blank" && zip -q ../blank.frameling manifest.json doc.json)

cat > "$work/steps.json" <<JSON
[
 {"eval": "__frameling.dock.applyWorkspace('draw'); __frameling.blank(true); true"},
 {"wait": 1200},
 {"eval": "if (window.__shotTheme) __frameling.prefs.set({ theme: window.__shotTheme }); true"},
 {"wait": 90000}
]
JSON
(cd "$root" && DISPLAY=:$DA SHOT_SHOW=1 SHOT_W=$W SHOT_H=$H timeout 100 npx electron scripts/shoot.cjs "$work/electron" "ab:cosy:$theme:$work/steps.json" >/dev/null 2>&1) & pids+=($!)
mkdir -p "$work/config"; printf '{"showWelcome":false}' > "$work/config/shell.json"
(cd "$root/native" && DISPLAY=:$DB FRAMELING_CONFIG_DIR="$work/config" timeout 100 "$BIN" "$work/blank.frameling" --size ${W}x${H} --theme "$theme" >/dev/null 2>&1) & pids+=($!)
sleep 9
# No window manager on these displays, so give each window the keyboard, as a window manager would. Without it the keys go nowhere.
for d in $DA $DB; do
    w=$(DISPLAY=:$d xdotool search --onlyvisible --name 'Frameling' 2>/dev/null | head -1)
    [ -n "$w" ] && { DISPLAY=:$d xdotool windowmove "$w" 0 0 2>/dev/null; DISPLAY=:$d xdotool windowfocus --sync "$w" 2>/dev/null; }
done
sleep 1
DISPLAY=:$DA import -window root "$work/a-before.png"
DISPLAY=:$DB import -window root "$work/b-before.png"

# Where each app's page is on its screen (the white rectangle), and where its Edit menu and the Undo row in it are (found from a picture of each).
python3 - "$work" <<'PY'
import json, sys
from PIL import Image
work = sys.argv[1]
def page(path):
    im = Image.open(path).convert("RGB"); w, h = im.size; px = im.load()
    y = h // 2
    xs = [x for x in range(w) if px[x, y] == (255, 255, 255)]
    x = xs[len(xs) // 2]
    ys = [yy for yy in range(h) if px[x, yy] == (255, 255, 255)]
    xs = [xx for xx in range(w) if px[xx, ys[len(ys) // 2]] == (255, 255, 255)]
    return [min(xs), min(ys), max(xs), max(ys)]
json.dump({"a": page(work + "/a-before.png"), "b": page(work + "/b-before.png")}, open(work + "/pages.json", "w"))
PY
python3 - "$work" <<'PY'
import json, math, sys
work = sys.argv[1]
pages = json.load(open(work + "/pages.json"))
# The Edit menu and its Undo row, per app, in screen pixels (Electron's top bar sits under its own menu bar).
edit = {"a": (204, 46, 250, 86), "b": (204, 22, 273, 62)}
def strokes():
    a = [(160 + i * 14, 200 + 70 * math.sin(i * 14 / 120)) for i in range(60)]
    b = [(220 + i * 12, 470 + 60 * math.cos(i * 12 / 90)) for i in range(70)]
    return [a, b]
for key in ("a", "b"):
    x0, y0, x1, y1 = pages[key]
    s = (x1 - x0 + 1) / 1280.0
    out = []
    def stroke(st):
        pts = [(int(round(x0 + x * s)), int(round(y0 + y * s))) for x, y in st]
        o = ["mousemove", str(pts[0][0]), str(pts[0][1]), "sleep", "0.15", "mousedown", "1", "sleep", "0.05"]
        px, py = pts[0]
        for x, y in pts[1:]:
            o += ["mousemove_relative", "--", str(x - px), str(y - py), "sleep", "0.012"]
            px, py = x, y
        return o + ["sleep", "0.05", "mouseup", "1", "sleep", "0.5"]
    for st in strokes():
        out += stroke(st)
    # Off the page, so the brush ring doesn't show while the keys are pressed.
    out += ["mousemove", "20", "880", "sleep", "0.8"]
    for k in ["ctrl+z", "ctrl+z", "ctrl+shift+z", "ctrl+shift+z", "ctrl+z"]:
        out += ["key", "--clearmodifiers", k, "sleep", "0.9"]
    ex, ey, ux, uy = edit[key]
    out += ["mousemove", str(ex), str(ey), "sleep", "0.2", "click", "1", "sleep", "1.4", "mousemove", str(ux), str(uy), "sleep", "0.8"]
    open(f"{work}/moves-{key}", "w").write(" ".join(out))
    open(f"{work}/after-{key}", "w").write(" ".join(["sleep", "1.2", "key", "Escape", "sleep", "0.8", "mousemove", "20", "880", "sleep", "1.0"]))
PY

# (A background job ignores Ctrl+C in a script, so it is stopped with TERM, which ffmpeg answers by finishing the file.)
rec() { ffmpeg -y -loglevel error -f x11grab -framerate 30 -video_size ${W}x${H} -i ":$1+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$2" >/dev/null 2>&1 </dev/null & echo $!; }
RA=$(rec $DA "$work/a.mp4"); RB=$(rec $DB "$work/b.mp4")
sleep 1.2
DISPLAY=:$DA xdotool $(cat "$work/moves-a") & XA=$!
DISPLAY=:$DB xdotool $(cat "$work/moves-b") & XB=$!
wait $XA $XB
# The menu is open now: a still of each.
DISPLAY=:$DA import -window root "$out/menu-$theme-electron.png"
DISPLAY=:$DB import -window root "$out/menu-$theme-native.png"
DISPLAY=:$DA xdotool $(cat "$work/after-a") & XA=$!
DISPLAY=:$DB xdotool $(cat "$work/after-b") & XB=$!
wait $XA $XB
sleep 0.5
kill -TERM $RA $RB 2>/dev/null; while kill -0 $RA 2>/dev/null || kill -0 $RB 2>/dev/null; do sleep 0.2; done
convert "$out/menu-$theme-electron.png" "$out/menu-$theme-native.png" +append "$out/menu-$theme-side-by-side.png"
# Both clips side by side, Electron on the left, even sizes, H.264.
ffmpeg -y -loglevel error -i "$work/a.mp4" -i "$work/b.mp4" -filter_complex "[0:v][1:v]hstack=inputs=2,format=yuv420p" -c:v libx264 -preset slow -crf 22 -movflags +faststart -an "$out/edit-$theme-side-by-side.mp4"
ls -l "$out"/*-$theme-*
