#!/usr/bin/env bash
# Makes the font files the native app bundles from the ones the Electron app loads (@fontsource-variable/nunito and
# @fontsource-variable/inter, SIL Open Font Licence 1.1): the Latin file of each, cut into one static file per weight,
# because egui picks a weight by family and not by axis. Needs `pip install fonttools brotli` (run it in a venv).
#   native/crates/fl-app/assets/make-fonts.sh
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
mods="$here/../../../../node_modules/@fontsource-variable"
python3 - "$mods" "$here/fonts" <<'PY'
import sys, os
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer
mods, out = sys.argv[1], sys.argv[2]
for fam, weights in (("nunito", (400, 600, 700, 800)), ("inter", (400, 600, 700, 800))):
    src = os.path.join(mods, fam, "files", f"{fam}-latin-wght-normal.woff2")
    for w in weights:
        f = TTFont(src)
        f.flavor = None
        axes = {"wght": w}
        if "opsz" in [a.axisTag for a in f["fvar"].axes]:
            axes["opsz"] = 14
        g = instancer.instantiateVariableFont(f, axes)
        g.save(os.path.join(out, f"{fam}-{w}.ttf"))
        print(fam, w)
PY
cp "$mods/nunito/LICENSE" "$here/fonts/Nunito-OFL.txt"
cp "$mods/inter/LICENSE" "$here/fonts/Inter-OFL.txt"
