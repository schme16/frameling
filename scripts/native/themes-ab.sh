#!/bin/bash
# Making a theme in the native app, with real pointer and keyboard input on a hidden X display (never the desktop someone is using):
# opens the theme editor, picks a colour in the picker, makes a palette from it, changes a colour by typing its code, holds Hold to peek,
# renames the theme and goes back to the gallery. Writes pictures of each step and an H.264 clip of the whole run, in one theme.
#
#   scripts/native/themes-ab.sh <dark|light> <outDir> <after binary> [<before binary>]
#
# With a before binary it also shoots the Themes page's foot with the theme just made, in both, for the before and after pictures.
# Pictures are cropped to the Preferences window (902 by 642 at 349,179 on the 1600 by 1000 screen).
set -euo pipefail
theme=${1:?dark or light}; out=$(mkdir -p "$2" && cd "$2" && pwd); after=$(realpath "$3"); before=${4:+$(realpath "$4")}
here=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
cfg=$work/cfg; mkdir -p "$cfg"
if [ "$theme" = light ]; then export LOW_TEXT='#c9c2d8' BG_TYPED='#fdebd3'; else export LOW_TEXT='#4d4768' BG_TYPED='#2a1208'; fi
cat > "$work/steps.sh" <<'STEPS'
REC=""
rec() { ffmpeg -y -loglevel error -f x11grab -framerate 30 -video_size 902x642 -i "$DISPLAY+349,179" -c:v libx264 -preset veryfast -crf 20 -pix_fmt yuv420p "$OUT/$1.mp4" </dev/null & REC=$!; }
stop() { kill -INT "$REC" 2>/dev/null; wait "$REC" 2>/dev/null || true; }
drag() { xdotool mousemove "$1" "$2" mousedown 1; sleep 0.15; xdotool mousemove_relative --sync -- "$3" "$4"; sleep 0.15; xdotool mouseup 1; sleep 0.3; }
# Window sits at 349,179: every number below is the window's own corner plus where the thing is in it.
X0=349; Y0=179
pause 2; move 700 500; move 705 505; pause 0.6
rec making-a-theme
pause 1.5
shot editor-opened
click $((X0+498)) $((Y0+262))        # the colour to start from
pause 0.8
drag $((X0+640)) $((Y0+486)) -125 0   # the hue strip: towards orange
drag $((X0+700)) $((Y0+380)) 20 -25   # the square: a bright, rich one
pause 0.6
shot editor-picker
click $((X0+498)) $((Y0+262))        # put the card away
pause 0.5
click $((X0+768)) $((Y0+262))        # Make my palette
pause 1.4
move 5 5
shot editor-palette
click $((X0+823)) $((Y0+432))        # type a colour code for the app background
key ctrl+a
type "$BG_TYPED"
pause 1.2
shot editor-typed-colour
xdotool mousemove 900 600            # scroll down to the Text group
xdotool click --repeat 5 5
pause 0.8
click $((X0+823)) $((Y0+415))        # main text, made too faint to read on the panels
key ctrl+a
type "$LOW_TEXT"
pause 1.2
move 5 5
shot editor-warnings
xdotool mousemove 900 600            # back up to the check at the top
xdotool click --repeat 8 4
pause 0.8
click $((X0+816)) $((Y0+325))        # Fix them for me
pause 1.2
move 5 5
shot editor-fixed
click $((X0+257)) $((Y0+463))        # Undo, twice: back to the palette
pause 0.5
click $((X0+257)) $((Y0+463))
pause 1.0
move 5 5
move $((X0+276)) $((Y0+335))          # Hold to peek: the whole app, in the theme being made
xdotool mousedown 1
pause 1.6
shot app-in-the-theme
xdotool mouseup 1
pause 1.0
click $((X0+520)) $((Y0+134))        # name it
key ctrl+a
type "Ember glow"
pause 0.9
click $((X0+271)) $((Y0+134))        # All themes
pause 1.0
xdotool mousemove 800 600
xdotool click --repeat 14 5
pause 1.4
move 5 5
shot gallery-with-it
stop
STEPS
run() { # <binary> <tag> <steps> [flags]
  local bin=$1 tag=$2 steps=$3; shift 3
  FRAMELING_IN_XVFB= SIZE=1600x1000 FRAMELING_THEME=$theme SHELL_EXTRA='"onboarded":true,"firstDrawn":true' OUT=$work/$tag FRAMELING_CONFIG_DIR=$cfg BIN=$bin FRAMELING_AUDIO=null SETTLE=2 "$here/native/scripts/capture.sh" "$steps" "$@" > "$work/$tag.log" 2>&1 || { tail -5 "$work/$tag.log"; return 1; }
}
mkdir -p "$work/making"
run "$after" making "$work/steps.sh" --run view.makeTheme
# The foot of the Themes page with the theme just made, in the app before and after.
if [ -n "$before" ]; then
  cat > "$work/foot.sh" <<'STEPS'
