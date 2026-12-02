#!/bin/bash
# The floating window styles side by side (Compact: the tabs in the bar; Titled: the name in the bar, the tabs in a row under it when there
# are two or more), a window with two panels and one with a single panel, in one theme. Hidden X display, throwaway settings.
#
#   scripts/native/float-style-ab.sh <dark|light> <outDir> <frameling binary>
set -euo pipefail
theme=${1:?dark or light}; out=$(mkdir -p "$2" && cd "$2" && pwd); bin=$(realpath "$3")
here=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
for demo in float-tabs float; do for chrome in compact titled; do
  SETTLE=3 BIN=$bin THEME=$theme SIZE=1400x900 FLOAT_AT=420,260 PREFS_JSON="{\"floatChrome\":\"$chrome\",\"onboarded\":true,\"firstDrawn\":true}" FRAMELING_AUDIO=null OUT=$work \
    "$here/native/scripts/dock-shots.sh" $demo "$here/test/fixtures/pan-fill-gap.frameling" >/dev/null 2>&1
  mv "$work/$demo.png" "$work/$demo-$chrome.png"
done; done
python3 - "$work" "$out" "$theme" <<'PY'
import os, sys
from PIL import Image, ImageDraw, ImageFont
work, out, theme = sys.argv[1:4]
f = ImageFont.truetype('/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf', 15)
box = (400, 240, 800, 580)
w, h = box[2] - box[0], box[3] - box[1]
sheet = Image.new('RGB', (w * 2 + 12, h * 2 + 12 + 56), (128, 128, 128))
d = ImageDraw.Draw(sheet)
for c, name in enumerate(('Compact (as it was)', 'Titled (new)')):
    d.text((c * (w + 12) + 8, 6), name, fill=(255, 255, 255), font=f)
for r, demo in enumerate(('float-tabs', 'float')):
    for c, chrome in enumerate(('compact', 'titled')):
        im = Image.open(os.path.join(work, f'{demo}-{chrome}.png')).convert('RGB').crop(box)
        sheet.paste(im, (c * (w + 12), 30 + r * (h + 12)))
sheet.save(os.path.join(out, f'floating-window-style-{theme}.png'))
open(os.path.join(out, f'floating-window-style-{theme}.txt'), 'w').write(f'Preferences, Workspaces, Window style: Compact (left) and Titled (right). A window with two panels (top) and one panel (bottom). Titled shows the name in the bar, with the tabs in a row under it when there are two or more. Native app, {theme} theme.\n')
PY
rm -rf "$work"
