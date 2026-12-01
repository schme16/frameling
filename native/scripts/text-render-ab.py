#!/usr/bin/env python3
"""Makes the side-by-side sheets for the text and renderer work (see text-render-ab.sh): each row is Electron on the left and native on
the right (or before and after, with Electron first), in the dark and the light page, labelled and cropped.

  text-render-ab.py <work dir> <out dir>
"""
import json
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

work, out = Path(sys.argv[1]), Path(sys.argv[2])
out.mkdir(parents=True, exist_ok=True)
FONT = "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"


def font(n):
    try:
        return ImageFont.truetype(FONT, n)
    except OSError:
        return ImageFont.load_default()


def theme_ui(theme):
    return ((20, 21, 28), (232, 234, 242)) if theme == "dark" else ((246, 246, 250), (29, 27, 38))


def sheet(rows, cols, theme, name, cell, note):
    """rows: [(row label, [image per column])]; cols: column labels."""
    bg, fg = theme_ui(theme)
    pad, head, side = 14, 58, 150
    w = side + len(cols) * (cell[0] + pad) + pad
    h = head + len(rows) * (cell[1] + pad + 22) + pad
    im = Image.new("RGB", (w, h), bg)
    d = ImageDraw.Draw(im)
    d.text((pad, 12), note, fill=fg, font=font(13))
    for i, c in enumerate(cols):
        d.text((side + i * (cell[0] + pad), head - 22), c, fill=fg, font=font(15))
    for r, (label, imgs) in enumerate(rows):
        y = head + r * (cell[1] + pad + 22)
        d.text((pad, y + cell[1] // 2 - 8), label, fill=fg, font=font(14))
        for i, img in enumerate(imgs):
            im.paste(img.resize(cell, Image.NEAREST).convert("RGB"), (side + i * (cell[0] + pad), y))
    im.save(out / f"{name}-{theme}.png")


def flatten(img, theme):
    bgc = (255, 255, 255) if theme == "light" else (11, 13, 20)
    base = Image.new("RGBA", img.size, bgc + (255,))
    return Image.alpha_composite(base, img.convert("RGBA"))


# ---- seams: Electron, native before, native after; a crop of each join kind at 6 times
kinds = ["grid", "bricks", "columns", "translucent", "gradient", "nested"]
for theme in ("dark", "light"):
    rows = []
    for k in kinds:
        n = f"{k}-{theme}"
        crop = (4, 4, 52, 44)  # 48 x 40 pixels of the page, 6x
        imgs = [Image.open(work / "seams" / d / f"{n}.png").convert("RGBA").crop(crop) for d in ("electron", "before", "after")]
        rows.append((k, [i.resize((288, 240), Image.NEAREST) for i in imgs]))
    sheet(rows, ["Electron (today)", "Native, before", "Native, after"], theme, "seams", (288, 240), "Where shapes meet: the page showing through the joins (6x). After closes them, as the truth (drawn 16x bigger) would.")

# ---- bent puppet: Electron, native before (shapes for every triangle), native after (a picture each triangle shows)
timings = json.loads((work / "puppet" / "timings.json").read_text()) if (work / "puppet" / "timings.json").exists() else {}
for theme in ("dark", "light"):
    imgs = [Image.open(work / "puppet" / f"{d}-{theme}.png").convert("RGBA").crop((95, 35, 225, 105)) for d in ("electron", "before", "after")]
    bg, fg = theme_ui(theme)
    sheet([("a bent sleeve\n4,000 strokes", [i.resize((560, 300), Image.LANCZOS) for i in imgs])], ["Electron (today)", "Native, before", "Native, after"], theme, "puppet", (560, 240), "A bent drawing (frame 18) with 4,000 brush strokes. " + timings.get("line", ""))

# ---- colour text: Electron | native
for theme in ("dark", "light"):
    a = Image.open(work / "colr" / "electron" / f"colr-{theme}.png").convert("RGBA")
    b = Image.open(work / "colr" / "native" / f"colr-{theme}.png").convert("RGBA")
    sheet([("COLR fonts", [a, b])], ["Electron (today)", "Native"], theme, "colr", a.size, "Colour fonts (COLR v0 and v1) drawn from their layers, gradients included.")
print("sheets in", out)
