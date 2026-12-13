#!/usr/bin/env python3
"""Writes a small sprite sheet with slices for the dock surveys: one pixel layer, three slices (one with 9-patch borders and a pivot, one
that changes between frames), so the Slices panel has its busy state to show.

    native/scripts/slices-doc.py <outFile.frameling>
"""
import io, json, sys, zipfile
from PIL import Image

W, H = 128, 64
im = Image.new("RGBA", (W, H), (0, 0, 0, 0))
px = im.load()
for y in range(H):
    for x in range(W):
        px[x, y] = (120 + x, 90 + y * 2, 200 - x, 255) if (x // 8 + y // 8) % 2 else (60, 70, 110, 255)
b = io.BytesIO()
im.save(b, "PNG")
slices = [
    {"id": "sl1", "name": "Button", "color": "#ff5d73", "x": 2, "y": 2, "w": 40, "h": 24, "center": {"x": 8, "y": 8, "w": 24, "h": 8}, "pivot": {"x": 20, "y": 12}},
    {"id": "sl2", "name": "Walk cycle", "color": "#35c2d6", "x": 50, "y": 4, "w": 24, "h": 32,
     "keys": [{"frame": 0, "x": 50, "y": 4, "w": 24, "h": 32}, {"frame": 6, "x": 80, "y": 4, "w": 24, "h": 32}]},
    {"id": "sl3", "name": "Heart icon", "color": "#7bd36b", "x": 10, "y": 36, "w": 16, "h": 16},
]
doc = {
    "format": "frameling", "version": 5, "lineage": True, "id": "d_slices", "name": "Sheet", "width": W, "height": H, "fps": 12, "length": 12, "background": "#ffffff",
    "layers": [{"id": "px", "name": "Sheet", "kind": "pixel", "pixelSize": 1, "visible": True, "locked": False, "opacity": 1, "slices": slices,
                "cels": [{"id": "c1", "start": 0, "length": 12, "drawingId": "dpx"}]}],
    "drawings": {"dpx": {"id": "dpx", "kind": "pixel", "width": W, "height": H, "pixels": "pixels/dpx.png"}},
    "clips": [], "markers": [], "swatches": [],
}
with zipfile.ZipFile(sys.argv[1], "w", zipfile.ZIP_DEFLATED) as z:
    z.writestr("manifest.json", json.dumps({"format": "frameling", "version": 5, "app": "slices-doc", "created": "2026-12-14T00:00:00.000Z", "name": "Sheet"}))
    z.writestr("doc.json", json.dumps(doc))
    z.writestr("pixels/dpx.png", b.getvalue())
