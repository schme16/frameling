#!/usr/bin/env python3
"""Panels and sections the native commands passes brought in, Electron beside native (Electron left, native right), both themes.

    python3 scripts/native/commands-ab.py [outDir] [name,name]

Each picture is the right column of a 1400 x 900 window, cosy look, the Properties layout, with the same drawing open in both apps. It runs
on hidden X displays of its own (never the desktop). Needs `npm run build` (Electron reads dist/), `cargo build -p fl-app` in native/,
and Python with PIL. Add a panel by adding an entry to SHOTS.
"""
import json, os, subprocess, sys, tempfile, zipfile, shutil
from PIL import Image, ImageDraw, ImageFont

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
NATIVE = os.path.join(ROOT, 'native')
OUT = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(ROOT, 'brand', 'ab', 'native-commands-4')
ONLY = set(sys.argv[2].split(',')) if len(sys.argv) > 2 else None
DOCS = os.path.join(NATIVE, 'goldens', 'render', 'docs')
W, H = 1400, 900
XVFB = ['xvfb-run', '-a', '-s', f'-screen 0 {W}x{H}x24']
CROP = (1000, 40, 1400, 892)

PICK = "(() => { const s = __frameling.store(); const d = s.get().doc; const l = d.layers[0]; const c = l.cels[0]; const dr = d.drawings[c.drawingId]; s.setUi({ frame: 0, activeLayerId: l.id, selection: dr.shapes.filter((x) => x.type === 'instance').map((x) => x.id) }); __frameling.showPanel('symbol-props'); return true; })()"
NONE = "(() => { const s = __frameling.store(); const d = s.get().doc; s.setUi({ frame: 0, activeLayerId: d.layers[0].id, selection: [] }); __frameling.showPanel('symbol-props'); return true; })()"

# Where each picture is cut from, Electron's and native's, when it is not the right column: name -> (electron box, native box).
CROPS = {
    'about-window': ((500, 200, 900, 700), (500, 200, 900, 700)),
    'grid-settings-window': ((450, 120, 950, 780), (450, 120, 950, 780)),
    'save-template-window': ((450, 60, 950, 860), (450, 60, 950, 860)),
    'snapping-options': ((380, 0, 840, 900), (480, 0, 940, 900)),
}

SHOTS = [
    ('snapping-options', 'tween-classic.frameling', "__frameling.run('view.snapOptions'); true", ['--run', 'view.snapOptions'],
     'The Snapping options window: the master switch, a tick for each thing to snap to for vector and pixel layers (the layer in hand is shown in bold), all layers, how close it reaches, what the pen, pencil and brush do, the artboard tick, and a way back to the usual choices. Electron shows it as a popover from the status bar; native as a window you can leave open.'),
    # name, drawing, what Electron does, native's extra flags, the note
    ('draw-on-panel', 'trim-stroke.frameling', "(() => { const s = __frameling.store(); const d = s.get().doc; const l = d.layers[0]; const c = l.cels[0]; const dr = d.drawings[c.drawingId]; s.setUi({ frame: 0, activeLayerId: l.id, selection: dr.shapes.map((x) => x.id) }); __frameling.showPanel('draw-on'); return true; })()", ['--run', 'select.all', '--run', 'view.panel.draw-on'],
     'The Draw on panel with a brush line picked: Start, End and Offset, the three buttons that make it draw itself, rub itself out or show it all, and how many frames it takes.'),
    ('notes-panel', 'stroke-taper.frameling+notes', "(() => { __frameling.showPanel('notes'); return true; })()", ['--run', 'view.panel.notes'],
     'The Notes panel with three notes (one on the layer and done, one on a frame with an answer): the counts, the switches and the list. The pins show on the page.'),
    ('about-window', 'stroke-taper.frameling', "__frameling.run('help.about'); true", ['--run', 'help.about'],
     'Help > About Frameling: the version, Quill saying hello, Meet Quill and Lovely.'),
    ('grid-settings-window', 'stroke-taper.frameling', "__frameling.run('view.gridSettings'); true", ['--run', 'view.gridSettings'],
     'View > Grid and perspective settings: none, squares or isometric, the size, the slope, snapping, and the perspective guides.'),
    ('save-template-window', 'stroke-taper.frameling', "__frameling.run('file.saveAsTemplate'); true", ['--run', 'file.saveAsTemplate'],
     'File > Save as template: name, what it is, tags, who made it, licence, and a copy to share.'),
    ('symbol-and-motion-picked', 'tween-classic.frameling', PICK, ['--run', 'select.all', '--run', 'view.panel.symbol-props'],
     'Symbol and motion with one symbol picked: which symbol it shows, see-through, colour wash, how its own animation plays, and the in-betweens on the key (move or morph, easing, spins, take off). The curve drawer, shape hints and drawing a path wait for their tools.'),
    ('symbol-and-motion-none', 'tween-classic.frameling', NONE, ['--run', 'view.panel.symbol-props'],
     'Symbol and motion with nothing picked: the hint, and the in-betweens on the key at the playhead.'),
]


