#!/usr/bin/env python3
"""Pixel-layer dry media at three sizes, the native app before and after the grain follows the brush.

    python3 scripts/native/dry-grain-ab.py <outDir> --before <frameling binary> --after <frameling binary> [--themes dark,light]

Each run is the native app on a hidden X display of its own (never the desktop someone is using), with a throwaway settings folder,
playing a scripted pen (FRAMELING_DAB_DEMO, draw/dab/demo.rs): soft pastel on rough paper and chalk on laid paper, each at a small, the
usual and a big size. The usual size is the medium's own, where the grain must look the same before and after.
"""
import json, os, shutil, subprocess, sys, tempfile
from PIL import Image, ImageDraw, ImageFont

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
W, H = 1400, 900


def arg(name, default=None):
    return sys.argv[sys.argv.index(name) + 1] if name in sys.argv else default


OUT = os.path.abspath(sys.argv[1])
BEFORE, AFTER = arg('--before'), arg('--after')
THEMES = arg('--themes', 'dark,light').split(',')
PAGE = {'light': '#f2e9d6', 'dark': '#26252d'}
INK = {'soft-pastel': ['#d6483f', '#ee6a5f'], 'chalk': ['#2a2830', '#f1ede2']}
# medium, paper, the three sizes (small, usual, big)
ROWS = [('soft-pastel', 'rough', [10, 26, 52]), ('chalk', 'laid', [8, 18, 36])]
DELAY = 10


def wave(x0, x1, y, amp, n):
    import math
    return [[round(x0 + (x1 - x0) * i / (n - 1)), round(y + amp * math.sin(i / (n - 1) * math.pi * 2)), 0.75] for i in range(n)]


def script(theme, shot):
    dark = 1 if theme == 'dark' else 0
    strokes = []
    for r, (medium, paper, sizes) in enumerate(ROWS):
        for c, size in enumerate(sizes):
            x0 = 30 + c * 195
            strokes.append({'tool': 'charcoal', 'colour': INK[medium][dark], 'media': {'medium': medium, 'paper': paper, 'size': size},
                            'mouse': False, 'events': [[i * DELAY, p[0], p[1], p[2]] for i, p in enumerate(wave(x0, x0 + 130, 70 + r * 220, 36, 44))]})
    return {'doc': {'width': 600, 'height': 400, 'pixelSize': 1, 'background': PAGE[theme]}, 'tool': 'charcoal', 'eventMs': DELAY, 'frameMs': 33.0, 'shot': shot, 'strokes': strokes}


def run(binary, tag, theme, work):
    shot = os.path.join(work, f'{tag}-{theme}.png')
    cfg = os.path.join(work, f'cfg-{tag}-{theme}')
    os.makedirs(cfg, exist_ok=True)
    json.dump({'theme': theme, 'look': 'cosy', 'showWelcome': False, 'firstDrawn': True, 'onboarded': True}, open(os.path.join(cfg, 'shell.json'), 'w'))
    f = os.path.join(work, f'{tag}-{theme}.json')
    json.dump(script(theme, shot), open(f, 'w'))
    env = dict(os.environ, FRAMELING_CONFIG_DIR=cfg, FRAMELING_DAB_DEMO=f, FRAMELING_AUDIO='null', WGPU_BACKEND='vulkan')
    env.pop('FRAMELING_INGEST_KEY', None)
    subprocess.run(['xvfb-run', '-a', '-s', f'-screen 0 {W}x{H}x24', binary, '--size', f'{W}x{H}', '--theme', theme], env=env, capture_output=True, text=True, timeout=300)
    return shot


def label(im, texts, font):
    d = ImageDraw.Draw(im)
    for (x, y), t, colour in texts:
        d.text((x, y), t, fill=colour, font=font)


def main():
    os.makedirs(OUT, exist_ok=True)
    work = tempfile.mkdtemp(prefix='drygrain-')
    font = ImageFont.truetype('/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf', 20)
    big = ImageFont.truetype('/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf', 26)
    for theme in THEMES:
        both = []
        for title, binary, tag in (('Before: the grain stays one size', BEFORE, 'before'), ('After: the grain grows with the brush', AFTER, 'after')):
            raw = run(binary, tag, theme, work)
            if not os.path.exists(raw):
                print('no picture', tag, theme)
                continue
            # The page is 600 by 400 where the app puts it; shown twice as big, with whole pixels kept sharp.
            im = Image.open(raw).convert('RGB').crop((303, 166, 903, 566)).resize((1200, 800), Image.NEAREST)
            ink = (255, 255, 255) if theme == 'dark' else (30, 28, 34)
            marks = []
            for r, (medium, _paper, sizes) in enumerate(ROWS):
                marks.append(((24, 40 + r * 440 - 24 + 2 * (70 - 70)), medium.replace('-', ' '), ink))
                for c, size in enumerate(sizes):
                    note = f'{size} px' + (' (the usual)' if c == 1 else '')
                    marks.append(((40 + c * 380, 70 * 2 + r * 440 + 120), note, ink))
            label(im, marks, font)
            im.save(os.path.join(OUT, f'dry-grain-{tag}-{theme}.png'))
            open(os.path.join(OUT, f'dry-grain-{tag}-{theme}.txt'), 'w').write(title + '. Soft pastel on rough paper (top) and chalk on laid paper (bottom) on a pixel layer, each at a small, the usual and a big width, native app, ' + theme + ' theme.\n')
            both.append((title, im))
        if len(both) == 2:
            w, h = both[0][1].size
            out = Image.new('RGB', (w * 2 + 12, h + 40), (128, 128, 128))
            d = ImageDraw.Draw(out)
            for i, (t, im) in enumerate(both):
                d.text((10 + i * (w + 12), 8), t, fill=(255, 255, 255), font=big)
                out.paste(im, (i * (w + 12), 40))
            out.save(os.path.join(OUT, f'dry-grain-side-by-side-{theme}.png'))
            open(os.path.join(OUT, f'dry-grain-side-by-side-{theme}.txt'), 'w').write('Pixel-layer dry media at three widths, before (left) and after (right) the paper grain follows the brush. The usual width (middle of each row) keeps the grain it had; smaller brushes get finer grain, bigger ones coarser.\n')
    shutil.rmtree(work, ignore_errors=True)


if __name__ == '__main__':
    main()
