#!/bin/bash
# Picking a colour and drawing with it, in the Electron app and in the native one, side by side: a short H.264 clip. Each app runs on a hidden
# X display of its own (never the desktop someone is using) and is driven by the X test extension (xdotool), the real way a pointer reaches
# a window: click a swatch, draw a line, drag in the picker's square and along the hue strip, draw again, click another swatch, draw once more.
# Where the picker, the swatches and the page are in each app is read from the app itself (Electron: its page's boxes; native: a picture of
# the window, since its layout is fixed at this size). Needs `npm run build` in the repo, `cargo build --release -p fl-app` in native/,
# xdotool, ffmpeg, ImageMagick and Python with PIL.
#
#   native/scripts/colour-ab.sh <dark|light> <outDir>
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-panels-1}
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

# One page for both: an empty 1280 by 720 drawing that keeps the ten swatches a new drawing starts with.
mkdir -p "$work/doc"
(cd "$work/doc" && unzip -q -o "$root/test/fixtures/pan-fill-gap.frameling" && python3 - <<'PY'
import json
d = json.load(open("doc.json"))
d.update(width=1280, height=720, name="Colour clip", drawings={}, layers=[{"id": "l1", "name": "Layer 1", "kind": "vector", "visible": True, "locked": False, "opacity": 1, "cels": []}], clips=[], markers=[], background="#ffffff")
for k in ("folders", "artboards", "symbols", "camera"):
    d.pop(k, None)
json.dump(d, open("doc.json", "w"))
PY
rm -f ../colour-clip.frameling; zip -q ../colour-clip.frameling manifest.json doc.json preview.png)
ls "$work/colour-clip.frameling" >/dev/null || exit 1

# Electron: the file open, the Colours tab at the front, and the boxes of what the clip clicks reported.
cat > "$work/steps.json" <<JSON
[
 {"eval": "__framelingIo.openPath('$work/colour-clip.frameling')"},
 {"wait": 1500},
 {"eval": "if (window.__shotTheme) __frameling.prefs.set({ theme: window.__shotTheme }); __frameling.dock.resetLayout(); __frameling.prefs.set({ rightSide: 'tabs' }); __frameling.showPanel('colors'); true"},
 {"wait": 8000},
 {"eval": "const r = (q, i = 0) => { const e = document.querySelectorAll(q)[i]; if (!e) return null; const b = e.getBoundingClientRect(); return [b.left, b.top, b.right, b.bottom]; }; console.error('BOXES ' + JSON.stringify({ off: window.outerHeight - window.innerHeight, sv: r('.cv-sv'), hue: r('.cv-hue'), sw3: r('.cv-swatches .cv-swatch', 2), sw7: r('.cv-swatches .cv-swatch', 6) }))"},
 {"wait": 90000}
]
JSON
(cd "$root" && DISPLAY=:$DA SHOT_SHOW=1 SHOT_LOG=1 SHOT_W=$W SHOT_H=$H timeout 110 npx electron scripts/shoot.cjs "$work/electron" "ab:cosy:$theme:$work/steps.json" > "$work/electron.log" 2>&1) & pids+=($!)
mkdir -p "$work/config"; printf '{"theme":"%s","look":"cosy","rightSide":"tabs","showWelcome":false}' "$theme" > "$work/config/shell.json"
(cd "$root/native" && DISPLAY=:$DB FRAMELING_DOCK_DEMO=front-colors FRAMELING_CONFIG_DIR="$work/config" timeout 110 "$BIN" "$work/colour-clip.frameling" --size ${W}x${H} >/dev/null 2>&1) & pids+=($!)
sleep 16
DISPLAY=:$DA import -window root "$work/a-before.png"
DISPLAY=:$DB import -window root "$work/b-before.png"

