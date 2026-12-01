#!/usr/bin/env python3
"""The third wave of the native Export window and its files against the Electron app's, side by side: Electron on the left, native on
the right. Formats: Lottie and dotLottie, Moving SVG, PDF, sticker packs.

    python3 scripts/native/export-ab3.py [outDir] [--only dialogs|files] [--theme dark|light]

Dialogs: the Export window with each format picked, in both themes (the same harness as export-ab2.py, so it needs the same things).
Files: the kitchen sink without effects exported by both apps (Electron through its real exporter, native through `frameling --export`),
then put side by side: Lottie and dotLottie played by lottie-web in a real browser page and the moving SVG played by Chromium, each as
an H.264 clip; PDF pages drawn by poppler; the sticker packs as the pictures they hold. Pictures and clips go to `outDir` (default
brand/ab/native-export-3) with a note for each in notes.txt. Needs `npm run build`, `cargo build -p fl-app` in native/, ffmpeg, poppler.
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
OUT = os.path.abspath(positional[0]) if positional else os.path.join(ROOT, 'brand', 'ab', 'native-export-3')
ab2.OUT, ab2.THEMES = OUT, themes
os.makedirs(OUT, exist_ok=True)
sh = ab2.sh
DOC, BIN = ab2.DOC, ab2.BIN
FPS, W, H, FRAMES = 12, 320, 192, 24

FORMATS = {
    'lottie': ('Lottie animation', 'The Export window with Lottie animation picked: the file type, and (when the drawing has Soften or Shadow) the choice to draw them as pictures.'),
    'svganim': ('Moving SVG', 'The Export window with Moving SVG picked: the size, the background, the loop and what carries over.'),
    'pdf': ('PDF', 'The Export window with PDF picked: what carries over, with the layers that turn into pictures listed.'),
    'stickers': ('Sticker and emoji pack', 'The Export window with Sticker and emoji pack picked: which apps, how a drawing that is not square fits.'),
}
ab2.FORMATS.clear()
ab2.FORMATS.update(FORMATS)

SHEET = ab2.SHEET
CASES = [
    {'name': 'lottie', 'frame': 0, 'settings': {'format': 'lottie', 'range': 'all', 'scale': 1, 'transparent': False}},
    {'name': 'dotlottie', 'frame': 0, 'settings': {'format': 'lottie', 'range': 'all', 'scale': 1, 'transparent': False, 'lottieFile': 'dotlottie'}},
    {'name': 'svganim', 'frame': 0, 'settings': {'format': 'svganim', 'range': 'all', 'scale': 1, 'transparent': False}},
    {'name': 'pdf', 'frame': 6, 'settings': {'format': 'pdf', 'range': 'frame', 'scale': 1}},
    {'name': 'stickers', 'frame': 6, 'settings': {'format': 'stickers', 'range': 'frame', 'scale': 1, 'stickerFor': 'slack,telegram,line'}},
]
ab2.CASES[:] = CASES


def native_exports(work):
    d = os.path.join(work, 'native')
    os.makedirs(d, exist_ok=True)
    env = dict(os.environ, FRAMELING_EXPORT_QUIET='1')
    runs = {
        'lottie': ['--export', f'{d}/lottie/kitchen.json', '--format', 'lottie'],
        'dotlottie': ['--export', f'{d}/dotlottie/kitchen.lottie', '--format', 'lottie'],
        'svganim': ['--export', f'{d}/svganim/kitchen.svg', '--format', 'svganim'],
        'pdf': ['--export', f'{d}/pdf/kitchen.pdf', '--format', 'pdf', '--frame', '7'],
        'stickers': ['--export', f'{d}/stickers/kitchen.zip', '--format', 'stickers', '--frame', '7', '--apps', 'slack,telegram,line'],
    }
    log = {}
    import time
    for name, a in runs.items():
        t = time.time()
        r = sh([BIN, DOC] + a, env=env)
        log[name] = {'out': (r.stdout + r.stderr).strip(), 'seconds': round(time.time() - t, 3)}
    return d, log


def lottie_json_from_dotlottie(path):
    """What a dotLottie player does: the animation, with its pictures put back as data addresses."""
    z = zipfile.ZipFile(path)
    names = z.namelist()
    a = next(n for n in names if re.match(r'^(a|animations)/.*\.json$', n))
    data = json.loads(z.read(a))
    for asset in data.get('assets', []):
        p = asset.get('p')
        if isinstance(p, str) and not p.startswith('data:'):
            folder = 'i/' if 'i/' in (asset.get('u') or '') or any(n.startswith('i/') for n in names) else 'images/'
            ext = p.rsplit('.', 1)[-1]
            import base64
            mime = {'png': 'png', 'jpg': 'jpeg', 'webp': 'webp', 'gif': 'gif'}.get(ext, 'png')
            asset['p'] = f'data:image/{mime};base64,' + base64.b64encode(z.read(folder + p)).decode()
            asset['u'] = ''
            asset['e'] = 1
    return json.dumps(data)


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
        elog = json.load(open(os.path.join(edir, 'log.json'))) if os.path.exists(os.path.join(edir, 'log.json')) else {}
        jobs = []
        def find(d, ext):
            return ab2.first(d, ext)
        ej, nj = find(os.path.join(edir, 'lottie'), '.json'), find(os.path.join(ndir, 'lottie'), '.json')
        edl, ndl = find(os.path.join(edir, 'dotlottie'), '.lottie'), find(os.path.join(ndir, 'dotlottie'), '.lottie')
        es, ns = find(os.path.join(edir, 'svganim'), '.svg'), find(os.path.join(ndir, 'svganim'), '.svg')
        conv = os.path.join(work, 'conv'); os.makedirs(conv, exist_ok=True)
        pairs = []
        if ej and nj:
            pairs.append(('lottie', 'lottie', ej, nj))
        if edl and ndl:
            e2, n2 = os.path.join(conv, 'e-dot.json'), os.path.join(conv, 'n-dot.json')
            open(e2, 'w').write(lottie_json_from_dotlottie(edl)); open(n2, 'w').write(lottie_json_from_dotlottie(ndl))
            pairs.append(('dotlottie', 'lottie', e2, n2))
        if es and ns:
            pairs.append(('svganim', 'svg', es, ns))
        for name, kind, e, n in pairs:
            for side, f in (('e', e), ('n', n)):
                jobs.append({'kind': kind, 'file': f, 'out': os.path.join(work, f'{side}-{name}'), 'frames': FRAMES, 'fps': FPS, 'width': W, 'height': H})
        play(work, jobs)
        for name, kind, e, n in pairs:
            ed, nd = os.path.join(work, f'e-{name}'), os.path.join(work, f'n-{name}')
            fn = {'lottie': 'file-lottie.mp4', 'dotlottie': 'file-dotlottie.mp4', 'svganim': 'file-svganim.mp4'}[name]
            ok = clip(ed, nd, os.path.join(OUT, fn))
            diffs = [mean_diff(os.path.join(ed, f'{k:04d}.png'), os.path.join(nd, f'{k:04d}.png')) for k in range(0, FRAMES, 4)]
            diffs = [d for d in diffs if d is not None]
            notes.append(f'{fn}: {name} of the whole kitchen sink, played in a real browser page ({"lottie-web" if kind == "lottie" else "Chromium"}), Electron left and native right, as an H.264 clip. Mean difference between the two over six sampled frames: ' + (', '.join(f'{d:.2f}' for d in diffs) or 'sizes differ') + f' of 255. File sizes {os.path.getsize(e)} and {os.path.getsize(n)} bytes.')
            if name == 'dotlottie':
                notes[-1] += f' dotLottie files: {os.path.getsize(edl)} and {os.path.getsize(ndl)} bytes.'
        # PDF: frame 8, drawn by poppler.
        ep, np_ = find(os.path.join(edir, 'pdf'), '.pdf'), find(os.path.join(ndir, 'pdf'), '.pdf')
        if ep and np_:
            for side, f in (('e', ep), ('n', np_)):
                sh(['pdftoppm', '-png', '-r', '144', '-singlefile', f, os.path.join(work, f'{side}-pdf')])
            ab2.side_by_side(os.path.join(work, 'e-pdf.png'), os.path.join(work, 'n-pdf.png'), os.path.join(OUT, 'file-pdf.png'))
            d = mean_diff(os.path.join(work, 'e-pdf.png'), os.path.join(work, 'n-pdf.png'))
            notes.append(f'file-pdf.png: the PDF of frame 7 of the kitchen sink drawn by poppler (pdftoppm, 144 dpi), Electron left and native right. Mean difference {d:.2f} of 255 where the two have the same size. Files {os.path.getsize(ep)} and {os.path.getsize(np_)} bytes.' if d is not None else 'file-pdf.png: the PDF pages side by side.')
        # Stickers: the pictures each zip holds.
        ez, nz = find(os.path.join(edir, 'stickers'), '.zip'), find(os.path.join(ndir, 'stickers'), '.zip')
        if ez and nz:
            el, nl = ab2.unzip(ez, os.path.join(work, 'e-st')), ab2.unzip(nz, os.path.join(work, 'n-st'))
            picks = [f for f in el if f in nl][:3]
            from PIL import Image as I
            tiles = []
            for side in ('e-st', 'n-st'):
                row = [I.open(os.path.join(work, side, f)).convert('RGBA') for f in picks]
                hh = max((r.height for r in row), default=1)
                strip = I.new('RGB', (sum(r.width for r in row) + 8 * (len(row) + 1), hh + 16), (200, 200, 200))
                x = 8
                for r in row:
                    strip.paste(r, (x, 8), r); x += r.width + 8
                tiles.append(strip)
            for k, t in enumerate(tiles):
                t.save(os.path.join(work, f'tile{k}.png'))
            ab2.side_by_side(os.path.join(work, 'tile0.png'), os.path.join(work, 'tile1.png'), os.path.join(OUT, 'file-stickers.png'))
            sizes = ', '.join(f'{f} {os.path.getsize(os.path.join(work, "e-st", f))} / {os.path.getsize(os.path.join(work, "n-st", f))} bytes' for f in picks)
            notes.append(f'file-stickers.png: three pictures from the sticker zips ({", ".join(picks)}), Electron left and native right. The zips hold {len(el)} files in Electron and {len(nl)} native, {"the same names" if el == nl else "different names: " + str(set(el) ^ set(nl))}. Sizes (Electron / native): {sizes}.')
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
    open(nf, 'w').write('Electron (today) on the left, native on the right, the kitchen sink without effects.\n\n' + '\n'.join(sorted(keep + notes)) + '\n')
    print('\n'.join(notes))


if __name__ == '__main__':
    main()
