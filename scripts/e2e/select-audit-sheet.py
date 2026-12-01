#!/usr/bin/env python3
"""Builds the contact sheet of the select audit for one theme: every drop-down that scripts/e2e/select-audit.cjs shot, with
the closed and the open picture of the old build beside the new one, each row named.

  python3 scripts/e2e/select-audit-sheet.py <beforeDir> <afterDir> <theme> <out.png> [--columns 2]

<beforeDir> and <afterDir> are the output folders of the audit (each holds <theme>/places.json and the pictures)."""
import json
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

args = [a for a in sys.argv[1:] if not a.startswith('--')]
before_dir, after_dir, theme, out = Path(args[0]), Path(args[1]), args[2], Path(args[3])
columns = int(sys.argv[sys.argv.index('--columns') + 1]) if '--columns' in sys.argv else 2
BG = (24, 22, 30) if theme == 'dark' else (247, 242, 232)
FG = (235, 232, 240) if theme == 'dark' else (40, 36, 30)
LINE = (70, 66, 84) if theme == 'dark' else (200, 192, 176)
FONT = ImageFont.truetype('/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf', 13)
BOLD = ImageFont.truetype('/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf', 14)
CLOSED_W, OPEN_W, OPEN_H = 440, 330, 300


def load(path: Path, max_w: int, max_h: int):
    if not path.exists():
        return None
    im = Image.open(path).convert('RGB')
    k = min(max_w / im.width, max_h / im.height, 1.0)
    return im.resize((max(1, int(im.width * k)), max(1, int(im.height * k))), Image.LANCZOS) if k < 1 else im


def rows(theme_dir_a: Path, theme_dir_b: Path):
    a = json.loads((theme_dir_a / theme / 'places.json').read_text())
    b = {r['id']: r for r in json.loads((theme_dir_b / theme / 'places.json').read_text())}
    for r in a:
        o = b.get(r['id'])
        for s in r['selects']:
            ob = {x['n']: x for x in o['selects']} if o else {}
            yield r['id'], r['file'], s['n'], s['label'], s, ob.get(s['n'])


items = []
for pid, file, n, label, s_after, s_before in rows(after_dir, before_dir):
    cells = []
    for d, tag in ((before_dir, 'before'), (after_dir, 'after')):
        cells.append((tag, 'closed', load(d / theme / f'{pid}-{n}-closed.png', CLOSED_W, 80)))
    for d, tag in ((before_dir, 'before'), (after_dir, 'after')):
        cells.append((tag, 'open', load(d / theme / f'{pid}-{n}-open.png', OPEN_W, OPEN_H)))
    items.append((f'{pid}  #{n}  {label[:34]}', file, cells))

col_w = CLOSED_W * 2 + OPEN_W * 2 + 5 * 12
heights = []
for _, _, cells in items:
    top = max([c[2].height for c in cells[:2] if c[2]] + [20])
    bot = max([c[2].height for c in cells[2:] if c[2]] + [20])
    heights.append(34 + max(top, bot) + 12)
per_col = (len(items) + columns - 1) // columns
col_h = [sum(heights[i * per_col:(i + 1) * per_col]) for i in range(columns)]
W = col_w * columns + 24 * (columns + 1)
H = max(col_h) + 70
sheet = Image.new('RGB', (W, H), BG)
d = ImageDraw.Draw(sheet)
d.text((24, 16), f'Drop-down audit, {theme} theme: before (old list) | after (themed list). Closed on the left, open on the right.', font=BOLD, fill=FG)
for c in range(columns):
    x0 = 24 + c * (col_w + 24)
    y = 50
    for i in range(c * per_col, min(len(items), (c + 1) * per_col)):
        title, file, cells = items[i]
        d.line((x0, y, x0 + col_w, y), fill=LINE)
        d.text((x0, y + 6), title, font=BOLD, fill=FG)
        d.text((x0 + 520, y + 7), file, font=FONT, fill=LINE if theme == 'dark' else (130, 120, 100))
        x = x0
        for k, (tag, kind, im) in enumerate(cells):
            w = CLOSED_W if kind == 'closed' else OPEN_W
            d.text((x, y + 24), f'{tag} {kind}', font=FONT, fill=(150, 150, 170))
            if im:
                sheet.paste(im, (x, y + 40))
            else:
                d.text((x, y + 44), '(none)', font=FONT, fill=(200, 80, 80))
            x += w + 12
        y += heights[i]
out.parent.mkdir(parents=True, exist_ok=True)
sheet.save(out, optimize=True)
print(f'{out}: {len(items)} drop-downs, {sheet.width}x{sheet.height}')
