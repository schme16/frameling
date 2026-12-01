#!/bin/bash
# The pieces of native-small-left-2, in the Electron app and in the native one, side by side (Electron left, native right): one picture per
# piece and theme. Each app runs on a hidden X display of its own (never the desktop someone is using). Needs `npm run build` in the repo,
# `cargo build` in native/ (BIN=... for another build), ImageMagick's `import` and Python with PIL.
#
#   native/scripts/small-left-2-ab.sh <dark|light> <outDir> [case ...]
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-small-left-2}; shift 2 || true
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/debug/frameling}
W=1400; H=900
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT
free_display() { n=${1:-210}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
D=$(free_display 210); Xvfb ":$D" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.6
python3 "$root/native/scripts/small-left-2-docs.py" "$work/docs" >/dev/null
mkdir -p "$work/config"; printf '{"theme":"%s","look":"cosy","showWelcome":false}' "$theme" > "$work/config/shell.json"

# case: name | document | what Electron does after opening it | what the native app is told (arguments) | the dock layout it shows
CASES=(
 "performance|frames|__frameling.run('view.performance')|--prefs performance|"
 "symbols-from-animation|frames|__frameling.dock.applyWorkspace('animate'); __frameling.run('symbols.makeFrames')|--workspace animate --run symbols.makeFrames|"
 "morph-back-to-move|morph|__frameling.dock.applyWorkspace('animate'); __frameling.store().setUi({ frame: 2 }); __frameling.showPanel('symbol-props')|--workspace animate --frame 2|"
 "repeat-tool|repeat|__frameling.run('select.all'); __frameling.run('repeat.tool')|--run select.all --run repeat.tool@4|"
 "gradient-wells|gradient|__frameling.run('select.all'); __frameling.showPanel('colors'); __frameling.run('colors.toggleWell'); __frameling.run('colors.angular')|--run select.all --run colors.toggleWell@4 --run colors.angular@8|front-colors"
 "edge-card|gradient|__frameling.run('select.all'); __frameling.run('select.edge')|--run select.all --run select.edge@4|"
 "variation-size|frames|__frameling.run('artboards.variation.square')|--run artboards.variation.square|"
 "remote-door|frames|__frameling.run('remote.settings')|--run remote.settings|"
 "perspective-guides|perspective|__frameling.run('view.showPerspective')|--run view.showPerspective|"
)
for row in "${CASES[@]}"; do
  IFS='|' read -r name doc estep nargs dock <<< "$row"
  if [ $# -gt 0 ] && ! printf '%s\n' "$@" | grep -qx "$name"; then continue; fi
  mkdir -p "$work/e"
  cat > "$work/steps-$name.json" <<JSON
[
 {"eval": "__framelingIo.openPath('$work/docs/$doc.frameling')"},
 {"wait": 1800},
 {"eval": "if (window.__shotTheme) __frameling.prefs.set({ theme: window.__shotTheme }); true"},
 {"eval": "$estep; true"},
 {"wait": 2500}
]
JSON
  (cd "$root" && DISPLAY=:$D SHOT_SHOW=1 SHOT_W=$W SHOT_H=$H timeout 90 npx electron scripts/shoot.cjs "$work/e" "$name:cosy:$theme:$work/steps-$name.json" > "$work/e-$name.log" 2>&1)
  cp "$work/config/shell.json" "$work/config/shell.keep"
  (cd "$root/native" && DISPLAY=:$D FRAMELING_DOCK_DEMO=${dock:-} FRAMELING_CONFIG_DIR="$work/config" timeout 60 "$BIN" "$work/docs/$doc.frameling" --size ${W}x${H} --theme "$theme" $nargs --shot "$work/n-$name.png" > "$work/n-$name.log" 2>&1)
  python3 - "$work" "$out" "$name" "$theme" <<'PY'
import os, sys
from PIL import Image, ImageDraw, ImageFont
work, out, name, theme = sys.argv[1:5]
e, n = work + "/e/" + name + ".png", work + "/n-" + name + ".png"
if not (os.path.exists(e) and os.path.exists(n)):
    print("missing", name, os.path.exists(e), os.path.exists(n)); sys.exit(0)
a, b = Image.open(e).convert("RGB"), Image.open(n).convert("RGB")
h = max(a.height, b.height)
bar = 34
im = Image.new("RGB", (a.width + b.width + 10, h + bar), (40, 40, 46) if theme == "dark" else (235, 235, 240))
im.paste(a, (0, bar)); im.paste(b, (a.width + 10, bar))
d = ImageDraw.Draw(im)
try:
    f = ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf", 18)
except Exception:
    f = ImageFont.load_default()
col = (230, 230, 236) if theme == "dark" else (30, 30, 36)
d.text((12, 7), "Electron", fill=col, font=f); d.text((a.width + 22, 7), "Native", fill=col, font=f)
im.save(f"{out}/{name}-{theme}.png")
print("wrote", f"{out}/{name}-{theme}.png")
PY
done
