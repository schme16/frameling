#!/bin/bash
# Quill's house as a window of its own, in the native app: a short H.264 clip of the window beside the drawing window, on a hidden X display
# of its own (never the desktop someone is using). He does a new trick he has just learned, then a few he's asked for, then something else in
# the app (the Quests panel) wants him, so he walks out of the door, and walks back in when it lets go. Needs `cargo build -p fl-app` in
# native/, ffmpeg, xdotool and Xvfb.
#
#   native/scripts/quill-house-clip.sh <dark|light> <outFile.mp4> [seconds]
#   native/scripts/quill-house-clip.sh <dark|light> <outFile.png> still      (one picture of the room, mid-trick)
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-quill-house/quill-house-$theme.mp4}; secs=${3:-52}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$(dirname "$root/$out")"; out="$(cd "$(dirname "$root/$out")" && pwd)/$(basename "$out")"
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/debug/frameling}
W=1480; H=780
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT
n=300; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done
Xvfb ":$n" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.6
mkdir -p "$work/cfg"; printf '{"showWelcome":false}' > "$work/cfg/shell.json"
today=$(date +%F)
# Close enough to know five tricks, and told about all but the lap: he opens on learning that one.
printf '{"metAt":1,"closeness":400,"days":30,"lastDay":"%s","colours":["#e07a5f","#3d85c6","#81b29a"],"things":[],"seen":["trick:double-hop","trick:bow","trick:fetch","trick:doodle"],"presents":[],"lastPresentAt":0}' "$today" > "$work/cfg/quill-pet.json"
# The window's place and size, as it remembers them: it comes back where it was left.
printf '{"x":1040,"y":10,"w":420,"h":700}' > "$work/cfg/quill-house.json"
doc="$root/native/goldens/render/docs/stroke-taper.frameling"
(cd "$root/native" && DISPLAY=:$n FRAMELING_CONFIG_DIR="$work/cfg" FRAMELING_PET_LOOK_MS=3600000 "$BIN" "$doc" --size 1020x760 --theme "$theme" --run quillPet.open >"$work/app.log" 2>&1) & pids+=($!)
# Wait for his window (nothing is recorded before it, or in the quiet start-up), then do what a person would: ask for tricks, and open the
# Quests panel, which wants him, so he walks out of the door; shut it again and he walks back in. Clicks on the hidden display only.
click() { DISPLAY=:$n xdotool mousemove "$1" "$2" click 1; }
for i in $(seq 1 240); do DISPLAY=:$n xdotool search --name "Quill's house" >/dev/null 2>&1 && break; sleep 0.25; done
DISPLAY=:$n xdotool search --onlyvisible --name . windowfocus %@ >/dev/null 2>&1 || true
if [ "${3:-}" = "still" ]; then
  sleep "${STILL_AT:-4}"
  ffmpeg -y -loglevel error -f x11grab -video_size 420x700 -i ":$n+1040,10" -frames:v 1 "$out" </dev/null
  ls -l "$out"; exit 0
fi
ffmpeg -y -loglevel error -f x11grab -framerate 24 -video_size ${W}x${H} -i ":$n+0,0" -c:v libx264 -preset veryfast -crf 20 -pix_fmt yuv420p "$work/raw.mp4" </dev/null & ff=$!
sleep 11                      # he learned the lap on opening, and does it
click 1250 479; sleep 8       # Fetch a pencil
click 1124 515; sleep 9       # Doodle on the window
click 1185 479; sleep 7       # Take a bow
click 978 340; sleep 7        # Quests wants him: out of the door
click 978 340; sleep 8        # shut: back in
kill -INT $ff; wait $ff 2>/dev/null
ffmpeg -y -loglevel error -i "$work/raw.mp4" -c:v libx264 -preset slow -crf 21 -pix_fmt yuv420p -movflags +faststart "$out"
ls -l "$out"
