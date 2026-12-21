#!/usr/bin/env python3
"""Writes the example drawings (the 21 templates) as .frameling files, so the native help harness can open them.

  native/help-media/make-docs.py <outDir>
"""
import base64, gzip, io, json, os, subprocess, sys, zipfile
from PIL import Image

root = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
out = sys.argv[1]
os.makedirs(out, exist_ok=True)
templates = json.load(gzip.open(os.path.join(root, "native/data/templates/templates.json.gz")))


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

# The road set the tile neighbours picture is made on (Crossing open, its eight slots picked).
subprocess.check_call([sys.executable, os.path.join(root, "native/scripts/tile-slots-doc.py"), os.path.join(out, "tile-neighbours.frameling")])
subprocess.check_call([sys.executable, os.path.join(root, "native/scripts/tile-slots-doc.py"), os.path.join(out, "tile-neighbours-plain.frameling"), "--plain"])


# Pixel text kept as words, in a built-in pixel font and in other fonts, for the pixel text topic.
_texts = [
    {"id": "t1", "text": "Classic, the built-in\npixel font", "x": 12, "y": 10, "color": "#2b2d42", "style": {"font": "classic", "scale": 1}},
    {"id": "t2", "text": "Inter at 16 pixels", "x": 12, "y": 40, "color": "#d62828", "style": {"font": "Inter", "size": 16}},
    {"id": "t3", "text": "Nunito, bold", "x": 12, "y": 66, "color": "#1d7874", "style": {"font": "Nunito", "size": 18, "bold": True}},
    {"id": "t4", "text": "TINY LABEL", "x": 12, "y": 100, "color": "#7b2cbf", "style": {"font": "tiny", "scale": 2}},
    {"id": "t5", "text": "BIG", "x": 196, "y": 86, "color": "#f77f00", "style": {"font": "Inter", "size": 48, "bold": True}},
]
write("pixel-text", {"format": "frameling", "version": 5, "id": "dpixeltext", "name": "Pixel text", "width": 640, "height": 280, "fps": 12, "length": 1,
                     "background": "#fdf6e3", "layers": [{"id": "lpx", "name": "Words", "kind": "pixel", "pixelSize": 2, "visible": True, "locked": False,
                                                          "opacity": 1, "cels": [{"id": "c1", "start": 0, "drawingId": "p1", "length": 1}]}],
                     "drawings": {"p1": {"id": "p1", "kind": "pixel", "width": 0, "height": 0, "pixels": "", "texts": _texts}}}, {})


# Sample files for the import topics: an SVG with named groups and a layered OpenRaster picture.
open(os.path.join(out, "scene.svg"), "w").write("""<svg xmlns="http://www.w3.org/2000/svg" width="800" height="500" viewBox="0 0 800 500">
  <rect width="800" height="500" fill="#bfe3ff"/>
  <g id="Hills"><path d="M0 380 Q200 250 400 340 T800 320 V500 H0Z" fill="#6cc070" stroke="#2f6b3a" stroke-width="4"/></g>
  <g id="House"><rect x="300" y="250" width="200" height="140" fill="#ffb877" stroke="#7a4a1a" stroke-width="5"/><path d="M280 250 L400 150 L520 250Z" fill="#e85a6e" stroke="#7a2a3a" stroke-width="5"/><rect x="380" y="320" width="40" height="70" fill="#7a5ac8"/></g>
  <g id="Sun"><circle cx="680" cy="90" r="50" fill="#ffd84a" stroke="#d9a400" stroke-width="5"/></g>
  <g id="Tree"><rect x="120" y="290" width="24" height="90" fill="#8a5a2a"/><circle cx="132" cy="270" r="56" fill="#3f9f4a" stroke="#1f5f2a" stroke-width="4"/></g>
</svg>""")
from PIL import ImageDraw


def _png(draw):
    im = Image.new("RGBA", (400, 250), (0, 0, 0, 0))
    draw(ImageDraw.Draw(im))
    b = io.BytesIO()
    im.save(b, "PNG")
    return b.getvalue()


_layers = [("Background", lambda d: d.rectangle([0, 0, 399, 249], fill=(190, 227, 255, 255))),
           ("Ground", lambda d: d.rectangle([0, 190, 399, 249], fill=(108, 192, 112, 255))),
           ("Hero", lambda d: (d.ellipse([160, 70, 240, 150], fill=(255, 184, 119, 255), outline=(0, 0, 0, 255), width=4), d.rectangle([180, 150, 220, 210], fill=(122, 90, 200, 255)))),
           ("Shadow", lambda d: d.ellipse([150, 200, 250, 222], fill=(0, 0, 0, 90)))]
_stack = '<?xml version="1.0"?><image version="0.0.1" w="400" h="250"><stack>' + "".join(f'<layer name="{n}" src="data/{n}.png" x="0" y="0" opacity="1" visibility="visible"/>' for n, _ in reversed(_layers)) + "</stack></image>"
with zipfile.ZipFile(os.path.join(out, "layers.ora"), "w") as z:
    z.writestr("mimetype", "image/openraster", compress_type=zipfile.ZIP_STORED)
    z.writestr("stack.xml", _stack)
    for n, f in _layers:
        z.writestr(f"data/{n}.png", _png(f))
    z.writestr("mergedimage.png", _png(lambda d: [f(d) for _, f in _layers]))


# A picture with a few families of colour, for the "take the colours from a picture" topic: a sunset over water.
_sun = Image.new("RGB", (480, 300))
_d = ImageDraw.Draw(_sun)
for _y in range(180):
    _t = _y / 179
    _d.line([(0, _y), (479, _y)], fill=(int(40 + 215 * _t), int(30 + 140 * _t ** 1.5), int(110 - 50 * _t)))
_d.ellipse([190, 120, 290, 220], fill=(255, 222, 120))
_d.rectangle([0, 180, 479, 299], fill=(30, 60, 110))
for _y in range(184, 300, 9):
    _d.line([(240 - (_y - 180) // 2, _y), (240 + (_y - 180) // 2, _y)], fill=(255, 196, 110), width=3)
_d.polygon([(0, 180), (70, 120), (130, 180)], fill=(30, 22, 50))
_d.polygon([(330, 180), (400, 100), (479, 180)], fill=(26, 18, 44))
_sun.save(os.path.join(out, "sunset.png"))


# A voice-like sound for the sound topics: syllables of a rising and falling hum, so the waveform on the timeline has a shape.
import math, struct, wave
with wave.open(os.path.join(out, "voice.wav"), "wb") as w:
    w.setnchannels(1)
    w.setsampwidth(2)
    w.setframerate(22050)
    frames = bytearray()
    for i in range(int(22050 * 1.2)):
        t = i / 22050
        syl = max(0.0, math.sin(math.pi * ((t * 3.4) % 1.0))) ** 0.7 * (0.5 + 0.5 * math.sin(t * 1.3))
        f = 140 + 40 * math.sin(t * 5)
        v = syl * (math.sin(2 * math.pi * f * t) + 0.5 * math.sin(2 * math.pi * 2 * f * t) + 0.25 * math.sin(2 * math.pi * 3 * f * t)) / 1.75
        frames += struct.pack("<h", int(v * 22000))
    w.writeframes(bytes(frames))

# A finished pixel font, for the font maker's topic: `FL_FONT_OUT=<dir> cargo test -p fl-font` writes it again as letters.frameling.
import shutil
shutil.copy(os.path.join(os.path.dirname(os.path.abspath(__file__)), "docs", "my-font.frameling"), os.path.join(out, "my-font.frameling"))
