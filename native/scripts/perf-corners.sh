#!/bin/bash
# Builds the stress set into OUTDIR (keep it out of git: native/target is a good place): the plain documents from perf-docs.py, then
# the two corners with a deep history (`small-hist`, `vec-stress-hist`: 4,000 edits through the store, the 2,000 steps the app can
# hold saved in the file).
#
#   native/scripts/perf-corners.sh OUTDIR [pix-huge]      (the second word adds the 4,096 x 4,096 pixel document, which is big)
#
# Needs the engine example built: cargo build --release -p fl-render --features mimalloc --example engine-perf
set -euo pipefail
cd "$(dirname "$0")/.."
OUT=${1:?a folder to put the documents in}
EX=${EX:-target/release/examples}
python3 scripts/perf-docs.py "$OUT" small vec-stress long-clip symbols-300 pix-stress vec-big layers-300 ${2:-}
"$EX/engine-perf" make-history "$OUT/small.frameling" "$OUT/small-hist.frameling" 4000
"$EX/engine-perf" make-history "$OUT/vec-stress.frameling" "$OUT/vec-stress-hist.frameling" 4000
