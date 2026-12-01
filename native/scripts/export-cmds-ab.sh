#!/bin/bash
# The export commands in the Electron app and in the native one, side by side (Electron on the left): the "Pack artboards into one sprite
# sheet" window, the timelapse's badge while it records and its "Make a timelapse video" window, and the "Walk me through going live" quest.
# Each app runs on a hidden X display of its own (never the desktop someone is using) and is driven by xdotool through the command palette,
# the way a person would. Then a short timelapse made by the native app itself (H.264). Needs `npm run build` in the repo, `cargo build`
# in native/ (or BIN=), xdotool, ffmpeg, ImageMagick and Python.
#
#   native/scripts/export-cmds-ab.sh <dark|light> <outDir> [movie]
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-export-cmds}; movie=${3:-}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/debug/frameling}
W=1400; H=900
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT
free_display() { n=${1:-190}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }

python3 "$root/native/scripts/artboards-doc.py" "$work/hero.frameling"
mkdir -p "$work/config" "$work/auto"; printf '{"showWelcome":false}' > "$work/config/shell.json"

# Native alone, making a timelapse movie.
if [ -n "$movie" ]; then
  DB=$(free_display 190); Xvfb ":$DB" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
  (cd "$root/native" && DISPLAY=:$DB FRAMELING_CONFIG_DIR="$work/config" FRAMELING_AUTOMATION_DIR="$work/auto" FRAMELING_TIMELAPSE_GAP_MS=600 timeout 170 "$BIN" "$work/hero.frameling" --size ${W}x${H} --theme "$theme" >"$work/native.log" 2>&1) & pids+=($!)
  sleep 9
  WINB=$(DISPLAY=:$DB xdotool search --name 'Frameling$' 2>/dev/null | head -1); [ -n "$WINB" ] && DISPLAY=:$DB xdotool windowmove "$WINB" 0 0 && DISPLAY=:$DB xdotool windowfocus --sync "$WINB"
  X() { DISPLAY=:$DB xdotool "$@"; }
  palette() { X key ctrl+k; sleep 0.8; X type --delay 60 "$1"; sleep 1.0; X key Return; sleep 1.0; }
  X key b; sleep 0.4
  palette "record a timelapse"; sleep 1.2
  # A little drawing, a stroke at a time, a curl and then a sun.
  for i in 1 2 3 4 5 6 7 8 9 10 11 12; do
    cx=$((215 + (i % 4) * 40)); cy=$((290 + (i / 4) * 45))
    X mousemove $cx $cy sleep 0.1 mousedown 1 sleep 0.05 mousemove_relative -- 20 -12 sleep 0.05 mousemove_relative -- 15 22 sleep 0.05 mousemove_relative -- -25 15 sleep 0.05 mouseup 1
    sleep 0.9
  done
  X key ctrl+alt+shift+r; sleep 1.5
  palette "make a timelapse video"; sleep 1.0
  X mousemove 857 668 sleep 0.4 click 1; sleep 14
  ls "$work/auto"
  f=$(ls "$work/auto"/*.mp4 2>/dev/null | head -1)
  [ -n "$f" ] && cp "$f" "$out/timelapse-native.mp4" && ffprobe -v error -show_entries stream=codec_name,pix_fmt,width,height -of csv=p=0 "$out/timelapse-native.mp4"
  exit 0
fi

DA=$(free_display 190); Xvfb ":$DA" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
DB=$(free_display $((DA + 1))); Xvfb ":$DB" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
cat > "$work/steps.json" <<JSON
[
 {"eval": "if (window.__shotTheme) __frameling.prefs.set({ theme: window.__shotTheme }); true"},
 {"eval": "__framelingIo.openPath('$work/hero.frameling')"},
 {"wait": 1500},
 {"wait": 170000}
]
JSON
(cd "$root" && DISPLAY=:$DA SHOT_SHOW=1 SHOT_W=$W SHOT_H=$H timeout 190 npx electron scripts/shoot.cjs "$work/electron" "ab:cosy:$theme:$work/steps.json" >"$work/electron.log" 2>&1) & pids+=($!)
(cd "$root/native" && DISPLAY=:$DB FRAMELING_CONFIG_DIR="$work/config" timeout 190 "$BIN" "$work/hero.frameling" --size ${W}x${H} --theme "$theme" >"$work/native.log" 2>&1) & pids+=($!)
sleep 10
WINB=$(DISPLAY=:$DB xdotool search --name 'Frameling$' 2>/dev/null | head -1)
[ -n "$WINB" ] && DISPLAY=:$DB xdotool windowmove "$WINB" 0 0 && DISPLAY=:$DB xdotool windowfocus --sync "$WINB"
both() { DISPLAY=:$DA xdotool "$@"; DISPLAY=:$DB xdotool "$@"; }
palette() { both key ctrl+k; sleep 0.8; both type --delay 60 "$1"; sleep 1.0; both key Return; sleep 1.5; }
shot() {
  DISPLAY=:$DA import -window root "$work/$1-a.png"; DISPLAY=:$DB import -window root "$work/$1-b.png"
  convert "$work/$1-a.png" "$work/$1-b.png" +append -resize 2000x "$out/$1-$theme-side-by-side.png"
}
# The atlas window.
palette "pack artboards into one sprite sheet"; sleep 1.0; shot atlas; both key Escape; sleep 0.8
# The timelapse: the badge while it records, then the window for the video.
both key b; sleep 0.4
palette "record a timelapse"; sleep 1.0
for i in 1 2; do
  cx=$((230 + i * 60)); cy=$((300 + i * 50))
  both mousemove $cx $cy sleep 0.1 mousedown 1 sleep 0.05 mousemove_relative -- 30 -15 sleep 0.05 mousemove_relative -- 20 30 sleep 0.05 mouseup 1
  sleep 5.5
done
shot timelapse-controls
both key ctrl+alt+shift+r; sleep 2.0
palette "make a timelapse video"; sleep 1.0; shot timelapse-video; both key Escape; sleep 0.8
# The go-live walk-through.
palette "walk me through going live"; sleep 2.5; shot golive
ls -l "$out"/*-$theme-*
