#!/bin/bash
# The command palette with Japanese, Chinese, Korean, Arabic and an emoji typed in, before (A: only Nunito, Inter and egui's own fonts)
# and after (B: the computer's fonts for those scripts), in both themes, on a hidden X display.
#
#   native/scripts/cjk-ab.sh [OUT]       OUT defaults to ../brand/ab/native-cjk-retire
set -euo pipefail

if [ -z "${FRAMELING_IN_XVFB:-}" ]; then
    export FRAMELING_IN_XVFB=1
    exec xvfb-run -a -s "-screen 0 1600x1000x24" "$0" "$@"
fi

cd "$(dirname "$0")/.."
OUT=${1:-../brand/ab/native-cjk-retire}
mkdir -p "$OUT"
BIN=target/debug/frameling
QUERY=${QUERY:-"日本語 中文 한국어 العربية עברית ไทย हिन्दी 😀🎉"}
export FRAMELING_CONFIG_DIR=$(mktemp -d)
export FRAMELING_PALETTE_QUERY="$QUERY"
for theme in dark light; do
    for way in before after; do
        if [ $way = before ]; then export FRAMELING_NO_UI_FALLBACK=1; else unset FRAMELING_NO_UI_FALLBACK; fi
        FRAMELING_LOG_FONTS=1 $BIN --shot "$OUT/palette-$way-$theme.png" --theme $theme --size 1000x560 --run view.commandPalette 2>&1 | grep -a "ui fallback" || true
    done
    # The palette is a box in the middle of the window: cut round it, A on the left and B on the right.
    for way in before after; do
        convert "$OUT/palette-$way-$theme.png" -gravity north -crop 760x150+0+60 +repage "$OUT/crop-$way-$theme.png"
    done
    convert \( "$OUT/crop-before-$theme.png" -background "#00000000" -gravity northwest -fill gray50 -pointsize 14 -annotate +8+4 "A: before" \) \
            \( "$OUT/crop-after-$theme.png" -gravity northwest -fill gray50 -pointsize 14 -annotate +8+4 "B: after" \) -append "$OUT/palette-$theme-side-by-side.png"
    rm -f "$OUT/crop-before-$theme.png" "$OUT/crop-after-$theme.png"
done
rm -rf "$FRAMELING_CONFIG_DIR"
