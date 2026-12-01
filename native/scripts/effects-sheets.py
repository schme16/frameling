#!/usr/bin/env python3
"""Side-by-sides of every effect, today's picture (Electron, left) and the native one (right), each effect on a sheet of its own and one
contact sheet of them all, in <outDir>. Today's pictures are native/goldens/render/<case>.png (Chromium's own Canvas2D, software drawing);
the native ones come from `cargo run --release -p fl-render --example fx-pictures -- <nativeDir>`.

    native/scripts/effects-sheets.py <nativeDir> <outDir>
"""
import os, sys
from PIL import Image, ImageDraw, ImageFont

native_dir, out = sys.argv[1], sys.argv[2]
root = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
gold = os.path.join(root, "native", "goldens", "render")
os.makedirs(out, exist_ok=True)

GROUPS = [
    ("soften", "Soften (blur)", [("fx-blur", "4 px"), ("fx-blur-wide", "20 px, done on a smaller picture on the card")]),
    ("glow", "Glow", [("fx-glow", "12 px, strength 1"), ("fx-glow-strong", "8 px, strength 2.5, stacked")]),
    ("shadow", "Shadow", [("fx-shadow", "6 px across and down, 5 px soft"), ("fx-shadow-hard", "no softness, up and to the left")]),
    ("colour-adjust", "Colour adjust", [("fx-adjust", "hue 70, more colour, brighter, punchier"), ("fx-adjust-grey", "colourfulness 0")]),
    ("outline", "Outline", [("fx-outline", "3 px"), ("fx-outline-wide", "9 px, white, on a dark page")]),
    ("pixelate", "Pixelate", [("fx-pixelate", "10 px squares"), ("fx-pixelate-odd", "7 px squares at scale 1.5")]),
    ("film-grain", "Film grain", [("fx-grain", "40 percent, 2 px specks, half coloured")]),
    ("wave", "Wave", [("fx-wave", "5 px every 30 px, turned 20 degrees")]),
    ("colour-fringe", "Colour fringe", [("fx-fringe", "4 px apart along 25 degrees")]),
    ("dark-corners", "Dark corners", [("fx-vignette", "70 percent"), ("fx-vignette-tint", "tinted red")]),
    ("motion-blur", "Motion blur", [("fx-motionblur", "24 px both ways along 30 degrees"), ("fx-motionblur-trail", "all of it trailing behind")]),
    ("paper-tooth", "Paper tooth on a layer", [("fx-tooth-layer", "solid parts fill, the see-through triangle catches the peaks")]),
    ("stack-and-places", "A stack, a folder, one shape, a mask, a symbol", [("fx-stack", "less colour, then outline, then shadow"), ("fx-folder", "Soften and Shadow on a folder"), ("fx-shape", "effects on single shapes"), ("fx-mask-soft", "Soften on a mask layer"), ("fx-symbol", "effects, a blend and a clip inside a symbol")]),
]

def font(size, bold=False):
    for p in ("/usr/share/fonts/truetype/inter-zorin-os/Inter-%s.ttf" % ("Bold" if bold else "Medium"), "/usr/share/fonts/truetype/dejavu/DejaVuSans%s.ttf" % ("-Bold" if bold else "")):
        if os.path.exists(p):
            return ImageFont.truetype(p, size)
    return ImageFont.load_default()

BG, INK, MUTED, LINE = (26, 24, 38), (240, 238, 250), (160, 156, 184), (60, 56, 84)
K = 3
sheets = []
for key, title, cases in GROUPS:
    rows = []
    for name, note in cases:
        a = Image.open(os.path.join(gold, name + ".png")).convert("RGBA")
        b = Image.open(os.path.join(native_dir, name + ".png")).convert("RGBA")
        k = K if a.width <= 200 else 2
        a = a.resize((a.width * k, a.height * k), Image.NEAREST)
        b = b.resize((b.width * k, b.height * k), Image.NEAREST)
        rows.append((a, b, note))
    pad, head, cap = 16, 56, 28
    w = max(r[0].width + r[1].width for r in rows) + pad * 3
    h = head + sum(max(r[0].height, r[1].height) + cap + pad for r in rows) + pad
    sheet = Image.new("RGB", (w, h), BG)
    d = ImageDraw.Draw(sheet)
    d.text((pad, 14), title, font=font(24, True), fill=INK)
    y = head
    for a, b, note in rows:
        d.text((pad, y), "Electron", font=font(13, True), fill=MUTED)
        d.text((pad * 2 + a.width, y), "Native", font=font(13, True), fill=MUTED)
        d.text((pad + 80, y), note, font=font(13), fill=MUTED)
        y += cap - 6
        for im, x in ((a, pad), (b, pad * 2 + a.width)):
            sheet.paste(im.convert("RGB"), (x, y))
            d.rectangle([x - 1, y - 1, x + im.width, y + im.height], outline=LINE)
        y += max(a.height, b.height) + pad + 6
    sheet.save(os.path.join(out, "effect-%s-side-by-side.png" % key))
    sheets.append(sheet)

# One contact sheet: every effect's sheet, two to a row, scaled down.
cols = 2
cell_w = 720
thumbs = []
for s in sheets:
    r = cell_w / s.width
    thumbs.append(s.resize((cell_w, int(s.height * r)), Image.LANCZOS))
rows_n = (len(thumbs) + cols - 1) // cols
heights = [max(t.height for t in thumbs[i * cols:(i + 1) * cols]) for i in range(rows_n)]
contact = Image.new("RGB", (cols * cell_w + (cols + 1) * 10, sum(heights) + (rows_n + 1) * 10), BG)
y = 10
for i in range(rows_n):
    for j, t in enumerate(thumbs[i * cols:(i + 1) * cols]):
        contact.paste(t, (10 + j * (cell_w + 10), y))
    y += heights[i] + 10
contact.save(os.path.join(out, "effects-side-by-side-all.png"))
print("wrote", len(sheets) + 1, "pictures into", out)
