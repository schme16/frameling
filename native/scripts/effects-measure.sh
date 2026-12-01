#!/bin/bash
# Frame times of drawings with effects, measured in the app's own window (the whole frame: building the picture, laying it out and
# drawing it), on a hidden X display, never the desktop someone is using. Each drawing is scrubbed from end to end twice, one frame
# to each screen frame, and the app (run with `--perf`) says the mean and worst whole frame and how many took over 20 ms.
#
#   native/scripts/effects-measure.sh [drawing.frameling ...]     (BIN=... for another build; no drawings means the effect goldens)
set -euo pipefail

if [ -z "${FRAMELING_IN_XVFB:-}" ]; then
    export FRAMELING_IN_XVFB=1
    exec xvfb-run -a -s "-screen 0 1600x1000x24" "$0" "$@"
fi

cd "$(dirname "$0")/.."
BIN=${BIN:-target/release/frameling}
docs=("$@")
[ ${#docs[@]} -eq 0 ] && docs=(goldens/render/docs/fx-stack.frameling goldens/render/docs/fx-symbol.frameling goldens/render/docs/fx-shape.frameling goldens/render/docs/kitchen-sink-effects.frameling goldens/render/docs/fx-pixelate.frameling goldens/render/docs/fx-grain.frameling)
conf=$(mktemp -d)
trap 'rm -rf "$conf"' EXIT
printf '{"showWelcome":false}' > "$conf/shell.json"
for d in "${docs[@]}"; do
    printf '%-32s ' "$(basename "$d" .frameling)"
    FRAMELING_CONFIG_DIR="$conf" WGPU_BACKEND=${WGPU_BACKEND:-vulkan} timeout 120 "$BIN" "$d" --size 1400x900 --perf 2>&1 | grep -E "^perf:" | sed -E 's/^perf: [0-9.]+ frames scrubbed over [^:]*: //' || echo "no result"
done
