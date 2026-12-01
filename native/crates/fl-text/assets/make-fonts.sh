#!/usr/bin/env bash
# Makes the font files the native text code bundles from the ones the Electron app loads (@fontsource-variable/nunito and
# @fontsource-variable/inter, SIL Open Font Licence 1.1): every subset file the app's CSS lists, turned from woff2 into plain
# TrueType, with the weight axis left in so weights 100 to 900 are the same ones as today. Needs `pip install fonttools brotli`
# (run it in a venv).
#   native/crates/fl-text/assets/make-fonts.sh
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
mods="$here/../../../../node_modules/@fontsource-variable"
python3 - "$mods" "$here/fonts" <<'PY'
import sys, os
from fontTools.ttLib import TTFont
mods, out = sys.argv[1], sys.argv[2]
subsets = {
    "nunito": ["latin", "latin-ext", "cyrillic", "cyrillic-ext", "vietnamese"],
    "inter": ["latin", "latin-ext", "cyrillic", "cyrillic-ext", "greek", "greek-ext", "vietnamese"],
}
for fam, subs in subsets.items():
    for sub in subs:
        f = TTFont(os.path.join(mods, fam, "files", f"{fam}-{sub}-wght-normal.woff2"))
        f.flavor = None
        f.save(os.path.join(out, f"{fam}-{sub}.ttf"))
        print(fam, sub)
PY
cp "$mods/nunito/LICENSE" "$here/fonts/Nunito-OFL.txt"
cp "$mods/inter/LICENSE" "$here/fonts/Inter-OFL.txt"
