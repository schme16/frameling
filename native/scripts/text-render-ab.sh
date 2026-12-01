#!/bin/bash
# Electron | native pictures for the seam fix, the bent puppet and colour (COLR) text, in the dark and the light page, with the numbers.
# Everything runs on hidden displays (xvfb-run). Needs `npm run build` (dist/, or DIST=<a dist/>), cargo, ImageMagick-free Python with PIL.
#
#   native/scripts/text-render-ab.sh [outDir]        (default brand/ab/native-text-render)
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
out=${1:-brand/ab/native-text-render}; mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=${WORK:-$(mktemp -d)}; mkdir -p "$work"
export DIST=${DIST:-$root/dist}
cd "$root/native"
cargo=(env -u FRAMELING_INGEST_KEY cargo)
xv=(xvfb-run -a -s "-screen 0 1600x1000x24")
fonts="$root/native/crates/fl-text/assets/test-fonts"
export FRAMELING_FONT_FILES="$fonts/emoji-colr.ttf:$fonts/colr-v1-test-glyphs.ttf"

echo "== seams"
"${cargo[@]}" build --release -q -p fl-render --examples
rel=target/release/examples
$rel/seams-joins "$work/seams" > /dev/null
(cd "$root" && "${xv[@]}" npx electron scripts/native/render-docs.cjs "$work/seams/docs" "$work/seams/electron" >/dev/null 2>&1)
$rel/seams-joins "$work/seams" | tee "$out/seams-numbers.txt"

echo "== puppet"
python3 scripts/puppet-doc.py "$work/puppet" > /dev/null
(cd "$root" && FRAME=18 "${xv[@]}" npx electron scripts/native/render-docs.cjs "$work/puppet" "$work/puppet/e" >/dev/null 2>&1)
for t in light dark; do
    mv "$work/puppet/e/heavy-$t.png" "$work/puppet/electron-$t.png"
    FRAMELING_MESH_SHAPES=1 $rel/render-doc "$work/puppet/heavy-$t.frameling" "$work/puppet/before-$t.png" 18
    $rel/render-doc "$work/puppet/heavy-$t.frameling" "$work/puppet/after-$t.png" 18
done
{
  echo "Electron:"; (cd "$root" && "${xv[@]}" npx electron scripts/native/puppet-time.cjs "$work/puppet/heavy.frameling" 2>&1 | tail -1)
  echo "Native, before (shapes for every triangle):"; "${xv[@]}" $rel/puppet-cost --shapes "$work/puppet/heavy.frameling" 6,12,18 2>&1 | tail -2
  echo "Native, after (a picture each triangle shows):"; "${xv[@]}" $rel/puppet-cost "$work/puppet/heavy.frameling" 6,12,18 2>&1 | tail -2
} | tee "$out/puppet-numbers.txt"

echo "== colour text"
mkdir -p "$work/colr/docs"
python3 scripts/colr-docs.py "$work/colr/docs"
(cd "$root" && FONTS="Emoji COLR=$fonts/emoji-colr.ttf,COLRv1 Static Test Glyphs=$fonts/colr-v1-test-glyphs.ttf" "${xv[@]}" npx electron scripts/native/render-docs.cjs "$work/colr/docs" "$work/colr/electron" >/dev/null 2>&1)
mkdir -p "$work/colr/native"
for t in light dark; do $rel/render-doc "$work/colr/docs/colr-$t.json" "$work/colr/native/colr-$t.png"; done

echo "== sheets"
python3 scripts/text-render-ab.py "$work" "$out"
