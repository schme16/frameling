#!/usr/bin/env python3
"""The Transform tool, Electron beside native (Electron left, native right), as short clips and a last picture, both themes: a shape
turned and stretched, and a pixel selection moved, stretched and turned.

    python3 scripts/native/transform-ab.py [outDir] [name,name]

Each gesture is a list of low-level steps in PAGE pixels (a press, moves, a release, a picture), run with real input events in Electron
(`scripts/shoot.cjs`) and by the native app's scripted hand (`FRAMELING_PEN_SCRIPT`, see `app/pen_script.rs`). The page is found in each
app's own picture (the page colour is white), so the same page point lands on the same place in both. The pictures from each step are put
side by side and made into an H.264 clip (libx264, yuv420p, even size). It runs on hidden X displays of its own (never the desktop).
Needs `npm run build` (Electron reads dist/), `cargo build -p fl-app` in native/, ffmpeg and Python with PIL.
"""
import json, os, subprocess, sys, tempfile, zipfile, shutil
from PIL import Image, ImageDraw, ImageFont

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
NATIVE = os.path.join(ROOT, 'native')
OUT = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(ROOT, 'brand', 'ab', 'native-transform')
ONLY = set(sys.argv[2].split(',')) if len(sys.argv) > 2 else None
DOCS = os.path.join(NATIVE, 'goldens', 'render', 'docs')
W, H = 1400, 900
XVFB = ['xvfb-run', '-a', '-s', f'-screen 0 {W}x{H}x24']
PAGE_W, PAGE_H = 400, 300
PIXEL_SIZE = 1
CANVAS = (150, 40, 1000, 625)  # what to keep of the window: the canvas

def P(x, y, mods=()):
    return (x, y, list(mods))

def click(x, y, shot=None, mods=()):
    s = [('down', x, y, mods), ('up', x, y, mods)]
    return s + ([('shot', shot)] if shot else [])

def drag(pts, shot_mid=None, shot_end=None, mods=()):
    s = [('down', pts[0][0], pts[0][1], mods)]
    for i, p in enumerate(pts[1:], 1):
        s.append(('move', p[0], p[1], mods))
        if shot_mid and i == len(pts) // 2:
            s.append(('shot', shot_mid))
    s.append(('up', pts[-1][0], pts[-1][1], mods))
    if shot_end:
        s.append(('shot', shot_end))
    return s

def line(a, b, n=6):
    return [(a[0] + (b[0] - a[0]) * i / n, a[1] + (b[1] - a[1]) * i / n) for i in range(n + 1)]

# name -> (what the page holds, the steps, the note). A step may give a last pair of numbers: screen pixels to add to where the page point is
# (the turn knob floats 28 screen pixels above the box, whatever the zoom).
KNOB = (0, -28)

def pdrag(pts, shot_mid=None, shot_end=None, mods=(), off=None):
    """A drag whose first point is offset in screen pixels (for the knob)."""
    s = drag(pts, shot_mid, shot_end, mods)
    if off:
        s[0] = s[0] + (off,)
    return s

GESTURES = {
    'transform-shape': ('blank', [('tool', 'rect')] + drag(line((80, 90), (190, 160), 4), shot_end='drawn')
                        + [('tool', 'transform')] + click(135, 110, 'picked')
                        + drag(line((190, 160), (250, 205), 4), 'stretching', 'stretched')
                        + pdrag([(165, 90), (190, 70), (225, 62), (262, 80)], 'turning', 'turned', off=KNOB)
                        + [('cmd', 'transform.apply'), ('shot', 'applied')]
                        + [('tool', 'select'), ('shot', 'done')],
                        'The Transform tool on a shape: click it, drag a corner to stretch, drag the round knob to turn, then apply. It lands as one undo step.'),
    'transform-pixels': ('pixels', [('tool', 'rect')] + drag(line((80, 80), (170, 150), 4), shot_end='drawn')
                         + [('tool', 'pixel-select')] + drag(line((72, 72), (178, 158), 4), shot_end='picked')
                         + [('tool', 'transform'), ('shot', 'box')]
                         + drag(line((100, 100), (150, 120), 4), 'moving', 'moved')
                         + drag(line((228, 178), (268, 198), 4), 'stretching', 'stretched')
                         + [('cmd', 'transform.apply'), ('shot', 'applied')]
                         + [('tool', 'select'), ('shot', 'done')],
                         'The Transform tool on selected pixels: select a box, move it by whole pixels, stretch it, apply. Stretching picks pixels again, never blends, so no new colours.'),
}

def blank_doc(work):
    out = os.path.join(work, 'blank.frameling')
    src = zipfile.ZipFile(os.path.join(DOCS, 'background-colour.frameling'))
    doc = json.loads(src.read('doc.json'))
    doc['width'], doc['height'], doc['background'] = PAGE_W, PAGE_H, '#ffffff'
    for d in doc.get('drawings', {}).values():
        if d.get('kind') == 'vector':
            d['shapes'] = []
    with zipfile.ZipFile(out, 'w', zipfile.ZIP_DEFLATED) as z:
        for i in src.infolist():
            z.writestr(i, json.dumps(doc) if i.filename == 'doc.json' else src.read(i.filename))
    return out

