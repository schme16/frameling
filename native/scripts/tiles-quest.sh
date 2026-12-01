#!/bin/bash
# The Tiles quest in the native window, step by step with a real pointer: Show me, then Next, for each step, with a picture after every Show me,
# so a step whose Show me doesn't land can be seen. Runs on a hidden X display (never the desktop someone is using). Needs `cargo build -p fl-app`
# in native/, xdotool and ImageMagick.
#
#   native/scripts/tiles-quest.sh <dark|light> <outDir>
set -u
theme=${1:-dark}; out=${2:-/tmp/tiles-quest}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$out"; out=$(cd "$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/debug/frameling}
W=${W:-1400}; H=${H:-900}
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; [ -n "${KEEP:-}" ] || rm -rf "$work"; }
trap cleanup EXIT
free_display() { n=${1:-190}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
DB=$(free_display 260); Xvfb ":$DB" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
mkdir -p "$work/config"
printf '{"theme":"%s","look":"cosy","showWelcome":false}\n' "$theme" > "$work/config/shell.json"
(cd "$root/native" && DISPLAY=:$DB FRAMELING_LOG_QUESTS=1 FRAMELING_QUEST=tiles FRAMELING_WINDOW=${W}x${H} FRAMELING_CONFIG_DIR="$work/config" timeout ${LIMIT:-400} "$BIN" >"$work/native.log" 2>&1) & pids+=($!)
for _ in $(seq 1 120); do WIN=$(DISPLAY=:$DB xdotool search --name 'Frameling$' 2>/dev/null | head -1); [ -n "$WIN" ] && break; sleep 0.5; done
[ -n "${WIN:-}" ] && DISPLAY=:$DB xdotool windowmove "$WIN" 0 0 windowsize "$WIN" $W $H
for _ in $(seq 1 120); do grep -q "QUESTBTN step:Show me" "$work/native.log" 2>/dev/null && break; sleep 0.5; done
grab() { DISPLAY=:$DB import -window root "$1"; }
btn() { grep "QUESTBTN $1" "$work/native.log" | tail -1 | awk '{print $(NF-1), $NF}'; }
click_at() { DISPLAY=:$DB xdotool mousemove $1 $2; sleep 0.2; DISPLAY=:$DB xdotool click 1; }
sleep 2; grab "$out/step0-$theme.png"
# Each round presses whichever main button the card showed last (Show me, or Next on the Great work card), and says what it was.
last=""
for round in $(seq 1 16); do
  grep -q "QUESTPARTY" "$work/native.log" && break
  line=$(grep -E "QUESTBTN (step:Show me|great:Next)" "$work/native.log" | tail -1)
  what=$(echo "$line" | sed -E 's/QUESTBTN ([a-z]+):([A-Za-z ]+) [0-9]+ [0-9]+/\1-\2/' | tr ' ' '-')
  pos=$(echo "$line" | awk '{print $(NF-1), $NF}')
  echo "round $round $what pos=$pos"
  [ -n "$pos" ] && click_at $pos
  sleep 3.5
  grab "$out/step$round-$what-$theme.png"
done
grep -q "QUESTPARTY" "$work/native.log" && echo "QUEST DONE" || echo "QUEST NOT DONE"
cp "$work/native.log" "$out/native-$theme.log"
