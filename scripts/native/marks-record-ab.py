#!/usr/bin/env python3
"""The Marks tool, marks on the canvas, the Notes card and Record a move, Electron beside native (Electron left, native right), as short clips
and a last picture, both themes.

    python3 scripts/native/marks-record-ab.py [outDir] [name,name]

Each gesture is a list of low-level steps in PAGE pixels (a press, moves, a release, a picture), run with real input events in Electron
(`scripts/shoot.cjs`) and by the native app's scripted hand (`FRAMELING_PEN_SCRIPT`, see `app/pen_script.rs`). The page is found in each
app's own picture (the page colour is white), so the same page point lands on the same place in both. The pictures from each step are put
side by side and made into an H.264 clip (libx264, yuv420p, even size). The Marks tool is also shot with its options beside the canvas.
It runs on hidden X displays of its own (never the desktop). Needs `npm run build` (Electron reads dist/), `cargo build` in native/, ffmpeg and
Python with PIL.
"""
import json, os, subprocess, sys, tempfile, zipfile, shutil
from PIL import Image, ImageDraw, ImageFont

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
NATIVE = os.path.join(ROOT, 'native')
OUT = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(ROOT, 'brand', 'ab', 'native-marks-record')
ONLY = set(sys.argv[2].split(',')) if len(sys.argv) > 2 else None
DOCS = os.path.join(NATIVE, 'goldens', 'render', 'docs')
W, H = 1400, 900
XVFB = ['xvfb-run', '-a', '-s', f'-screen 0 {W}x{H}x24']
PAGE_W, PAGE_H = 400, 300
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

def pause(n):
    return [('pause', n)]

def hand(pts, wait=3):
    """A drag with a pause after each move, so the playhead has time to run (Record a move)."""
    s = [('down', pts[0][0], pts[0][1], [])]
    for p in pts[1:]:
        s += pause(wait) + [('move', p[0], p[1], [])]
    return s + pause(wait) + [('up', pts[-1][0], pts[-1][1], [])]

def swoop(n=14):
    import math
    return [(70 + 250 * i / n, 210 - 120 * math.sin(math.pi * i / n)) for i in range(n + 1)]

# name -> (what the page holds, the steps, the note)
GESTURES = {
    'marks': ('still', [('cmd', 'marks.arrow')]
              + drag(line((60, 240), (170, 150), 5), None, 'arrow')
              + [('cmd', 'marks.circle')] + drag([(230, 90), (330, 190)], None, 'circle')
              + [('cmd', 'marks.scribble')] + drag([(70, 70), (95, 50), (120, 85), (150, 55), (180, 95), (205, 60)], 'sketching', 'sketch')
              + [('shot', 'done')],
              'The Marks tool: an arrow, a ring and a quick sketch drawn over the picture. They show over the canvas and never come out in an export.'),
    'marks-hidden': ('still', [('cmd', 'marks.arrow')] + drag(line((60, 240), (170, 150), 5), None, 'drawn') + [('cmd', 'marks.toggleShow'), ('shot', 'hidden'), ('cmd', 'marks.toggleShow'), ('shot', 'shown')],
                     'Marks: one switch shows or hides every mark (Ctrl+Alt+A). They stay in the file.'),
    'record': ('blank', [('realtime',), ('tool', 'rect')] + drag(line((60, 190), (110, 240), 3)) + [('cmd', 'tween.recordMove'), ('shot', 'ready')]
               + hand(swoop(), 3)[:9] + [('shot', 'dragging')] + hand(swoop(), 3)[9:] + pause(6) + [('shot', 'keys')],
               'Record a move: press on the canvas and drag; the timeline plays while you move the box, and your drag becomes keys. The bar says how many.'),
}

def blank_doc(work, still=False):
    out = os.path.join(work, 'still.frameling' if still else 'blank.frameling')
    src = zipfile.ZipFile(os.path.join(DOCS, 'background-colour.frameling'))
    doc = json.loads(src.read('doc.json'))
    doc['width'], doc['height'], doc['background'] = PAGE_W, PAGE_H, '#ffffff'
    if still:
        # One frame, one layer: nothing to ask about where marks belong.
        doc['length'] = 1
        for l in doc.get('layers', []):
            for c in l.get('cels', []):
                c['length'] = 1
            l['cels'] = [c for c in l.get('cels', []) if c.get('start', 0) == 0][:1]
    for d in doc.get('drawings', {}).values():
        if d.get('kind') == 'vector':
            d['shapes'] = []
    with zipfile.ZipFile(out, 'w', zipfile.ZIP_DEFLATED) as z:
        for i in src.infolist():
            z.writestr(i, json.dumps(doc) if i.filename == 'doc.json' else src.read(i.filename))
    return out

def page_box(img):
    """The page: the longest runs of pure white pixels across and down (the page colour is white)."""
    px = img.convert('RGB').load()
    w, h = img.size
    best = (0, 0, 0, 0)
    for y in range(40, h - 40, 4):
        x = 0
        while x < w:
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
    ys = [y for y in range(h) if px[xm, y] == (255, 255, 255)]
    return x0, min(ys), x1, max(ys)

