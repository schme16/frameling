#!/bin/bash
# A row's own keys and the Drawings panel in the Electron app and in the native one, side by side (Electron on the left): a short
# H.264 clip each of dragging a symbol's Position key on its own row, deleting a key from its row, and opening the Drawings panel and
# clicking a picture, plus a picture at the end of each. Each app runs on a hidden X display of its own (never the desktop someone is
# using) and is driven by the X test extension (xdotool). Needs `npm run build` in the repo, `cargo build --release -p fl-app` in
# native/, xdotool, ffmpeg, ImageMagick and Python.
#
#   native/scripts/timeline-tl3-ab.sh <dark|light> <outDir>
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-tl-3}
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

# One drawing for both: a square symbol that moves and turns, held for four frames at a time; the top layer is the one that is picked.
python3 - "$work" <<'PY'
import json, sys, zipfile
work = sys.argv[1]
def inst(i, x, y, rot=0):
    return {"id": i, "type": "instance", "symbolId": "s1", "transform": {"x": x, "y": y, "rotation": rot, "scaleX": 1, "scaleY": 1, "skew": 0}, "opacity": 1, "play": "loop", "firstFrame": 0}
drawings = {
    "sq": {"id": "sq", "kind": "vector", "shapes": [{"id": "sqs", "type": "fill", "paths": [{"points": [{"x": 0, "y": 0}, {"x": 60, "y": 0}, {"x": 60, "y": 60}, {"x": 0, "y": 60}], "closed": True}], "color": "#cc3344", "opacity": 1}]},
    "m1": {"id": "m1", "kind": "vector", "shapes": [inst("i1", 90, 150)]},
    "m2": {"id": "m2", "kind": "vector", "shapes": [inst("i2", 240, 150)]},
    "m3": {"id": "m3", "kind": "vector", "shapes": [inst("i3", 240, 150, 35)]},
    "m4": {"id": "m4", "kind": "vector", "shapes": [inst("i4", 400, 220, 35)]},
    "b1": {"id": "b1", "kind": "vector", "shapes": [{"id": "bs1", "type": "fill", "paths": [{"points": [{"x": 40, "y": 340}, {"x": 600, "y": 340}, {"x": 600, "y": 370}, {"x": 40, "y": 370}], "closed": True}], "color": "#1d1b26", "opacity": 1}]},
    "b2": {"id": "b2", "kind": "vector", "shapes": [{"id": "bs2", "type": "fill", "paths": [{"points": [{"x": 40, "y": 320}, {"x": 600, "y": 320}, {"x": 600, "y": 370}, {"x": 40, "y": 370}], "closed": True}], "color": "#3366cc", "opacity": 1}]},
}
mover = {"id": "L2", "name": "Mover", "kind": "vector", "visible": True, "locked": False, "opacity": 1, "cels": [
    {"id": "c1", "start": 0, "length": 4, "drawingId": "m1", "name": "Start"}, {"id": "c2", "start": 4, "length": 4, "drawingId": "m2", "name": "Slide"},
    {"id": "c3", "start": 8, "length": 4, "drawingId": "m3", "name": "Turn"}, {"id": "c4", "start": 12, "length": 4, "drawingId": "m4"}]}
back = {"id": "L1", "name": "Ground", "kind": "vector", "visible": True, "locked": False, "opacity": 1, "cels": [
    {"id": "c5", "start": 0, "length": 8, "drawingId": "b1"}, {"id": "c6", "start": 8, "length": 8, "drawingId": "b2"}]}
doc = {"format": "frameling", "version": 5, "lineage": True, "id": "d_ab3", "name": "Row keys", "width": 640, "height": 400, "fps": 12, "length": 16, "background": "#ffffff", "animated": True,
       "layers": [back, mover], "drawings": drawings, "clips": [], "markers": [], "swatches": [],
       "symbols": {"s1": {"id": "s1", "name": "Square", "length": 1, "origin": {"x": 30, "y": 30}, "layers": [{"id": "sl", "name": "Layer 1", "kind": "vector", "visible": True, "locked": False, "opacity": 1, "cels": [{"id": "sc", "start": 0, "length": 1, "drawingId": "sq"}]}]}}}
with zipfile.ZipFile(work + "/rows.frameling", "w") as z:
    z.writestr("manifest.json", json.dumps({"format": "frameling", "version": 5, "app": "timeline-tl3-ab", "created": "2026-12-01T00:00:00.000Z", "name": "Row keys"}))
    z.writestr("doc.json", json.dumps(doc))
