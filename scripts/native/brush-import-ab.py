#!/usr/bin/env python3
"""The brush file importers, Electron on the left and native on the right, in both themes: the window that lists what a file holds
(GIMP, Photoshop, Krita and Procreate samples from test/fixtures/brushes), and a stroke drawn with the first brush of each.

    python3 scripts/native/brush-import-ab.py <outDir> [dark|light ...] [--only summary,stroke]

Everything runs inside xvfb on screens of its own, never on the desktop. Needs `npm run build`, `cargo build -p fl-app` and
`cargo build -p fl-import --examples` in native/, and Pillow. The strokes use the very same brush JSON in both apps (today's reader and the
native one agree on it, see native/goldens/brushes).
"""
import base64, json, math, os, re, shutil, subprocess, sys, tempfile
from PIL import Image, ImageDraw, ImageFont

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
NATIVE = os.path.join(ROOT, 'native')
BIN = os.environ.get('BIN', os.path.join(NATIVE, 'target', 'debug', 'frameling'))
DUMP = os.environ.get('DUMP', os.path.join(NATIVE, 'target', 'debug', 'examples', 'brush_json'))
FX = os.path.join(ROOT, 'test', 'fixtures', 'brushes')
W, H = 1400, 900
XVFB = ['xvfb-run', '-a', '-s', f'-screen 0 {W}x{H}x24']
WORK = tempfile.mkdtemp(prefix='brush-import-ab-')

# One sample file of each kind, and which of its brushes the stroke is drawn with.
KINDS = [
    ('gimp', 'GIMP', 'gimp/Oils-01.gbr', 0),
    ('photoshop', 'Photoshop', 'abr/photoshop_dynamics.abr', 0),
    ('krita', 'Krita', 'krita/small-set.bundle', 2),
    ('procreate', 'Procreate', 'procreate/Sequins.brush', 0),
]


def run(cmd, **kw):
    return subprocess.run(cmd, capture_output=True, text=True, **kw)


def font(size):
    for f in ['/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf', '/usr/share/fonts/TTF/DejaVuSans-Bold.ttf']:
        if os.path.exists(f):
            return ImageFont.truetype(f, size)
    return ImageFont.load_default()


def electron(name, theme, steps):
    f = os.path.join(WORK, f'{name}-steps.json')
    json.dump([{'eval': f'window.__shotTheme = {json.dumps(theme)}; true'}] + steps, open(f, 'w'))
    out = os.path.join(WORK, 'shots')
    os.makedirs(out, exist_ok=True)
    env = dict(os.environ, SHOT_SHOW='1', SHOT_LOG='1', SHOT_W=str(W), SHOT_H=str(H))
    p = run(XVFB + ['npx', 'electron', 'scripts/shoot.cjs', out, f'{name}:cosy:{theme}:{f}'], cwd=ROOT, env=env, timeout=300)
    img = os.path.join(out, f'{name}.png')
    if not os.path.exists(img):
        sys.exit(f'{name}: Electron made no picture\n{(p.stdout + p.stderr)[-1500:]}')
    return Image.open(img).convert('RGB'), p.stdout + p.stderr


def log_json(log, tag):
    m = re.search(rf'LOG {tag} (\{{.*?\}}|\[.*?\])\s*$', log, re.M)
    return json.loads(m.group(1)) if m else None


def native(name, theme, args, env_extra=None):
    out = os.path.join(WORK, f'{name}-native.png')
    cfg = tempfile.mkdtemp(dir=WORK)
    json.dump({'theme': theme, 'look': 'cosy', 'showWelcome': False}, open(os.path.join(cfg, 'shell.json'), 'w'))
    env = dict(os.environ, FRAMELING_CONFIG_DIR=cfg, **(env_extra or {}))
    cmd = [BIN] + args + ['--shot', out, '--size', f'{W}x{H}']
    p = run(XVFB + cmd, env=env, timeout=240)
    m = re.search(r'canvas (\d+),(\d+),(\d+),(\d+)\)', p.stdout + p.stderr)
    if not os.path.exists(out):
        sys.exit(f'{name}: native made no picture\n{(p.stdout + p.stderr)[-1200:]}')
    return Image.open(out).convert('RGB'), tuple(int(x) for x in m.groups()) if m else None