pause 2; move 700 500; move 705 505; pause 0.5
xdotool mousemove 800 600
xdotool click --repeat 14 5
pause 1.2
move 5 5
pause 0.5
shot foot
STEPS
  # capture.sh writes a fresh settings file, so the theme just made goes in through SHELL_EXTRA.
  extra=$(python3 - "$cfg/shell.json" <<'PY'
import json, sys
s = json.load(open(sys.argv[1]))
keep = {k: s[k] for k in ('customThemes', 'darkTheme', 'lightTheme', 'onboarded', 'firstDrawn') if k in s}
print(json.dumps(keep, separators=(',', ':'))[1:-1])
PY
)
  for pair in "before:$before" "after:$after"; do
    tag=${pair%%:*}; bin=${pair#*:}; mkdir -p "$work/cfg-$tag"
    FRAMELING_IN_XVFB= SHELL_EXTRA="$extra" SIZE=1600x1000 FRAMELING_THEME=$theme OUT=$work/foot-$tag FRAMELING_CONFIG_DIR=$work/cfg-$tag BIN=$bin FRAMELING_AUDIO=null SETTLE=2 "$here/native/scripts/capture.sh" "$work/foot.sh" --prefs themes > "$work/foot-$tag.log" 2>&1 || tail -3 "$work/foot-$tag.log"
  done
fi
python3 - "$work" "$out" "$theme" <<'PY'
import os, shutil, sys
from PIL import Image
work, out, theme = sys.argv[1:4]
box = (349, 179, 1251, 821)
caps = {
    'editor-opened': 'The theme editor, opened with the theme in use copied. The picture, Hold to peek, dark or light, undo and the colours are all here.',
    'editor-picker': 'Start from a colour: the colour card open on the start colour, after real drags on its hue strip and square.',
    'editor-palette': 'After Make my palette: a whole set of colours worked out from the one picked, and the app behind the window wears it.',
    'editor-typed-colour': 'A colour changed by typing its code into the box: the picture and the app behind follow at once.',
    'editor-warnings': 'Main text made too faint to read: every colour it sits on says so in plain words under its name, with a button that nudges the words until they read.',
    'editor-fixed': 'After Fix them for me at the top: the words are nudged until they read, and the check says everything looks easy to read. Undo steps back from it.',
    'app-in-the-theme': 'Hold to peek held down: the window steps aside and the whole app shows in the theme being made.',
    'gallery-with-it': 'Back on the gallery: the new theme is the last card, picked for this mode, with its name.',
}
for name, cap in caps.items():
    src = os.path.join(work, 'making', name + '.png')
    if not os.path.exists(src):
        print('missing', name)
        continue
    im = Image.open(src).convert('RGB')
    if name != 'app-in-the-theme':
        im = im.crop(box)
    im.save(os.path.join(out, f'themes-{name}-{theme}.png'))
    open(os.path.join(out, f'themes-{name}-{theme}.txt'), 'w').write(cap + f' Native app, {theme} theme.\n')
clip = os.path.join(work, 'making', 'making-a-theme.mp4')
if os.path.exists(clip):
    shutil.copy(clip, os.path.join(out, f'themes-making-a-theme-{theme}.mp4'))
    open(os.path.join(out, f'themes-making-a-theme-{theme}.txt'), 'w').write(f'Making a theme in the editor with real pointer and keyboard input: pick a colour, make a palette, type a colour code, hold to peek, rename it, back to the gallery. Native app, {theme} theme.\n')
for tag in ('before', 'after'):
    src = os.path.join(work, f'foot-{tag}', 'foot.png')
    if os.path.exists(src):
        Image.open(src).convert('RGB').crop(box).save(os.path.join(out, f'themes-foot-{tag}-{theme}.png'))
        words = ('The Themes page foot before: Make my own theme and Import a theme file are greyed and a note says the theme editor has not come.' if tag == 'before' else 'The Themes page foot after: your own theme is a card in the gallery, and Make my own theme and Import a theme file work.')
        open(os.path.join(out, f'themes-foot-{tag}-{theme}.txt'), 'w').write(words + f' Native app, {theme} theme.\n')
PY
rm -rf "$work"
