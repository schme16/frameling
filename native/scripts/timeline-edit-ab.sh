#!/bin/bash
# Editing the timeline in the Electron app and in the native one, side by side: a short H.264 clip each of dragging a key, stretching a
# hold and reordering layers (Electron on the left), and a picture of each row menu, in one theme. Each app runs on a hidden X
# display of its own (never the desktop someone is using) and is driven by the X test extension (xdotool), the real way a pointer
# reaches a window. Needs `npm run build` in the repo, `cargo build --release -p fl-app` in native/, xdotool, ffmpeg, ImageMagick
# and Python with PIL.
#
#   native/scripts/timeline-edit-ab.sh <dark|light> <outDir>
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-tl-edit}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/release/frameling}
W=1400; H=900; TLH=${TLH:-330}
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT

free_display() { n=${1:-190}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
DA=$(free_display 190); Xvfb ":$DA" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
DB=$(free_display $((DA + 1))); Xvfb ":$DB" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5

# One drawing for both: five layers with drawings held for a few frames, so there is something to retime, stretch and reorder.
python3 - "$work" <<'PY'
import json, sys, zipfile
work = sys.argv[1]
names = ["Sparkle", "Hat", "Face", "Body", "Back"]
plan = {"Sparkle": [(0, 2), (2, 2), (6, 3)], "Hat": [(0, 4), (5, 3)], "Face": [(0, 3), (3, 3), (7, 4)], "Body": [(0, 6), (6, 5)], "Back": [(0, 12)]}
layers, drawings = [], {}
for i, n in enumerate(names):
    cels = []
    for k, (s, l) in enumerate(plan[n]):
        did = f"d{i}_{k}"
        cx = 60 + 40 * k + 20 * i
        drawings[did] = {"id": did, "kind": "vector", "shapes": [{"id": f"s{i}_{k}", "type": "stroke", "points": [{"x": cx, "y": 60 + 30 * i, "p": 0.5}, {"x": cx + 50, "y": 90 + 30 * i, "p": 0.5}], "color": "#1d1b26", "size": 6}]}
        cels.append({"id": f"c{i}_{k}", "start": s, "length": l, "drawingId": did})
    layers.append({"id": f"l{i}", "name": n, "kind": "vector", "visible": True, "locked": False, "opacity": 1, "cels": cels})
layers.reverse()  # the file lists the bottom layer first: Back is the bottom one
doc = {"format": "frameling", "version": 5, "lineage": True, "id": "d_ab", "name": "Editing", "width": 640, "height": 400, "fps": 12, "length": 16, "background": "#ffffff", "animated": True, "layers": layers, "drawings": drawings, "clips": [], "markers": [], "swatches": []}
with zipfile.ZipFile(work + "/edit.frameling", "w") as z:
    z.writestr("manifest.json", json.dumps({"format": "frameling", "version": 5, "app": "timeline-edit-ab", "created": "2026-12-01T00:00:00.000Z", "name": "Editing"}))
    z.writestr("doc.json", json.dumps(doc))
PY

# Electron: display A. It reports where its timeline's rows and frames are.
cat > "$work/steps.json" <<JSON
[
 {"eval": "if (window.__shotTheme) __frameling.prefs.set({ theme: window.__shotTheme }); true"},
 {"eval": "__framelingIo.openPath('$work/edit.frameling')"},
 {"wait": 1500},
 {"eval": "const r = (e) => { const b = e.getBoundingClientRect(); return [b.left, b.top, b.width, b.height]; }; const rows = [...document.querySelectorAll('.tl-rows .tl-row')].map(r); const main = document.querySelector('.tl-main'); console.error('GEO ' + JSON.stringify({ rows, root: r(document.querySelector('.tl-root')), main: r(main), cw: parseFloat(getComputedStyle(main).getPropertyValue('--cw')) })); true"},
 {"wait": 120000}
]
JSON
(cd "$root" && DISPLAY=:$DA SHOT_SHOW=1 SHOT_LOG=1 SHOT_W=$W SHOT_H=$H timeout 140 npx electron scripts/shoot.cjs "$work/electron" "ab:cosy:$theme:$work/steps.json" >"$work/electron.log" 2>&1) & pids+=($!)
# Native: display B.
mkdir -p "$work/config"; printf '{"showWelcome":false}' > "$work/config/shell.json"
(cd "$root/native" && DISPLAY=:$DB FRAMELING_LOG_TIMELINE=1 FRAMELING_CONFIG_DIR="$work/config" timeout 140 "$BIN" "$work/edit.frameling" --size ${W}x${H} --theme "$theme" --timeline-h $TLH >"$work/native.log" 2>&1) & pids+=($!)
for i in $(seq 1 40); do grep -q "LOG GEO" "$work/electron.log" 2>/dev/null && grep -q "TIMELINE RECT" "$work/native.log" 2>/dev/null && break; sleep 1; done
sleep 1
DISPLAY=:$DA import -window root "$work/a-before.png"
DISPLAY=:$DB import -window root "$work/b-before.png"

python3 - "$work" <<'PY'
import json, re, sys
work = sys.argv[1]
g = json.loads(re.search(r"LOG GEO (\{.*\})", open(work + "/electron.log").read()).group(1))
n = re.search(r"TIMELINE RECT (\S+) (\S+) (\S+) (\S+)", open(work + "/native.log").read())
nl, nt, nw, nh = map(float, n.groups())
# Each app as: x of frame 0, the width of a frame, the middle of each layer row (top first), the x of the layer names, and the panel.
rows = g["rows"]
a = {"x0": g["main"][0], "cw": g["cw"], "ys": [r[1] + r[3] / 2 for r in rows[:5]], "side": g["main"][0] - 150, "panel": g["root"]}
top = nt + 39 + 68
b = {"x0": nl + 236, "cw": 22.0, "ys": [top + 28 * i + 14 for i in range(5)], "side": nl + 90, "panel": [nl, nt, nw, nh]}
json.dump({"a": a, "b": b}, open(work + "/geo.json", "w"))
print(json.dumps({"a": a, "b": b}))
PY

# Electron's page starts below its 24 px menu bar, which the page's own numbers do not count.
python3 - "$work" <<'PY'
import json, sys
work = sys.argv[1]
geo = json.load(open(work + "/geo.json"))
geo["a"]["ys"] = [y + 24 for y in geo["a"]["ys"]]
def drag(app, x0, y0, x1, y1, hold=0.5):
    out = ["mousemove", str(int(x0)), str(int(y0)), "sleep", "0.35", "mousedown", "1", "sleep", "0.25"]
    # A few small steps first: a page's own drag and drop only starts once the pointer has moved a little.
    for i in range(1, 5):
        out += ["mousemove_relative", "--", str(6 if x1 != x0 else 0), str(-6 if y1 < y0 else (6 if y1 > y0 else 0)), "sleep", "0.15"]
    x0 += (24 if x1 != x0 else 0); y0 += (-24 if y1 < y0 else (24 if y1 > y0 else 0))
    n = 18
    for i in range(1, n + 1):
        out += ["mousemove", str(int(x0 + (x1 - x0) * i / n)), str(int(y0 + (y1 - y0) * i / n)), "sleep", "0.035"]
    out += ["sleep", str(hold), "mouseup", "1", "sleep", "0.9"]
    return out
for key, g in geo.items():
    x0, cw, ys, side = g["x0"], g["cw"], g["ys"], g["side"]
    fx = lambda fr: x0 + fr * cw
    scenes = {
        # Face's second drawing starts at frame 4 (0-based 3): grab its key and drag it three frames on.
        "key-drag": drag(key, fx(3.5), ys[2], fx(6.5), ys[2]),
        # Hat's first drawing is held for 4 frames: drag its end three frames longer.
        "hold-extend": drag(key, fx(4) - 3, ys[1], fx(7) - 3, ys[1]),
        # Body goes up above everything.
        "layer-reorder": drag(key, 215, ys[3], 215, ys[0] - 12),
    }
    for name, moves in scenes.items():
        open(f"{work}/{name}-{key}", "w").write(" ".join(moves))
json.dump(geo, open(work + "/geo.json", "w"))
PY

rec() { ffmpeg -y -loglevel error -f x11grab -framerate 30 -video_size ${W}x${H} -i ":$1+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$2" >/dev/null 2>&1 </dev/null & echo $!; }
for scene in key-drag hold-extend layer-reorder; do
  RA=$(rec $DA "$work/$scene-a.mp4"); RB=$(rec $DB "$work/$scene-b.mp4")
  sleep 1.0
  DISPLAY=:$DA xdotool $(cat "$work/$scene-a") & XA=$!
  DISPLAY=:$DB xdotool $(cat "$work/$scene-b") & XB=$!
  wait $XA $XB
  sleep 0.8
  DISPLAY=:$DA import -window root "$work/$scene-a-after.png"
  DISPLAY=:$DB import -window root "$work/$scene-b-after.png"
  kill -TERM $RA $RB 2>/dev/null; while kill -0 $RA 2>/dev/null || kill -0 $RB 2>/dev/null; do sleep 0.2; done
  # Both clips side by side (Electron on the left), cropped to the timeline, even sizes, H.264.
  ffmpeg -y -loglevel error -i "$work/$scene-a.mp4" -i "$work/$scene-b.mp4" -filter_complex "[0:v]crop=900:340:140:560[a];[1:v]crop=900:340:140:560[b];[a][b]hstack=inputs=2,format=yuv420p" -c:v libx264 -preset slow -crf 22 -movflags +faststart -an "$out/$scene-$theme-side-by-side.mp4"
  convert "$work/$scene-a-after.png" -crop 900x340+140+560 +repage "$work/$scene-ca.png"
  convert "$work/$scene-b-after.png" -crop 900x340+140+560 +repage "$work/$scene-cb.png"
  convert "$work/$scene-ca.png" "$work/$scene-cb.png" +append "$out/$scene-$theme-after.png"
  # Back to how it was, for the next one.
  DISPLAY=:$DA xdotool key ctrl+z; DISPLAY=:$DB xdotool key ctrl+z; sleep 0.8
done

# The menus: right-click a layer's name, then a drawing.
python3 - "$work" <<'PY'
import json, sys
work = sys.argv[1]
geo = json.load(open(work + "/geo.json"))
for key, g in geo.items():
    x0, cw, ys, side = g["x0"], g["cw"], g["ys"], g["side"]
    open(f"{work}/menu1-{key}", "w").write(f"mousemove {int(side)} {int(ys[2])} sleep 0.4 click 3 sleep 1.2")
    open(f"{work}/menu2-{key}", "w").write(f"mousemove {int(x0 + 14 * cw)} {int(ys[0] - 66)} sleep 0.3 click 1 sleep 0.5 mousemove {int(x0 + 3.5 * cw)} {int(ys[2])} sleep 0.4 click 3 sleep 1.2")
PY
for m in menu1 menu2; do
  DISPLAY=:$DA xdotool $(cat "$work/$m-a") & XA=$!
  DISPLAY=:$DB xdotool $(cat "$work/$m-b") & XB=$!
  wait $XA $XB
  DISPLAY=:$DA import -window root "$work/$m-a.png"; DISPLAY=:$DB import -window root "$work/$m-b.png"
  name=layer-menu; [ $m = menu2 ] && name=drawing-menu
  convert "$work/$m-a.png" -crop 900x520+60+380 +repage "$work/$m-ca.png"; convert "$work/$m-b.png" -crop 900x520+60+380 +repage "$work/$m-cb.png"
  convert "$work/$m-ca.png" "$work/$m-cb.png" +append "$out/$name-$theme-side-by-side.png"
done
ls -l "$out"/*-$theme-*
