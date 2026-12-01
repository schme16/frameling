#!/usr/bin/env python3
"""The "Canvas size and speed" window in both apps, for before and after pictures.

    python3 scripts/native/canvas-size-ab.py shoot <tag> <outDir>      (tag is "before" or "after")
    python3 scripts/native/canvas-size-ab.py compose <outDir> <finalDir>

`shoot` opens the window in the Electron app (scripts/shoot.cjs, built `dist/`) and the native one (native/scripts/capture-side.sh, built
debug binary) on the same animated drawing, in millimetres so the dots-per-inch box shows too, in both themes, both looks, at the big window
and at the smallest window today's app allows (800 x 560). Each window is cropped out of its picture into <outDir>/<app>-<tag>-<theme>-<look>-<size>.png.
`compose` puts before and after side by side. Everything runs on a hidden X display, never the desktop. Needs `npm run build`, `cargo build -p fl-app`
in native/, ImageMagick and Python with PIL.
"""
import json, os, re, subprocess, sys, tempfile
from PIL import Image, ImageDraw, ImageFont, ImageChops

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
NATIVE = os.path.join(ROOT, 'native')
DOC = os.path.join(NATIVE, 'goldens', 'render', 'docs', 'folder-nested.frameling')
SIZES = {'big': (1400, 900), 'small': (800, 560)}
XVFB = ['xvfb-run', '-a', '-s', '-screen 0 1600x1000x24']
PAD = 14


def shoot_electron(tag, out, work):
    for size, (w, h) in SIZES.items():
        variants = []
        for theme in ('dark', 'light'):
            for look in ('cosy', 'crisp'):
                name = f'{theme}-{look}'
                steps = [
                    {'eval': "window.__frameling.prefs.set({units:'mm'})"},
                    {'eval': f"__framelingIo.openPath({json.dumps(DOC)})"},
                    {'wait': 2500},
                    {'eval': "__frameling.run('document.settings')"},
                    {'wait': 1200},
                    {'eval': "console.error('RECT ' + JSON.stringify(document.querySelector('.ds-modal').getBoundingClientRect()))"},
                    {'wait': 300},
                ]
                f = os.path.join(work, f'e-{name}-{size}.json')
                json.dump(steps, open(f, 'w'))
                variants.append(f'e-{name}-{size}:{look}:{theme}:{f}')
        env = dict(os.environ, SHOT_SHOW='1', SHOT_W=str(w), SHOT_H=str(h))
        r = subprocess.run(XVFB + ['npx', 'electron', 'scripts/shoot.cjs', work] + variants, cwd=ROOT, env=env, capture_output=True, text=True, timeout=900)
        rects = []
        for blk in r.stdout.split('shot ')[1:]:
            m = re.search(r'RECT (\{.*?\})', blk)
            if m:
                rects.append((blk.split()[0], m.group(1)))
        for v, rect in rects:
            rc = json.loads(rect)
            im = Image.open(os.path.join(work, v + '.png')).convert('RGB')
            box = (max(0, int(rc['x']) - PAD), max(0, int(rc['y']) - PAD), min(im.width, int(rc['x'] + rc['width']) + PAD), min(im.height, int(rc['y'] + rc['height']) + PAD))
            name = v.replace('e-', '', 1)
            theme, look, sz = name.split('-')
            im.crop(box).save(os.path.join(out, f'electron-{tag}-{theme}-{look}-{sz}.png'))
            print('electron', tag, theme, look, sz, 'window', int(rc['width']), 'x', int(rc['height']))
        if len(rects) != len(variants):
            print(r.stdout[-1500:], r.stderr[-800:])


def shoot_native(tag, out, work):
    for size, (w, h) in SIZES.items():
        for theme in ('dark', 'light'):
            for look in ('cosy', 'crisp'):
                name = f'n-{theme}-{look}-{size}'
                steps = os.path.join(work, name + '.sh')
                open(steps, 'w').write(f'pause 2\nkey ctrl+alt+c\npause 1.5\nmove {w - 5} {h - 5}\npause 0.5\nshot {name}\n')
                env = dict(os.environ, OUT=work, SETTLE='2', FRAMELING_THEME=theme, FRAMELING_LOOK=look, FRAMELING_UNITS='mm', SIZE=f'{w}x{h}')
                subprocess.run([os.path.join(NATIVE, 'scripts', 'capture-side.sh'), steps, DOC], cwd=NATIVE, env=env, capture_output=True, text=True, timeout=240)
                im = Image.open(os.path.join(work, name + '.png')).convert('RGB')
                crop_native(im).save(os.path.join(out, f'native-{tag}-{theme}-{look}-{size}.png'))
                print('native', tag, theme, look, size)


def crop_native(im):
    """The window is 540 wide in the middle of the picture, on a dimmed page. Its height is the run of panel colour down a column just inside its left edge."""
    w, h = im.size
    px = im.load()
    cx, cy = w // 2, h // 2
    x = cx - 262
    panel = px[x, cy]
    def near(y):
        return sum(abs(p - q) for p, q in zip(px[x, y], panel)) < 12
    def run(step):
        y, miss = cy, 0
        while 0 < y + step < h - 1:
            y += step
            if near(y):
                miss = 0
            else:
                miss += 1
                if miss > 3:
                    return y - step * miss
        return y
    top, bottom = run(-1), run(1)
    return im.crop((max(0, cx - 270 - PAD), max(0, top - PAD), min(w, cx + 270 + PAD), min(h, bottom + PAD)))


def label(txt, width, font):
    img = Image.new('RGB', (width, 30), (24, 24, 28))
    ImageDraw.Draw(img).text((10, 6), txt, fill=(235, 235, 235), font=font)
    return img


def compose(out, final):
    os.makedirs(final, exist_ok=True)
    fp = '/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf'
    font = ImageFont.truetype(fp, 15) if os.path.exists(fp) else ImageFont.load_default()
    for app in ('electron', 'native'):
        for theme in ('dark', 'light'):
            for look in ('cosy', 'crisp'):
                for size in SIZES:
                    a = os.path.join(out, f'{app}-before-{theme}-{look}-{size}.png')
                    b = os.path.join(out, f'{app}-after-{theme}-{look}-{size}.png')
                    if not (os.path.exists(a) and os.path.exists(b)):
                        continue
                    ia, ib = Image.open(a), Image.open(b)
                    gap = 20
                    wid = ia.width + ib.width + gap
                    hei = max(ia.height, ib.height) + 30
                    sheet = Image.new('RGB', (wid, hei), (24, 24, 28))
                    sheet.paste(label(f'{app} before', ia.width, font), (0, 0))
                    sheet.paste(label(f'{app} after', ib.width, font), (ia.width + gap, 0))
                    sheet.paste(ia, (0, 30))
                    sheet.paste(ib, (ia.width + gap, 30))
                    sheet.save(os.path.join(final, f'{app}-{theme}-{look}-{size}.png'))


if __name__ == '__main__':
    cmd = sys.argv[1]
    if cmd == 'shoot':
        tag, out = sys.argv[2], os.path.abspath(sys.argv[3])
        os.makedirs(out, exist_ok=True)
        work = tempfile.mkdtemp(prefix='csc-')
        which = sys.argv[4] if len(sys.argv) > 4 else 'both'
        if which in ('both', 'electron'):
            shoot_electron(tag, out, work)
        if which in ('both', 'native'):
            shoot_native(tag, out, work)
    elif cmd == 'compose':
        compose(os.path.abspath(sys.argv[2]), os.path.abspath(sys.argv[3]))
