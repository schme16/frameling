#!/bin/bash
# A picked vector shape follows colours A and B: stills of swapping them (X), of the eyedropper and of a Palette panel click, in both themes, on a hidden X display.
# BIN= picks the build, so a before and an after can be shot from two builds.
#
#   native/scripts/colour-follow-ab.sh <outDir> <name>      e.g. brand/ab/fb-followups before
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=$(realpath -m "$1"); name=${2:-after}
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
mkdir -p "$work/doc" "$out"
shape() { # id x0 y0 x1 y1 fill stroke
  echo "{\"id\":\"$1\",\"type\":\"path\",\"paths\":[{\"closed\":true,\"points\":[{\"x\":$2,\"y\":$3},{\"x\":$4,\"y\":$3},{\"x\":$4,\"y\":$5},{\"x\":$2,\"y\":$5}]}],\"fill\":\"$6\",\"stroke\":{\"color\":\"$7\",\"width\":10,\"join\":\"round\",\"cap\":\"round\"},\"opacity\":1,\"transform\":{\"x\":0,\"y\":0,\"scaleX\":1,\"scaleY\":1,\"rotation\":0,\"skew\":0}}"
}
cat > "$work/doc/doc.json" <<JSON
{"format":"frameling","version":5,"lineage":true,"id":"d_follow","name":"Colours follow","width":800,"height":500,"fps":12,"length":1,"background":"#ffffff","layers":[{"id":"l1","name":"Shapes","kind":"vector","visible":true,"locked":false,"opacity":1,"cels":[{"id":"c1","start":0,"length":1,"drawingId":"d1"}]}],"drawings":{"d1":{"id":"d1","kind":"vector","shapes":[$(shape r1 80 120 340 380 '#d64034' '#2a3a8a'),$(shape r2 460 120 720 380 '#3f9d5a' '#1f5a33')]}},"clips":[],"markers":[],"swatches":[]}
JSON
printf '{"format":"frameling","version":5,"app":"clip","created":"2026-12-01T00:00:00.000Z","name":"Colours follow"}' > "$work/doc/manifest.json"
(cd "$work/doc" && zip -q ../follow.frameling manifest.json doc.json)
cat > "$work/steps.sh" <<STEPS
key v
click \${PICK_X:-420} \${PICK_Y:-420}
pause 0.8
shot "$name-1-picked-\$THEME"
key x
pause 0.8
shot "$name-2-swapped-\$THEME"
key x
key i
click \${EYE_X:-780} \${EYE_Y:-420}
pause 0.8
shot "$name-3-eyedropper-\$THEME"
click \${PAL_X:-1167} \${PAL_Y:-838}
pause 0.8
shot "$name-4-palette-\$THEME"
STEPS
for theme in dark light; do
  OUT=$out THEME=$theme FRAMELING_THEME=$theme SIZE=${SIZE:-1400x900} "$here/capture.sh" "$work/steps.sh" "$work/follow.frameling" --colours '#d64034,#2a3a8a'
done
