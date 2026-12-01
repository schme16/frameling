#!/bin/bash
# The help window in the Electron app and in the native one, side by side (Electron left, native right): three topics with a
# picture, one with a clip, and a search, in both themes. Each app runs on a hidden X display of its own. Writes, for each view
# and theme, a picture of each app's help window and the two side by side, and one H.264 clip of the clip topic playing in both.
# Needs `npm run build` in the repo, `cargo build -p fl-app` in native/ (or BIN=), Xvfb, ImageMagick and ffmpeg.
#
#   native/scripts/help-ab.sh <outDir> [theme ...]      (default: both themes; ONLY=search runs one view)
set -u
out=${1:-brand/ab/native-help}; shift || true
themes=${*:-dark light}
root=$(cd "$(dirname "$0")/../.." && pwd)
case "$out" in /*) ;; *) out="$root/$out" ;; esac
mkdir -p "$out"; out=$(cd "$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/debug/frameling}
W=1400; H=900
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT

free_display() { n=${1:-190}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
DA=$(free_display 190); Xvfb ":$DA" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
DB=$(free_display $((DA + 1))); Xvfb ":$DB" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5

mkdir -p "$work/config"; printf '{"showWelcome":false}' > "$work/config/shell.json"

# name | topic title in the contents (empty for a search) | what to search for | native --help-page
views=(
  "welcome|Welcome to Frameling||welcome"
  "finding-things|Finding things||command-palette"
  "new-drawing|Starting a new drawing||new-document"
  "tour-clip|What's in Frameling||whats-in-frameling"
  "search||onoin skin|?onoin skin"
)

# Opens the help window in the Electron app and does what the view needs.
steps_for() { # title query -> steps.json
  python3 - "$1" "$2" "$work/steps.json" <<'PY'
import json, sys
title, query, path = sys.argv[1], sys.argv[2], sys.argv[3]
steps = [{"wait": 1500}, {"key": "Escape"}, {"wait": 500}, {"eval": "__frameling.run('help.contents'); true"}, {"wait": 900}]
if title:
    steps.append({"eval": "[...document.querySelectorAll('.ui-help-link')].find(b => b.textContent.trim() === " + json.dumps(title) + ").click(); true"})
if query:
    steps.append({"eval": "(() => { const i = document.querySelector('.ui-help-search input'); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(i, " + json.dumps(query) + "); i.dispatchEvent(new Event('input', { bubbles: true })); })(); true"})
steps.append({"wait": 120000})
json.dump(steps, open(path, "w"))
PY
}

shoot() { # theme name title query native
  local theme=$1 name=$2 title=$3 query=$4 nat=$5
  steps_for "$title" "$query"
  (cd "$root" && DISPLAY=:$DA SHOT_SHOW=1 SHOT_W=$W SHOT_H=$H timeout 60 npx electron scripts/shoot.cjs "$work/electron" "ab:cosy:$theme:$work/steps.json" >/dev/null 2>&1) & local pa=$!
  (cd "$root/native" && DISPLAY=:$DB FRAMELING_CONFIG_DIR="$work/config" timeout 60 "$BIN" --size ${W}x${H} --theme "$theme" --help-page "$nat" >/dev/null 2>&1) & local pb=$!
  sleep ${SETTLE:-11}
  for d in $DA $DB; do
    w=$(DISPLAY=:$d xdotool search --onlyvisible --name 'Frameling$' 2>/dev/null | head -1)
    [ -n "$w" ] && { DISPLAY=:$d xdotool windowmove "$w" 0 0 2>/dev/null; DISPLAY=:$d xdotool windowfocus --sync "$w" 2>/dev/null; }
  done
  # The native window was given the keyboard after it had started, so the search box is pressed to have it, as a person would;
  # the pointer then goes to a corner, so no row is lit.
  DISPLAY=:$DB xdotool mousemove 370 210; sleep 0.4; DISPLAY=:$DB xdotool click 1; sleep 0.5
  DISPLAY=:$DB xdotool mousemove 1395 895; DISPLAY=:$DA xdotool mousemove 1395 895; sleep 1.5
  DISPLAY=:$DA import -window root "$work/a-full.png"; DISPLAY=:$DB import -window root "$work/b-full.png"
  # The help window is 902 by 642, in the middle: a little round it on each side.
  # (The Electron window's page sits 12 pixels lower on its screen than the native window's.)
  convert "$work/a-full.png" -crop 920x660+240+132 +repage "$out/$name-$theme-electron.png"
  convert "$work/b-full.png" -crop 920x660+240+120 +repage "$out/$name-$theme-native.png"
  convert "$out/$name-$theme-electron.png" "$out/$name-$theme-native.png" +append "$out/$name-$theme-side-by-side.png"
  if [ "$name" = tour-clip ] && [ "$theme" = dark ]; then
    rec() { ffmpeg -y -loglevel error -f x11grab -framerate 25 -video_size 920x660 -i ":$1+240,$3" -t 7 -c:v libx264 -preset veryfast -crf 20 -pix_fmt yuv420p "$2" >/dev/null 2>&1 </dev/null; }
    rec $DA "$work/a.mp4" 132 & ra=$!; rec $DB "$work/b.mp4" 120 & rb=$!; wait $ra $rb
    ffmpeg -y -loglevel error -i "$work/a.mp4" -i "$work/b.mp4" -filter_complex "[0:v][1:v]hstack=inputs=2,format=yuv420p" -c:v libx264 -preset slow -crf 22 -movflags +faststart -an "$out/$name-$theme-side-by-side.mp4"
  fi
  kill $pa $pb 2>/dev/null; pkill -P $pa 2>/dev/null; pkill -P $pb 2>/dev/null; sleep 1.5
  # Electron leaves its children behind sometimes; only the ones started here (by display) are touched.
  for p in $(pgrep -f "shoot.cjs $work/electron" 2>/dev/null); do kill "$p" 2>/dev/null; done
}

for theme in $themes; do
  for v in "${views[@]}"; do
    IFS='|' read -r name title query nat <<<"$v"
    [ -n "${ONLY:-}" ] && [ "$ONLY" != "$name" ] && continue
    shoot "$theme" "$name" "$title" "$query" "$nat"
  done
done
ls -l "$out"
