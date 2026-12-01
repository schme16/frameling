#!/usr/bin/env python3
"""Writes the example drawings (the 21 templates) as .frameling files, so the native help harness can open them.

  native/help-media/make-docs.py <outDir>
"""
import base64, gzip, io, json, os, sys, zipfile
from PIL import Image

root = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
out = sys.argv[1]
os.makedirs(out, exist_ok=True)
templates = json.load(gzip.open(os.path.join(root, "native/goldens/save/templates.json.gz")))


def write(name, doc, blobs):
    with zipfile.ZipFile(os.path.join(out, name + ".frameling"), "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("manifest.json", json.dumps({"format": "frameling", "version": 5, "app": "help-media", "created": "2026-12-01T00:00:00.000Z", "name": doc.get("name", name)}))
        z.writestr("doc.json", json.dumps(doc))
        for path, data in blobs.items():
            z.writestr(path, data)


def lift(doc):
    """Swaps each {"$bytes": ...} for a path inside the file."""
    blobs = {}
    for did, d in doc.get("drawings", {}).items():
        p = d.get("pixels")
        if isinstance(p, dict) and "$bytes" in p:
            path = f"pixels/{did}.png"
            raw = base64.b64decode(p["$bytes"])
            w, h = d.get("width", 0), d.get("height", 0)
            if w < 1 or h < 1 or len(raw) != w * h * 4:
                print("odd pixel drawing", did, w, h, len(raw))
                d["width"], d["height"] = max(w, 1), max(h, 1)
                raw = bytes(d["width"] * d["height"] * 4)
            img = Image.frombytes("RGBA", (d["width"], d["height"]), raw)
            buf = io.BytesIO()
            img.save(buf, "PNG")
            blobs[path] = buf.getvalue()
            d["pixels"] = path
    return blobs


for t in templates:
    doc = json.loads(json.dumps(t["doc"]))
    write(t["id"], doc, lift(doc))
print(len(templates), "drawings in", out)
