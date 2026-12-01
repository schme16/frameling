#!/bin/bash
# Soft paint, dry media and a zoom on a drawing full of chalk, drawn the same way in the Electron app and in the native one, side by side:
# one H.264 clip (Electron on the left, native on the right, even sizes) and a picture of the end, in one theme. Each app runs on a hidden
# X display of its own, never the desktop someone is using. Electron plays a pretend pen through real pointer events (scripts/shoot.cjs, or
# the zoom harness scripts/perf/zoomfile.cjs); the native app plays the same strokes through its scripted pen (draw/dab/demo.rs), one picture
# a frame at a fixed 30 frames a second, so the clip does not depend on how fast the card drew.
# Needs `npm run build` in the repo, `cargo build --release -p fl-app` in native/, ffmpeg, ImageMagick, xvfb and python3.
#
#   native/scripts/media-ab.sh <soft|dry|zoom> <dark|light> <outDir>
set -u
scene=${1:-soft}; theme=${2:-dark}; out=${3:-brand/ab/native-soft-dry}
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
mkdir -p "$work/frames"
rec() { ffmpeg -y -loglevel error -f x11grab -framerate 30 -video_size ${W}x${H} -i ":$1+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$2" >/dev/null 2>&1 </dev/null & echo $!; }

if [ "$scene" = zoom ]; then
  doc=${CHALK_DOC:-$root/native/target/chalk-$theme.frameling}
  [ -f "$doc" ] || node "$root/native/scripts/media-ab/chalk-file.cjs" 1500 "$doc" "$theme" >/dev/null
  # Electron first, on its own: the harness says CLIP_START when the wheel is about to turn, and that is when the recording starts.
  (cd "$root" && DISPLAY=:$DA __NV_PRIME_RENDER_OFFLOAD=1 __GLX_VENDOR_LIBRARY_NAME=nvidia PERF_SHOW=1 ZOOM_DOC="$doc" ZOOM_CLIP=1 timeout 300 npx electron scripts/perf/zoomfile.cjs --out "$work/zoom.json" >"$work/electron.log" 2>&1) & EP=$!
  for _ in $(seq 1 300); do grep -q CLIP_START "$work/electron.log" && break; sleep 0.2; done
  RA=$(rec $DA "$work/a-raw.mp4")
  wait $EP; sleep 0.5; kill -TERM $RA 2>/dev/null
  # Native: the same gesture as a sweep (fit, in to 3x about the middle, hold, out), a picture a frame at 30 a second.
  cat > "$work/native.json" <<JSON
{"file":"$doc","eventMs":10,"frameMs":33.333,"frames":"$work/frames","shot":"$work/native-end.png","sweep":{"frames":240,"zoom":[0.45,0.45,3,3,3,3,0.45,0.45],"anchor":[960,540,430,270]}}
JSON
  (cd "$root/native" && DISPLAY=:$DB FRAMELING_CONFIG_DIR="$work/config" FRAMELING_DAB_DEMO="$work/native.json" WGPU_BACKEND=${WGPU_BACKEND:-vulkan} timeout 600 "$BIN" --size ${W}x${H} --theme "$theme" >"$work/native.log" 2>&1)
else
  node "$root/native/scripts/media-ab/scenes.cjs" $scene $theme electron "$work/steps.json"
  node "$root/native/scripts/media-ab/scenes.cjs" $scene $theme native "$work/native.json" "$work/frames" "$work/native-end.png"
  (cd "$root" && DISPLAY=:$DA SHOT_SHOW=1 SHOT_W=$W SHOT_H=$H timeout 200 npx electron scripts/shoot.cjs "$work/electron" "ab:cosy:$theme:$work/steps.json" >"$work/electron.log" 2>&1) & EP=$!
  sleep 5; RA=$(rec $DA "$work/a-raw.mp4")
  (cd "$root/native" && DISPLAY=:$DB FRAMELING_CONFIG_DIR="$work/config" FRAMELING_DAB_DEMO="$work/native.json" WGPU_BACKEND=${WGPU_BACKEND:-vulkan} timeout 600 "$BIN" --size ${W}x${H} --theme "$theme" >"$work/native.log" 2>&1) & NP=$!
  wait $NP
  DISPLAY=:$DA import -window root "$work/a-end.png"
  kill -TERM $RA 2>/dev/null; kill $EP 2>/dev/null
fi
while kill -0 $RA 2>/dev/null; do sleep 0.2; done

# The native frames as a clip at 30 frames a second, and Electron's recording cut to where the drawing starts and stops.
ffmpeg -y -loglevel error -framerate 30 -pattern_type glob -i "$work/frames/s*.png" -vf "scale=${W}:${H},format=yuv420p" -c:v libx264 -preset veryfast -crf 18 "$work/b.mp4"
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
ffmpeg -y -loglevel error -i "$work/a.mp4" -i "$work/b.mp4" -filter_complex "[0:v][1:v]hstack=inputs=2,format=yuv420p" -c:v libx264 -preset slow -crf 22 -movflags +faststart -an "$out/$scene-$theme-side-by-side.mp4"
ffmpeg -y -loglevel error -sseof -0.2 -i "$work/a.mp4" -frames:v 1 "$work/a-end.png" 2>/dev/null
[ -f "$work/native-end.png" ] && convert "$work/a-end.png" "$work/native-end.png" +append "$out/$scene-$theme-end.png"
cp "$work/native.log" "$out/$scene-$theme-native.log" 2>/dev/null
[ -f "$work/zoom.json" ] && cp "$work/zoom.json" "$out/$scene-$theme-electron-zoom.json"
ls -l "$out"/$scene-$theme-*