PY

# Electron: display A. It reports where its rows, keys and (once open) the Drawings panel are, when asked.
cat > "$work/steps.json" <<JSON
[
 {"eval": "if (window.__shotTheme) __frameling.prefs.set({ theme: window.__shotTheme }); true"},
 {"eval": "__framelingIo.openPath('$work/rows.frameling')"},
 {"wait": 1500},
 {"wait": 120000}
]
JSON
(cd "$root" && DISPLAY=:$DA SHOT_SHOW=1 SHOT_LOG=1 SHOT_W=$W SHOT_H=$H timeout 200 npx electron scripts/shoot.cjs "$work/electron" "ab:cosy:$theme:$work/steps.json" >"$work/electron.log" 2>&1) & pids+=($!)
# Native: display B.
mkdir -p "$work/config"; printf '{"showWelcome":false}' > "$work/config/shell.json"
(cd "$root/native" && DISPLAY=:$DB FRAMELING_LOG_TIMELINE=1 FRAMELING_LOG_DRAWINGS=1 FRAMELING_CONFIG_DIR="$work/config" timeout 200 "$BIN" "$work/rows.frameling" --size ${W}x${H} --theme "$theme" --timeline-h $TLH >"$work/native.log" 2>&1) & pids+=($!)
for i in $(seq 1 40); do grep -q "TIMELINE RECT" "$work/native.log" 2>/dev/null && break; sleep 1; done
sleep 4
# Open the picked layer's property rows in both apps (the arrow in front of its name).
DISPLAY=:$DA xdotool mousemove 176 780 click 1; sleep 0.5
DISPLAY=:$DB xdotool mousemove 155 719 click 1; sleep 0.5
DISPLAY=:$DA xdotool mousemove 700 888; DISPLAY=:$DB xdotool mousemove 700 888; sleep 1
DISPLAY=:$DA import -window root "$work/a-rows.png"
DISPLAY=:$DB import -window root "$work/b-rows.png"
# Keyboard focus goes to the window under the pointer only when there is a window manager; there is none here, so give it by hand.
for D in $DA $DB; do W_=$(DISPLAY=:$D xdotool search --name 'Frameling' 2>/dev/null | head -1); [ -n "$W_" ] && DISPLAY=:$D xdotool windowfocus "$W_"; done
# The Drawings panel: the Animation menu, Move around the timeline, See the drawings in this clip (the same three clicks in both).
DISPLAY=:$DA xdotool mousemove 522 46 click 1; sleep 0.8; DISPLAY=:$DB xdotool mousemove 522 22 click 1; sleep 0.8
DISPLAY=:$DA xdotool mousemove 586 359 sleep 0.2 mousemove 590 360 sleep 0.8 mousemove 960 360 mousemove 960 580 sleep 0.5; DISPLAY=:$DB xdotool mousemove 586 335 sleep 0.2 mousemove 590 336 sleep 0.8 mousemove 960 336 mousemove 960 557 sleep 0.5
DISPLAY=:$DA xdotool click 1; DISPLAY=:$DB xdotool click 1; sleep 1.5
DISPLAY=:$DA xdotool mousemove 700 888; DISPLAY=:$DB xdotool mousemove 700 888; sleep 1.5

if [ -n "${PROBE:-}" ]; then
  DISPLAY=:$DA xdotool mousemove 204 46 click 1; DISPLAY=:$DB xdotool mousemove 204 22 click 1; sleep 1
  DISPLAY=:$DA import -window root "$out/probe-edit-a.png"; DISPLAY=:$DB import -window root "$out/probe-edit-b.png"; exit 0
fi
# Where things are, per app: x of the middle of frame 0, the Position and Turn rows, the Drawings pictures and the first name.
python3 - "$work" <<'PY'
import json, sys
work = sys.argv[1]
a = {"x0": 409, "pos": 807, "turn": 829, "pic1": [1119, 211], "pic3": [1119, 336], "name1": [1119, 271], "crop": "900:300:152:631", "bar": 46, "del": 490, "undo": 86}
b = {"x0": 387, "pos": 744, "turn": 766, "pic1": [1089, 202], "pic3": [1089, 329], "name1": [1089, 263], "crop": "900:300:130:570", "bar": 22, "del": 467, "undo": 63}
def drag(x0, y0, x1, y1):
    out = ["mousemove", str(x0), str(y0), "sleep", "0.35", "mousedown", "1", "sleep", "0.25"]
    # A few small steps first: a page's own drag and drop only starts once the pointer has moved a little.
    for i in range(1, 5):
        out += ["mousemove_relative", "--", "6", "0", "sleep", "0.15"]
    x0 += 24
    n = 18
    for i in range(1, n + 1):
        out += ["mousemove", str(int(x0 + (x1 - x0) * i / n)), str(y0), "sleep", "0.035"]
    out += ["sleep", "0.5", "mouseup", "1", "sleep", "0.9"]
    return out