def native_demo(name, theme, script, shot):
    cfg = tempfile.mkdtemp(dir=WORK)
    json.dump({'theme': theme, 'look': 'cosy', 'showWelcome': False}, open(os.path.join(cfg, 'shell.json'), 'w'))
    env = dict(os.environ, FRAMELING_CONFIG_DIR=cfg, FRAMELING_DAB_DEMO=script, FRAMELING_WINDOW=f'{W}x{H}')
    p = run(XVFB + [BIN], env=env, timeout=240)
    if not os.path.exists(shot):
        sys.exit(f'{name}: native made no picture\n{(p.stdout + p.stderr)[-1200:]}')
    return Image.open(shot).convert('RGB')


def side_by_side(out, left, right, caption, box_l=None, box_r=None):
    a = left.crop(box_l) if box_l else left
    b = right.crop(box_r) if box_r else right
    h = max(a.height, b.height)
    gap, top = 12, 44
    img = Image.new('RGB', (a.width + b.width + gap * 3, h + top + gap), (38, 38, 44))
    d = ImageDraw.Draw(img)
    d.text((gap, 10), caption, fill=(235, 235, 240), font=font(16))
    img.paste(a, (gap, top))
    img.paste(b, (a.width + gap * 2, top))
    d.text((gap + 6, top + 4), 'Electron', fill=(255, 220, 90), font=font(13))
    d.text((a.width + gap * 2 + 6, top + 4), 'Native', fill=(255, 220, 90), font=font(13))
    img.save(out)
    print('wrote', out)


MODAL_RECT = "(() => { const m = document.querySelector('.io-modal'); const b = m.getBoundingClientRect(); console.error('LOG MODAL ' + JSON.stringify([Math.round(b.x), Math.round(b.y), Math.round(b.width), Math.round(b.height)])); })()"


