#!/bin/bash
# Two native copies of Frameling on one machine, each on a hidden X display of its own (never the desktop someone is using). The sharer
# on the left starts a live review and the reviewer on the right joins; then the sharer draws a slow stroke and the clip shows it
# growing on the reviewer's side while the pen is still down. Both windows are recorded and put side by side in one H.264 clip
# (yuv420p, even sizes), with a picture of how it ends. Driven by the X test extension (xdotool). Needs xdotool, ffmpeg, ImageMagick,
# Xvfb and `cargo build -p fl-app` in native/ (or BIN=). The two copies find each other through the loopback (no servers).
#
#   native/scripts/sharing-live-ab.sh <vector|pixel> <dark|light> <outDir>
set -u
scene=${1:-vector}; theme=${2:-dark}; out=${3:-brand/ab/native-sharing-2}
root=$(cd "$(dirname "$0")/../.." && pwd)
case "$out" in /*) ;; *) out="$root/$out";; esac; mkdir -p "$out"; out=$(cd "$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/debug/frameling}
case "$scene" in
  pixel) DOC=${DOC:-$root/native/goldens/file/template-blank-pixel.frameling}; EXTRA="--workspace pixel";;
  *) DOC=${DOC:-$root/native/goldens/file/template-bouncing-ball.frameling}; EXTRA="";;
esac
OWN=${OWN:-$root/brand/mascot/mascot.frameling}
W=1200; H=800
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; [ -n "${KEEP:-}" ] || rm -rf "$work"; }
trap cleanup EXIT

free_display() { n=${1:-250}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
DA=$(free_display 250); Xvfb ":$DA" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.6
DB=$(free_display $((DA + 1))); Xvfb ":$DB" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.6

# SAFE=1 turns Stream-safe on for the sharer, so reviewers' names and words are covered on their card.
for n in a b; do mkdir -p "$work/cfg-$n"; printf '{"showWelcome":false}' > "$work/cfg-$n/shell.json"; done
# (A run given --theme ignores the settings file, so this one takes its theme from the file.)
THEME_A="--theme $theme"
if [ -n "${SAFE:-}" ]; then printf '{"showWelcome":false,"streamSafe":true,"theme":"%s"}' "$theme" > "$work/cfg-a/shell.json"; THEME_A=""; printf '{"audience.view":"screen","share.network":"public"}' > "$work/cfg-a/choices.json"; fi
mkdir -p "$work/book"
(cd "$root/native" && DISPLAY=:$DA FRAMELING_CONFIG_DIR="$work/cfg-a" FRAMELING_SHARE_DIRECT="$work/book" FRAMELING_SHARE_PRINT_CODE=1 timeout 240 "$BIN" "$DOC" --size ${W}x${H} $THEME_A $EXTRA >"$work/a.log" 2>&1) & pids+=($!)
(cd "$root/native" && DISPLAY=:$DB FRAMELING_CONFIG_DIR="$work/cfg-b" FRAMELING_SHARE_DIRECT="$work/book" timeout 240 "$BIN" "$OWN" --size ${W}x${H} --theme "$theme" >"$work/b.log" 2>&1) & pids+=($!)
sleep 9
WA=$(DISPLAY=:$DA xdotool search --name 'Frameling$' | head -1)
WB=$(DISPLAY=:$DB xdotool search --name 'Frameling$' | head -1)
xa() { DISPLAY=:$DA xdotool "$@"; }
xb() { DISPLAY=:$DB xdotool "$@"; }
xa windowfocus --sync "$WA" 2>/dev/null; xb windowfocus --sync "$WB" 2>/dev/null
rec() { ffmpeg -loglevel error -y -f x11grab -framerate 20 -video_size ${W}x${H} -i ":$1" -c:v libx264 -preset veryfast -crf 22 -pix_fmt yuv420p "$2" </dev/null & pids+=($!); }

# 1. The sharer starts a live review; the first time they say whose servers carry a code, and take the public ones.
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

# 3. The sharer lets them in.
for i in $(seq 1 60); do grep -q 'share knock' "$work/a.log" && break; sleep 0.5; done
sleep 1.5; xa mousemove 872 296; sleep 1.2; xa click 1
sleep 5
RW=$(DISPLAY=:$DB xdotool search --name 'Live review' | head -1)
[ -z "$RW" ] && { echo "no review window" >&2; exit 1; }
xb windowfocus --sync "$RW" 2>/dev/null
xa mousemove 480 300; sleep 1
rec $DA "$work/a.mp4"; rec $DB "$work/b.mp4"
sleep 1.5

# 4. The sharer draws, slowly, with the pen held down: the reviewer sees each mark grow.
stroke() { # points as "x y" pairs, a pause between each
  local first=1
  for p in "$@"; do
    if [ $first = 1 ]; then xa mousemove $p; xa mousedown 1; first=0; else xa mousemove $p; fi
    sleep 0.09
  done
  xa mouseup 1
}
if [ "$scene" = pixel ]; then
  P1=(); for i in $(seq 0 40); do P1+=("$((500 + i * 5)) $((170 + (i % 8) * 7 + i * 3))"); done
  stroke "${P1[@]}"; sleep 1.2
  P2=(); for i in $(seq 0 30); do P2+=("$((510 + i * 6)) $((400 - i * 4 - (i % 6) * 5))"); done
  stroke "${P2[@]}"
else
  P1=(); for i in $(seq 0 50); do P1+=("$((230 + i * 9)) $((200 + (i % 10) * 3 + (i * i) / 60))"); done
  stroke "${P1[@]}"; sleep 1.2
  P2=(); for i in $(seq 0 36); do P2+=("$((260 + i * 11)) $((330 - (i * 5)))"); done
  stroke "${P2[@]}"
fi
sleep 2.5
if [ "$scene" = vector ] && [ -z "${NOMARKS:-}" ]; then
  # The reviewer marks the picture: an arrow, a circle and a sketch.
  xb mousemove 325 25 click 1; sleep 0.6
  xb mousemove 300 330; xb mousedown 1; for p in "340 320" "400 300" "460 280" "520 260"; do xb mousemove $p; sleep 0.1; done; xb mouseup 1; sleep 0.8
  xb mousemove 404 25 click 1; sleep 0.6
  xb mousemove 640 200; xb mousedown 1; for p in "670 230" "700 260" "730 300"; do xb mousemove $p; sleep 0.1; done; xb mouseup 1; sleep 0.8
  xb mousemove 481 25 click 1; sleep 0.6
  xb mousemove 200 480; xb mousedown 1; for p in "230 450" "260 490" "290 450" "320 490" "350 450" "380 490"; do xb mousemove $p; sleep 0.1; done; xb mouseup 1; sleep 3
fi
DISPLAY=:$DA import -window root "$work/a-end.png"; DISPLAY=:$DB import -window root "$work/b-end.png"
pkill -INT -P $$ ffmpeg 2>/dev/null
sleep 1.5
ffmpeg -loglevel error -y -i "$work/a.mp4" -i "$work/b.mp4" -filter_complex "[0:v]scale=960:640[l];[1:v]scale=960:640[r];[l][r]hstack=inputs=2,format=yuv420p" -c:v libx264 -preset medium -crf 22 -pix_fmt yuv420p -movflags +faststart "$out/live-$scene-$theme.mp4"
convert "$work/a-end.png" "$work/b-end.png" +append -resize 1920x "$out/live-$scene-$theme.png"
echo "wrote $out/live-$scene-$theme.mp4 and .png (code was $code)"
