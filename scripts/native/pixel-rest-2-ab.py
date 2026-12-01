#!/usr/bin/env python3
"""What the second pixel pass brought in, Electron beside native (Electron left, native right), both themes: the clone stamp's options, the Slices
panel with a few slices, the Preview panel, the Parts of this brush box, and the window that changes how a sprite is built.

    python3 scripts/native/pixel-rest-2-ab.py [outDir] [name,name]

Each picture is the right column (or the middle) of a 1400 x 900 window, cosy look, the same drawing open in both apps. It runs on hidden X
displays of its own (never the desktop). Needs `npm run build` (Electron reads dist/), `cargo build -p fl-app` in native/, and Python with PIL.
"""
import json, os, subprocess, sys, tempfile, zipfile
from PIL import Image, ImageDraw, ImageFont

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
NATIVE = os.path.join(ROOT, 'native')
OUT = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(ROOT, 'brand', 'ab', 'native-pixel-rest-2')
ONLY = set(sys.argv[2].split(',')) if len(sys.argv) > 2 else None
DOCS = os.path.join(NATIVE, 'goldens', 'render', 'docs')
W, H = 1400, 900
XVFB = ['xvfb-run', '-a', '-s', f'-screen 0 {W}x{H}x24']
CROP = (1000, 40, 1400, 892)
WHOLE = (0, 0, 1400, 900)
MIDDLE = (300, 60, 1100, 860)

PIXEL_LAYER = "(() => { const s = __frameling.store(); const d = s.get().doc; const l = d.layers.find((x) => x.kind === 'pixel'); if (l) s.setUi({ activeLayerId: l.id, frame: 0 }); return true; })()"
CLONE = PIXEL_LAYER + "; (() => { __frameling.store().setUi({ tool: 'clone-stamp' }); __frameling.showPanel('tool-options'); return true; })()"
SLICES = PIXEL_LAYER + "; (() => { __frameling.store().setUi({ tool: 'slice' }); __frameling.showPanel('slices'); return true; })()"
PREVIEW = PIXEL_LAYER + "; (() => { __frameling.showPanel('preview'); return true; })()"
PARTS = PIXEL_LAYER + "; (() => { const s = __frameling.store(); s.setUi({ tool: 'pixel-brush' }); __frameling.run('brush.pick.starter:px-round6'); __frameling.showPanel('tool-options'); return true; })()"
CHANGE_WAY = PIXEL_LAYER + "; __frameling.run('pixel.changeWay'); true"


def slices_doc(work):
    """pixel-size-4 with three slices on its layer: a plain one, a 9-patch and one with a pivot."""
    src = os.path.join(DOCS, 'pixel-size-4.frameling')
    dst = os.path.join(work, 'pixel-slices.frameling')
    with zipfile.ZipFile(src) as zi, zipfile.ZipFile(dst, 'w', zipfile.ZIP_DEFLATED) as zo:
        for item in zi.infolist():
            data = zi.read(item.filename)
            if item.filename == 'doc.json':
                d = json.loads(data)
                d['layers'][0]['slices'] = [
                    {'id': 'sl1', 'name': 'Hero', 'x': 2, 'y': 2, 'w': 12, 'h': 12, 'pivot': {'x': 8, 'y': 14}},
                    {'id': 'sl2', 'name': 'Panel', 'x': 18, 'y': 3, 'w': 20, 'h': 10, 'center': {'x': 22, 'y': 6, 'w': 12, 'h': 4}},
                    {'id': 'sl3', 'name': 'Coin', 'x': 40, 'y': 8, 'w': 8, 'h': 8},
                ]
                data = json.dumps(d).encode()
            zo.writestr(item.filename, data)
    return dst


# name, drawing, what Electron does, native's extra flags, the note, the crop of the window
SHOTS = [
    ('clone-stamp-options', 'pixel-size-4.frameling', CLONE, ['--show', 'tool-options', '--run', 'tools.clone-stamp'],
     'The Clone stamp options on a pixel layer: where it copies from, what lifting the pen does, and its own size, hardness, spacing and flow.', CROP),
    ('slices-panel', '@slices', SLICES, ['--run', 'tools.slice', '--run', 'view.panel.slices'],
     'The Slices panel with three slices on the layer: a plain one, a 9-patch and one with a pivot, and the same rectangles drawn over the picture.', WHOLE),
    ('preview-panel', 'pixel-size-4.frameling', PREVIEW, ['--run', 'view.panel.preview'],
     'The Preview panel: the animation playing at real size, with Play, Loop, the size and what it plays.', CROP),
    ('parts-of-this-brush', 'pixel-size-4.frameling', PARTS, ['--show', 'tool-options', '--run', 'tools.pixel-brush', '--run', 'brush.pick.starter:px-round6'],
     'Parts of this brush on the pixel panel: the Tip as Round, Square or a Picture, saying as it comes or changed.', CROP),
    ('change-way', 'pixel-size-4.frameling', CHANGE_WAY, ['--run', 'pixel.changeWay'],
     'Change how this sprite is built: the four ways, what each would do to this sprite, and why one cannot be chosen.', MIDDLE),
]


def docpath(work, doc):
    return slices_doc(work) if doc == '@slices' else os.path.join(DOCS, doc)


def shoot_electron(work, theme):
    variants = []
    for name, doc, js, _flags, _note, _crop in SHOTS:
        if ONLY and name not in ONLY:
            continue
        steps = [
            {'eval': f"__framelingIo.openPath({json.dumps(docpath(work, doc))})"}, {'wait': 1500},
            {'eval': "__frameling.dock.resetLayout(); true"}, {'wait': 400},
            {'eval': "window.__frameling.prefs.set({rightSide:'inspector'})"}, {'wait': 900},
            {'eval': "__frameling.dock.resetLayout(); true"}, {'wait': 600},
            {'eval': js}, {'wait': 1200},
        ]
        f = os.path.join(work, f'e-{name}.json')
        json.dump(steps, open(f, 'w'))
        variants.append(f'e-{name}-{theme}:cosy:{theme}:{f}')
    env = dict(os.environ, SHOT_SHOW='1', SHOT_W=str(W), SHOT_H=str(H))
    subprocess.run(XVFB + ['npx', 'electron', 'scripts/shoot.cjs', work] + variants, cwd=ROOT, env=env, capture_output=True, text=True, timeout=600)


def shoot_native(work, theme):
    for name, doc, _js, flags, _note, _crop in SHOTS:
        if ONLY and name not in ONLY:
            continue
        out = os.path.join(work, f'n-{name}-{theme}.png')
        subprocess.run(XVFB + [os.path.join(NATIVE, 'target', 'debug', 'frameling'), docpath(work, doc), '--shot', out, '--size', f'{W}x{H}', '--theme', theme] + flags, cwd=NATIVE, capture_output=True, text=True, timeout=180)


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
        ce = cn = crop
        a, b = Image.open(e).convert('RGB').crop(ce), Image.open(n).convert('RGB').crop(cn)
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
    open(os.path.join(OUT, 'notes.txt'), 'w').write('Electron on the left, native on the right, the right column of a 1400 x 900 window, cosy look.\n\n' + '\n'.join(notes) + '\n')
    print('\n'.join(notes))


if __name__ == '__main__':
    main()
