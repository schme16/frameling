#!/usr/bin/env python3
"""What the third pixel pass brought in, Electron beside native (Electron left, native right), both themes: Turn into pixels, the picture tip
editor opened on a picture file, and a stroke of the Battlements edged brush.

    python3 scripts/native/pixel-rest-3-ab.py [outDir] [name,name]

Each picture is a 1400 x 900 window, cosy look, the same drawing open in both apps. It runs on hidden X displays of its own (never the desktop).
Needs `npm run build` (Electron reads dist/), `cargo build -p fl-app` in native/, and Python with PIL.
"""
import io, json, os, subprocess, sys, tempfile, zipfile
from PIL import Image, ImageDraw, ImageFont

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
NATIVE = os.path.join(ROOT, 'native')
OUT = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(ROOT, 'brand', 'ab', 'native-pixel-rest-3')
ONLY = set(sys.argv[2].split(',')) if len(sys.argv) > 2 else None
DOCS = os.path.join(NATIVE, 'goldens', 'render', 'docs')
STARTERS = os.path.join(NATIVE, 'goldens', 'commands2', 'starters.json')
W, H = 1400, 900
XVFB = ['xvfb-run', '-a', '-s', f'-screen 0 {W}x{H}x24']
WHOLE = (0, 0, 1400, 900)
MIDDLE = (200, 40, 1200, 860)


def flat(points):
    return [{'x': round(x, 3), 'y': round(y, 3)} for x, y in points]


def vector_doc(work, name, shapes, w=160, h=120):
    doc = {
        'format': 'frameling', 'version': 5, 'lineage': True, 'id': 'd3', 'name': name, 'width': w, 'height': h, 'fps': 12, 'length': 1, 'background': '#fffaf0',
        'layers': [{'id': 'lv', 'name': 'Shapes', 'kind': 'vector', 'visible': True, 'locked': False, 'opacity': 1, 'cels': [{'id': 'cv', 'start': 0, 'length': 1, 'drawingId': 'dv'}]}],
        'drawings': {'dv': {'id': 'dv', 'kind': 'vector', 'shapes': shapes}}, 'clips': [], 'markers': [],
        'swatches': [{'id': 's1', 'name': 'Ink', 'color': '#1d1b26'}],
    }
    path = os.path.join(work, f'{name}.frameling')
    with zipfile.ZipFile(path, 'w', zipfile.ZIP_DEFLATED) as z:
        z.writestr('manifest.json', json.dumps({'format': 'frameling', 'version': 5, 'app': 'pixel-rest-3', 'created': '2026-12-02T00:00:00.000Z', 'name': name}))
        z.writestr('doc.json', json.dumps(doc))
    return path


def convert_doc(work):
    import math
    circle = [(60 + 22 * math.cos(i / 24 * 2 * math.pi), 56 + 22 * math.sin(i / 24 * 2 * math.pi)) for i in range(24)]
    hexa = [(118 + 20 * math.cos(i / 6 * 2 * math.pi), 70 + 20 * math.sin(i / 6 * 2 * math.pi)) for i in range(6)]
    fills = [
        ('a', [(14, 18), (74, 18), (74, 98), (14, 98)], '#5ab8ff'),
        ('b', circle, '#ff6f91'),
        ('c', hexa, '#ffc94a'),
        ('d', [(96, 22), (140, 22), (118, 50)], '#4fd1a5'),
    ]
    shapes = [{'id': i, 'type': 'fill', 'paths': [{'closed': True, 'points': flat(p)}], 'color': c, 'opacity': 1} for i, p, c in fills]
    return vector_doc(work, 'convert-shapes', shapes)


def edged_doc(work):
    battlements = next(s for s in json.load(open(STARTERS))['starters'] if s['id'] == 'starter:battlements')['brush']
    # Round the whole way: a rectangle with rounded corners, a point every few pixels, so the pieces follow the line.
    import math
    x0, y0, x1, y1, r = 34, 40, 166, 140, 22
    pts = []
    for i in range(0, 41):
        pts.append((x0 + r + (x1 - x0 - 2 * r) * i / 40, y0))
    for a in range(0, 10):
        t = -math.pi / 2 + a / 9 * math.pi / 2
        pts.append((x1 - r + r * math.cos(t), y0 + r + r * math.sin(t)))
    for i in range(1, 30):
        pts.append((x1, y0 + r + (y1 - y0 - 2 * r) * i / 30))
    for a in range(0, 10):
        t = a / 9 * math.pi / 2
        pts.append((x1 - r + r * math.cos(t), y1 - r + r * math.sin(t)))
    for i in range(1, 40):
        pts.append((x1 - r - (x1 - x0 - 2 * r) * i / 40, y1))
    stroke = {'id': 'st', 'type': 'stroke', 'points': [{'x': x, 'y': y, 'p': 0.5} for x, y in pts], 'brush': battlements, 'color': '#7a5a3a', 'opacity': 1}
    return vector_doc(work, 'edged-stroke', [stroke], 200, 180)


