#!/bin/bash
# The same strokes drawn through a turned, panned and zoomed camera, in the Electron app and in the native one, side by side: a short
# H.264 clip and a picture of the finished page, in one theme. Both look through the camera, so the page on screen is what the camera sees,
# and each stroke must land where the pen was on it. Each app runs on a hidden X display of its own (never the desktop someone is using) and is drawn on by the X test
# extension (xdotool), the real way a pointer reaches a window. The strokes are the same in document pixels in both; each app's page
# is found on its screen from a picture, so the pointer lands where the page is. Needs `npm run build` in the repo, `cargo build
# --release -p fl-app` in native/, xdotool, ffmpeg, ImageMagick and Python with PIL.
#
#   native/scripts/camera-ab.sh <dark|light> <outDir>
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-camera-seams}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/release/frameling}
W=1400; H=900
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT

free_display() { n=${1:-230}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
DA=$(free_display 230); Xvfb ":$DA" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
DB=$(free_display $((DA + 1))); Xvfb ":$DB" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5

# One drawing for both: a white 1280 by 720 page, a vector layer, and a camera panned, zoomed in and turned 25 degrees (its key is the only
# one, so the view is the same on every frame). The camera layer is the bottom one, so the vector layer is the one that is picked.
mkdir -p "$work/cam"
python3 - "$work" <<'PY'
import json, sys
work = sys.argv[1]
box = lambda i, x0, y0, x1, y1, c: {"id": i, "type": "path", "paths": [{"closed": True, "points": [{"x": x0, "y": y0}, {"x": x1, "y": y0}, {"x": x1, "y": y1}, {"x": x0, "y": y1}]}], "fill": c, "stroke": None, "opacity": 1}
doc = {"format": "frameling", "version": 5, "lineage": True, "id": "d_camera", "name": "Camera", "width": 1280, "height": 720, "fps": 12, "length": 24, "background": "#ffffff",
       "layers": [
           {"id": "cam", "name": "Camera", "kind": "camera", "visible": True, "locked": False, "opacity": 1, "onion": False, "cels": [{"id": "cc", "start": 0, "length": 24, "drawingId": "k1"}]},
           {"id": "l1", "name": "Layer 1", "kind": "vector", "visible": True, "locked": False, "opacity": 1, "cels": [{"id": "c1", "start": 0, "length": 24, "drawingId": "d1"}]}],
       "drawings": {"k1": {"id": "k1", "kind": "camera", "view": {"x": 700, "y": 340, "zoom": 1.5, "rotation": 25}}, "d1": {"id": "d1", "kind": "vector", "shapes": [box("s1", 300, 140, 560, 300, "#ffc94a"), box("s2", 720, 380, 1000, 560, "#6fb3ff"), box("s3", 120, 480, 330, 620, "#ff6f91")]}},
       "clips": [], "markers": [], "swatches": []}
json.dump(doc, open(work + "/cam/doc.json", "w"))
json.dump([
    {"eval": "__frameling.dock.applyWorkspace('draw'); __frameling.store().load(" + json.dumps(doc) + "); true"},
    {"wait": 1200},
    {"eval": "if (window.__shotTheme) __frameling.prefs.set({ theme: window.__shotTheme }); __frameling.anim.view({ throughCamera: true }); __frameling.store().setUi({ tool: 'brush', activeLayerId: 'l1' }); __frameling.run('view.fit'); true"},
    {"wait": 90000}], open(work + "/steps.json", "w"))
PY
printf '{"format":"frameling","version":5,"app":"camera-ab","created":"2026-12-01T00:00:00.000Z","name":"Camera"}' > "$work/cam/manifest.json"
(cd "$work/cam" && zip -q ../camera.frameling manifest.json doc.json)

(cd "$root" && DISPLAY=:$DA SHOT_SHOW=1 SHOT_W=$W SHOT_H=$H timeout 100 npx electron scripts/shoot.cjs "$work/electron" "ab:cosy:$theme:$work/steps.json" >/dev/null 2>&1) & pids+=($!)
# Native: display B. The pointer is a mouse in both apps (the stand-in pen of pen-measure.sh would draw even-width lines, as a pen with
# no pressure does, where Electron's mouse lines thin with speed), so the two are drawn the same way.
mkdir -p "$work/config"; printf '{"showWelcome":false}' > "$work/config/shell.json"
(cd "$root/native" && DISPLAY=:$DB FRAMELING_CONFIG_DIR="$work/config" timeout 100 "$BIN" "$work/camera.frameling" --size ${W}x${H} --theme "$theme" --workspace draw --through-camera >/dev/null 2>&1) & pids+=($!)
sleep 9
DISPLAY=:$DA import -window root "$work/a-before.png"
DISPLAY=:$DB import -window root "$work/b-before.png"

# Where each app's page is on its screen (the white rectangle, found in the dark picture and kept for the light one: the layout is the same).
cache="$(dirname "$BIN")/camera-ab-pages.json"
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

python3 - "$work" "$cache" <<'PY'
import json, math, sys
work, cache = sys.argv[1:3]
pages = json.load(open(cache))
def strokes():
    a = [(120 + i * 12, 190 + 80 * math.sin(i * 12 / 110)) for i in range(88)]
    b = [(640 + (20 + t * 1.6) * math.cos(t / 9), 470 + (20 + t * 1.2) * math.sin(t / 9)) for t in range(0, 118)]
    c = [(200 + i * 14 + (18 if i % 2 else -18) * 0.0, 640 + (-45 if i % 2 else 45)) for i in range(60)]
    return [a, b, c]
for key in ("a", "b"):
    x0, y0, x1, y1 = pages[key]
    s = (x1 - x0 + 1) / 1280.0
    out = []
    for stroke in strokes():
        pts = [(int(round(x0 + x * s)), int(round(y0 + y * s))) for x, y in stroke]
        out += ["mousemove", str(pts[0][0]), str(pts[0][1]), "sleep", "0.15", "mousedown", "1", "sleep", "0.05"]
        px, py = pts[0]
        for x, y in pts[1:]:
            out += ["mousemove_relative", "--", str(x - px), str(y - py), "sleep", "0.008"]
            px, py = x, y
        out += ["sleep", "0.05", "mouseup", "1", "sleep", "0.3"]
    open(f"{work}/moves-{key}", "w").write(" ".join(out))
PY

# (A background job ignores Ctrl+C in a script, so it is stopped with TERM, which ffmpeg answers by finishing the file.)
rec() { ffmpeg -y -loglevel error -f x11grab -framerate 30 -video_size ${W}x${H} -i ":$1+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$2" >/dev/null 2>&1 </dev/null & echo $!; }
RA=$(rec $DA "$work/a.mp4"); RB=$(rec $DB "$work/b.mp4")
sleep 1.2
DISPLAY=:$DA xdotool $(cat "$work/moves-a") & XA=$!
DISPLAY=:$DB xdotool $(cat "$work/moves-b") & XB=$!
wait $XA $XB
sleep 1.2
DISPLAY=:$DA import -window root "$out/camera-$theme-electron.png"
DISPLAY=:$DB import -window root "$out/camera-$theme-native.png"
kill -TERM $RA $RB 2>/dev/null; while kill -0 $RA 2>/dev/null || kill -0 $RB 2>/dev/null; do sleep 0.2; done
convert "$out/camera-$theme-electron.png" "$out/camera-$theme-native.png" +append "$out/camera-$theme-side-by-side.png"
# Both clips side by side, Electron on the left, even sizes, H.264.
ffmpeg -y -loglevel error -i "$work/a.mp4" -i "$work/b.mp4" -filter_complex "[0:v][1:v]hstack=inputs=2,format=yuv420p" -c:v libx264 -preset slow -crf 22 -movflags +faststart -an "$out/camera-$theme-side-by-side.mp4"
ls -l "$out"/*-$theme-*
