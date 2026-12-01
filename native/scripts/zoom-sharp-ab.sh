#!/bin/bash
# The zoom over 1,500 chalk lines three ways, side by side in one H.264 clip: today's Electron app, the native app before (a stretched
# overview while the view moves, one swap when it is still: FRAMELING_TOOTH_GPU=0) and the native app now (the card draws every line at
# the view it is at). Same drawing, same gesture (fit, in to 3x about the middle, hold, out), one theme. Each app runs on a hidden X
# display of its own, never the desktop someone is using. Electron plays real wheel events (scripts/perf/zoomfile.cjs); the native app
# plays the gesture as a sweep (draw/dab/demo.rs), one picture a frame at a fixed 30 frames a second, so the clip does not depend on how
# fast the card drew. Also a still of a frame in the middle of the zoom, the three ways, cropped to the same place.
# Needs `npm run build` in the repo, `cargo build --release -p fl-app` in native/, ffmpeg, ImageMagick, xvfb and python3.
#
#   native/scripts/zoom-sharp-ab.sh <dark|light> <outDir>
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-zoom-sharp}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/release/frameling}
W=1400; H=900
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; [ -n "${KEEP:-}" ] || rm -rf "$work"; }
trap cleanup EXIT
free_display() { n=${1:-190}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
DA=$(free_display 190); Xvfb ":$DA" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
DB=$(free_display $((DA + 1))); Xvfb ":$DB" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
mkdir -p "$work/config"; printf '{"showWelcome":false}' > "$work/config/shell.json"
rec() { ffmpeg -y -loglevel error -f x11grab -framerate 30 -video_size ${W}x${H} -i ":$1+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$2" >/dev/null 2>&1 </dev/null & echo $!; }

doc=${CHALK_DOC:-$root/native/target/chalk-$theme.frameling}
[ -f "$doc" ] || node "$root/native/scripts/media-ab/chalk-file.cjs" 1500 "$doc" "$theme" >/dev/null

# Electron first, on its own: the harness says CLIP_START when the wheel is about to turn, and that is when the recording starts.
(cd "$root" && DISPLAY=:$DA __NV_PRIME_RENDER_OFFLOAD=1 __GLX_VENDOR_LIBRARY_NAME=nvidia PERF_SHOW=1 ZOOM_DOC="$doc" ZOOM_CLIP=1 timeout 300 npx electron scripts/perf/zoomfile.cjs --out "$work/zoom.json" >"$work/electron.log" 2>&1) & EP=$!
for _ in $(seq 1 300); do grep -q CLIP_START "$work/electron.log" && break; sleep 0.2; done
RA=$(rec $DA "$work/a-raw.mp4")
wait $EP; sleep 0.5; kill -TERM $RA 2>/dev/null
while kill -0 $RA 2>/dev/null; do sleep 0.2; done

# Native, before and now: the same gesture as a sweep, a picture a frame at 30 a second.
for way in before now; do
  mkdir -p "$work/frames-$way"
  cat > "$work/native-$way.json" <<JSON
{"file":"$doc","eventMs":10,"frameMs":33.333,"frames":"$work/frames-$way","shot":"$work/native-$way-end.png","sweep":{"frames":240,"zoom":[0.45,0.45,3,3,3,3,0.45,0.45],"anchor":[960,540,430,270]}}
JSON
  card=1; [ $way = before ] && card=0
  (cd "$root/native" && DISPLAY=:$DB FRAMELING_CONFIG_DIR="$work/config" FRAMELING_TOOTH_GPU=$card FRAMELING_DAB_DEMO="$work/native-$way.json" WGPU_BACKEND=${WGPU_BACKEND:-vulkan} timeout 600 "$BIN" --size ${W}x${H} --theme "$theme" >"$work/native-$way.log" 2>&1)
  ffmpeg -y -loglevel error -framerate 30 -pattern_type glob -i "$work/frames-$way/s*.png" -vf "scale=${W}:${H},format=yuv420p" -c:v libx264 -preset veryfast -crf 18 "$work/$way.mp4"
done

# Electron's recording cut to where the zoom starts and stops.
python3 - "$work" <<'PY'
import subprocess, sys, os
from PIL import Image
work = sys.argv[1]
os.makedirs(work + "/ea", exist_ok=True)
subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-i", work + "/a-raw.mp4", "-vf", "fps=10,scale=350:-1", work + "/ea/%04d.png"], check=True)
names = sorted(os.listdir(work + "/ea"))
ims = [Image.open(work + "/ea/" + n).convert("L") for n in names]
def diff(a, b):
    return sum(abs(x - y) for x, y in zip(a.getdata(), b.getdata())) / (a.size[0] * a.size[1])
ref = ims[min(len(ims) - 1, 5)]
first = next((i for i, im in enumerate(ims) if i > 5 and diff(ref, im) > 0.4), 5)
last = max((i for i in range(len(ims) - 1) if diff(ims[i], ims[i + 1]) > 0.02), default=len(ims) - 1)
start = max(0, first - 3) / 10.0
dur = (last + 15 - max(0, first - 3)) / 10.0
open(work + "/cut", "w").write(f"{start} {dur}")
PY
read -r SS DUR < "$work/cut"
ffmpeg -y -loglevel error -ss "$SS" -t "$DUR" -i "$work/a-raw.mp4" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$work/a.mp4"

# Three panels, each labelled, 900 wide (even sizes, yuv420p).
PW=900; PH=578
font=/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf; [ -f "$font" ] || font=$(fc-match -f '%{file}' sans:bold)
printf '%s' "Today's app (Electron)" > "$work/l-a.txt"; printf '%s' "Native before: stretched until still" > "$work/l-b.txt"; printf '%s' "Native now: sharp all the way" > "$work/l-c.txt"
lab() { echo "scale=${PW}:${PH},drawtext=fontfile=$font:textfile=$work/l-$1.txt:fontcolor=white:fontsize=26:box=1:boxcolor=black@0.6:boxborderw=8:x=12:y=12"; }
ffmpeg -y -loglevel error -i "$work/a.mp4" -i "$work/before.mp4" -i "$work/now.mp4" -filter_complex "[0:v]$(lab a)[a];[1:v]$(lab b)[b];[2:v]$(lab c)[c];[a][b][c]hstack=inputs=3,format=yuv420p" -c:v libx264 -preset slow -crf 22 -movflags +faststart -an "$out/zoom-$theme-before-after.mp4"

# A frame in the middle of the zoom (the 52nd of 240, at about 1.7x and still moving), the same place cropped from each native clip.
for way in before now; do
  f=$(ls "$work/frames-$way"/s*.png | sed -n 52p)
  convert "$f" -crop 640x400+300+250 +repage -gravity NorthWest -fill white -undercolor '#00000099' -pointsize 22 -annotate +8+8 "$([ $way = before ] && echo 'before: stretched while it moves' || echo 'now: sharp while it moves')" "$work/mid-$way.png"
done
convert "$work/mid-before.png" "$work/mid-now.png" +append "$out/zoom-$theme-mid-zoom.png"
cp "$work/native-now.log" "$out/zoom-$theme-native.log" 2>/dev/null
[ -f "$work/zoom.json" ] && cp "$work/zoom.json" "$out/zoom-$theme-electron-zoom.json"
ls -l "$out"/zoom-$theme-*