def tip_picture(work):
    """A one-colour leaf with soft edges, so the editor opens on it without asking anything."""
    im = Image.new('RGBA', (96, 96), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    d.ellipse((14, 26, 82, 70), fill=(46, 140, 80, 255))
    d.line((8, 78, 50, 48), fill=(46, 140, 80, 255), width=5)
    d.polygon([(70, 14), (88, 22), (80, 34)], fill=(46, 140, 80, 255))
    im = im.resize((32, 32), Image.LANCZOS)
    # One flat colour with soft edges, so the editor opens without asking about colours.
    px = im.load()
    for y in range(32):
        for x in range(32):
            a = px[x, y][3]
            px[x, y] = (46, 140, 80, a if a > 40 else 0)
    path = os.path.join(work, 'leaf.png')
    im.save(path)
    return path


PIXEL_LAYER = "(() => { const s = __frameling.store(); const d = s.get().doc; const l = d.layers.find((x) => x.kind === 'pixel'); if (l) s.setUi({ activeLayerId: l.id, frame: 0 }); return true; })()"
VECTOR_LAYER = "(() => { const s = __frameling.store(); const d = s.get().doc; const l = d.layers.find((x) => x.kind === 'vector'); if (l) s.setUi({ activeLayerId: l.id, frame: 0 }); return true; })()"

# name, drawing, what Electron does ({png} is the picture's bytes), native's extra flags, the note, the crop of the window
SHOTS = [
    ('convert-to-pixels', '@convert', VECTOR_LAYER + "; __frameling.run('convert.toPixels'); true", ['--run', 'convert.toPixels'],
     'Turn into pixels on a drawing of four shapes: what you lose, where it goes, how many frames, the pixel size and edges, and this frame before and after.', WHOLE),
    ('picture-tip-editor', 'pixel-size-4.frameling', PIXEL_LAYER + "; (async () => { await window.__framelingDab.editorFromBytes({png}); return true; })()", ['--run', 'pixelbrush.picture.file'],
     'The picture tip editor opened on a leaf picture file: the grid to paint on, the tools, the live dab and stroke, flips and turns, and start from a picture or the selection.', WHOLE),
    ('edged-brush-stroke', '@edged', VECTOR_LAYER, [],
     'A stroke of the Battlements edged brush round a rectangle: the sides repeat along each line, with a start, an end and a corner at each turn.', MIDDLE),
]


def docpath(work, doc):
    return {'@convert': convert_doc, '@edged': edged_doc}[doc](work) if doc.startswith('@') else os.path.join(DOCS, doc)


def shoot_electron(work, theme, png):
    variants = []
    for name, doc, js, _flags, _note, _crop in SHOTS:
        if ONLY and name not in ONLY:
            continue
        steps = [
            {'eval': f"__framelingIo.openPath({json.dumps(docpath(work, doc))})"}, {'wait': 1500},
            {'eval': "__frameling.dock.resetLayout(); true"}, {'wait': 400},
            {'eval': js.replace('{png}', json.dumps(list(open(png, 'rb').read())))}, {'wait': 1500},
        ]
        f = os.path.join(work, f'e-{name}.json')
        json.dump(steps, open(f, 'w'))
        variants.append(f'e-{name}-{theme}:cosy:{theme}:{f}')
    env = dict(os.environ, SHOT_SHOW='1', SHOT_W=str(W), SHOT_H=str(H))
    r = subprocess.run(XVFB + ['npx', 'electron', 'scripts/shoot.cjs', work] + variants, cwd=ROOT, env=env, capture_output=True, text=True, timeout=900)
    if r.returncode:
        print(r.stdout[-600:], r.stderr[-600:])


def shoot_native(work, theme, png):
    auto = os.path.join(work, 'auto')
    os.makedirs(auto, exist_ok=True)
    open(os.path.join(auto, 'pick-picture.txt'), 'w').write(png)
    for name, doc, _js, flags, _note, _crop in SHOTS:
        if ONLY and name not in ONLY:
            continue
        out = os.path.join(work, f'n-{name}-{theme}.png')
        env = dict(os.environ, FRAMELING_AUTOMATION_DIR=auto)
        subprocess.run(XVFB + [os.path.join(NATIVE, 'target', 'debug', 'frameling'), docpath(work, doc), '--shot', out, '--size', f'{W}x{H}', '--theme', theme] + flags, cwd=NATIVE, env=env, capture_output=True, text=True, timeout=240)


def compose(work, theme):
    fp = '/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf'
    font = ImageFont.truetype(fp, 15) if os.path.exists(fp) else ImageFont.load_default()
    notes = []
    for name, _doc, _js, _flags, note, crop in SHOTS:
        if ONLY and name not in ONLY:
            continue
        e, n = os.path.join(work, f'e-{name}-{theme}.png'), os.path.join(work, f'n-{name}-{theme}.png')
        if not (os.path.exists(e) and os.path.exists(n)):
            print('missing', e if not os.path.exists(e) else n)
            continue
        a, b = Image.open(e).convert('RGB').crop(crop), Image.open(n).convert('RGB').crop(crop)
        gap, head = 12, 28
        out = Image.new('RGB', (a.width + b.width + gap, a.height + head), (128, 128, 128))
        d = ImageDraw.Draw(out)
        d.text((8, 5), 'Electron', fill=(255, 255, 255), font=font)
        d.text((a.width + gap + 8, 5), 'Native', fill=(255, 255, 255), font=font)
        out.paste(a, (0, head))
        out.paste(b, (a.width + gap, head))
        fn = f'{name}-{theme}.png'
        out.save(os.path.join(OUT, fn))
        notes.append(f'{fn}: {note}')
    return notes


def main():
    os.makedirs(OUT, exist_ok=True)
    notes = []
    for theme in ('dark', 'light'):
        with tempfile.TemporaryDirectory() as work:
            png = tip_picture(work)
            shoot_electron(work, theme, png)
            shoot_native(work, theme, png)
            notes += compose(work, theme)
    open(os.path.join(OUT, 'notes.txt'), 'w').write('Electron on the left, native on the right, a 1400 x 900 window, cosy look.\n\n' + '\n'.join(notes) + '\n')
    print('\n'.join(notes))


if __name__ == '__main__':
    main()