def summary(out, theme, key, label, rel):
    path = os.path.join(FX, rel)
    b64 = base64.b64encode(open(path, 'rb').read()).decode()
    name = f'summary-{key}'
    steps = [
        {'eval': "if (window.__shotTheme) __frameling.prefs.set({ theme: window.__shotTheme }); true"},
        {'wait': 600},
        {'eval': f"__brushImport.show({json.dumps(b64)}, {json.dumps(os.path.basename(path))})"},
        {'wait': 1500},
        {'eval': MODAL_RECT},
        {'wait': 200},
    ]
    el, log = electron(name, theme, steps)
    rect = log_json(log, 'MODAL')
    na, _ = native(name, theme, [path])
    # The window is in the middle of the screen in both: the same strip of the screen from each.
    ebox = (rect[0] - 10, max(0, rect[1] - 10), rect[0] + rect[2] + 10, min(H, rect[1] + rect[3] + 10)) if rect else (330, 0, 1070, H)
    nbox = (W // 2 - 340, 0, W // 2 + 340, H)
    side_by_side(os.path.join(out, f'summary-{key}-{theme}.png'), el, na, f'The window that lists a {label} brush file ({theme})', ebox, nbox)


STROKE = "(async () => { const root = document.querySelector('.cv-root'); const r = root.getBoundingClientRect(); const cx = r.left + r.width / 2, cy = r.top + r.height / 2; const send = (t, x, y, p) => root.dispatchEvent(new PointerEvent(t, { bubbles: true, cancelable: true, pointerId: 1, pointerType: 'pen', clientX: x, clientY: y, pressure: p, button: 0, buttons: t === 'pointerup' ? 0 : 1 })); const pts = [...Array(26)].map((_, i) => [cx - 160 + i * 13, cy + 38 * Math.sin(i / 3.2), 0.25 + 0.6 * Math.sin(i / 24 * Math.PI)]); send('pointerdown', pts[0][0], pts[0][1], pts[0][2]); for (const p of pts.slice(1)) { send('pointermove', p[0], p[1], p[2]); await new Promise((q) => setTimeout(q, 16)); } send('pointerup', pts[25][0], pts[25][1], 0); return true; })()"


def dab_of(rel, at):
    p = run([DUMP, os.path.join(FX, rel), str(at)])
    if p.returncode:
        sys.exit(f'{rel}: {p.stderr}')
    return json.loads(p.stdout), p.stderr.strip()


def stroke(out, theme, key, label, rel, at):
    dab, note = dab_of(rel, at)
    name = f'stroke-{key}'
    bname = re.search(r'using (.*)$', note).group(1)
    b64 = base64.b64encode(open(os.path.join(FX, rel), 'rb').read()).decode()
    wave = [[400 + i * 20, 450 + int(70 * math.sin(i / 3.2))] for i in range(0, 26)]
    steps = [
        {'eval': "__frameling.dock.applyWorkspace('draw'); __framelingPixel.newSprite('picture', 420); true"},
        {'wait': 900},
        {'eval': "if (window.__shotTheme) __frameling.prefs.set({ theme: window.__shotTheme }); __frameling.store().update('paper', (d) => { d.background = '#ffffff'; }); __frameling.store().setUi({ tool: 'pixel-brush', color: '#2f2f3a' }); __framelingSoft.edge('smooth'); true"},
        {'key': 'Escape'},
        {'wait': 500},
        {'eval': f"__brushImport.show({json.dumps(b64)}, {json.dumps(os.path.basename(rel))})"},
        {'wait': 1200},
        {'eval': "document.querySelector('.io-modal .io-primary').click(); true"},
        {'wait': 600},
        {'eval': f"__frameling.run('view.zoom100'); const l = __brushes.list('pixel').find((p) => p.name === {json.dumps(bname)}); __brushes.use(l.id); true"},
        {'wait': 700},
        {'eval': STROKE},
        {'wait': 500},
        {'eval': "const b = document.querySelector('.cv-root').getBoundingClientRect(); console.error('LOG CANVAS ' + JSON.stringify([Math.round(b.x), Math.round(b.y), Math.round(b.width), Math.round(b.height)])); true"},
        {'wait': 200},
    ]
    el, log = electron(name, theme, steps)
    rect = log_json(log, 'CANVAS')
    script = os.path.join(WORK, f'{name}.json')
    pts = [[60 + i * 13, 70 + 38 * math.sin(i / 3.2), 0.25 + 0.6 * math.sin(i / 24 * 3.14159)] for i in range(0, 26)]
    shot = os.path.join(WORK, f'{name}-native.png')
    json.dump({'doc': {'width': 420, 'height': 160, 'pixelSize': 1, 'background': '#ffffff'}, 'brush': dab, 'colour': '#2f2f3a', 'strokes': [{'path': pts, 'speed': 0.5}], 'zoom': 1.0, 'frameMs': 16.7, 'shot': shot}, open(script, 'w'))
    na = native_demo(name, theme, script, shot)
    nrect = (140, 46, 860, 578)
    ebox = (rect[0] + rect[2] // 2 - 360, rect[1] + rect[3] // 2 - 140, rect[0] + rect[2] // 2 + 360, rect[1] + rect[3] // 2 + 140) if rect else None
    nbox = (nrect[0] + nrect[2] // 2 - 360, nrect[1] + nrect[3] // 2 - 140, nrect[0] + nrect[2] // 2 + 360, nrect[1] + nrect[3] // 2 + 140) if nrect else None
    side_by_side(os.path.join(out, f'stroke-{key}-{theme}.png'), el, na, f'A stroke with a brush from a {label} file ({theme}): {note}', ebox, nbox)


def main():
    args = [a for a in sys.argv[1:] if not a.startswith('--')]
    out = os.path.abspath(args[0]) if args else os.path.join(ROOT, 'brand', 'ab', 'native-brush-import')
    themes = [t for t in args[1:] if t in ('dark', 'light')] or ['dark', 'light']
    only = (sys.argv[sys.argv.index('--only') + 1].split(',') if '--only' in sys.argv else ['summary', 'stroke'])
    os.makedirs(out, exist_ok=True)
    try:
        for t in themes:
            for key, label, rel, at in KINDS:
                if 'summary' in only:
                    summary(out, t, key, label, rel)
                if 'stroke' in only:
                    stroke(out, t, key, label, rel, at)
    finally:
        shutil.rmtree(WORK, ignore_errors=True)


main()
