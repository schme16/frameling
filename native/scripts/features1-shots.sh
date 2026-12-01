#!/bin/bash
# Pictures of the native-only windows and panels (wip/native-features-1), dark and light, in an hidden X display (never the desktop someone is using):
#   recolour-palette-<theme>.png   Electron | native: today's Recolour window beside the native one with the palette next to the picker
#   timers-<theme>.png             the Timers panel (stopwatch with splits) beside the Pomodoro tab
#   jumble-<theme>.png             the Jumble tool's options with the tool picked on a pixel drawing, before | after a stroke
#   tablet-buttons-<theme>.png     Preferences > Pen and tablet with the buttons and dials learned
# Needs cargo build -p fl-app in native/, ImageMagick and Python with PIL. Today's Recolour picture is the help picture public/help/recolour-animation.
#
#   native/scripts/features1-shots.sh <outDir>
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
out=${1:-brand/ab/native-features-1}
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
BIN=${BIN:-$root/native/target/debug/frameling}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
DOC=$root/brand/mascot/mascot.frameling
shot() { # theme name args...
    local theme=$1 name=$2; shift 2
    local cfg=$work/cfg-$theme-$name; mkdir -p "$cfg"
    printf '{"theme":"%s","look":"cosy","showWelcome":false}\n' "$theme" > "$cfg/shell.json"
    [ -f "$work/timers.json" ] && cp "$work/timers.json" "$cfg/timers.json"
    [ -f "$work/tablet.json" ] && cp "$work/tablet.json" "$cfg/tablet.json"
    local size=${SHOT_SIZE:-1400x900}
    FRAMELING_CONFIG_DIR=$cfg FRAMELING_AUDIO=null xvfb-run -a -s "-screen 0 1600x1800x24" "$BIN" "$@" --shot "$work/$theme-$name.png" --size $size >/dev/null 2>&1
}
cat > "$work/tablet.json" <<'JSON'
{"alsoUsual": false, "extraKeys": 0, "controls": [
 {"control":"pen1","sends":"key:Ctrl+Shift+Z","does":"edit.redo"},
 {"control":"pen2","sends":"key:Ctrl+Z","does":"edit.undo"},
 {"control":"key1","sends":"key:B","does":"tools.brush"},
 {"control":"key2","sends":"key:Ctrl+Alt+N","does":"layers.addPixel"},
 {"control":"key3","sends":"key:Ctrl+S","does":"file.save"},
 {"control":"key4","sends":"key:Space","does":"tools.hand"},
 {"control":"dial1-up","sends":"scroll:up","does":"view.zoomIn"},
 {"control":"dial1-down","sends":"scroll:down","does":"view.zoomOut"},
 {"control":"dial2-up","sends":"key:]","does":"pixel.sizeUp"}
]}
JSON
for theme in dark light; do
    shot $theme recolour "$DOC" --run colors.recolourAll
    shot $theme timers-pomodoro "$DOC" --run view.panel.timers
    echo '{"tab":"stopwatch","names":["Sketch","Lines","Colour","Shine"],"bestRun":[60000,150000,260000,330000],"bestLaps":[60000,90000,110000,70000]}' > "$work/timers.json"
    shot $theme timers-stopwatch "$DOC" --run view.panel.timers --run timers.stopwatch
    rm -f "$work/timers.json"
    shot $theme jumble "$DOC" --run tools.jumble
    shot $theme tablet "$DOC" --prefs "pen#Your tablet's buttons and dials"
    shot $theme tablet2 "$DOC" --prefs "pen#Also do what a key normally does"
done
python3 - "$root" "$work" "$out" <<'PY'
import sys
from PIL import Image
root, work, out = sys.argv[1:4]
for theme in ("dark", "light"):
    nat = Image.open(f"{work}/{theme}-recolour.png").convert("RGB")
    eld = Image.open(f"{root}/public/help/recolour-animation-{theme}.png").convert("RGB")
    # Native's window sits in the middle of the page: crop to it, keep today's as it is.
    box = nat.crop((340, 40, 1070, 860))
    h = max(eld.height, box.height)
    canvas = Image.new("RGB", (eld.width + box.width + 24, h), (24, 22, 32) if theme == "dark" else (240, 236, 228))
    canvas.paste(eld, (0, (h - eld.height) // 2)); canvas.paste(box, (eld.width + 24, (h - box.height) // 2))
    canvas.save(f"{out}/recolour-palette-{theme}.png")
    for name in ("timers-pomodoro", "timers-stopwatch"):
        pass
    a = Image.open(f"{work}/{theme}-timers-pomodoro.png").convert("RGB").crop((1000, 40, 1400, 640))
    b = Image.open(f"{work}/{theme}-timers-stopwatch.png").convert("RGB").crop((1000, 40, 1400, 640))
    c = Image.new("RGB", (a.width * 2 + 16, a.height), (24, 22, 32) if theme == "dark" else (240, 236, 228))
    c.paste(a, (0, 0)); c.paste(b, (a.width + 16, 0)); c.save(f"{out}/timers-{theme}.png")
    Image.open(f"{work}/{theme}-jumble.png").convert("RGB").crop((0, 40, 1400, 640)).save(f"{out}/jumble-tool-{theme}.png")
    box = (250, 130, 1150, 770)
    a = Image.open(f"{work}/{theme}-tablet.png").convert("RGB").crop(box)
    b = Image.open(f"{work}/{theme}-tablet2.png").convert("RGB").crop(box)
    t = Image.new("RGB", (a.width * 2 + 16, a.height), (24, 22, 32) if theme == "dark" else (240, 236, 228))
    t.paste(a, (0, 0)); t.paste(b, (a.width + 16, 0))
    t.save(f"{out}/tablet-buttons-{theme}.png")
# The same pictures as help pictures (the native-only help topics name timers, recolour-palette and tablet-buttons).
import shutil
for theme in ("dark", "light"):
    shutil.copy(f"{out}/timers-{theme}.png", f"{root}/public/help/timers-{theme}.png")
    shutil.copy(f"{out}/tablet-buttons-{theme}.png", f"{root}/public/help/tablet-buttons-{theme}.png")
    nat = Image.open(f"{work}/{theme}-recolour.png").convert("RGB").crop((340, 40, 1070, 860))
    nat.save(f"{root}/public/help/recolour-palette-{theme}.png")
print("pictures in", out)
PY