def pixel_doc(work):
    """A pixel page the same size, one page pixel to each art pixel (so no grid is drawn over it in either app), with one pixel layer."""
    out = os.path.join(work, 'pixels.frameling')
    src = zipfile.ZipFile(os.path.join(DOCS, 'background-colour.frameling'))
    doc = json.loads(src.read('doc.json'))
    doc['width'], doc['height'], doc['background'] = PAGE_W, PAGE_H, '#ffffff'
    doc['pixel'] = {'pixelSize': PIXEL_SIZE}
    doc['drawings'] = {}
    doc['layers'] = [{'id': 'l1', 'name': 'Pixels', 'kind': 'pixel', 'visible': True, 'locked': False, 'opacity': 1, 'pixelSize': PIXEL_SIZE, 'cels': []}]
    with zipfile.ZipFile(out, 'w', zipfile.ZIP_DEFLATED) as z:
        for i in src.infolist():
            z.writestr(i, json.dumps(doc) if i.filename == 'doc.json' else src.read(i.filename))
    return out

def page_box(img):
    """The page: the longest runs of pure white pixels across and down (the page colour is white)."""
    px = img.convert('RGB').load()
    w, h = img.size
    best = (0, 0, 0, 0)
    # Only the middle of the window: the side panels have white in them too (in the light look).
    for y in range(40, min(h - 40, 625), 4):
        x = 150
        while x < min(w, 1000):
            if px[x, y] == (255, 255, 255):
                s = x
                while x < w and px[x, y] == (255, 255, 255):
                    x += 1
                if x - s > best[0]:
                    best = (x - s, s, x - 1, y)
            else:
                x += 1
    _, x0, x1, ymid = best
    # down the middle of that row, from the top of the white to the bottom
    xm = (x0 + x1) // 2
    ys = [y for y in range(40, min(h, 625)) if px[xm, y] == (255, 255, 255)]
    return x0, min(ys), x1, max(ys)

def to_window(box, x, y, off=None):
    x0, y0, x1, y1 = box
    ox, oy = off or (0, 0)
    return x0 + (x1 - x0) * x / PAGE_W + ox, y0 + (y1 - y0) * y / PAGE_H + oy

def electron_steps(doc, steps, box, workspace=None):
    out = [{'eval': f"__framelingIo.openPath({json.dumps(doc)})"}, {'wait': 1500}, {'eval': "__frameling.dock.resetLayout(); true"}, {'wait': 600}]
    if workspace:
        out += [{'eval': f"__frameling.dock.applyWorkspace({json.dumps(workspace)}); true"}, {'wait': 2500}]
    for s in steps:
        k = s[0]
        if k == 'tool':
            out += [{'eval': f"__frameling.store().setUi({{tool: {json.dumps(s[1])}}}); true"}, {'wait': 250}]
        elif k in ('down', 'move', 'up'):
            wx, wy = to_window(box, s[1], s[2], s[4] if len(s) > 4 else None)
            out.append({k: [round(wx), round(wy)]})
        elif k == 'shot':
            out += [{'wait': 200}, {'shot': s[1]}]
        elif k == 'cmd':
            out += [{'eval': f"__frameling.run({json.dumps(s[1])}); true"}, {'wait': 300}]
    return out

def native_steps(steps, box):
    out = []
    for s in steps:
        k = s[0]
        if k == 'tool':
            out.append({'tool': s[1]})
        elif k in ('down', 'move', 'up'):
            wx, wy = to_window(box, s[1], s[2], s[4] if len(s) > 4 else None)
            out.append({k: [round(wx), round(wy)], 'mods': s[3] if len(s) > 3 else []})
        elif k == 'shot':
            out.append({'shot': s[1]})
        elif k == 'cmd':
            out.append({'cmd': s[1]})
    return out

def probe_boxes(work, theme, kind='blank'):
    """Where the page is in each app's window, found in a picture of each with the page open (the pixel page opens the pixel layout in Electron,
    so it is put on the drawing layout, which native has)."""
    doc = pixel_doc(work) if kind == 'pixels' else blank_doc(work)
    steps = electron_steps(doc, [], (0, 0, PAGE_W, PAGE_H), 'draw' if kind == 'pixels' else None)
    f = os.path.join(work, f'probe-{kind}.json')
    json.dump(steps, open(f, 'w'))
    env = dict(os.environ, SHOT_SHOW='1', SHOT_W=str(W), SHOT_H=str(H))
    subprocess.run(XVFB + ['npx', 'electron', 'scripts/shoot.cjs', work, f'probe-e-{theme}:cosy:{theme}:{f}'], cwd=ROOT, env=env, capture_output=True, text=True, timeout=300)
    n = os.path.join(work, f'probe-n-{theme}.png')
    subprocess.run(XVFB + [os.path.join(NATIVE, 'target', 'debug', 'frameling'), doc, '--shot', n, '--size', f'{W}x{H}', '--theme', theme], cwd=NATIVE, env=dict(os.environ, FRAMELING_CONFIG_DIR=os.path.join(work, 'config')), capture_output=True, text=True, timeout=180)
    return page_box(Image.open(os.path.join(work, f'probe-e-{theme}.png'))), page_box(Image.open(n))

