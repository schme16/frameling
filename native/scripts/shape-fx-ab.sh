#!/bin/bash
# Effects on just the picked shapes, in the Electron app and in the native one, same drawing (three shapes with a shadow and outline, none,
# and a soften), all three picked, the Effects panel showing, in one theme, each on a hidden X display of its own:
#   shape-fx-<theme>.png   Electron on the left, native on the right: the canvas and the Effects panel (Properties column scrolled to it)
# Needs `npm run build`, `cargo build -p fl-app` in native/ (BIN=... for another build), ImageMagick.
#
#   native/scripts/shape-fx-ab.sh <dark|light> <outDir>
set -e
theme=${1:-dark}; out=${2:-brand/ab/native-fx-2}
root=$(cd "$(dirname "$0")/../.." && pwd)
doc="$root/native/goldens/render/docs/fx-shape.frameling"
BIN=${BIN:-$root/native/target/debug/frameling}
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd); work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/shots" "$work/conf"; printf '{"effects.addTarget":"shapes"}' > "$work/conf/choices.json"
printf 'key ctrl+k\ntype "Select all"\nkey Return\npause 1\nshot native\n' > "$work/steps.sh"
(cd "$root/native" && SIZE=1400x1000 OUT="$work/shots" FRAMELING_CONFIG_DIR="$work/conf" FRAMELING_THEME=$theme FRAMELING_LOOK=cosy SHELL_EXTRA='"rightSide":"tabs"' FRAMELING_DOCK_DEMO=front-effects BIN="$BIN" scripts/capture.sh "$work/steps.sh" "$doc" >/dev/null 2>&1)
cat > "$work/steps.json" <<JSON
[
 {"eval": "__framelingIo.openPath(\"$doc\")"}, {"wait": 1500},
 {"eval": "__frameling.run('view.panel.effects'); __frameling.store().setUi({frame:0, selection:['s1xm','s1xp','s1xq']}); true"}, {"wait": 1000},
 {"eval": "document.querySelector('.fx-panel')?.scrollIntoView({block: 'start'}); true"}, {"wait": 600},
 {"shot": "electron"}
]
JSON
(cd "$root" && SHOT_SHOW=1 SHOT_W=1400 SHOT_H=1000 xvfb-run -a -s "-screen 0 1600x1100x24" npx electron scripts/shoot.cjs "$work/e" "e:cosy:$theme:$work/steps.json" --prefs '{"rightSide":"tabs"}' >/dev/null 2>&1)
convert "$work/e/electron.png" -resize 1400x1000! "$work/e.png"
convert "$work/e.png" -crop 1400x1000+0+0 +repage "$work/e.png"
convert "$work/e.png" -background '#888' -splice 6x0 "$work/shots/native.png" +append "$out/shape-fx-$theme.png"
ls -l "$out/shape-fx-$theme.png"
