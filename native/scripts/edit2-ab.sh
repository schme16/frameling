#!/bin/bash
# The placing commands in the Electron app and in the native one, side by side (Electron left, native right): Align and Space out, the
# Position and size boxes, the Repeat set and Canvas size and speed, in one theme. Each app runs on a hidden X display of its own and is
# driven the same way (the command palette, typed keys, a click on a shape), the real way input reaches a window. Writes a picture of both
# windows at each step and one H.264 clip of the whole run. Needs `npm run build` in the repo, `cargo build -p fl-app` in native/ (or BIN=),
# xdotool, ffmpeg, ImageMagick and Python with PIL.
#
#   native/scripts/edit2-ab.sh <dark|light> <outDir>
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-edit-2}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/debug/frameling}
W=1400; H=900
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT

free_display() { n=${1:-190}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
DA=$(free_display 190); Xvfb ":$DA" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
DB=$(free_display $((DA + 1))); Xvfb ":$DB" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5

# The same page for both: three coloured boxes on a 1280 x 720 page, one vector layer.
python3 - "$work" <<'PY'
import json, sys, zipfile
work = sys.argv[1]
def box(i, x, y, w, h, fill):
    return {"id": i, "type": "path", "paths": [{"closed": True, "points": [{"x": x, "y": y}, {"x": x + w, "y": y}, {"x": x + w, "y": y + h}, {"x": x, "y": y + h}]}], "fill": fill, "stroke": None, "opacity": 1}
doc = {"format": "frameling", "version": 5, "lineage": True, "id": "d_edit2", "name": "Placing", "width": 1280, "height": 720, "fps": 12, "length": 24, "background": "#ffffff",
       "layers": [{"id": "L1", "name": "Layer 1", "kind": "vector", "visible": True, "locked": False, "opacity": 1, "cels": [{"id": "c1", "start": 0, "length": 24, "drawingId": "fx1"}]}],
       "drawings": {"fx1": {"id": "fx1", "kind": "vector", "shapes": [box("a", 180, 160, 220, 140, "#e8553d"), box("b", 520, 330, 150, 260, "#3d8be8"), box("c", 860, 120, 260, 110, "#43b36b")]}},
       "clips": [], "markers": [], "swatches": []}
with zipfile.ZipFile(work + "/place.frameling", "w") as z:
    z.writestr("manifest.json", json.dumps({"format": "frameling", "version": 5, "app": "edit2-ab", "created": "2026-12-01T00:00:00.000Z", "name": "Placing"}))
    z.writestr("doc.json", json.dumps(doc))
steps = [
    {"eval": "__frameling.dock.applyWorkspace('draw'); __frameling.store().load(" + json.dumps(doc) + "); __frameling.store().setUi({ activeLayerId: 'L1', frame: 0 }); true"},
    {"wait": 1200},
    {"eval": "if (window.__shotTheme) __frameling.prefs.set({ theme: window.__shotTheme }); true"},
    {"wait": 120000},
]
json.dump(steps, open(work + "/steps.json", "w"))
PY
(cd "$root" && DISPLAY=:$DA SHOT_SHOW=1 SHOT_W=$W SHOT_H=$H timeout 170 npx electron scripts/shoot.cjs "$work/electron" "ab:cosy:$theme:$work/steps.json" >/dev/null 2>&1) & pids+=($!)
mkdir -p "$work/config"; printf '{"showWelcome":false}' > "$work/config/shell.json"
(cd "$root/native" && DISPLAY=:$DB FRAMELING_CONFIG_DIR="$work/config" timeout 170 "$BIN" "$work/place.frameling" --size ${W}x${H} --theme "$theme" >/dev/null 2>&1) & pids+=($!)
sleep 10
for d in $DA $DB; do
    w=$(DISPLAY=:$d xdotool search --onlyvisible --name 'Frameling' 2>/dev/null | head -1)
    [ -n "$w" ] && { DISPLAY=:$d xdotool windowmove "$w" 0 0 2>/dev/null; DISPLAY=:$d xdotool windowfocus --sync "$w" 2>/dev/null; }
done
sleep 1
DISPLAY=:$DA import -window root "$work/a-0.png"
DISPLAY=:$DB import -window root "$work/b-0.png"

# Where each app's page is on its screen, so a click lands on the same box in both.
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
json.dump({"a": page(work + "/a-0.png"), "b": page(work + "/b-0.png")}, open(work + "/pages.json", "w"))
PY
click_at() { python3 - "$work" "$1" "$2" "$3" <<'PY'
import json, sys
work, k, x, y = sys.argv[1], sys.argv[2], float(sys.argv[3]), float(sys.argv[4])
x0, y0, x1, y1 = json.load(open(work + "/pages.json"))[k]
s = (x1 - x0 + 1) / 1280.0
print(int(round(x0 + x * s)), int(round(y0 + y * s)))
PY
}

rec() { ffmpeg -y -loglevel error -f x11grab -framerate 25 -video_size ${W}x${H} -i ":$1+0,0" -c:v libx264 -preset veryfast -crf 20 -pix_fmt yuv420p "$2" >/dev/null 2>&1 </dev/null & echo $!; }
RA=$(rec $DA "$work/a.mp4"); RB=$(rec $DB "$work/b.mp4")
sleep 1
# One input for both apps.
both() { DISPLAY=:$DA "$@" & XA=$!; DISPLAY=:$DB "$@" & XB=$!; wait $XA $XB; }
key() { both xdotool key --clearmodifiers "$@"; sleep ${PAUSE:-0.7}; }
typ() { both xdotool type --delay 45 "$1"; sleep 0.5; }
palette() { key ctrl+k; sleep 0.4; typ "$1"; sleep 0.4; key Return; sleep 0.9; }
step=0
shot() { step=$((step + 1)); sleep 0.5; DISPLAY=:$DA import -window root "$work/a-$step.png"; DISPLAY=:$DB import -window root "$work/b-$step.png"; cp "$work/a-$step.png" "$out/$2-$theme-electron.png"; cp "$work/b-$step.png" "$out/$2-$theme-native.png"; convert "$work/a-$step.png" "$work/b-$step.png" +append "$out/$2-$theme-side-by-side.png"; }
click_both() { read ax ay <<<"$(click_at a "$1" "$2")"; read bx by <<<"$(click_at b "$1" "$2")"; DISPLAY=:$DA xdotool mousemove $ax $ay & XA=$!; DISPLAY=:$DB xdotool mousemove $bx $by & XB=$!; wait $XA $XB; sleep 0.3; both xdotool click 1; sleep 0.6; }

# The Select tool, everything picked, then Align left and Space out down.
key v
click_both 290 230
key ctrl+a
shot x picked
palette "Align left"
shot x align-left
key ctrl+z
palette "Space out down"
shot x space-out
key ctrl+z
# Type an exact position.
palette "exact position"
shot x position-and-size
key ctrl+a
typ "300"
key Return
shot x position-typed
key ctrl+z
# One shape, repeated in rows and columns.
click_both 1100 640
click_both 290 230
palette "Repeat in rows and columns"
shot x repeat-grid
key ctrl+z
# Canvas size and speed.
key Escape
palette "Canvas size and speed"
shot x canvas-size
key Escape
sleep 0.5
kill -TERM $RA $RB 2>/dev/null; while kill -0 $RA 2>/dev/null || kill -0 $RB 2>/dev/null; do sleep 0.2; done
ffmpeg -y -loglevel error -i "$work/a.mp4" -i "$work/b.mp4" -filter_complex "[0:v][1:v]hstack=inputs=2,format=yuv420p" -c:v libx264 -preset slow -crf 22 -movflags +faststart -an "$out/placing-$theme-side-by-side.mp4"
ls -l "$out"/*-$theme-*