def run_one(work, theme, name, boxes):
    kind, steps, _note = GESTURES[name]
    doc = pixel_doc(work) if kind == 'pixels' else blank_doc(work)
    eb, nb = boxes
    ed = os.path.join(work, f'e-{name}-{theme}')
    nd = os.path.join(work, f'n-{name}-{theme}')
    os.makedirs(ed, exist_ok=True); os.makedirs(nd, exist_ok=True)
    f = os.path.join(work, f'e-{name}.json')
    json.dump(electron_steps(doc, steps, eb, 'draw' if kind == 'pixels' else None), open(f, 'w'))
    env = dict(os.environ, SHOT_SHOW='1', SHOT_W=str(W), SHOT_H=str(H))
    subprocess.run(XVFB + ['npx', 'electron', 'scripts/shoot.cjs', ed, f'last:cosy:{theme}:{f}'], cwd=ROOT, env=env, capture_output=True, text=True, timeout=600)
    nf = os.path.join(work, f'n-{name}.json')
    json.dump(native_steps(steps, nb), open(nf, 'w'))
    env = dict(os.environ, FRAMELING_PEN_SCRIPT=nf, FRAMELING_PEN_SHOTS=nd, FRAMELING_CONFIG_DIR=os.path.join(work, 'config'))
    subprocess.run(XVFB + [os.path.join(NATIVE, 'target', 'debug', 'frameling'), doc, '--size', f'{W}x{H}', '--theme', theme], cwd=NATIVE, env=env, capture_output=True, text=True, timeout=150)
    names = [s[1] for s in steps if s[0] == 'shot']
    return ed, nd, names

def compose(work, theme, name, ed, nd, names, note):
    fp = '/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf'
    font = ImageFont.truetype(fp, 15) if os.path.exists(fp) else ImageFont.load_default()
    # native pictures are numbered by step: NNN-name.png
    native = {}
    for fn in sorted(os.listdir(nd)):
        native[fn.split('-', 1)[1][:-4]] = os.path.join(nd, fn)
    frames = []
    for n in names:
        e = os.path.join(ed, f'{n}.png')
        if not (os.path.exists(e) and n in native):
            print('missing', name, theme, n)
            continue
        a, b = Image.open(e).convert('RGB').crop(CANVAS), Image.open(native[n]).convert('RGB').crop(CANVAS)
        gap, head = 12, 28
        out = Image.new('RGB', (a.width + b.width + gap, a.height + head), (128, 128, 128))
        d = ImageDraw.Draw(out)
        d.text((8, 5), 'Electron', fill=(255, 255, 255), font=font)
        d.text((a.width + gap + 8, 5), 'Native', fill=(255, 255, 255), font=font)
        out.paste(a, (0, head)); out.paste(b, (a.width + gap, head))
        frames.append(out)
    if not frames:
        return None
    last = frames[-1]
    last.save(os.path.join(OUT, f'{name}-{theme}.png'))
    seq = os.path.join(work, f'seq-{name}-{theme}')
    os.makedirs(seq, exist_ok=True)
    w, h = last.size
    for i, fr in enumerate(frames):
        fr.crop((0, 0, w - w % 2, h - h % 2)).save(os.path.join(seq, f'{i:03d}.png'))
    mp4 = os.path.join(OUT, f'{name}-{theme}.mp4')
    subprocess.run(['ffmpeg', '-y', '-loglevel', 'error', '-framerate', '1.6', '-i', os.path.join(seq, '%03d.png'), '-c:v', 'libx264', '-pix_fmt', 'yuv420p', '-vf', 'pad=ceil(iw/2)*2:ceil(ih/2)*2', '-r', '25', mp4], check=True)
    return f'{name}-{theme}.mp4 and .png: {note}'

def main():
    os.makedirs(OUT, exist_ok=True)
    notes = []
    for theme in ('dark', 'light'):
        with tempfile.TemporaryDirectory() as work:
            all_boxes = {k: probe_boxes(work, theme, k) for k in ('blank', 'pixels')}
            for k, boxes in all_boxes.items():
                print(theme, k, 'page in Electron', boxes[0], 'and in native', boxes[1])
            for name in GESTURES:
                if ONLY and name not in ONLY:
                    continue
                ed, nd, names = run_one(work, theme, name, all_boxes[GESTURES[name][0]])
                note = compose(work, theme, name, ed, nd, names, GESTURES[name][2])
                if note:
                    notes.append(note)
    open(os.path.join(OUT, 'notes.txt'), 'w').write('Electron on the left, native on the right, the canvas of a 1400 x 900 window, cosy look. Clips are H.264, one step a little over half a second.\n\n' + '\n'.join(notes) + '\n')
    print('\n'.join(notes))

if __name__ == '__main__':
    main()
