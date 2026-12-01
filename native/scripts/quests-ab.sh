#!/bin/bash
# Quests and Quill in the Electron app and the native one, side by side (Electron on the left), in one theme: the guide card with Quill, the Great
# work card, the badge card with its confetti and the Quests panel, plus H.264 clips of Quill moving on the first step and of the first quest done
# step by step (Show me, Next, Show me...). Each app runs on a hidden X display of its own; the Electron one is driven from inside the page, the
# native one with xdotool, finding its buttons from the lines it prints with FRAMELING_LOG_QUESTS=1. Needs `npm run build`,
# `cargo build -p fl-app` in native/, xdotool, ffmpeg and ImageMagick.
#
#   native/scripts/quests-ab.sh <dark|light> <outDir>
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-quests}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/debug/frameling}
W=1400; H=900
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT
free_display() { n=${1:-190}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
DA=$(free_display 250); Xvfb ":$DA" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
DB=$(free_display $((DA + 1))); Xvfb ":$DB" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5

# Electron: the whole run happens in the page, with a mark printed at each moment worth a picture.
cat > "$work/steps.json" <<'JSON'
[
 {"eval": "window.__ab_sleep = (ms) => new Promise((r) => setTimeout(r, ms)); true"},
 {"wait": 2500},
 {"eval": "if (window.__shotTheme) __frameling.prefs.set({ theme: window.__shotTheme }); true"},
 {"wait": 800},
 {"eval": "(async () => { const s = window.__ab_sleep; const mark = (n) => console.error('MARK ' + n); const go = () => document.querySelector('.qb .qb-go'); window.__frameling.overlays.closeSheet(); await s(800); await window.__frameling.quests.start('first-animation'); await s(3000); mark('card1'); await s(6500); mark('card1end'); for (let i = 0; i < 14; i++) { const b = go(); if (!b) break; b.click(); await s(2400); if (i === 0) { mark('great'); await s(900); } if (document.querySelector('.qc')) break; } await s(300); mark('party'); await s(2500); mark('partyend'); window.__frameling.run('quests.open'); await s(1800); mark('panel'); await s(600000); })()"}
]
JSON
(cd "$root" && DISPLAY=:$DA SHOT_SHOW=1 SHOT_LOG=1 SHOT_W=$W SHOT_H=$H timeout 170 npx electron scripts/shoot.cjs "$work/electron" "ab:cosy:$theme:$work/steps.json" >"$work/electron.log" 2>&1) & pids+=($!)

# Native: the same, from outside.
mkdir -p "$work/config"
printf '{"theme":"%s","look":"cosy","showWelcome":false}\n' "$theme" > "$work/config/shell.json"
(cd "$root/native" && DISPLAY=:$DB FRAMELING_LOG_QUESTS=1 FRAMELING_QUEST=first-animation FRAMELING_WINDOW=${W}x${H} FRAMELING_CONFIG_DIR="$work/config" timeout 170 "$BIN" >"$work/native.log" 2>&1) & pids+=($!)

grab() { ffmpeg -y -loglevel error -f x11grab -draw_mouse 1 -video_size ${W}x${H} -i ":$1+0,0" -frames:v 1 "$2" </dev/null; }
rec() { ffmpeg -y -loglevel error -f x11grab -framerate 25 -video_size ${W}x${H} -i ":$1+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$2" >/dev/null 2>&1 </dev/null & echo $!; }
stop() { kill -TERM "$@" 2>/dev/null; while kill -0 "$1" 2>/dev/null; do sleep 0.2; done; }
wait_mark() { for _ in $(seq 1 200); do grep -q "MARK $1" "$work/electron.log" 2>/dev/null && return 0; sleep 0.5; done; echo "never saw MARK $1" >&2; return 1; }
side() { convert "$work/$1-a.png" "$work/$1-b.png" +append "$out/$2-$theme-side-by-side.png"; }

# Native's window takes a moment; it is put at the corner of its screen, as the harness for one app's pictures does.
for _ in $(seq 1 60); do WIN=$(DISPLAY=:$DB xdotool search --name 'Frameling$' 2>/dev/null | head -1); [ -n "$WIN" ] && break; sleep 0.3; done
[ -n "${WIN:-}" ] && DISPLAY=:$DB xdotool windowmove "$WIN" 0 0 windowsize "$WIN" $W $H
# Its first card is the one in the first mark.
for _ in $(seq 1 60); do grep -q "QUESTBTN step:Show me" "$work/native.log" 2>/dev/null && break; sleep 0.5; done
# Pictures of Electron are taken the moment its mark is printed.
watch() { ( wait_mark "$1" && sleep 0.15 && grab $DA "$work/$2-a.png" ) & pids+=($!); }
watch great great; watch party party; watch panel panel
wait_mark card1
RA=$(rec $DA "$work/step-a.mp4"); RB=$(rec $DB "$work/step-b.mp4")
grab $DA "$work/card1-a.png"; grab $DB "$work/card1-b.png"; side card1 first-step-card
# Quill, moving: the same minute for both, the first step's card for a few seconds.
sleep 6.5

btn() { grep "QUESTBTN $1" "$work/native.log" | tail -1 | awk '{print $(NF-1), $NF}'; }
click_at() { DISPLAY=:$DB xdotool mousemove $1 $2; sleep 0.2; DISPLAY=:$DB xdotool click 1; }
i=0
for round in $(seq 1 14); do
  # Show me, then Next, as the Electron loop does (it presses whichever main button there is).
  if grep -q "QUESTPARTY" "$work/native.log"; then break; fi
  if [ $((round % 2)) = 1 ]; then pos=$(btn "step:Show me"); else pos=$(btn "great:Next"); fi
  echo "round $round pos=$pos" >&2
  [ -n "$pos" ] && click_at $pos
  sleep 2.4
  if [ $((round % 2)) = 1 ] && ! grep -q QUESTPARTY "$work/native.log"; then
    grab $DA "$work/after$round-a.png" 2>/dev/null; grab $DB "$work/after$round-b.png"
    [ "$round" = 1 ] && { cp "$work/after$round-b.png" "$work/great-b.png"; }
  fi
done
wait_mark party
sleep 0.5
grab $DB "$work/party-b.png"
wait_mark partyend
stop $RA $RB
side party badge-card
side great great-work-card
# The panel.
DISPLAY=:$DB xdotool mousemove 1358 340; sleep 0.2; DISPLAY=:$DB xdotool click 1; sleep 0.4; DISPLAY=:$DB xdotool mousemove 700 300; sleep 1.2
wait_mark panel; sleep 0.5; grab $DB "$work/panel-b.png"; side panel quests-panel

# The clips: both apps scaled to half width, Electron on the left.
tile() { ffmpeg -y -loglevel error -i "$1" -i "$2" -t "$3" -filter_complex "[0:v]scale=700:-2[a];[1:v]scale=700:-2[b];[a][b]hstack=inputs=2,format=yuv420p" -c:v libx264 -preset veryfast -crf 20 -pix_fmt yuv420p "$4" </dev/null; }
tile "$work/step-a.mp4" "$work/step-b.mp4" 8 "$out/quill-animating-$theme-side-by-side.mp4"
tile "$work/step-a.mp4" "$work/step-b.mp4" 60 "$out/quest-step-by-step-$theme-side-by-side.mp4"
ls -l "$out"/*-$theme-*
