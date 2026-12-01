#!/usr/bin/env python3
"""The brush picker on a vector and a pixel layer, Levels and Curves: what the pixel-rest pass brought in, Electron beside native (Electron left, native right), both themes.

    python3 scripts/native/pixel-rest-ab.py [outDir] [name,name]

Each picture is the right column of a 1400 x 900 window, cosy look, the Properties layout, with the same drawing open in both apps. It runs
on hidden X displays of its own (never the desktop). Needs `npm run build` (Electron reads dist/), `cargo build -p fl-app` in native/,
and Python with PIL. Add a panel by adding an entry to SHOTS.
"""
import json, os, subprocess, sys, tempfile
from PIL import Image, ImageDraw, ImageFont

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
NATIVE = os.path.join(ROOT, 'native')
OUT = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(ROOT, 'brand', 'ab', 'native-pixel-rest')
ONLY = set(sys.argv[2].split(',')) if len(sys.argv) > 2 else None
DOCS = os.path.join(NATIVE, 'goldens', 'render', 'docs')
W, H = 1400, 900
XVFB = ['xvfb-run', '-a', '-s', f'-screen 0 {W}x{H}x24']
CROP = (1000, 40, 1400, 892)

PICK = "(() => { const s = __frameling.store(); const d = s.get().doc; const l = d.layers[0]; const c = l.cels[0]; const dr = d.drawings[c.drawingId]; s.setUi({ frame: 0, activeLayerId: l.id, selection: dr.shapes.filter((x) => x.type === 'instance').map((x) => x.id) }); __frameling.showPanel('symbol-props'); return true; })()"
NONE = "(() => { const s = __frameling.store(); const d = s.get().doc; s.setUi({ frame: 0, activeLayerId: d.layers[0].id, selection: [] }); __frameling.showPanel('symbol-props'); return true; })()"

BRUSH = "(() => { const s = __frameling.store(); s.setUi({ tool: 'brush' }); __frameling.run('brush.pick.starter:pencil'); __frameling.showPanel('tool-options'); return true; })()"
BRUSH_OPEN = "(() => { const s = __frameling.store(); s.setUi({ tool: 'brush' }); __frameling.run('brush.pick.starter:pencil'); __frameling.showPanel('tool-options'); setTimeout(() => document.querySelector('[data-control=\"brush-picker\"] button')?.click(), 300); return true; })()"
PIXEL_LAYER = "(() => { const s = __frameling.store(); const d = s.get().doc; const l = d.layers.find((x) => x.kind === 'pixel'); if (l) s.setUi({ activeLayerId: l.id, frame: 0 }); return true; })()"
VECTOR_LAYER = "(() => { const s = __frameling.store(); const d = s.get().doc; const l = d.layers.find((x) => x.kind === 'vector'); if (l) s.setUi({ activeLayerId: l.id, frame: 0 }); return true; })()"

CROP = (1000, 40, 1400, 892)
WHOLE = (0, 0, 1400, 900)
MIDDLE = (300, 60, 1100, 860)
CROPS = {}

# name, drawing, what Electron does, native's extra flags, the note, the crop of the window
SHOTS = [
    ('brush-picker-vector', 'tween-classic.frameling', VECTOR_LAYER + '; ' + BRUSH_OPEN, ['--show', 'tool-options', '--run', 'tools.brush', '--run', 'brush.pick.starter:pencil', '--run', 'brush.picker'],
     'The brush picker open on a vector layer: a stroke drawn across every brush (the half this kind of layer draws), the live size and smoothing, search, and the Row size slider.', WHOLE),
    ('brush-picker-pixel', 'pixel-size-4.frameling', PIXEL_LAYER + '; ' + BRUSH_OPEN, ['--show', 'tool-options', '--run', 'tools.brush', '--run', 'brush.pick.starter:pencil', '--run', 'brush.picker'],
     'The same picker on a pixel layer: the same brushes, drawn as the pixels they make. A brush made for vectors is drawn on pixels as close as pixels can.', WHOLE),
    ('brush-options-vector', 'tween-classic.frameling', VECTOR_LAYER + '; ' + BRUSH, ['--show', 'tool-options', '--run', 'tools.brush', '--run', 'brush.pick.starter:pencil'],
     'The Brush options on a vector layer: the picker, the Tip, the sliders and the buttons to keep, update and rename a brush.', CROP),
    ('brush-options-pixel', 'pixel-size-4.frameling', PIXEL_LAYER + '; ' + BRUSH, ['--show', 'tool-options', '--run', 'tools.brush', '--run', 'brush.pick.starter:pencil'],
     'The Brush options on a pixel layer: the same picker and the same buttons as the vector layer, and what pixels cannot draw of the brush said in a line.', CROP),
    ('levels', 'pixel-size-4.frameling', PIXEL_LAYER + "; __frameling.run('tone.levels'); true", ['--run', 'tone.levels'],
     'Levels: a histogram with the darkest, middle and lightest to set, and a live look at the picture.', MIDDLE),
    ('curves', 'pixel-size-4.frameling', PIXEL_LAYER + "; __frameling.run('tone.curves'); true", ['--run', 'tone.curves'],
     'Curves: a graph to bend, presets, and a live look at the picture.', MIDDLE),
]


def shoot_electron(work, theme):
    variants = []
    for name, doc, js, _flags, _note, _crop in SHOTS:
        if ONLY and name not in ONLY:
            continue
        steps = [
            {'eval': f"__framelingIo.openPath({json.dumps(os.path.join(DOCS, doc))})"}, {'wait': 1500},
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
        subprocess.run(XVFB + [os.path.join(NATIVE, 'target', 'debug', 'frameling'), os.path.join(DOCS, doc), '--shot', out, '--size', f'{W}x{H}', '--theme', theme] + flags, cwd=NATIVE, capture_output=True, text=True, timeout=180)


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
