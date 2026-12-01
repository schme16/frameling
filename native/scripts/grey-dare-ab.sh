#!/bin/bash
# The Go greyscale dare on the native canvas: a colourful page before, and the same page with the dare running (the drawing area in greys,
# the panels as they were), in both themes. Runs on a hidden display.
#
#   native/scripts/grey-dare-ab.sh <outDir>
set -u
out=${1:?an output folder}
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$out"; out=$(cd "$out" && pwd)
steps=$(mktemp)
cat > "$steps" <<'STEPS'
pause 1
shot before
key ctrl+k
pause 0.8
type "Try the dare: Go greyscale"
pause 0.8
key Return
pause 2
shot during
STEPS
for theme in dark light; do
  FRAMELING_THEME=$theme OUT="$out" "$here/capture.sh" "$steps" "$here/../goldens/render/docs/kitchen-sink-no-effects.frameling"
  mv "$out/before.png" "$out/grey-dare-$theme-before.png"; mv "$out/during.png" "$out/grey-dare-$theme-during.png"
done
rm -f "$steps"