def to_window(box, x, y):
    x0, y0, x1, y1 = box
    return x0 + (x1 - x0) * x / PAGE_W, y0 + (y1 - y0) * y / PAGE_H

def electron_steps(doc, steps, box):
    out = [{'eval': f"__framelingIo.openPath({json.dumps(doc)})"}, {'wait': 1500}, {'eval': "__frameling.dock.resetLayout(); true"}, {'wait': 600}]
    for s in steps:
        k = s[0]
        if k == 'tool':
            out += [{'eval': f"__frameling.store().setUi({{tool: {json.dumps(s[1])}}}); true"}, {'wait': 250}]
        elif k in ('down', 'move', 'up'):
            wx, wy = to_window(box, s[1], s[2])
            out.append({k: [round(wx), round(wy)]})
        elif k == 'shot':
            out += [{'wait': 200}, {'shot': s[1]}]
        elif k == 'cmd':
            out += [{'eval': f"__frameling.run({json.dumps(s[1])}); true"}, {'wait': 300}]
        elif k == 'pause':
            out.append({'wait': 60 * s[1]})
        elif k == 'realtime':
            pass
    return out

def native_steps(steps, box):
    out = []
    for s in steps:
        k = s[0]
        if k == 'tool':
            out.append({'tool': s[1]})
        elif k in ('down', 'move', 'up'):
            wx, wy = to_window(box, s[1], s[2])
            out.append({k: [round(wx), round(wy)], 'mods': s[3] if len(s) > 3 else []})
        elif k == 'shot':
            out.append({'shot': s[1]})
        elif k == 'cmd':
            out.append({'cmd': s[1]})
        elif k == 'pause':
            out.append({'wait': 4 * s[1]})
        elif k == 'realtime':
            out.append({'realtime': True})
    return out

def probe_boxes(work, theme):
    """Where the page is in each app's window, found in a picture of each with the blank page open."""
    doc = blank_doc(work)
    steps = electron_steps(doc, [], (0, 0, PAGE_W, PAGE_H))
    f = os.path.join(work, 'probe.json')
    json.dump(steps, open(f, 'w'))
    env = dict(os.environ, SHOT_SHOW='1', SHOT_W=str(W), SHOT_H=str(H))
    subprocess.run(XVFB + ['npx', 'electron', 'scripts/shoot.cjs', work, f'probe-e-{theme}:cosy:{theme}:{f}'], cwd=ROOT, env=env, capture_output=True, text=True, timeout=300)
    n = os.path.join(work, f'probe-n-{theme}.png')
    subprocess.run(XVFB + [os.path.join(NATIVE, 'target', 'debug', 'frameling'), doc, '--shot', n, '--size', f'{W}x{H}', '--theme', theme], cwd=NATIVE, env=dict(os.environ, FRAMELING_CONFIG_DIR=os.path.join(work, 'config')), capture_output=True, text=True, timeout=180)
    return page_box(Image.open(os.path.join(work, f'probe-e-{theme}.png'))), page_box(Image.open(n))

def run_one(work, theme, name, boxes):
    kind, steps, _note = GESTURES[name]
    doc = blank_doc(work, still=kind == 'still')
    eb, nb = boxes
    ed = os.path.join(work, f'e-{name}-{theme}')
    nd = os.path.join(work, f'n-{name}-{theme}')
    os.makedirs(ed, exist_ok=True); os.makedirs(nd, exist_ok=True)
    f = os.path.join(work, f'e-{name}.json')
    json.dump(electron_steps(doc, steps, eb), open(f, 'w'))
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
    if name == 'marks':
        # The whole window as well, so the options beside the canvas are seen.
        n = names[-1]
        a, b = Image.open(os.path.join(ed, f'{n}.png')).convert('RGB'), Image.open(native[n]).convert('RGB')
        full = Image.new('RGB', (a.width + b.width + 12, a.height + 28), (128, 128, 128))
        d = ImageDraw.Draw(full)
        d.text((8, 5), 'Electron', fill=(255, 255, 255), font=font)
        d.text((a.width + 20, 5), 'Native', fill=(255, 255, 255), font=font)
        full.paste(a, (0, 28)); full.paste(b, (a.width + 12, 28))
        full.save(os.path.join(OUT, f'{name}-window-{theme}.png'))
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
            boxes = probe_boxes(work, theme)
            print(theme, 'page in Electron', boxes[0], 'and in native', boxes[1])
            for name in GESTURES:
                if ONLY and name not in ONLY:
                    continue
                ed, nd, names = run_one(work, theme, name, boxes)
                note = compose(work, theme, name, ed, nd, names, GESTURES[name][2])
                if note:
                    notes.append(note)
    open(os.path.join(OUT, 'notes.txt'), 'w').write('Electron on the left, native on the right, the canvas of a 1400 x 900 window, cosy look. Clips are H.264, one step a little over half a second.\n\n' + '\n'.join(notes) + '\n')
    print('\n'.join(notes))

if __name__ == '__main__':
    main()
