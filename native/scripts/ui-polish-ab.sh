#!/bin/bash
# Pointer shapes, pop-up menus and tooltips in the Electron app and the native one, side by side (Electron on the left), in one theme:
# a long menu at the bottom edge, the tips on the timeline header and the layer buttons, and a short H.264 clip of the pointer moving
# over a header button, the ruler, a key, a hold's end, the splitters and a layer (the clip draws the real pointer). Each app runs on a
# hidden X display of its own and is driven by xdotool. Needs `npm run build`, `cargo build --release -p fl-app` in native/, xdotool,
# ffmpeg, ImageMagick and Python.
#
#   native/scripts/ui-polish-ab.sh <dark|light> <outDir>
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-ui-polish}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/release/frameling}
W=1400; H=900
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT
free_display() { n=${1:-190}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
DA=$(free_display 240); Xvfb ":$DA" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
DB=$(free_display $((DA + 1))); Xvfb ":$DB" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5

python3 - "$work" <<'PY'
import json, sys, zipfile
work = sys.argv[1]
names = ["Sparkle", "Hat", "Face", "Body", "Back"]
plan = {"Sparkle": [(0, 2), (2, 2), (6, 3)], "Hat": [(0, 4), (5, 3)], "Face": [(0, 3), (3, 3), (7, 4)], "Body": [(0, 6), (6, 5)], "Back": [(0, 60)]}
layers, drawings = [], {}
for i, n in enumerate(names):
    cels = []
    for k, (s, l) in enumerate(plan[n]):
        did = f"d{i}_{k}"
        cx = 60 + 40 * k + 20 * i
        drawings[did] = {"id": did, "kind": "vector", "shapes": [{"id": f"s{i}_{k}", "type": "stroke", "points": [{"x": cx, "y": 60 + 30 * i, "p": 0.5}, {"x": cx + 50, "y": 90 + 30 * i, "p": 0.5}], "color": "#1d1b26", "size": 6}]}
        cels.append({"id": f"c{i}_{k}", "start": s, "length": l, "drawingId": did})
    layers.append({"id": f"l{i}", "name": n, "kind": "vector", "visible": True, "locked": False, "opacity": 1, "cels": cels})
layers.reverse()
doc = {"format": "frameling", "version": 5, "lineage": True, "id": "d_ab", "name": "Editing", "width": 640, "height": 400, "fps": 12, "length": 60, "background": "#ffffff", "animated": True, "layers": layers, "drawings": drawings, "clips": [], "markers": [], "swatches": []}
with zipfile.ZipFile(work + "/edit.frameling", "w") as z:
    z.writestr("manifest.json", json.dumps({"format": "frameling", "version": 5, "app": "ui-polish-ab", "created": "2026-12-01T00:00:00.000Z", "name": "Editing"}))
    z.writestr("doc.json", json.dumps(doc))
PY

cat > "$work/steps.json" <<JSON
[
 {"eval": "if (window.__shotTheme) __frameling.prefs.set({ theme: window.__shotTheme }); true"},
 {"eval": "__framelingIo.openPath('$work/edit.frameling')"},
 {"wait": 3500},
 {"eval": "const r = (e) => { if (!e) return null; const b = e.getBoundingClientRect(); return [b.left, b.top, b.width, b.height]; }; const q = (s) => r(document.querySelector(s)); const rows = [...document.querySelectorAll('.tl-rows .tl-row')].map(r); const main = document.querySelector('.tl-main'); console.error('GEO ' + JSON.stringify({ rows, main: r(main), cw: parseFloat(getComputedStyle(main).getPropertyValue('--cw')), first: q('[data-testid=\"timeline.firstFrame\"]'), prev: q('[data-testid=\"timeline.prevFrame\"]'), vec: q('button[aria-label=\"New vector layer\"]'), split: q('.ui-splitter-h'), vsplit: q('.ui-splitter-v'), ruler: q('.tl-ruler') })); true"},
 {"wait": 120000}
]
JSON
(cd "$root" && DISPLAY=:$DA SHOT_SHOW=1 SHOT_LOG=1 SHOT_W=$W SHOT_H=$H timeout 150 npx electron scripts/shoot.cjs "$work/electron" "ab:cosy:$theme:$work/steps.json" >"$work/electron.log" 2>&1) & pids+=($!)
(cd "$root/native" && DISPLAY=:$DB FRAMELING_LOG_TIMELINE=1 FRAMELING_CONFIG_DIR="$work/config" timeout 150 "$BIN" "$work/edit.frameling" --size ${W}x${H} --theme "$theme" --timeline-h 330 >"$work/native.log" 2>&1) & pids+=($!)
for i in $(seq 1 40); do grep -q "LOG GEO" "$work/electron.log" 2>/dev/null && grep -q "TIMELINE RECT" "$work/native.log" 2>/dev/null && break; sleep 1; done
sleep 1.5

# Where things are, in each app's own screen pixels. Electron's page sits under a 24 px menu bar.
python3 - "$work" <<'PY'
import json, re, sys
work = sys.argv[1]
g = json.loads(re.search(r"LOG GEO (\{.*\})", open(work + "/electron.log").read()).group(1))
nl, nt, nw, nh = map(float, re.search(r"TIMELINE RECT (\S+) (\S+) (\S+) (\S+)", open(work + "/native.log").read()).groups())
c = lambda r: (r[0] + r[2] / 2, r[1] + r[3] / 2 + 24)
x0, cw = g["main"][0], g["cw"]
ys = [r[1] + r[3] / 2 + 24 for r in g["rows"]]
a = {"first": c(g["first"]), "prev": c(g["prev"]), "vec": c(g["vec"]), "ruler": (x0 + 10 * cw, g["ruler"][1] + g["ruler"][3] / 2 + 24),
     "key": (x0 + 2.5 * cw, ys[0]), "hold": (x0 + 4 * cw - 3, ys[1]), "hsplit": c(g["split"]), "vsplit": (g["vsplit"][0] + g["vsplit"][2] / 2, 300), "layer": (210, ys[1]),
     "cel": (x0 + 20 * cw, ys[4]), "menu": (x0 + 20 * cw, ys[4])}
nx0 = nl + 236; top = nt + 39 + 68
nys = [top + 28 * i + 14 for i in range(5)]
b = {"first": (165, nt + 19), "prev": (197, nt + 19), "vec": (250, nt + 89), "ruler": (nx0 + 10 * 22 + 11, nt + 57), "key": (nx0 + 2.5 * 22, nys[0]), "hold": (nx0 + 4 * 22 - 3, nys[1]),
     "hsplit": (600, nt - 40), "vsplit": (1005, 300), "layer": (200, nys[1]), "cel": (nx0 + 20 * 22, nys[4]), "menu": (nx0 + 20 * 22, nys[4])}
json.dump({"a": a, "b": b}, open(work + "/geo.json", "w"))
print(json.dumps({"a": a, "b": b}))
PY
mv_() { echo "mousemove $(python3 -c "import json;g=json.load(open('$work/geo.json'))['$1']['$2'];print(int(g[0]),int(g[1]))")"; }
both() { DISPLAY=:$DA xdotool $(mv_ a "$1") $2 & XA=$!; DISPLAY=:$DB xdotool $(mv_ b "$1") $2 & XB=$!; wait $XA $XB; }
# ffmpeg's X grab draws the pointer (ImageMagick's import leaves it out).
grab() { ffmpeg -y -loglevel error -f x11grab -draw_mouse 1 -video_size ${W}x${H} -i ":$1+0,0" -frames:v 1 "$2" </dev/null; }
shot() { grab $DA "$work/$1-a.png"; grab $DB "$work/$1-b.png"; }
side() { convert "$work/$1-a.png" -crop $2 +repage "$work/$1-ca.png"; convert "$work/$1-b.png" -crop $2 +repage "$work/$1-cb.png"; convert "$work/$1-ca.png" "$work/$1-cb.png" +append "$out/$3-$theme-side-by-side.png"; }

# A long menu at the bottom: right-click a drawing on the bottom layer.
both menu "sleep 0.5 click 3 sleep 1.5"; shot menu; side menu 900x740+300+160 long-menu
DISPLAY=:$DA xdotool mousemove 900 60 click 1; DISPLAY=:$DB xdotool mousemove 900 22 click 1; sleep 0.6
# Tips on the timeline header and the layer buttons.
both prev "sleep 0.3 mousemove_relative 1 1 sleep 1.8"; shot tip1; side tip1 700x260+0+500 tip-header
both vec "sleep 0.3 mousemove_relative 1 1 sleep 1.8"; shot tip2; side tip2 700x260+0+500 tip-layer-buttons

# The pointer clip.
rec() { ffmpeg -y -loglevel error -f x11grab -framerate 30 -video_size ${W}x${H} -i ":$1+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$2" >/dev/null 2>&1 </dev/null & echo $!; }
RA=$(rec $DA "$work/pa.mp4"); RB=$(rec $DB "$work/pb.mp4"); sleep 1
for s in first ruler key hold hsplit vsplit layer cel; do both $s "sleep 1.1"; done
sleep 0.5
kill -TERM $RA $RB 2>/dev/null; while kill -0 $RA 2>/dev/null || kill -0 $RB 2>/dev/null; do sleep 0.2; done
ffmpeg -y -loglevel error -i "$work/pa.mp4" -i "$work/pb.mp4" -filter_complex "[0:v]crop=1000:620:100:280[a];[1:v]crop=1000:620:100:280[b];[a][b]hstack=inputs=2,format=yuv420p" -c:v libx264 -preset veryfast -crf 20 -pix_fmt yuv420p "$out/pointers-$theme-side-by-side.mp4" </dev/null
ls -l "$out"/*-$theme-*
