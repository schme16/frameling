#!/bin/bash
# Electron | native pictures of the joins between see-through shapes (different amounts, boxes that overlap, see-through gradients), in the dark
# and the light page, with the numbers: today's Canvas2D, native before the fix for them, native after. Hidden display (xvfb-run). Needs
# `npm run build` (dist/, or DIST=<a dist/>), cargo, Python with PIL.
#
#   native/scripts/seams-ab.sh [outDir]        (default brand/ab/native-camera-seams)
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
out=${1:-brand/ab/native-camera-seams}; mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=${WORK:-$(mktemp -d)}; mkdir -p "$work"
export DIST=${DIST:-$root/dist}
cd "$root/native"
cargo=(env -u FRAMELING_INGEST_KEY cargo)
xv=(xvfb-run -a -s "-screen 0 1600x1000x24")
"${cargo[@]}" build --release -q -p fl-render --examples
rel=${CARGO_TARGET_DIR:-target}/release/examples
$rel/seams-joins "$work/seams" > /dev/null
(cd "$root" && "${xv[@]}" npx electron scripts/native/render-docs.cjs "$work/seams/docs" "$work/seams/electron" >/dev/null 2>&1)
$rel/seams-joins "$work/seams" | tee "$out/seams-numbers.txt"
python3 scripts/seams-ab.py "$work" "$out"
