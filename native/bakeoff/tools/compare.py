#!/usr/bin/env python3
"""Builds the comparison pictures and the difference table.
Reads out/quality-<engine>/<engine>/<scene>.png and out/canvas2d/<scene>.png, writes PNGs into brand/ab/engine-bakeoff/."""
import json, os, sys
import numpy as np
from PIL import Image, ImageDraw, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, '..', 'out')
DEST = os.path.abspath(os.path.join(HERE, '..', '..', '..', 'brand', 'ab', 'engine-bakeoff'))
FONT = ImageFont.truetype('/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf', 13) if os.path.exists('/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf') else ImageFont.load_default()
BOLD = ImageFont.truetype('/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf', 15) if os.path.exists('/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf') else FONT

ENGINES = ['tiny-skia', 'vello_cpu', 'vello', 'vello-msaa16', 'vello_hybrid', 'skia-cpu', 'skia-ganesh', 'skia-ganesh-msaa4', 'skia-graphite', 'femtovg', 'cairo', 'truth-8x']
SHOW = {  # which engines go in each picture (always Canvas2D first)
    'default': ['tiny-skia', 'vello_cpu', 'vello', 'vello_hybrid', 'skia-graphite', 'femtovg', 'cairo'],
}

def path_for(engine, scene):
    if engine == 'canvas2d':
        return os.path.join(OUT, 'canvas2d', scene + '.png')
    return os.path.join(OUT, f'quality-{engine}', engine, scene + '.png')

def load(engine, scene):
    p = path_for(engine, scene)
    if engine == 'tiny-skia-linearlight': p = os.path.join(OUT, 'quality-tiny-skia-linear', engine, scene + '.png')
    if engine == 'skia-cpu-f16-linear': p = os.path.join(OUT, 'quality-skia-cpu-f16', engine, scene + '.png')
    if not os.path.exists(p):
        return None
    return Image.open(p).convert('RGB')

def diff_stats(a, b):
    if a is None or b is None or a.size != b.size:
        return None
    x = np.asarray(a, dtype=np.int16); y = np.asarray(b, dtype=np.int16)
    d = np.abs(x - y).max(axis=2)
    return {'mae': float(np.abs(x - y).mean()), 'over8': float((d > 8).mean() * 100), 'max': int(d.max())}

def tile(img, rect, zoom, enhance=False):
    x, y, w, h = rect
    c = img.crop((x, y, x + w, y + h))
    if enhance:  # stretch the contrast so banding shows
        a = np.asarray(c, dtype=np.float32)
        lo, hi = a.min(), a.max()
        a = (a - lo) / max(hi - lo, 1) * 255
        c = Image.fromarray(a.astype(np.uint8))
    return c.resize((w * zoom, h * zoom), Image.NEAREST)

