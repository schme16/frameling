#!/usr/bin/env python3
"""The Illustrator export and Lottie's baked effect pictures of the native app against the Electron app's, side by side: Electron on the
left, native on the right.

    python3 scripts/native/export-ab4.py [outDir] [--only dialogs|files] [--theme dark|light]

Dialogs: the Export window with Illustrator picked (several frames), in both themes (the same harness as export-ab2.py).
Files: a layered drawing (the kitchen sink without effects) written as .ai by both apps and opened in a PDF viewer (poppler's pdftoppm: the
page every other program sees), then a drawing with Colour adjust, Outline and Drop shadow written as Lottie by both apps and played by
lottie-web in a real browser page, as an H.264 clip. Pictures and clips go to `outDir` (default brand/ab/native-export-4), with a note for
each in notes.txt. Needs `npm run build`, `cargo build -p fl-app` in native/, ffmpeg, poppler.
"""
import importlib.util, json, os, re, shutil, subprocess, sys, tempfile, zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
args = sys.argv[1:]
sys.argv = ['export-ab2.py', '--only', 'none'] + [a for a in args if a not in ('--only',)][:0]
spec = importlib.util.spec_from_file_location('ab2', os.path.join(HERE, 'export-ab2.py'))
ab2 = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ab2)
from PIL import Image

only, themes, positional = None, ('dark', 'light'), []
i = 0
while i < len(args):
    if args[i] == '--only':
        only = args[i + 1]; i += 2
    elif args[i] == '--theme':
        themes = (args[i + 1],); i += 2
    else:
        positional.append(args[i]); i += 1
ROOT = ab2.ROOT
OUT = os.path.abspath(positional[0]) if positional else os.path.join(ROOT, 'brand', 'ab', 'native-export-4')
ab2.OUT, ab2.THEMES = OUT, themes
os.makedirs(OUT, exist_ok=True)
sh = ab2.sh
DOC, BIN = ab2.DOC, ab2.BIN
FPS, W, H, FRAMES = 12, 320, 192, 24

FORMATS = {
    'ai': ('Illustrator', 'The Export window with Illustrator picked, on a drawing of several frames: what several frames become, and what carries over.'),
}
ab2.FORMATS.clear()
ab2.FORMATS.update(FORMATS)

NATIVE_DOCS = os.path.join(ab2.NATIVE, 'goldens', 'render', 'docs')
LAYERED = os.path.join(NATIVE_DOCS, 'kitchen-sink-no-effects.frameling')
EFFECTS = os.path.join(NATIVE_DOCS, 'fx-stack.frameling')
ab2.DOC = LAYERED
ab2.CASES[:] = [
    {'name': 'ai', 'frame': 6, 'settings': {'format': 'ai', 'range': 'frame', 'scale': 1}},
    {'name': 'ai-artboards', 'frame': 0, 'settings': {'format': 'ai', 'range': 'all', 'scale': 1, 'aiFrames': 'artboards'}},
]
EFFECT_CASES = [
    {'name': 'lottie', 'frame': 0, 'settings': {'format': 'lottie', 'range': 'all', 'scale': 1, 'transparent': False}},
]


def native_exports(work):
    d = os.path.join(work, 'native')
    os.makedirs(d, exist_ok=True)
    env = dict(os.environ, FRAMELING_EXPORT_QUIET='1')
    runs = {
        'ai': [LAYERED, '--export', f'{d}/ai/kitchen.ai', '--format', 'ai', '--frame', '7'],
        'ai-artboards': [LAYERED, '--export', f'{d}/ai-artboards/kitchen.ai', '--format', 'ai', '--ai-frames', 'artboards', '--all'],
        'lottie': [EFFECTS, '--export', f'{d}/lottie/effects.json', '--format', 'lottie'],
    }
    log = {}
    import time
    for name, a in runs.items():
        t = time.time()
        r = sh([BIN] + a, env=env)
        log[name] = {'out': (r.stdout + r.stderr).strip(), 'seconds': round(time.time() - t, 3)}
    return d, log


def play(work, jobs):
    cfg = os.path.join(work, 'jobs.json')
    json.dump(jobs, open(cfg, 'w'))
    r = subprocess.run(ab2.XVFB + ['npx', 'electron', 'scripts/native/ab3-play.cjs', cfg], cwd=ROOT, capture_output=True, text=True, timeout=900)
    if r.returncode:
        print('play failed', r.stderr[-500:])


def clip(left_dir, right_dir, dest):
    """Two folders of frames as one H.264 clip, Electron on the left, native on the right."""
    flt = '[0:v]scale=iw*2:ih*2:flags=neighbor,pad=iw+6:ih:0:0:gray[a];[1:v]scale=iw*2:ih*2:flags=neighbor[b];[a][b]hstack,pad=ceil(iw/2)*2:ceil(ih/2)*2:color=gray,format=yuv420p'
    r = sh(['ffmpeg', '-y', '-loglevel', 'error', '-framerate', str(FPS), '-i', os.path.join(left_dir, '%04d.png'), '-framerate', str(FPS), '-i', os.path.join(right_dir, '%04d.png'), '-filter_complex', flt, '-c:v', 'libx264', '-pix_fmt', 'yuv420p', '-movflags', '+faststart', dest])
    return r.returncode == 0


