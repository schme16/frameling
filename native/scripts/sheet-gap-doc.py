#!/usr/bin/env python3
"""Writes a small sprite sheet (three 16 pixel boards side by side, Hero, Enemy and Item, each with its own empty pixel layer) as a
.frameling file, the shape the "Sprites on a sheet" template makes. Usage: sheet-gap-doc.py out.frameling"""
import json, sys, zipfile

PS, N, W = 32, 16, 512
def board(i, name):
    layer = {"id": f"l{i}", "name": "Sprite", "kind": "pixel", "pixelSize": PS, "visible": True, "locked": False, "opacity": 1, "cels": []}
    return layer, {"width": W, "height": W, "background": None, "length": 4, "layers": [layer], "clips": [], "markers": []}, {"id": f"ab{i}", "name": name, "x": i * 563, "y": 0}

l0, c0, a0 = board(0, "Hero")
l1, c1, a1 = board(1, "Enemy")
l2, c2, a2 = board(2, "Item")
doc = {
    "format": "frameling", "version": 5, "lineage": True, "id": "d_sheet", "name": "Sprites", "width": W, "height": W, "fps": 12, "length": 4,
    "background": None, "animated": True, "layers": [l0], "drawings": {}, "clips": [], "markers": [], "swatches": [],
    "artboards": [a0, {**a1, "content": c1}, {**a2, "content": c2}], "activeArtboard": "ab0", "sprite": {"way": "sheet"},
}
with zipfile.ZipFile(sys.argv[1], "w") as z:
    z.writestr("manifest.json", json.dumps({"format": "frameling", "version": 5, "app": "sheet-gap", "created": "2026-12-01T00:00:00.000Z", "name": "Sprites"}))
    z.writestr("doc.json", json.dumps(doc))
