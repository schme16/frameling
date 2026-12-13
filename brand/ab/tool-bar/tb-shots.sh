#!/bin/bash
# usage: tb-shots.sh <bin> <tag> <outdir> [tools...]   (runs on the media server)
BIN=$1; TAG=$2; OUT=$3; shift 3
W=~/frameling-build/wt-tool-bar/native
DOCS=~/frameling-build/tb-docs
mkdir -p "$OUT"
# name|tool|doc|workspace
SETS=${SETS:-"select|tools.select|blank-vector|draw
brush|tools.brush|blank-vector|draw
rect|tools.rect|blank-vector|draw
pencilpx|tools.pencil|hero-sprites|draw
wandpx|tools.pixel-select-wand|hero-sprites|draw
tilebrush|tools.tile-brush|blank-level|draw
text|tools.text|blank-vector|draw
zoom|tools.zoom|blank-vector|draw
transform|tools.transform|blank-vector|draw
eraserpx|tools.eraser|hero-sprites|draw"}
for theme in dark light; do
 for wide in wide narrow; do
  if [ $wide = wide ]; then SZ=1700x900; else SZ=1000x800; fi
  echo "$SETS" | while IFS='|' read name tool doc ws; do
    [ -n "$name" ] || continue
    for open in 0 1; do
      [ $wide = wide ] && [ $open = 1 ] && continue
      steps=$(mktemp)
      { echo "pause 3"; [ $open = 1 ] && { echo "click \$MOREX \$MOREY"; echo "move 900 780"; echo "pause 1.5"; }; echo "shot s"; } > $steps
      f="$OUT/$TAG-$name-$theme-$wide$([ $open = 1 ] && echo -more).png"
      td=$(mktemp -d)
      SIZE=$SZ FRAMELING_THEME=$theme OUT=$td BIN=$BIN MOREX=620 MOREY=68 bash -c "cd $W && ./scripts/capture.sh $steps $DOCS/$doc.frameling --workspace $ws --run $tool" >/dev/null 2>&1
      cp "$td/s.png" "$f" 2>/dev/null; rm -rf $td
      echo "$f"
    done
  done
 done
done