def mean_diff(a, b):
    ia, ib = Image.open(a).convert('RGB'), Image.open(b).convert('RGB')
    if ia.size != ib.size:
        return None
    from PIL import ImageChops, ImageStat
    return sum(ImageStat.Stat(ImageChops.difference(ia, ib)).mean) / 3


def files():
    notes = []
    with tempfile.TemporaryDirectory() as work:
        ndir, nlog = native_exports(work)
        edir = ab2.electron_exports(work)
        ab2.DOC = EFFECTS
        ab2.CASES[:] = EFFECT_CASES
        edir2 = ab2.electron_exports(os.path.join(work, 'fx'))  # its own folder so the first run's files stay
        ab2.DOC = LAYERED
        elog = {}
        for d in (edir, edir2):
            lf = os.path.join(d, 'log.json')
            if os.path.exists(lf):
                elog.update(json.load(open(lf)))
        # The .ai files as a PDF viewer shows them (every program that is not Illustrator reads the PDF part).
        for name, frames, note in (('ai', 'frame 7', 'one frame, with the layers and folders kept'), ('ai-artboards', 'every frame as an artboard', 'every frame side by side')):
            ef, nf = ab2.first(os.path.join(edir, name), '.ai'), ab2.first(os.path.join(ndir, name), '.ai')
            if not (ef and nf):
                print('missing .ai', name)
                continue
            for side, f in (('e', ef), ('n', nf)):
                sh(['pdftoppm', '-png', '-r', '144', '-f', '1', '-l', '1', '-singlefile', f, os.path.join(work, f'{side}-{name}')])
            fn = f'file-{name}.png'
            ab2.side_by_side(os.path.join(work, f'e-{name}.png'), os.path.join(work, f'n-{name}.png'), os.path.join(OUT, fn))
            d = mean_diff(os.path.join(work, f'e-{name}.png'), os.path.join(work, f'n-{name}.png'))
            notes.append(f'{fn}: the .ai of the kitchen sink ({frames}: {note}) drawn by poppler (pdftoppm, 144 dpi), Electron left and native right. Mean difference {d:.2f} of 255 where the two have the same size. Files {os.path.getsize(ef)} and {os.path.getsize(nf)} bytes.' if d is not None else f'{fn}: the .ai pages side by side.')
        # Lottie with effects baked into pictures, played by lottie-web.
        ej = ab2.first(os.path.join(edir2, 'lottie'), '.json')
        nj = ab2.first(os.path.join(ndir, 'lottie'), '.json')
        if ej and nj:
            jobs = [{'kind': 'lottie', 'file': f, 'out': os.path.join(work, f'{s}-lottie'), 'frames': FRAMES, 'fps': FPS, 'width': W, 'height': H} for s, f in (('e', ej), ('n', nj))]
            play(work, jobs)
            ed, nd = os.path.join(work, 'e-lottie'), os.path.join(work, 'n-lottie')
            ok = clip(ed, nd, os.path.join(OUT, 'file-lottie-effects.mp4'))
            diffs = [mean_diff(os.path.join(ed, f'{k:04d}.png'), os.path.join(nd, f'{k:04d}.png')) for k in range(0, FRAMES, 4)]
            diffs = [x for x in diffs if x is not None]
            for k in (0, 12):
                if os.path.exists(os.path.join(ed, f'{k:04d}.png')):
                    ab2.side_by_side(os.path.join(ed, f'{k:04d}.png'), os.path.join(nd, f'{k:04d}.png'), os.path.join(OUT, f'file-lottie-effects-{k}.png'))
            notes.append('file-lottie-effects.mp4: the Lottie of a drawing with Colour adjust, Outline and Drop shadow (Lottie has no word for the first two, so they are pictures) played in a real browser page (lottie-web), Electron left and native right, as an H.264 clip. Mean difference between the two over six sampled frames: ' + (', '.join(f'{x:.2f}' for x in diffs) or 'sizes differ') + f' of 255. File sizes {os.path.getsize(ej)} and {os.path.getsize(nj)} bytes.')
        with open(os.path.join(OUT, 'files-log.json'), 'w') as f:
            json.dump({'native': nlog, 'electron': elog}, f, indent=1)
    return notes


def main():
    notes = []
    if only in (None, 'dialogs'):
        notes += ab2.dialogs()
    if only in (None, 'files'):
        notes += files()
    nf = os.path.join(OUT, 'notes.txt')
    old = open(nf).read().splitlines() if os.path.exists(nf) else []
    keep = [l for l in old[2:] if l and not any(l.startswith(n.split(':')[0] + ':') for n in notes)]
    open(nf, 'w').write('Electron (today) on the left, native on the right.\n\n' + '\n'.join(sorted(keep + notes)) + '\n')
    print('\n'.join(notes))


if __name__ == '__main__':
    main()
