#!/usr/bin/env python3
"""Text in the exports and the new text looks, Electron on the left and native on the right, in both themes.

    python3 native/scripts/text-ab2.py [outDir]        (default brand/ab/native-text-2)

Lottie and Moving SVG: today's file (written in Chromium, native/goldens/text/exports.json.gz) and the native file (`frameling --export`),
each played in a browser page (lottie-web, Chromium) at frame 8 of the wave text. PDF: both drawn by poppler (pdftoppm). Colour emoji and
the fallback bold letters: today's picture and the native one (the native renders are the ones `cargo test -p fl-render --test
text_goldens` keeps in native/target/text-renders). Needs `npm run build` not at all, but cargo build -p fl-app, xvfb-run, poppler, PIL.
"""
import base64, gzip, json, os, subprocess, sys, tempfile
from PIL import Image, ImageDraw, ImageFont

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
OUT = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(ROOT, 'brand', 'ab', 'native-text-2')
BIN = os.environ.get('BIN', os.path.join(ROOT, 'native', 'target', 'debug', 'frameling'))
XVFB = ['xvfb-run', '-a', '-s', '-screen 0 1600x1000x24']
GOLD = os.path.join(ROOT, 'native', 'goldens', 'text')
os.makedirs(OUT, exist_ok=True)

THEMES = {'dark': ((24, 24, 32), (232, 230, 240), (46, 46, 58)), 'light': ((246, 244, 250), (40, 36, 52), (210, 206, 222))}


def sh(cmd, **kw):
    r = subprocess.run(cmd, capture_output=True, text=True, **kw)
    if r.returncode:
        print('failed:', cmd[:3], (r.stdout + r.stderr)[-400:])
    return r


def font(size):
    for p in ('/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf', '/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf'):
        if os.path.exists(p):
            return ImageFont.truetype(p, size)
    return ImageFont.load_default()


def sheet(left, right, dest, title, theme, pad=20):
    """Two pictures with their names over them, on the theme's own colour."""
    bg, fg, edge = THEMES[theme]
    a, b = Image.open(left).convert('RGB'), Image.open(right).convert('RGB')
    h = max(a.height, b.height)
    head = 44
    im = Image.new('RGB', (a.width + b.width + pad * 3, h + head + pad), bg)
    d = ImageDraw.Draw(im)
    f = font(18)
    d.text((pad, 12), 'Electron (today)', fill=fg, font=f)
    d.text((pad * 2 + a.width, 12), 'Native', fill=fg, font=f)
    for img, x in ((a, pad), (b, pad * 2 + a.width)):
        d.rectangle((x - 2, head - 2, x + img.width + 1, head + img.height + 1), outline=edge, width=2)
        im.paste(img, (x, head))
    im.save(dest)


def flat(path, dest, bg=(255, 255, 255)):
    im = Image.open(path).convert('RGBA')
    base = Image.new('RGBA', im.size, bg + (255,))
    base.alpha_composite(im)
    base.convert('RGB').save(dest)
    return dest


def main():
    notes = []
    exp = json.load(gzip.open(os.path.join(GOLD, 'exports.json.gz')))
    cases = {c['name']: c for c in exp['cases']}
    with tempfile.TemporaryDirectory() as work:
        # ---- the files: today's from the golden, native's from the command line.
        jobs, pdfs = [], []
        for name, fmt, ext in (('anim-wave', 'lottie', 'json'), ('anim-wave', 'svganim', 'svg'), ('fonts', 'pdf', 'pdf')):
            c = cases[name]
            doc = os.path.join(GOLD, c['doc'])
            e = os.path.join(work, f'e-{fmt}.{ext}')
            n = os.path.join(work, f'n-{fmt}.{ext}')
            if fmt == 'lottie':
                open(e, 'w').write(c['lottie'])
            elif fmt == 'svganim':
                open(e, 'w').write(c['svg'])
            else:
                open(e, 'wb').write(base64.b64decode(c['pdf']))
            args = [BIN, doc, '--export', n, '--format', fmt] + (['--frame', '0'] if fmt == 'pdf' else [])
            sh(args, env=dict(os.environ, FRAMELING_EXPORT_QUIET='1'))
            if fmt == 'pdf':
                pdfs.append((e, n))
            else:
                jobs.append({'kind': 'lottie' if fmt == 'lottie' else 'svg', 'fmt': fmt, 'e': e, 'n': n})
        play = []
        for j in jobs:
            for side in ('e', 'n'):
                play.append({'kind': j['kind'], 'file': j[side], 'out': os.path.join(work, f'{side}-{j["fmt"]}'), 'frames': 9, 'fps': 12, 'width': 480, 'height': 150})
        cfg = os.path.join(work, 'jobs.json')
        json.dump(play, open(cfg, 'w'))
        sh(XVFB + ['npx', 'electron', 'scripts/native/ab3-play.cjs', cfg], cwd=ROOT, timeout=600)
        pics = {}
        for j in jobs:
            pics[j['fmt']] = (os.path.join(work, f'e-{j["fmt"]}', '0008.png'), os.path.join(work, f'n-{j["fmt"]}', '0008.png'))
        for e, n in pdfs:
            for side, f in (('e', e), ('n', n)):
                sh(['pdftoppm', '-png', '-r', '96', '-singlefile', f, os.path.join(work, f'{side}-pdf')])
            pics['pdf'] = (os.path.join(work, 'e-pdf.png'), os.path.join(work, 'n-pdf.png'))
        # ---- the pictures made by the renderer.
        render = os.path.join(ROOT, 'native', 'target', 'text-renders')
        for name in ('emoji', 'fallback-bold'):
            e = flat(os.path.join(GOLD, f'{name}.png'), os.path.join(work, f'e-{name}.png'))
            n = flat(os.path.join(render, f'{name}.png'), os.path.join(work, f'n-{name}.png'))
            pics[name] = (e, n)
        captions = {
            'lottie': 'Text in a Lottie file: the wave text at frame 8, played by lottie-web. Every letter is its own little shape with its own motion.',
            'svganim': 'Text in a Moving SVG: the wave text at frame 8, played by Chromium. The words stay real text.',
            'pdf': 'Text in a PDF: the fonts sheet drawn by poppler. The letters are filled outlines.',
            'emoji': 'Colour emoji drawn at the text size from the emoji font, in regular and bold text.',
            'fallback-bold': 'Letters from a fallback font with no bold (Chinese, Japanese, Thai, Hindi, Korean) are thickened for bold, as the browser does.',
        }
        from PIL import ImageChops, ImageStat
        for k, (e, n) in pics.items():
            ia, ib = Image.open(e).convert('RGB'), Image.open(n).convert('RGB')
            diff = ''
            if ia.size == ib.size:
                diff = f' Mean difference {sum(ImageStat.Stat(ImageChops.difference(ia, ib)).mean) / 3:.2f} of 255.'
            for theme in THEMES:
                sheet(e, n, os.path.join(OUT, f'{k}-{theme}.png'), k, theme)
            notes.append(f'{k}-dark.png, {k}-light.png: {captions[k]} Electron left, native right.{diff}')
    open(os.path.join(OUT, 'notes.txt'), 'w').write('\n'.join(notes) + '\n')
    print('\n'.join(notes))


main()