for key, g in (("a", a), ("b", b)):
    fx = lambda fr: g["x0"] + 22 * fr
    P = lambda *a: " ".join(str(x) for x in a)
    scenes = {
        # Position's key on frame 5 (the second diamond): drag it two frames on.
        "key-drag": [P(*drag(fx(4), g["pos"], fx(6), g["pos"]))],
        # Turn's key on frame 9: pick it, then Delete.
        "key-delete": [P("mousemove", fx(8), g["turn"], "sleep", 0.5, "click", 1, "sleep", 1.0, "mousemove", 522, g["bar"], "click", 1, "sleep", 0.8, "mousemove", 590, g["del"], "sleep", 0.5, "click", 1, "sleep", 1.2)],
        # The Drawings panel: pick the third picture (the playhead goes there), then double-click the words under the first and name it.
        "drawings": [P("mousemove", g["pic3"][0], g["pic3"][1], "sleep", 0.6, "click", 1, "sleep", 1.3, "mousemove", g["name1"][0], g["name1"][1], "sleep", 0.5, "click", "--repeat", 2, "--delay", 120, 1, "sleep", 0.8), "type --delay 90 Hello", "sleep 0.6", "key Return", "sleep 1.5"],
    }
    for name, moves in scenes.items():
        open(f"{work}/{name}-{key}", "w").write("\n".join(moves) + "\n")
json.dump({"a": a, "b": b}, open(work + "/geo.json", "w"))
PY

rec() { ffmpeg -y -loglevel error -f x11grab -framerate 30 -video_size ${W}x${H} -i ":$1+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$2" >/dev/null 2>&1 </dev/null & echo $!; }
for scene in drawings key-drag key-delete; do
  RA=$(rec $DA "$work/$scene-a.mp4"); RB=$(rec $DB "$work/$scene-b.mp4")
  sleep 1.0
  run_scene() { while read -r line; do DISPLAY=:$1 xdotool $line; done < "$2"; }
  run_scene $DA "$work/$scene-a" & XA=$!
  run_scene $DB "$work/$scene-b" & XB=$!
  wait $XA $XB
  sleep 0.8
  DISPLAY=:$DA import -window root "$work/$scene-a-after.png"
  DISPLAY=:$DB import -window root "$work/$scene-b-after.png"
  kill -TERM $RA $RB 2>/dev/null; while kill -0 $RA 2>/dev/null || kill -0 $RB 2>/dev/null; do sleep 0.2; done
  if [ $scene = drawings ]; then
    ffmpeg -y -loglevel error -i "$work/$scene-a.mp4" -i "$work/$scene-b.mp4" -filter_complex "[0:v][1:v]hstack=inputs=2,scale=2000:-2,format=yuv420p" -c:v libx264 -preset slow -crf 22 -movflags +faststart -an "$out/$scene-$theme-side-by-side.mp4"
    convert "$work/$scene-a-after.png" "$work/$scene-b-after.png" +append "$out/$scene-$theme-after.png"
  else
    ffmpeg -y -loglevel error -i "$work/$scene-a.mp4" -i "$work/$scene-b.mp4" -filter_complex "[0:v]crop=900:300:152:631[a];[1:v]crop=900:300:130:570[b];[a][b]vstack=inputs=2,format=yuv420p" -c:v libx264 -preset slow -crf 22 -movflags +faststart -an "$out/$scene-$theme-side-by-side.mp4"
    convert "$work/$scene-a-after.png" -crop 900x300+152+631 +repage "$work/$scene-ca.png"
    convert "$work/$scene-b-after.png" -crop 900x300+130+570 +repage "$work/$scene-cb.png"
    convert "$work/$scene-ca.png" "$work/$scene-cb.png" -append "$out/$scene-$theme-after.png"
  fi
done
ls -l "$out"/*-$theme-*
