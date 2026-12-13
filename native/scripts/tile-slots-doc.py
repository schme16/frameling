#!/usr/bin/env python3
"""Writes the little road set the tile neighbours pictures are made on: four 24 pixel tiles on four artboards (Grass with a tree, Road across,
Road down, Crossing), Crossing open, with its eight neighbour slots already picked so the roads run into each other, as a .frameling file.

    native/scripts/tile-slots-doc.py <outFile.frameling> [--plain]

--plain leaves out the picks (every slot repeats Crossing), for the "before" picture.
"""
import io, json, sys, zipfile
from PIL import Image

N = 24      # art pixels a side
SIZE = 8    # stage units an art pixel
STAGE = N * SIZE

GRASS = [(120, 196, 96, 255), (104, 180, 84, 255)]
ROAD = (108, 112, 128, 255)
EDGE = (84, 88, 104, 255)
LINE = (246, 214, 98, 255)
TRUNK = (122, 84, 52, 255)
LEAF = [(52, 140, 72, 255), (70, 164, 86, 255)]


def grass_px(x, y):
    return GRASS[(x * 5 + y * 3) % 7 == 0]


def tree(px):
    # Only on the grass tile, up in the left half, so a flip is easy to see.
    for dy in range(3):
        for dx in range(5):
            if abs(dx - 2) + abs(dy - 1) < 3:
                px[3 + dx, 3 + dy] = LEAF[(dx + dy) % 2]
    px[5, 6] = TRUNK
    px[5, 7] = TRUNK


def road(across, down):
    lo, hi = 9, 14  # the road's rows or columns
    im = Image.new("RGBA", (N, N))
    px = im.load()
    for y in range(N):
        for x in range(N):
            px[x, y] = grass_px(x, y)
    for y in range(N):
        for x in range(N):
            in_row = lo <= y <= hi and across
            in_col = lo <= x <= hi and down
            if in_row or in_col:
                edge = (across and y in (lo, hi) and not (down and lo < x < hi)) or (down and x in (lo, hi) and not (across and lo < y < hi))
                px[x, y] = EDGE if edge else ROAD
                mid = (across and y in (11, 12) and not (down and 8 < x < 15) and x % 6 < 3 and y == 12) or (down and x in (11, 12) and not (across and 8 < y < 15) and y % 6 < 3 and x == 12)
                if mid:
                    px[x, y] = LINE
    return im


def grass_tile():
    im = Image.new("RGBA", (N, N))
    px = im.load()
    for y in range(N):
        for x in range(N):
            px[x, y] = grass_px(x, y)
    tree(px)
    return im


def png(im):
    b = io.BytesIO()
    im.save(b, "PNG")
    return b.getvalue()


tiles = [("grass", "Grass", grass_tile()), ("across", "Road across", road(True, False)), ("down", "Road down", road(False, True)), ("cross", "Crossing", road(True, True))]
drawings = {f"p_{k}": {"id": f"p_{k}", "kind": "pixel", "width": N, "height": N, "pixels": f"pixels/p_{k}.png"} for k, _, _ in tiles}
pngs = {f"p_{k}": png(im) for k, _, im in tiles}


def layer(k):
    return {"id": f"l_{k}", "name": "Tile", "kind": "pixel", "pixelSize": SIZE, "visible": True, "locked": False, "opacity": 1, "cels": [{"id": f"c_{k}", "start": 0, "length": 1, "drawingId": f"p_{k}"}]}


def content(k):
    return {"width": STAGE, "height": STAGE, "background": "#ffffff", "length": 1, "layers": [layer(k)], "clips": [], "markers": []}


# Crossing (open) first, at the origin; the others are well to the right, out of the nine tiles round it.
boards = []
for i, (k, name, _) in enumerate(sorted(tiles, key=lambda t: t[0] != "cross")):
    b = {"id": f"ab_{k}", "name": name, "x": 0 if i == 0 else 4 * STAGE + i * (STAGE + 32), "y": 0}
    if k != "cross":
        b["content"] = content(k)
    boards.append(b)

doc = {
    "format": "frameling", "version": 3, "lineage": True, "id": "d_roads", "name": "Roads", "width": STAGE, "height": STAGE, "fps": 12, "length": 1, "background": "#ffffff",
    "layers": [layer("cross")], "drawings": drawings, "clips": [], "markers": [], "swatches": [],
    "artboards": boards, "activeArtboard": "ab_cross",
}
if "--plain" not in sys.argv:
    doc["tileSlots"] = {"ab_cross": {
        "1": {"board": "ab_grass"}, "2": {"board": "ab_down"}, "3": {"board": "ab_grass", "flipX": True},
        "4": {"board": "ab_across"}, "6": {"board": "ab_across", "flipX": True},
        "7": {"board": "ab_grass", "flipY": True}, "8": {"board": "ab_down", "flipY": True}, "9": {"board": "ab_grass", "flipX": True, "flipY": True},
    }}
out = sys.argv[1]
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
    z.writestr("manifest.json", json.dumps({"format": "frameling", "version": 3, "app": "tile-slots", "created": "2026-12-14T00:00:00.000Z", "name": "Roads"}))
    z.writestr("doc.json", json.dumps(doc))
    for k, b in pngs.items():
        z.writestr(f"pixels/{k}.png", b)
