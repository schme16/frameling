#!/usr/bin/env python3
"""What the pixel gaps pass brought in, Electron beside native (Electron left, native right), both themes: a brush made from picked shapes, and
the Turn into pixels window with its exact size box.

    python3 scripts/native/pixel-gaps-ab.py [outDir] [name,name]

Each picture is a 1400 x 900 window, cosy look, the same drawing open in both apps. It runs on hidden X displays of its own (never the desktop).
Needs `npm run build` (Electron reads dist/), `cargo build -p fl-app` in native/, and Python with PIL.
"""
import json, math, os, subprocess, sys, tempfile, zipfile
from PIL import Image, ImageDraw, ImageFont

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
NATIVE = os.path.join(ROOT, 'native')
OUT = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(ROOT, 'brand', 'ab', 'native-pixel-gaps')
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
        z.writestr('manifest.json', json.dumps({'format': 'frameling', 'version': 5, 'app': 'pixel-gaps', 'created': '2026-12-02T00:00:00.000Z', 'name': name}))
        z.writestr('doc.json', json.dumps(doc))
    return path


def convert_doc(work):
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


def clover_doc(work):
    """Four round leaves and a stalk: picked together they make one clover stamp."""
    fills = []
    for i, (cx, cy) in enumerate([(70, 40), (96, 40), (70, 66), (96, 66)]):
        fills.append((f'l{i}', [(cx + 14 * math.cos(k / 20 * 2 * math.pi), cy + 14 * math.sin(k / 20 * 2 * math.pi)) for k in range(20)], '#3aa86a'))
    fills.append(('stalk', [(81, 70), (85, 70), (87, 104), (79, 104)], '#2b7a4b'))
    shapes = [{'id': i, 'type': 'fill', 'paths': [{'closed': True, 'points': flat(p)}], 'color': c, 'opacity': 1} for i, p, c in fills]
    return vector_doc(work, 'clover', shapes, 180, 130)


VECTOR_LAYER = "(() => { const s = __frameling.store(); const d = s.get().doc; const l = d.layers.find((x) => x.kind === 'vector'); if (l) s.setUi({ activeLayerId: l.id, frame: 0 }); return true; })()"
PICK_ALL = "(() => { const s = __frameling.store(); const d = s.get().doc; const l = d.layers.find((x) => x.kind === 'vector'); const dr = d.drawings[l.cels[0].drawingId]; s.setUi({ activeLayerId: l.id, frame: 0, tool: 'select', selection: dr.shapes.map((x) => x.id) }); return true; })()"

# name, drawing, what Electron does, native's extra flags, the note, the crop of the window
SHOTS = [
    ('brush-from-shapes', '@clover', PICK_ALL + "; __frameling.run('brush.fromSelection'); true", ['--run', 'tools.select', '--run', 'select.all@1', '--run', 'brush.fromSelection@4'],
     'A brush made from the five shapes picked on a drawing layer: the options show the new stamp brush, sized like the drawing, with Undo in the toast.', WHOLE),
    ('convert-window', '@convert', VECTOR_LAYER + "; __frameling.run('convert.toPixels'); true", ['--run', 'convert.toPixels'],
     'Turn into pixels on a drawing of four shapes. The pixel size has its exact number in a box beside the usual sizes, as in Electron.', WHOLE),
]


def docpath(work, doc):
    return {'@convert': convert_doc, '@clover': clover_doc}[doc](work)


def shoot_electron(work, theme):
    variants = []
    for name, doc, js, _flags, _note, _crop in SHOTS:
        if ONLY and name not in ONLY:
            continue
        steps = [
            {'eval': f"__framelingIo.openPath({json.dumps(docpath(work, doc))})"}, {'wait': 1500},
            {'eval': "__frameling.dock.resetLayout(); true"}, {'wait': 400},
            {'eval': js}, {'wait': 1500},
        ]
        f = os.path.join(work, f'e-{name}.json')
        json.dump(steps, open(f, 'w'))
        variants.append(f'e-{name}-{theme}:cosy:{theme}:{f}')
    env = dict(os.environ, SHOT_SHOW='1', SHOT_W=str(W), SHOT_H=str(H))
    r = subprocess.run(XVFB + ['npx', 'electron', 'scripts/shoot.cjs', work] + variants, cwd=ROOT, env=env, capture_output=True, text=True, timeout=900)
    if r.returncode:
        print(r.stdout[-600:], r.stderr[-600:])


def shoot_native(work, theme):
    for name, doc, _js, flags, _note, _crop in SHOTS:
        if ONLY and name not in ONLY:
            continue
        out = os.path.join(work, f'n-{name}-{theme}.png')
        cfg = os.path.join(work, f'cfg-{name}-{theme}')
        os.makedirs(cfg, exist_ok=True)
        env = dict(os.environ, FRAMELING_CONFIG_DIR=cfg)
        env.pop('FRAMELING_INGEST_KEY', None)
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
            shoot_electron(work, theme)
            shoot_native(work, theme)
            notes += compose(work, theme)
    open(os.path.join(OUT, 'notes.txt'), 'w').write('Electron on the left, native on the right, a 1400 x 900 window, cosy look.\n\n' + '\n'.join(notes) + '\n')
    print('\n'.join(notes))


if __name__ == '__main__':
    main()