python3 - "$work" "$out" "$theme" <<'PY'
import json, math, re, sys
from PIL import Image
work, out, theme = sys.argv[1:4]
log = open(work + "/electron.log").read()
m = re.search(r"BOXES (\{.*\})", log)
boxes = json.loads(m.group(1)) if m else {}
# The page sits under the window's own menu bar on the screen: the boxes are in page points.
off = boxes.pop("off", 0)
boxes = {k: [v[0], v[1] + off, v[2], v[3] + off] for k, v in boxes.items()}
def page(path):
    im = Image.open(path).convert("RGB"); w, h = im.size; px = im.load()
    y = h // 2
    xs = [x for x in range(w) if px[x, y] == (255, 255, 255)]
    x = xs[len(xs) // 2]
    ys = [yy for yy in range(h) if px[x, yy] == (255, 255, 255)]
    xs = [xx for xx in range(w) if px[xx, ys[len(ys) // 2]] == (255, 255, 255)]
    return [min(xs), min(ys), max(xs), max(ys)]
def native_boxes():
    # Native, tabs layout at 1400 x 900: the Colours tab's picker and swatches (read off a picture of the window).
    im = Image.open(work + "/b-before.png").convert("RGB")
    return {"sv": [1088, 242, 1380, 369], "hue": [1088, 386, 1380, 400], "sw3": [1152, 536, 1178, 562], "sw7": [1280, 536, 1306, 562]}
pages = {"a": page(work + "/a-before.png"), "b": page(work + "/b-before.png")}
allboxes = {"a": boxes, "b": native_boxes()}
json.dump({"pages": pages, "boxes": allboxes}, open(work + "/where.json", "w"))
def line(key, n, y0, amp, ph):
    x0, y0p, x1, y1p = pages[key]
    s = (x1 - x0 + 1) / 1280.0
    pts = [(120 + i * 18, y0 + amp * math.sin(i * 0.45 + ph)) for i in range(n)]
    return [(int(round(x0 + x * s)), int(round(y0p + y * s))) for x, y in pts]
def centre(b):
    return int((b[0] + b[2]) / 2), int((b[1] + b[3]) / 2)
for key in ("a", "b"):
    bx = allboxes[key]
    out_cmds = []
    def move(x, y): out_cmds.extend(["mousemove", str(x), str(y), "sleep", "0.15"])
    def stroke(pts):
        move(*pts[0]); out_cmds.extend(["mousedown", "1", "sleep", "0.05"])
        px, py = pts[0]
        for x, y in pts[1:]:
            out_cmds.extend(["mousemove_relative", "--", str(x - px), str(y - py), "sleep", "0.012"]); px, py = x, y
        out_cmds.extend(["sleep", "0.05", "mouseup", "1", "sleep", "0.4"])
    def drag(a, b, steps=24):
        move(*a); out_cmds.extend(["mousedown", "1", "sleep", "0.05"])
        px, py = a
        for i in range(1, steps + 1):
            x, y = int(a[0] + (b[0] - a[0]) * i / steps), int(a[1] + (b[1] - a[1]) * i / steps)
            out_cmds.extend(["mousemove_relative", "--", str(x - px), str(y - py), "sleep", "0.03"]); px, py = x, y
        out_cmds.extend(["sleep", "0.05", "mouseup", "1", "sleep", "0.4"])
    def click(p):
        move(*p); out_cmds.extend(["click", "1", "sleep", "0.5"])
    sv, hue = bx["sv"], bx["hue"]
    lerp = lambda b, fx, fy: (int(b[0] + (b[2] - b[0]) * fx), int(b[1] + (b[3] - b[1]) * fy))
    click(centre(bx["sw3"]))
    stroke(line(key, 40, 160, 50, 0.0))
    drag(lerp(sv, 0.2, 0.25), lerp(sv, 0.85, 0.6))
    stroke(line(key, 40, 300, 50, 1.2))
    drag(lerp(hue, 0.15, 0.5), lerp(hue, 0.62, 0.5))
    stroke(line(key, 40, 440, 50, 2.4))
    click(centre(bx["sw7"]))
    stroke(line(key, 40, 580, 50, 3.6))
    open(f"{work}/moves-{key}", "w").write(" ".join(out_cmds))
PY
cat "$work/where.json"; echo
[ -s "$work/moves-a" ] && [ -s "$work/moves-b" ] || { echo "no moves made; Electron said:"; tail -5 "$work/electron.log"; exit 1; }

rec() { ffmpeg -y -loglevel error -f x11grab -framerate 30 -video_size ${W}x${H} -i ":$1+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$2" >/dev/null 2>&1 </dev/null & echo $!; }
RA=$(rec $DA "$work/a.mp4"); RB=$(rec $DB "$work/b.mp4")
sleep 1.2
DISPLAY=:$DA xdotool $(cat "$work/moves-a") & XA=$!
DISPLAY=:$DB xdotool $(cat "$work/moves-b") & XB=$!
wait $XA $XB
sleep 1.2
DISPLAY=:$DA import -window root "$out/colour-draw-$theme-electron.png"
DISPLAY=:$DB import -window root "$out/colour-draw-$theme-native.png"
kill -TERM $RA $RB 2>/dev/null; while kill -0 $RA 2>/dev/null || kill -0 $RB 2>/dev/null; do sleep 0.2; done
ffmpeg -y -loglevel error -i "$work/a.mp4" -i "$work/b.mp4" -filter_complex "[0:v][1:v]hstack=inputs=2,format=yuv420p" -c:v libx264 -preset slow -crf 22 -movflags +faststart -an "$out/colour-draw-$theme-side-by-side.mp4"
ls -l "$out"/colour-draw-$theme-*
