#!/bin/bash
# Quill pottering about his room in the native app: a short H.264 clip of the Room tab, on a hidden X display of its own (never the desktop
# someone is using). Needs `cargo build -p fl-app` in native/, ffmpeg and Xvfb.
#
#   native/scripts/pet-walk-clip.sh <dark|light> <outFile.mp4> [seconds]
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-pet-builder/quill-walks-$theme.mp4}; secs=${3:-40}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$(dirname "$root/$out")"; out="$(cd "$(dirname "$root/$out")" && pwd)/$(basename "$out")"
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/debug/frameling}
W=1400; H=900
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT
n=250; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done
Xvfb ":$n" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.6
mkdir -p "$work/cfg"; printf '{"showWelcome":false}' > "$work/cfg/shell.json"
today=$(date +%F)
printf '{"metAt":1,"closeness":40,"days":9,"lastDay":"%s","colours":["#e07a5f","#3d85c6","#81b29a"],"things":[],"seen":[],"presents":[],"lastPresentAt":0}' "$today" > "$work/cfg/quill-pet.json"
doc="$root/native/goldens/render/docs/stroke-taper.frameling"
(cd "$root/native" && DISPLAY=:$n FRAMELING_CONFIG_DIR="$work/cfg" timeout $((secs + 20)) "$BIN" "$doc" --size ${W}x${H} --theme "$theme" --run quillPet.open >"$work/app.log" 2>&1) & pids+=($!)
sleep 8
# With no window manager on the hidden display nothing gives the window focus, and he only potters while it has it.
DISPLAY=:$n xdotool search --onlyvisible --name . windowfocus %@ >/dev/null 2>&1 || true
sleep 1
# The room is near the top of the right column.
ffmpeg -y -loglevel error -f x11grab -framerate 24 -video_size 400x340 -i ":$n+1000,90" -t "$secs" -c:v libx264 -preset slow -crf 20 -pix_fmt yuv420p -movflags +faststart "$out" </dev/null
ls -l "$out"
