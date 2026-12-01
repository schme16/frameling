#!/bin/bash
# A short H.264 clip of one of the two audience dares that move what is drawn, in the native app on a hidden X display (never the desktop
# someone is using): a little house scene, then Try the dare from the command palette, the toast, and one Undo putting it back.
# Needs cargo build -p fl-app in native/ (or BIN=), xdotool, ffmpeg, ImageMagick and Python.
#
#   native/scripts/dares-clip.sh <jelly|budge> <dark|light> <outDir>
set -u
dare=${1:-jelly}; theme=${2:-dark}; out=${3:-brand/ab/native-answers-1}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
case "$dare" in
  jelly) words="Try the dare: Jelly wobble" ;;
  budge) words="Try the dare: Budge the drawing" ;;
  *) echo "jelly or budge" >&2; exit 1 ;;
esac
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/debug/frameling}
W=1400; H=900
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT
free_display() { n=${1:-230}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
D=$(free_display 230); Xvfb ":$D" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
export DISPLAY=:$D

# A scene to move: a house, a sun, a fence and a few lines, as shapes on one drawing layer.
mkdir -p "$work/doc"
python3 - "$work/doc" <<'PY'
import json, sys
d = sys.argv[1]
n = [0]
def sid():
    n[0] += 1
    return f"s{n[0]}"
def poly(pts, fill, stroke="#33284a", w=7):
    return {"id": sid(), "type": "path", "paths": [{"closed": True, "points": [{"x": x, "y": y} for x, y in pts]}], "fill": fill,
            "stroke": {"color": stroke, "width": w, "join": "round", "cap": "round"}, "opacity": 1}
K = 0.5522847498
def ellipse(cx, cy, rx, ry, fill):
    def p(x, y, c1, c2): return {"x": x, "y": y, "c1": {"x": c1[0], "y": c1[1]}, "c2": {"x": c2[0], "y": c2[1]}}
    pts = [p(cx + rx, cy, (cx + K * rx, cy - ry), (cx + rx, cy - K * ry)), p(cx, cy + ry, (cx + rx, cy + K * ry), (cx + K * rx, cy + ry)),
           p(cx - rx, cy, (cx - K * rx, cy + ry), (cx - rx, cy + K * ry)), p(cx, cy - ry, (cx - rx, cy - K * ry), (cx - K * rx, cy - ry))]
    return {"id": sid(), "type": "path", "paths": [{"closed": True, "points": pts}], "fill": fill, "stroke": {"color": "#33284a", "width": 7, "join": "round", "cap": "round"}, "opacity": 1}
def line(pts, colour="#33284a", size=9):
    return {"id": sid(), "type": "stroke", "points": [{"x": x, "y": y, "p": 0.5} for x, y in pts], "color": colour, "opacity": 1,
            "brush": {"size": size, "thinning": 0, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0, "taperEnd": 0, "capStart": True, "capEnd": True}}
shapes = [
    poly([(0, 560), (1280, 560), (1280, 720), (0, 720)], "#8fd16f"),
    ellipse(1060, 150, 80, 80, "#ffd23f"),
    poly([(330, 560), (330, 330), (790, 330), (790, 560)], "#f6d28b"),
    poly([(290, 340), (560, 150), (830, 340)], "#e0604f"),
    poly([(520, 560), (520, 430), (620, 430), (620, 560)], "#6a8fd8"),
    poly([(380, 400), (380, 470), (450, 470), (450, 400)], "#bfe6ff", w=6),
    poly([(670, 400), (670, 470), (740, 470), (740, 400)], "#bfe6ff", w=6),
    line([(60 + i * 40, 640 + (6 if i % 2 else 0)) for i in range(0, 12)]),
    line([(900, 600), (940, 520), (980, 600)], "#7a4a2a", 14),
    line([(120, 200), (240, 170), (360, 200)], "#ffffff", 14),
    line([(1000, 330), (1100, 300), (1200, 330)], "#ffffff", 14),
]
doc = {"format": "frameling", "version": 5, "id": "dare-demo", "name": "House", "width": 1280, "height": 720, "fps": 12, "length": 1, "background": "#a9dcff",
       "layers": [{"id": "L1", "name": "Lines", "kind": "vector", "visible": True, "locked": False, "opacity": 1, "cels": [{"id": "c1", "start": 0, "length": 1, "drawingId": "d1"}]}],
       "drawings": {"d1": {"id": "d1", "kind": "vector", "shapes": shapes}}, "clips": [], "markers": [], "swatches": []}
json.dump(doc, open(d + "/doc.json", "w"))
json.dump({"format": "frameling", "version": 5, "app": "dares-clip", "created": "2026-12-02T00:00:00.000Z", "name": "House"}, open(d + "/manifest.json", "w"))
PY
(cd "$work/doc" && zip -q ../demo.frameling manifest.json doc.json)

export FRAMELING_CONFIG_DIR=$work/cfg; mkdir -p "$FRAMELING_CONFIG_DIR"
printf '{"theme":"%s","look":"cosy","showWelcome":false}\n' "$theme" > "$FRAMELING_CONFIG_DIR/shell.json"
FRAMELING_WINDOW=${W}x${H} FRAMELING_AUDIO=null WGPU_BACKEND=${WGPU_BACKEND:-vulkan} "$BIN" "$work/demo.frameling" --workspace draw >"$work/app.log" 2>&1 & pids+=($!)
for _ in $(seq 1 120); do WIN=$(xdotool search --name 'Frameling$' 2>/dev/null | head -1 || true); [ -n "$WIN" ] && break; sleep 0.25; done
[ -n "${WIN:-}" ] || { echo "no window; see $work/app.log" >&2; cat "$work/app.log" | tail -5 >&2; exit 1; }
xdotool windowmove "$WIN" 0 0; xdotool windowsize "$WIN" $W $H; sleep 4
focus() { xdotool windowfocus --sync "$WIN" 2>/dev/null || true; }

ffmpeg -y -loglevel error -f x11grab -draw_mouse 0 -framerate 24 -video_size ${W}x${H} -i ":$D+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$work/raw.mp4" >/dev/null 2>&1 </dev/null & rec=$!
sleep 2.5
# Try the dare from the command palette.
focus; xdotool key --clearmodifiers ctrl+k; sleep 0.9
focus; xdotool type --delay 45 -- "$words"
sleep 0.9; focus; xdotool key Return; sleep 4.5
# One Undo puts it back.
focus; xdotool key --clearmodifiers ctrl+z; sleep 3
kill -INT $rec 2>/dev/null; wait $rec 2>/dev/null
ffmpeg -y -loglevel error -i "$work/raw.mp4" -c:v libx264 -preset slow -crf 22 -pix_fmt yuv420p -vf "crop=${W}:${H}:0:0" -movflags +faststart -an "$out/dare-$dare-$theme.mp4"
echo "wrote $out/dare-$dare-$theme.mp4"
