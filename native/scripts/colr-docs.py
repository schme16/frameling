#!/usr/bin/env python3
"""Two documents of colour text (COLR v0 and v1 test fonts) for the Electron | native pictures: colr-light.json and colr-dark.json."""
import json
import sys
from pathlib import Path


def text(i, t, font, size, x, y, color):
    return {"id": f"t{i}", "type": "text", "text": t, "font": font, "size": size, "weight": 400, "color": color, "align": "left", "lineHeight": 1.2, "letterSpacing": 0, "opacity": 1, "transform": {"x": x, "y": y, "scaleX": 1, "scaleY": 1, "rotation": 0, "skew": 0}}


def doc(bg):
    fg = "#1d1b26" if bg == "#ffffff" else "#e8eaf2"
    shapes = [
        text(0, "COLR v0 (layers of flat colour)", "Inter", 20, 16, 30, fg),
        text(1, "♢ ♢♢", "Emoji COLR", 96, 16, 150, fg),
        text(2, "COLR v1 (gradients and layers)", "Inter", 20, 16, 200, fg),
        text(3, "\U000F0100\U000F0101\U000F0102\U000F0103\U000F0200\U000F0201", "COLRv1 Static Test Glyphs", 60, 16, 290, fg),
    ]
    return {"format": "frameling", "version": 5, "id": "colr", "name": "colr", "width": 480, "height": 330, "fps": 12, "length": 1, "background": bg, "clips": [], "markers": [], "swatches": [],
            "layers": [{"id": "l", "name": "art", "kind": "vector", "visible": True, "locked": False, "opacity": 1, "cels": [{"id": "c", "start": 0, "length": 1, "drawingId": "d"}]}],
            "drawings": {"d": {"id": "d", "kind": "vector", "shapes": shapes}}}


out = Path(sys.argv[1])
out.mkdir(parents=True, exist_ok=True)
(out / "colr-light.json").write_text(json.dumps(doc("#ffffff")))
(out / "colr-dark.json").write_text(json.dumps(doc("#14151c")))
