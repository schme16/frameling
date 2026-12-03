#!/bin/bash
# Pictures of where Quill's commands and choices live, in the native app on a hidden X display of its own (never the desktop someone is
# using). One scene and one theme a run:
#
#   menu   View > Quill's house, open on its submenu, cropped to the menu
#   prefs  Preferences > Behaviour, scrolled to the Quill group
#
#   BIN=<built frameling> native/scripts/quill-ai-6-shots.sh <dark|light> <outDir> <menu|prefs>
#
# Needs xdotool, ImageMagick and Python with Pillow. Every run uses a throwaway FRAMELING_CONFIG_DIR.
set -u
theme=${1:-dark}; out=${2:-brand/ab/quill-pet-upgrade}; scene=${3:-menu}
root=$(cd "$(dirname "$0")/../.." && pwd)
case "$out" in /*) ;; *) out="$root/$out";; esac
mkdir -p "$out"; out=$(cd "$out" && pwd)
work=$(mktemp -d); pids=()
trap 'for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"' EXIT
BIN=${BIN:-${CARGO_TARGET_DIR:-$root/native/target}/release/frameling}
n=470; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done
Xvfb ":$n" -screen 0 1600x1500x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.6
export DISPLAY=:$n FRAMELING_NO_HELLO=1 FRAMELING_AUDIO=null FRAMELING_CONFIG_DIR=$work/cfg FRAMELING_PET_LOOK_MS=3600000
mkdir -p "$FRAMELING_CONFIG_DIR"
printf '{"theme":"%s","showWelcome":false,"firstDrawn":true,"onboarded":true}' "$theme" > "$FRAMELING_CONFIG_DIR/shell.json"
printf '{"nudge.drawn":"off","nudge.page":"off"}\n' > "$FRAMELING_CONFIG_DIR/choices.json"
printf '{"shown":99}' > "$FRAMELING_CONFIG_DIR/nudges.json"
python3 "$root/native/help-media/make-docs.py" "$work/docs" >/dev/null 2>&1
args=(--theme "$theme" --size 1400x1440)
[ "$scene" = prefs ] && args+=(--prefs "behaviour#Soft sounds from Quill")
"$BIN" "${args[@]}" "$work/docs/bouncing-ball.frameling" >"$work/app.log" 2>&1 & pids+=($!)
sleep 6
case "$scene" in
  menu)
    xdotool mousemove 253 22 click 1; sleep 1
    xdotool mousemove 330 910; sleep 0.3; xdotool mousemove 340 917; sleep 1.3
    import -window root "$work/full.png"
    convert "$work/full.png" -crop 780x880+220+560 +repage "$out/menu-$theme.png";;
  prefs)
    sleep 2.5
    import -window root "$work/full.png"
    convert "$work/full.png" -crop 920x660+240+390 +repage "$out/prefs-$theme.png";;
esac