def made_doc(name):
    """A doc from the render goldens, or one of them with something added ('base+notes')."""
    if '+' not in name:
        return os.path.join(DOCS, name)
    base, extra = name.split('+', 1)
    out = os.path.join(tempfile.gettempdir(), f'ab-{base}-{extra}.frameling')
    src = zipfile.ZipFile(os.path.join(DOCS, base))
    doc = json.loads(src.read('doc.json'))
    if extra == 'notes':
        lid = doc['layers'][0]['id']
        doc['notes'] = [
            {'id': 'n1', 'x': 30, 'y': 20, 'text': 'Make the tail bigger', 'by': 'Sam', 'at': 1700000000000},
            {'id': 'n2', 'x': 80, 'y': 40, 'text': 'Lovely. Keep this one.', 'pin': 'layer', 'layer': lid, 'by': 'Ash', 'at': 1700000100000, 'done': True},
            {'id': 'n3', 'x': 60, 'y': 60, 'text': 'Frame two needs a hold', 'pin': 'frame', 'frame': 2, 'at': 1700000200000, 'replies': [{'id': 'r1', 'text': 'Done, thanks', 'by': 'Sam', 'at': 1700000300000}]},
        ]
    with zipfile.ZipFile(out, 'w', zipfile.ZIP_DEFLATED) as z:
        for i in src.infolist():
            z.writestr(i, json.dumps(doc) if i.filename == 'doc.json' else src.read(i.filename))
    return out


def shoot_electron(work, theme):
    variants = []
    for name, doc, js, _flags, _note in SHOTS:
        if ONLY and name not in ONLY:
            continue
        steps = [
            {'eval': f"__framelingIo.openPath({json.dumps(made_doc(doc))})"}, {'wait': 1500},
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
    for name, doc, _js, flags, _note in SHOTS:
        if ONLY and name not in ONLY:
            continue
        out = os.path.join(work, f'n-{name}-{theme}.png')
        subprocess.run(XVFB + [os.path.join(NATIVE, 'target', 'debug', 'frameling'), made_doc(doc), '--shot', out, '--size', f'{W}x{H}', '--theme', theme] + flags, cwd=NATIVE, capture_output=True, text=True, timeout=180)


def compose(work, theme):
    fp = '/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf'
    font = ImageFont.truetype(fp, 15) if os.path.exists(fp) else ImageFont.load_default()
    notes = []
    for name, _doc, _js, _flags, note in SHOTS:
        if ONLY and name not in ONLY:
            continue
        e, n = os.path.join(work, f'e-{name}-{theme}.png'), os.path.join(work, f'n-{name}-{theme}.png')
        if not (os.path.exists(e) and os.path.exists(n)):
            print('missing', e if not os.path.exists(e) else n)
            continue
        ce, cn = CROPS.get(name, (CROP, CROP))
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
