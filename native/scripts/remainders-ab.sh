#!/bin/bash
# Two side-by-sides for the Illustrator and camera remainders, in one theme, Electron on the left and native on the right.
#
#   1. lines.png: guides, rulers and the pixel grid looking through a turned, zoomed camera. Both apps open the same drawing (a camera
#      turned 25 degrees; boxes that sit on the pixel layer's cells; guides along their edges), so the lines must run along the edges.
#   2. pdf.png: a symbol whose layers blend (multiply, screen) as a PDF viewer shows it: today's file (written by the TypeScript) and the
#      native one, both drawn by pdftoppm.
#
# Each app runs on a hidden X display of its own, never the desktop someone is using. Needs `npm run build` in the repo, `cargo build -p
# fl-app` in native/, ImageMagick, pdftoppm and Python with PIL.
#
#   native/scripts/remainders-ab.sh <dark|light> <outDir>
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-remainders}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/debug/frameling}
W=1400; H=900
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT

free_display() { n=${1:-240}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
DA=$(free_display 240); Xvfb ":$DA" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
DB=$(free_display $((DA + 1))); Xvfb ":$DB" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5

# ------------------------------------------------------------------------------------------------ 1. the lines through the camera
mkdir -p "$work/cam"
python3 - "$work" <<'PY'
import json, sys
work = sys.argv[1]
box = lambda i, x0, y0, x1, y1, c: {"id": i, "type": "path", "paths": [{"closed": True, "points": [{"x": x0, "y": y0}, {"x": x1, "y": y0}, {"x": x1, "y": y1}, {"x": x0, "y": y1}]}], "fill": c, "stroke": None, "opacity": 1}
# Boxes on whole cells of the pixel layer (cells are 40 wide), and guides along some of their edges.
doc = {"format": "frameling", "version": 5, "lineage": True, "id": "d_lines", "name": "Lines", "width": 1280, "height": 720, "fps": 12, "length": 24, "background": "#ffffff",
       "guides": [{"id": "g1", "axis": "x", "at": 320}, {"id": "g2", "axis": "x", "at": 480}, {"id": "g3", "axis": "y", "at": 280}, {"id": "g4", "axis": "y", "at": 520}],
       "layers": [
           {"id": "cam", "name": "Camera", "kind": "camera", "visible": True, "locked": False, "opacity": 1, "onion": False, "cels": [{"id": "cc", "start": 0, "length": 24, "drawingId": "k1"}]},
           {"id": "art", "name": "Art", "kind": "vector", "visible": True, "locked": False, "opacity": 1, "cels": [{"id": "c1", "start": 0, "length": 24, "drawingId": "d1"}]},
           {"id": "px", "name": "Pixels", "kind": "pixel", "pixelSize": 40, "visible": True, "locked": False, "opacity": 1, "cels": [{"id": "c2", "start": 0, "length": 24, "drawingId": "p1"}]}],
       "drawings": {"k1": {"id": "k1", "kind": "camera", "view": {"x": 640, "y": 360, "zoom": 1.25, "rotation": 25}},
                    "d1": {"id": "d1", "kind": "vector", "shapes": [box("s1", 320, 160, 480, 280, "#ffc94a"), box("s2", 640, 400, 880, 520, "#6fb3ff"), box("s3", 160, 440, 320, 560, "#ff6f91")]},
                    "p1": {"id": "p1", "kind": "pixel", "width": 32, "height": 18, "pixels": "pixels/p1.png"}},
       "clips": [], "markers": [], "swatches": []}
json.dump(doc, open(work + "/cam/doc.json", "w"))
# The pixel layer holds a few cells of its own (green, on the same 40 pixel cells the grid draws).
from PIL import Image
im = Image.new("RGBA", (32, 18), (0, 0, 0, 0))
for c in [(14, 10), (15, 10), (14, 11), (20, 6), (21, 6), (21, 7)]:
    im.putpixel(c, (48, 164, 108, 255))
import os
os.makedirs(work + "/cam/pixels", exist_ok=True)
im.save(work + "/cam/pixels/p1.png")
json.dump([
    {"eval": "const d = " + json.dumps(doc) + "; const px = new Uint8ClampedArray(32 * 18 * 4); for (const [x, y] of [[14, 10], [15, 10], [14, 11], [20, 6], [21, 6], [21, 7]]) px.set([48, 164, 108, 255], (y * 32 + x) * 4); d.drawings.p1.pixels = px; __frameling.dock.applyWorkspace('draw'); __frameling.store().load(d); true"},
    {"wait": 1200},
    {"eval": "if (window.__shotTheme) __frameling.prefs.set({ theme: window.__shotTheme }); __frameling.anim.view({ throughCamera: true, rulers: true, guides: true, pixelGrid: true }); __frameling.store().setUi({ tool: 'pencil', activeLayerId: 'px' }); __frameling.run('view.fit'); true"},
    {"wait": 90000}], open(work + "/steps.json", "w"))
PY
printf '{"format":"frameling","version":5,"app":"remainders-ab","created":"2026-12-02T00:00:00.000Z","name":"Lines"}' > "$work/cam/manifest.json"
(cd "$work/cam" && zip -q -r ../lines.frameling manifest.json doc.json pixels)

(cd "$root" && DISPLAY=:$DA SHOT_SHOW=1 SHOT_W=$W SHOT_H=$H timeout 100 npx electron scripts/shoot.cjs "$work/electron" "ab:cosy:$theme:$work/steps.json" >/dev/null 2>&1) & pids+=($!)
mkdir -p "$work/config"
printf '{"showWelcome":false}' > "$work/config/shell.json"
printf '{"pixelGrid":true,"rulers":true,"guides":true,"grid":"off"}' > "$work/config/view.json"
(cd "$root/native" && DISPLAY=:$DB FRAMELING_CONFIG_DIR="$work/config" timeout 100 "$BIN" "$work/lines.frameling" --size ${W}x${H} --theme "$theme" --workspace draw --through-camera >/dev/null 2>&1) & pids+=($!)
sleep 12
DISPLAY=:$DA import -window root "$out/lines-$theme-electron.png"
DISPLAY=:$DB import -window root "$out/lines-$theme-native.png"
convert "$out/lines-$theme-electron.png" "$out/lines-$theme-native.png" +append "$out/lines-$theme-side-by-side.png"

# ------------------------------------------------------------------------------------------------ 2. the symbol with blend modes, in a PDF viewer
gold=$root/native/goldens/export
python3 - "$gold" "$work" <<'PY'
import base64, gzip, json, sys
gold, work = sys.argv[1:3]
for c in json.load(gzip.open(gold + "/ai.json.gz"))["cases"]:
    if c["name"] == "ai-symbol-blend#big":
        open(work + "/today.pdf", "wb").write(base64.b64decode(c["ai"]))
PY
"$BIN" "$gold/ai/docs/ai-symbol-blend.frameling" --export "$work/native.pdf" --scale 2 >/dev/null 2>&1
pdftoppm -r 144 -png -singlefile "$work/today.pdf" "$work/today"
pdftoppm -r 144 -png -singlefile "$work/native.pdf" "$work/native"
if [ "$theme" = dark ]; then bg='#1c1a24'; fg='#e9e6f2'; else bg='#f4f2f8'; fg='#26232f'; fi
mk() { convert "$1" -bordercolor "$bg" -border 24 -background "$bg" -fill "$fg" -font DejaVu-Sans -pointsize 22 -gravity north -splice 0x44 -annotate +0+10 "$2" "$3"; }
mk "$work/today.png" "Electron (today's file)" "$work/a.png"
mk "$work/native.png" "Native" "$work/b.png"
convert "$work/a.png" "$work/b.png" -background "$bg" +append "$out/pdf-$theme-side-by-side.png"
ls -l "$out"/*-$theme-*
