#!/bin/bash
# Two native copies of Frameling on one machine, each on a hidden X display of its own (never the desktop someone is using): the sharer on
# the left starts a live review, the reviewer on the right joins with the code, is let in, points, and leaves a note that lands in the
# sharer's drawing. Both windows are recorded and put side by side in one H.264 clip (yuv420p, even sizes), with a picture of how it ends.
# The two copies find each other through the public relays (or `FRAMELING_SHARE_DIRECT=<folder>` for the loopback with no servers).
# Driven by the X test extension (xdotool), the way a pointer and keys reach a window. Needs xdotool, ffmpeg, ImageMagick, Xvfb and
# `cargo build -p fl-app` in native/ (or BIN=).
#
#   native/scripts/sharing-ab.sh <dark|light> <outDir>
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-sharing}
root=$(cd "$(dirname "$0")/../.." && pwd)
case "$out" in /*) ;; *) out="$root/$out";; esac; mkdir -p "$out"; out=$(cd "$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/debug/frameling}
DOC=${DOC:-$root/native/goldens/file/template-bouncing-ball.frameling}
OWN=${OWN:-$root/brand/mascot/mascot.frameling}
W=1200; H=800
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; [ -n "${KEEP:-}" ] || rm -rf "$work"; }
trap cleanup EXIT

free_display() { n=${1:-230}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
DA=$(free_display 230); Xvfb ":$DA" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.6
DB=$(free_display $((DA + 1))); Xvfb ":$DB" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.6

for n in a b; do mkdir -p "$work/cfg-$n"; printf '{"showWelcome":false}' > "$work/cfg-$n/shell.json"; done
(cd "$root/native" && DISPLAY=:$DA FRAMELING_CONFIG_DIR="$work/cfg-a" FRAMELING_SHARE_PRINT_CODE=1 timeout 200 "$BIN" "$DOC" --size ${W}x${H} --theme "$theme" >"$work/a.log" 2>&1) & pids+=($!)
(cd "$root/native" && DISPLAY=:$DB FRAMELING_CONFIG_DIR="$work/cfg-b" timeout 200 "$BIN" "$OWN" --size ${W}x${H} --theme "$theme" >"$work/b.log" 2>&1) & pids+=($!)
sleep 9
WA=$(DISPLAY=:$DA xdotool search --name 'Frameling$' | head -1)
WB=$(DISPLAY=:$DB xdotool search --name 'Frameling$' | head -1)
xa() { DISPLAY=:$DA xdotool "$@"; }
xb() { DISPLAY=:$DB xdotool "$@"; }
xa windowfocus --sync "$WA" 2>/dev/null; xb windowfocus --sync "$WB" 2>/dev/null
# The reviewer's window is made on the right-hand display; pause the sharer's drawing on its first frame.
rec() { ffmpeg -loglevel error -y -f x11grab -framerate 15 -video_size ${W}x${H} -i ":$1" -c:v libx264 -preset veryfast -crf 22 -pix_fmt yuv420p "$2" </dev/null & pids+=($!); }
rec $DA "$work/a.mp4"; rec $DB "$work/b.mp4"
sleep 1.5

# 1. The sharer starts a live review. The first time, they are asked whose servers carry a code; they take the public ones.
xa mousemove 480 300; xa key ctrl+alt+l; sleep 2.5
xa mousemove 766 638 click 1
code=""
for i in $(seq 1 40); do code=$(grep -o 'share code [a-z-]*' "$work/a.log" | head -1 | sed 's/share code //'); [ -n "$code" ] && break; sleep 0.5; done
[ -z "$code" ] && { echo "no code came" >&2; exit 1; }
sleep 2.5

# 2. The reviewer joins with the code and a name.
xb mousemove 600 400; xb key ctrl+k; sleep 0.8; xb type --delay 45 "join a live review"; sleep 0.8; xb key Return; sleep 2.5
xb mousemove 766 638 click 1; sleep 1.5
xb type --delay 70 "$code"; sleep 0.4; xb key Tab; xb key ctrl+a; xb type --delay 70 "Sam"; sleep 1.2; xb key Return
sleep 4.5

# 3. The sharer sees the knock and lets them in.
for i in $(seq 1 60); do grep -q 'share knock' "$work/a.log" && break; sleep 0.5; done
sleep 1.5; xa mousemove 872 296; sleep 1.2; xa click 1
sleep 5
RW=$(DISPLAY=:$DB xdotool search --name 'Live review' | head -1)
[ -z "$RW" ] && { echo "no review window" >&2; exit 1; }
xb windowfocus --sync "$RW" 2>/dev/null

# 4. Pointers both ways: the reviewer moves over the picture, then the sharer does, draws a stroke, and steps to another frame.
for p in "300 300" "420 260" "540 330" "650 280" "560 200"; do xb mousemove $p; sleep 0.35; done
sleep 0.8
for p in "300 250" "380 300" "470 230" "560 300"; do xa mousemove $p; sleep 0.35; done
# The sharer draws a stroke: it reaches the reviewer's picture as it is made.
xa mousemove 580 330; xa mousedown 1
for p in "600 310" "625 300" "650 305" "670 320" "690 340" "700 360"; do xa mousemove $p; sleep 0.08; done
xa mouseup 1; sleep 1.8
xa mousemove 520 640 click 1; sleep 1.5
xa mousemove 480 300; sleep 0.6

# 5. The reviewer leaves a note on the picture; it goes straight into the sharer's drawing.
xb windowfocus --sync "$RW" 2>/dev/null
xb mousemove 225 24 click 1; sleep 0.7
xb mousemove 560 300 click 1; sleep 0.9
xb type --delay 55 "Squash the ball a little more as it lands"; sleep 0.8
xb key Return
sleep 3.5
xa mousemove 470 300; sleep 3

# 6. A second note, to show them stacking up in the card.
xb windowfocus --sync "$RW" 2>/dev/null
xb mousemove 700 400 click 1; sleep 0.9
xb type --delay 55 "Love the shadow"; sleep 0.6; xb key Return
sleep 4

DISPLAY=:$DA import -window root "$work/a-end.png"; DISPLAY=:$DB import -window root "$work/b-end.png"
for p in "${pids[@]}"; do :; done
pkill -INT -P $$ ffmpeg 2>/dev/null
sleep 1.5
ffmpeg -loglevel error -y -i "$work/a.mp4" -i "$work/b.mp4" -filter_complex "[0:v]scale=960:640[l];[1:v]scale=960:640[r];[l][r]hstack=inputs=2,format=yuv420p" -c:v libx264 -preset medium -crf 22 -pix_fmt yuv420p -movflags +faststart "$out/sharing-$theme.mp4"
convert "$work/a-end.png" "$work/b-end.png" +append -resize 1920x "$out/sharing-$theme.png"
echo "wrote $out/sharing-$theme.mp4 and .png (code was $code)"
