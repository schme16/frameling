#!/bin/bash
# A short H.264 clip of the Timers panel and the Jumble tool in the native app, on a hidden X display (never the desktop someone is using):
# the stopwatch runs and takes splits, then Jumble is picked and dragged across a pixel drawing a few times. The pointer and keys are the real
# X test extension (xdotool). Needs cargo build -p fl-app in native/, xdotool, ffmpeg, ImageMagick and Python with PIL.
#
#   native/scripts/features1-clip.sh <dark|light> <outDir>
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-features-1}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/debug/frameling}
W=1400; H=900
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT

free_display() { n=${1:-210}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
D=$(free_display 210); Xvfb ":$D" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
export DISPLAY=:$D

# A pixel drawing to stir: 56 x 40 art pixels at 12 a pixel, rainbow sky, a sun and a green hill.
mkdir -p "$work/doc/pixels"
python3 - "$work/doc" <<'PY'
import json, sys
from PIL import Image
d = sys.argv[1]
W, H = 56, 40
im = Image.new("RGBA", (W, H), (0, 0, 0, 0))
bands = [(0xff, 0x6f, 0x91), (0xff, 0x9f, 0x5a), (0xff, 0xd0, 0x4a), (0x7d, 0xd6, 0x8a), (0x4f, 0x9b, 0xd1), (0x8a, 0x6b, 0xe0)]
for y in range(H):
    for x in range(W):
        c = bands[(y // 5) % len(bands)]
        im.putpixel((x, y), c + (255,))
cx, cy, r = 28, 18, 9
for y in range(H):
    for x in range(W):
        if (x - cx) ** 2 + (y - cy) ** 2 <= r * r:
            im.putpixel((x, y), (0xff, 0xf2, 0xc4, 255))
for y in range(28, H):
    for x in range(W):
        if y > 28 + 4 * abs((x - 14) % 28 - 14) / 14 * 3:
            im.putpixel((x, y), (0x2f, 0x7d, 0x4a, 255))
im.save(d + "/pixels/art.png")
doc = {"format": "frameling", "version": 5, "id": "jumble-demo", "name": "Jumble demo", "width": W * 12, "height": H * 12, "fps": 12, "length": 1, "background": "#ffffff",
       "layers": [{"id": "L1", "name": "Pixels", "kind": "pixel", "pixelSize": 12, "visible": True, "locked": False, "opacity": 1, "cels": [{"id": "c1", "start": 0, "length": 1, "drawingId": "art"}]}],
       "drawings": {"art": {"id": "art", "kind": "pixel", "width": W, "height": H, "pixels": "pixels/art.png"}}, "clips": [], "markers": [], "swatches": []}
json.dump(doc, open(d + "/doc.json", "w"))
json.dump({"format": "frameling", "version": 5, "app": "features1-clip", "created": "2026-12-01T00:00:00.000Z", "name": "Jumble demo"}, open(d + "/manifest.json", "w"))
PY
(cd "$work/doc" && zip -q -r ../demo.frameling manifest.json doc.json pixels)

export FRAMELING_CONFIG_DIR=$work/cfg; mkdir -p "$FRAMELING_CONFIG_DIR"
printf '{"theme":"%s","look":"cosy","showWelcome":false}\n' "$theme" > "$FRAMELING_CONFIG_DIR/shell.json"
printf '{"settings":{"workMin":25,"shortMin":5,"longMin":15,"rounds":4,"countdownSecs":300},"tab":"stopwatch","chime":false,"cheer":false,"onOverlay":false,"names":["Sketch","Lines","Colour","Shine"]}\n' > "$FRAMELING_CONFIG_DIR/timers.json"
FRAMELING_WINDOW=${W}x${H} FRAMELING_AUDIO=null WGPU_BACKEND=${WGPU_BACKEND:-vulkan} "$BIN" "$work/demo.frameling" --run view.panel.timers --run tools.jumble >"$work/app.log" 2>&1 & pids+=($!)
for _ in $(seq 1 80); do WIN=$(xdotool search --name 'Frameling$' 2>/dev/null | head -1 || true); [ -n "$WIN" ] && break; sleep 0.25; done
[ -n "${WIN:-}" ] || { echo "no window; see $work/app.log" >&2; exit 1; }
xdotool windowmove "$WIN" 0 0; xdotool windowsize "$WIN" $W $H; sleep 3

ffmpeg -y -loglevel error -f x11grab -draw_mouse 0 -framerate 24 -video_size ${W}x${H} -i ":$D+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$work/raw.mp4" >/dev/null 2>&1 </dev/null & rec=$!
sleep 1
# The stopwatch: Start, then a split every little while. Where the buttons are comes from the Timers panel's picture at this size.
click() { xdotool mousemove "$1" "$2"; sleep 0.15; xdotool click 1; }
click 1044 252; sleep 2.4     # Start
click 1101 252; sleep 1.8     # Split
click 1101 252; sleep 2.0
click 1101 252; sleep 1.5
click 1101 252; sleep 1.5
# Jumble: drag across the drawing a few times, each pass lower, so the stripes and the sun get stirred.
for pass in 1 2 3; do
  xdotool mousemove 270 $((140 + pass * 70)); sleep 0.1; xdotool mousedown 1
  for i in $(seq 0 16); do xdotool mousemove $((270 + i * 36)) $((140 + pass * 70 + (i % 4) * 34)); sleep 0.035; done
  xdotool mouseup 1; sleep 0.7
done
click 1358 70; sleep 1.2     # the Properties tab: Jumble's size and strength
kill -INT $rec 2>/dev/null; wait $rec 2>/dev/null
ffmpeg -y -loglevel error -i "$work/raw.mp4" -c:v libx264 -preset slow -crf 22 -pix_fmt yuv420p -vf "crop=${W}:${H}:0:0" -movflags +faststart -an "$out/timer-and-jumble-$theme.mp4"
# A still of the stirred drawing with the tool's options beside it: the help picture for Jumble, and a picture for the board.
ffmpeg -y -loglevel error -ss 14.5 -i "$out/timer-and-jumble-$theme.mp4" -frames:v 1 -vf "crop=${W}:640:0:40" "$out/jumble-stirred-$theme.png"
cp "$out/jumble-stirred-$theme.png" "$root/public/help/pixel-jumble-$theme.png"
echo "wrote $out/timer-and-jumble-$theme.mp4"