def sheet(title, note, items, cols, name):
    """items: list of (caption, PIL image or None)"""
    tw = max(i.size[0] for _, i in items if i is not None)
    th = max(i.size[1] for _, i in items if i is not None)
    pad, cap = 10, 38
    rows = (len(items) + cols - 1) // cols
    W = cols * (tw + pad) + pad
    H = 64 + rows * (th + cap + pad) + pad
    im = Image.new('RGB', (W, H), (28, 30, 36))
    d = ImageDraw.Draw(im)
    d.text((pad, 8), title, fill=(255, 255, 255), font=BOLD)
    d.text((pad, 30), note, fill=(190, 195, 205), font=FONT)
    for k, (cp, t) in enumerate(items):
        cx = pad + (k % cols) * (tw + pad)
        cy = 64 + (k // cols) * (th + cap + pad)
        if t is not None:
            im.paste(t, (cx, cy))
        else:
            d.rectangle((cx, cy, cx + tw, cy + th), outline=(120, 60, 60))
            d.text((cx + 8, cy + 8), 'did not draw', fill=(220, 120, 120), font=FONT)
        for j, line in enumerate(cp.split('\n')):
            d.text((cx, cy + th + 4 + j * 15), line, fill=(235, 238, 245) if j == 0 else (170, 178, 190), font=FONT)
    os.makedirs(DEST, exist_ok=True)
    im.save(os.path.join(DEST, name + '.png'))
    print('wrote', name)

# (file name, scene, crop rect, zoom, title, what to look at, enhance)
CROPS = [
    ('seams-grid', 'seams', (10, 10, 96, 62), 5, 'Seams: cells sharing an edge', 'Pale lines across the dark blue are seams: the shared edge was blended twice (conflation). Clean = solid blue.', False),
    ('seams-diagonal', 'seams', (12, 168, 76, 70), 5, 'Seams: a square cut along its diagonal', 'The same, along a slanted edge.', False),
    ('seams-fan', 'seams', (320, 150, 100, 100), 4, 'Seams: a fan of wedges meeting at a point', 'Pale spokes are seams.', False),
    ('freehand-overlap', 'freehand', (90, 90, 110, 80), 5, 'Overlapping translucent freehand strokes', 'Edge smoothing and how colours build up where strokes cross.', False),
    ('hairlines-strokes', 'hairlines', (8, 8, 130, 112), 4, 'Hairlines: stroke widths 0.1 to 2 px', 'Top row is 0.1 px. Lines should fade in evenly, not vanish or jump.', False),
    ('hairlines-thin-quads', 'hairlines', (8, 136, 110, 96), 4, 'Hairlines: thin filled quads, tilted', 'How sub-pixel slivers of fill behave.', False),
    ('precision-zoom64', 'precision', (0, 0, 240, 240), 2, 'Precision: a thin ring and curve at 64x zoom', 'The ring should be a smooth circle, not a polygon.', False),
    ('precision-far', 'precision', (250, 15, 232, 175), 3, 'Precision: the same shape 1e5, 1e6 and 1e7 from the origin', 'Wobble or jagged edges mean single-precision maths ran out of digits.', False),
    ('gradients-banding', 'gradients', (0, 0, 240, 80), 3, 'Gradients: banding (contrast stretched 8x to make it visible)', 'Smooth is good. Visible steps are banding; fine noise is dithering.', True),
    ('gradients-fade', 'gradients', (0, 155, 480, 50), 2, 'Gradients: fading to transparent', 'Left half fades red to nothing; right half white to nothing, over navy.', False),
    ('gradients-all', 'gradients', (0, 0, 480, 300), 1, 'Gradients: the whole scene', '', False),
    ('blends-nonseparable', 'blends', (0, 270, 480, 90), 1, 'Blend modes: hue, saturation, colour, luminosity', 'The four non-separable modes (bottom row of the 16).', False),
    ('blends-all', 'blends', (0, 0, 480, 360), 1, 'All 16 blend modes', '', False),
    ('compose-ops', 'compose', (0, 0, 360, 200), 1, 'Compositing: destination-out, destination-in, source-atop, destination-over, xor, lighter', '', False),
    ('layers-nested', 'layers', (0, 0, 360, 300), 1, 'Nested layers with opacity and blend', '', False),
    ('fillrules', 'fillrules', (0, 0, 410, 200), 1, 'Nonzero and even-odd fills with holes', '', False),
    ('images-all', 'images', (0, 0, 480, 330), 1, 'Images: 8x pixel art, smooth, rotated, shrunk', '', False),
    ('images-zoneplate', 'images', (290, 10, 130, 130), 3, 'Images: a fine pattern shrunk 4x', 'Rings that were not in the picture are aliasing. A good shrink is a smooth grey.', False),
    ('images-sprite-nearest', 'images', (10, 10, 130, 130), 3, 'Images: a 16 px sprite at 8x, nearest neighbour', 'Hard square pixels, no blur, no half-pixel shifts.', False),
    ('mesh-warp', 'mesh', (14, 24, 280, 270), 1, 'Mesh warp (drawMeshed)', '', False),
    ('mesh-seams-3x', 'mesh', (270, 30, 240, 200), 2, 'Mesh warp at 3x zoom', 'Pale lines between triangles are seams.', False),
    ('colour-linear-light-strokes', 'freehand', (60, 60, 160, 120), 3, 'Colour: blending in linear light (right two) against today (left)', 'Same strokes, same colours. Skia in half-float linear light (bottom) is lighter and softer where strokes overlap. tiny-skia\'s colourspace option (right) goes neon, which looks like a bug rather than a style.', False),
    ('colour-linear-light-blends', 'blends', (0, 0, 480, 360), 1, 'Colour: blend modes in linear light against today', 'The 16 blend modes. Linear light changes every mode, so a port that chose it would look different from every file saved so far.', False),
    ('colour-linear-light-gradients', 'gradients', (0, 80, 480, 120), 2, 'Colour: gradients in linear light against today', 'A sky ramp, the rainbow and the fade to transparent.', False),
    ('clip-edges', 'clipping', (20, 15, 70, 70), 6, 'Clipping: edge of a round clip', 'Smooth edge versus stair steps.', False),
    ('clip-all', 'clipping', (0, 0, 400, 300), 1, 'Clipping: circle, star, nested, translucent layer, image', '', False),
]

def main():
    only = sys.argv[1:]
    table = {}
    for (name, scene, rect, zoom, title, note, enh) in CROPS:
        if only and name not in only:
            continue
        engines = ['canvas2d'] + SHOW['default']
        if scene == 'seams':
            engines = ['canvas2d', 'tiny-skia', 'vello', 'vello-msaa16', 'skia-cpu', 'skia-ganesh', 'skia-ganesh-msaa4', 'skia-graphite', 'femtovg', 'cairo', 'truth-8x']
        if name.startswith('colour-linear'):
            engines = ['canvas2d', 'tiny-skia', 'tiny-skia-linearlight', 'skia-cpu-f16-linear']
        elif scene == 'gradients':
            engines = ['canvas2d', 'tiny-skia', 'vello_cpu', 'vello', 'skia-cpu', 'skia-graphite', 'femtovg', 'cairo']
        items = []
        ref = load('canvas2d', scene)
        for e in engines:
            im = load(e, scene)
            cap = 'Canvas2D (today)' if e == 'canvas2d' else e
            if im is not None:
                s = diff_stats(ref, im) if e != 'canvas2d' else None
                if s:
                    cap += f"\nmean diff {s['mae']:.2f}/255, {s['over8']:.1f}% px off by >8"
                    table.setdefault(scene, {})[e] = s
            items.append((cap, tile(im, rect, zoom, enh) if im is not None else None))
        cols = 4 if items and (rect[2] * zoom) < 400 else (3 if rect[2] * zoom < 700 else 2)
        sheet(title, note, items, cols, name)
    if not only:
        with open(os.path.join(OUT, 'diff-table.json'), 'w') as f:
            json.dump(table, f, indent=1)

main()
