#!/usr/bin/env python3
"""Writes a small level with a tileset for the Electron | native pictures: four 16 pixel tiles (grass, dirt, animated water, brick with a
collision box), a tilemap layer at two pixels an art pixel with a bit of ground painted, and nothing else.

    native/scripts/tiles-doc.py <outFile.frameling>
"""
import io, json, sys, zipfile
from PIL import Image

W = H = 16

def tile(draw):
    im = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    px = im.load()
    for y in range(H):
        for x in range(W):
            px[x, y] = draw(x, y)
    b = io.BytesIO()
    im.save(b, "PNG")
    return b.getvalue()

def grass(x, y):
    if y < 5:
        return (92, 184, 76, 255) if (x + y * 3) % 5 else (64, 148, 56, 255)
    return (134, 98, 62, 255) if (x * 7 + y * 3) % 11 else (108, 76, 46, 255)

def dirt(x, y):
    return (134, 98, 62, 255) if (x * 7 + y * 3) % 11 else (108, 76, 46, 255)

def water(shift):
    def f(x, y):
        wave = (x + shift) % 8 < 4
        return (74, 140, 232, 255) if (y + (1 if wave else 0)) % 6 else (122, 176, 248, 255)
    return f

def brick(x, y):
    row = y // 4
    off = 8 if row % 2 else 0
    if y % 4 == 3 or (x + off) % 16 == 15:
        return (96, 88, 88, 255)
    return (196, 84, 70, 255)

pngs = {"t_grass": tile(grass), "t_dirt": tile(dirt), "t_water1": tile(water(0)), "t_water2": tile(water(4)), "t_brick": tile(brick)}
drawings = {k: {"id": k, "kind": "pixel", "width": W, "height": H, "pixels": f"pixels/{k}.png"} for k in pngs}
box = {"shapes": [{"kind": "box", "x": 0, "y": 0, "w": W, "h": H}]}
tiles = [
    {"key": 1, "name": "Grass", "frames": [{"drawingId": "t_grass", "duration": 1}], "collision": box},
    {"key": 2, "name": "Dirt", "frames": [{"drawingId": "t_dirt", "duration": 1}]},
    {"key": 3, "name": "Water", "frames": [{"drawingId": "t_water1", "duration": 6}, {"drawingId": "t_water2", "duration": 6}]},
    {"key": 4, "name": "Brick", "frames": [{"drawingId": "t_brick", "duration": 1}], "collision": box},
]
cols, rows = 10, 6
cells = [0] * (cols * rows)
for x in range(cols):
    cells[5 * cols + x] = 2
    cells[4 * cols + x] = 1 if x not in (4, 5, 6) else 3
cells[3 * cols + 8] = 4
cells[3 * cols + 9] = 4
cells[2 * cols + 9] = 4
drawings["m1"] = {"id": "m1", "kind": "tilemap", "columns": cols, "rows": rows, "cells": cells}
doc = {
    "format": "frameling", "version": 3, "lineage": True, "id": "d_tiles", "name": "Level", "width": 320, "height": 192, "fps": 12, "length": 12, "background": "#bfe6ff",
    "layers": [{"id": "ground", "name": "Ground", "kind": "tilemap", "pixelSize": 2, "visible": True, "locked": False, "opacity": 1, "cels": [{"id": "c1", "start": 0, "length": 12, "drawingId": "m1"}]}],
    "drawings": drawings, "clips": [], "markers": [], "swatches": [],
    "tileset": {"tileWidth": W, "tileHeight": H, "tiles": tiles, "nextKey": 5},
}
out = sys.argv[1]
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
    z.writestr("manifest.json", json.dumps({"format": "frameling", "version": 3, "app": "tiles-ab", "created": "2026-12-02T00:00:00.000Z", "name": "Level"}))
    z.writestr("doc.json", json.dumps(doc))
    for k, b in pngs.items():
        z.writestr(f"pixels/{k}.png", b)
