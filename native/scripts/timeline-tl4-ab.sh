#!/bin/bash
# Pasting a drawing from a vector layer onto a pixel layer, the other half of a layer (the pair commands) and the offer of in-betweens, in
# the Electron app and in the native one, side by side (Electron on the left): a short H.264 clip each, and a picture of how it ends. Each
# app runs on a hidden X display of its own (never the desktop someone is using) and is driven by the X test extension (xdotool). Needs
# `npm run build` in the repo, `cargo build -p fl-app` in native/ (or BIN=), xdotool, ffmpeg, ImageMagick and Python.
#
#   native/scripts/timeline-tl4-ab.sh <dark|light> <outDir>      (PROBE=1 takes a picture of each start and stops)
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-tl-4}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/debug/frameling}
W=1400; H=900; TLH=${TLH:-330}
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT

free_display() { n=${1:-190}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
DA=$(free_display 190); Xvfb ":$DA" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
DB=$(free_display $((DA + 1))); Xvfb ":$DB" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5

# One drawing for both: a red blob that holds for eight frames and then a blue one, and an empty pixel layer under it.
python3 - "$work" <<'PY'
import json, sys, zipfile, math
work = sys.argv[1]
def blob(i, cx, cy, r, colour, n=24):
    pts = [{"x": round(cx + r * math.cos(k / n * 2 * math.pi), 2), "y": round(cy + r * (0.8 + 0.2 * math.sin(3 * k / n * 2 * math.pi)) * math.sin(k / n * 2 * math.pi), 2)} for k in range(n)]
    return {"id": i, "type": "fill", "paths": [{"points": pts, "closed": True}], "color": colour, "opacity": 1}
drawings = {
    "d1": {"id": "d1", "kind": "vector", "shapes": [blob("s1", 150, 200, 80, "#cc3344")]},
    "d2": {"id": "d2", "kind": "vector", "shapes": [blob("s2", 480, 160, 80, "#3366cc")]},
}
draw = {"id": "L2", "name": "Drawing", "kind": "vector", "visible": True, "locked": False, "opacity": 1, "cels": [
    {"id": "c1", "start": 0, "length": 8, "drawingId": "d1"}, {"id": "c2", "start": 8, "length": 8, "drawingId": "d2"}]}
pix = {"id": "L1", "name": "Pixels", "kind": "pixel", "pixelSize": 8, "visible": True, "locked": False, "opacity": 1, "cels": []}
doc = {"format": "frameling", "version": 5, "lineage": True, "id": "d_ab4", "name": "Between kinds", "width": 640, "height": 400, "fps": 12, "length": 16, "background": "#ffffff", "animated": True,
       "layers": [pix, draw], "drawings": drawings, "clips": [], "markers": [], "swatches": []}
with zipfile.ZipFile(work + "/kinds.frameling", "w") as z:
    z.writestr("manifest.json", json.dumps({"format": "frameling", "version": 5, "app": "timeline-tl4-ab", "created": "2026-12-01T00:00:00.000Z", "name": "Between kinds"}))
    z.writestr("doc.json", json.dumps(doc))
PY

start_apps() {
  cat > "$work/steps.json" <<JSON
[
 {"eval": "if (window.__shotTheme) __frameling.prefs.set({ theme: window.__shotTheme }); true"},
 {"eval": "__framelingIo.openPath('$work/kinds.frameling')"},
 {"wait": 1500},
 {"wait": 150000}
]
JSON
  (cd "$root" && DISPLAY=:$DA SHOT_SHOW=1 SHOT_LOG=1 SHOT_W=$W SHOT_H=$H timeout 600 npx electron scripts/shoot.cjs "$work/electron" "ab:cosy:$theme:$work/steps.json" >"$work/electron.log" 2>&1) & pids+=($!)
  mkdir -p "$work/config"; printf '{"showWelcome":false}' > "$work/config/shell.json"
  (cd "$root/native" && DISPLAY=:$DB FRAMELING_LOG_TIMELINE=1 FRAMELING_LOG_COMMANDS=1 FRAMELING_CONFIG_DIR="$work/config" timeout 600 "$BIN" "$work/kinds.frameling" --size ${W}x${H} --theme "$theme" --timeline-h $TLH >"$work/native.log" 2>&1) & pids+=($!)
  for i in $(seq 1 40); do grep -q "TIMELINE RECT" "$work/native.log" 2>/dev/null && break; sleep 1; done
  sleep 5
  for D in $DA $DB; do W_=$(DISPLAY=:$D xdotool search --name 'Frameling' 2>/dev/null | head -1); [ -n "$W_" ] && DISPLAY=:$D xdotool windowfocus "$W_"; done
  DISPLAY=:$DA xdotool mousemove 700 888; DISPLAY=:$DB xdotool mousemove 700 888; sleep 1
}
start_apps

if [ -n "${PROBE:-}" ]; then
  # A click on a held frame: where does the offer land?
  DISPLAY=:$DA xdotool mousemove 475 782 click 1; DISPLAY=:$DB xdotool mousemove 453 719 click 1; sleep 1; DISPLAY=:$DA xdotool mousemove 700 888; DISPLAY=:$DB xdotool mousemove 700 888; sleep 1
  DISPLAY=:$DA import -window root "$work/probe-a.png"; DISPLAY=:$DB import -window root "$work/probe-b.png"
  convert "$work/probe-a.png" -crop 700x140+300+720 +repage "$out/probe-a.png"; convert "$work/probe-b.png" -crop 700x140+300+660 +repage "$out/probe-b.png"
  exit 0
fi

# What each scene does, in each app's own pixels (Electron's window has a bar the native one does not): the same clicks and keys.
python3 - "$work" <<'PY'
import sys
work = sys.argv[1]
a = {"key0": (409, 782), "fx": lambda f: 409 + 22 * f, "draw_y": 782, "pix_y": 808, "name": (230, 780), "move": (550, 784)}
b = {"key0": (387, 719), "fx": lambda f: 387 + 22 * f, "draw_y": 719, "pix_y": 747, "name": (210, 719), "move": (525, 719)}
for key, g in (("a", a), ("b", b)):
    P = lambda *x: " ".join(str(v) for v in x)
    scenes = {
        # Copy the drawing's first key and paste it on the pixel layer: the curves become pixels.
        "paste-pixels": [P("mousemove", *g["key0"], "sleep", 0.6, "click", 1, "sleep", 1.0), "key ctrl+c", "sleep 0.8", P("mousemove", g["fx"](10), g["pix_y"], "sleep", 0.6, "click", 1, "sleep", 1.0), "key ctrl+v", "sleep 2.0", P("mousemove", 640, 400, "sleep", 1.0, "mousemove", 700, 888, "sleep", 1.5)],
        # Click a held frame: the offer; press Move.
        "tween-chip": [P("mousemove", g["fx"](3), g["draw_y"], "sleep", 0.6, "click", 1, "sleep", 2.0, "mousemove", *g["move"], "sleep", 0.9, "click", 1, "sleep", 2.5)],
        # The other half of the layer from the command search, then the Pixels | Vectors swap.
        "pair-commands": [P("mousemove", *g["name"], "sleep", 0.5, "click", 1, "sleep", 0.8), "key ctrl+k", "sleep 1.0", "type --delay 110 add", "key space", "type --delay 110 the", "key space", "type --delay 110 other", "key space", "type --delay 110 half", "sleep 1.2", "key Return", "sleep 2.0", "key ctrl+alt+x", "sleep 1.5", "key ctrl+alt+x", "sleep 1.5"],
    }
    for name, moves in scenes.items():
        open(f"{work}/{name}-{key}", "w").write("\n".join(moves) + "\n")
PY

rec() { ffmpeg -y -loglevel error -f x11grab -framerate 30 -video_size ${W}x${H} -i ":$1+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$2" >/dev/null 2>&1 </dev/null & echo $!; }
for scene in ${SCENES:-paste-pixels tween-chip pair-commands}; do
  DISPLAY=:$DA xdotool mousemove 700 888; DISPLAY=:$DB xdotool mousemove 700 888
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
  ffmpeg -y -loglevel error -i "$work/$scene-a.mp4" -i "$work/$scene-b.mp4" -filter_complex "[0:v][1:v]hstack=inputs=2,scale=2000:-2,format=yuv420p" -c:v libx264 -preset slow -crf 22 -movflags +faststart -an "$out/$scene-$theme-side-by-side.mp4"
  convert "$work/$scene-a-after.png" "$work/$scene-b-after.png" +append "$out/$scene-$theme-after.png"
done
grep COMMAND "$work/native.log" | tail -12
ls -l "$out"/*-$theme-*
