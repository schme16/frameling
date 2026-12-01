#!/bin/bash
# The dock's pictures for side-by-side looks: the native app's, in both themes (the Electron app's come from scripts/shoot.cjs, see
# brand/ab/native-dock/README.txt). Writes brand/ab/native-dock/<layout>-<theme>-native.png.
set -euo pipefail
cd "$(dirname "$0")/.."
OUT=$(realpath ../brand/ab/native-dock)
FILE=../native/goldens/file/template-bouncing-logo.frameling
for theme in dark light; do
    for layout in default split float drag; do
        THEME=$theme OUT=$OUT FLOAT_AT=300,200 scripts/dock-shots.sh "$layout" "$FILE"
        mv "$OUT/$layout.png" "$OUT/$layout-$theme-native.png"; rm -f "$OUT/$layout.log"
    done
    # A window on the second screen of two: the display is twice as wide.
    THEME=$theme OUT=$OUT SCREENS=2 FLOAT_AT=1750,160 scripts/dock-shots.sh float "$FILE"
    mv "$OUT/float.png" "$OUT/float-second-screen-$theme-native.png"; rm -f "$OUT/float.log"
done
