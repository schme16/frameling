#!/bin/bash
# The Tileset panel and a tilemap being painted, in the Electron app and in the native one, side by side: a picture of the Tileset panel with
# its tiles, one of the finished level, and a short H.264 clip of the tile brush at work, in one theme. Each app runs on a hidden X display
# of its own (never the desktop someone is using) and is drawn on by the X test extension (xdotool), the real way a pointer reaches a window.
# The same level goes into both (`tiles-doc.py`); the strokes are the same in document pixels, and each app's page is found on its screen
# from a picture, so the pointer lands where the page is. Needs `npm run build` in the repo, `cargo build -p fl-app` in native/ (or
# --release, with BIN), xdotool, ffmpeg, ImageMagick and Python with PIL.
#
#   native/scripts/tiles-ab.sh <dark|light> <outDir>
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-tiles}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=$(mktemp -d); echo "work: $work"
BIN=${BIN:-$root/native/target/debug/frameling}
W=${W:-1400}; H=${H:-900}
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; [ -n "${KEEP:-}" ] || rm -rf "$work"; }
trap cleanup EXIT

free_display() { n=${1:-240}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
DA=$(free_display 240); Xvfb ":$DA" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
DB=$(free_display $((DA + 1))); Xvfb ":$DB" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5

python3 "$root/native/scripts/tiles-doc.py" "$work/level.frameling"
python3 - "$work" <<'PY'
import base64, json, sys, zipfile
work = sys.argv[1]
z = zipfile.ZipFile(work + "/level.frameling")
doc = json.loads(z.read("doc.json"))
pngs = {n.split("/")[-1][:-4]: base64.b64encode(z.read(n)).decode() for n in z.namelist() if n.startswith("pixels/")}
build = """(async () => {
  const doc = %s; const pngs = %s;
  for (const [id, b64] of Object.entries(pngs)) {
    const img = new Image(); img.src = 'data:image/png;base64,' + b64; await img.decode();
    const c = document.createElement('canvas'); c.width = img.width; c.height = img.height;
    const g = c.getContext('2d'); g.drawImage(img, 0, 0);
    doc.drawings[id].pixels = g.getImageData(0, 0, c.width, c.height).data;
  }
  doc.drawings.m1.cells = Uint32Array.from(doc.drawings.m1.cells);
  __frameling.dock.applyWorkspace('pixel');
  __frameling.store().load(doc);
  if (window.__shotTheme) __frameling.prefs.set({ theme: window.__shotTheme });
  __frameling.tiles.showPanel('tileset');
  __frameling.tiles.setTileUi({ brush: 4 });
  __frameling.store().setUi({ tool: 'tile-brush', activeLayerId: 'ground' });
  return true;
})()""" % (json.dumps(doc), json.dumps(pngs))
json.dump([{"wait": 1500}, {"eval": build}, {"wait": 1500}, {"eval": "__frameling.run('view.fit'); true"}, {"wait": 90000}], open(work + "/steps.json", "w"))
PY

(cd "$root" && DISPLAY=:$DA SHOT_SHOW=1 SHOT_W=$W SHOT_H=$H timeout 140 npx electron scripts/shoot.cjs "$work/electron" "ab:cosy:$theme:$work/steps.json" >"$work/electron.log" 2>&1) & pids+=($!)
mkdir -p "$work/config"; printf '{"showWelcome":false}' > "$work/config/shell.json"
(cd "$root/native" && DISPLAY=:$DB FRAMELING_CONFIG_DIR="$work/config" timeout 140 "$BIN" "$work/level.frameling" --size ${W}x${H} --theme "$theme" --workspace pixel --run tiles.nextTile --run tiles.nextTile --run tiles.nextTile --run tiles.nextTile --run tools.tile-brush >/dev/null 2>&1) & pids+=($!)
sleep ${SETTLE:-25}
# The Tileset panel is a section of Properties: open it in the native window (Electron was told to show it).
DISPLAY=:$DB xdotool mousemove 1358 75 click 1 mousemove 700 450
sleep 3
DISPLAY=:$DA import -window root "$work/a-before.png"
DISPLAY=:$DB import -window root "$work/b-before.png"

python3 - "$work" <<'PY'
import json, math, sys
from PIL import Image
work = sys.argv[1]
def page(path):
    # The page is the sky colour: its width and top say where the whole 320 x 192 page is.
    im = Image.open(path).convert("RGB"); w, h = im.size; px = im.load()
    sky = (191, 230, 255)
    xs = []; ys = []
    for y in range(0, h, 2):
        for x in range(0, w, 2):
            p = px[x, y]
            if abs(p[0] - sky[0]) < 6 and abs(p[1] - sky[1]) < 6 and abs(p[2] - sky[2]) < 6:
                xs.append(x); ys.append(y)
    return min(xs), min(ys), max(xs), max(ys)
for key in ("a", "b"):
    x0, y0, x1, y1 = page(f"{work}/{key}-before.png")
    s = (x1 - x0 + 2) / 320.0
    def at(x, y):
        return (int(round(x0 + x * s)), int(round(y0 + y * s)))
    strokes = [
        [(24 + i * 6, 80) for i in range(0, 36)],
        [(60 + i * 4, 22 + i * 2.2) for i in range(0, 30)] ,
        [(150 + i * 5, 30 + 14 * math.sin(i / 3.0)) for i in range(0, 30)],
    ]
    out = []
    for stroke in strokes:
        pts = [at(x, y) for x, y in stroke]
        out += ["mousemove", str(pts[0][0]), str(pts[0][1]), "sleep", "0.3", "mousedown", "1", "sleep", "0.1"]
        px_, py_ = pts[0]
        for x, y in pts[1:]:
            out += ["mousemove_relative", "--", str(x - px_), str(y - py_), "sleep", "0.03"]
            px_, py_ = x, y
        out += ["sleep", "0.1", "mouseup", "1", "sleep", "0.6"]
    open(f"{work}/moves-{key}", "w").write(" ".join(out))
    open(f"{work}/page-{key}.json", "w").write(json.dumps([x0, y0, x1, y1]))
PY

rec() { ffmpeg -y -loglevel error -f x11grab -framerate 30 -video_size ${W}x${H} -i ":$1+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$2" >/dev/null 2>&1 </dev/null & echo $!; }
DISPLAY=:$DA import -window root "$out/tileset-$theme-electron.png"
DISPLAY=:$DB import -window root "$out/tileset-$theme-native.png"
RA=$(rec $DA "$work/a.mp4"); RB=$(rec $DB "$work/b.mp4")
sleep 1.2
DISPLAY=:$DA xdotool $(cat "$work/moves-a") & XA=$!
DISPLAY=:$DB xdotool $(cat "$work/moves-b") & XB=$!
wait $XA $XB
sleep 1.2
DISPLAY=:$DA import -window root "$out/level-$theme-electron.png"
DISPLAY=:$DB import -window root "$out/level-$theme-native.png"
kill -TERM $RA $RB 2>/dev/null; while kill -0 $RA 2>/dev/null || kill -0 $RB 2>/dev/null; do sleep 0.2; done
convert "$out/tileset-$theme-electron.png" "$out/tileset-$theme-native.png" +append "$out/tileset-$theme-side-by-side.png"
convert "$out/level-$theme-electron.png" "$out/level-$theme-native.png" +append "$out/level-$theme-side-by-side.png"
ffmpeg -y -loglevel error -i "$work/a.mp4" -i "$work/b.mp4" -filter_complex "[0:v][1:v]hstack=inputs=2,format=yuv420p" -c:v libx264 -preset slow -crf 22 -movflags +faststart -an "$out/tilemap-$theme-side-by-side.mp4"
ls -l "$out"/*-$theme-*
