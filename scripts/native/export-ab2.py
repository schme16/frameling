#!/usr/bin/env python3
"""The native Export window and what it writes, against the Electron app's, side by side: Electron on the left, native on the right.

    python3 scripts/native/export-ab.py [outDir] [--only dialogs|files] [--theme dark|light]

Dialogs: the Export window for each format this version makes (GIF, animated PNG, PNG picture, PNG sequence, SVG, sprite sheet), in both
themes, 1400 x 900, the cosy look, on hidden X displays (never the desktop someone is using). Both open the same drawing, the kitchen
sink without its effects (native/goldens/render/docs/kitchen-sink-no-effects.frameling).
Files: that drawing exported by both apps (Electron through its real exporter, native through `frameling --export`), then put side by
side: the PNG of one frame, the SVG drawn by rsvg-convert, the GIF and the animated PNG as H.264 clips, the PNG sequence as a contact
sheet and the sprite sheet with its data file compared. The pictures go to `outDir` (default brand/ab/native-export-2) with a note for
each in notes.txt. Needs `npm run build` (the Electron side reads dist/), `cargo build -p fl-app` in native/, ImageMagick, ffmpeg and
rsvg-convert.
"""
import json, os, shutil, subprocess, sys, tempfile
from PIL import Image, ImageDraw, ImageFont

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
NATIVE = os.path.join(ROOT, 'native')
argv = sys.argv[1:]
ONLY = None
THEMES = ('dark', 'light')
positional = []
i = 0
while i < len(argv):
    if argv[i] == '--only':
        ONLY = argv[i + 1]
        i += 2
    elif argv[i] == '--theme':
        THEMES = (argv[i + 1],)
        i += 2
    else:
        positional.append(argv[i])
        i += 1
OUT = os.path.abspath(positional[0]) if positional else os.path.join(ROOT, 'brand', 'ab', 'native-export-2')
W, H = 1400, 900
XVFB = ['xvfb-run', '-a', '-s', f'-screen 0 {W}x{H}x24']
DOC = os.path.join(NATIVE, 'goldens', 'render', 'docs', 'kitchen-sink-no-effects.frameling')
BIN = os.path.join(NATIVE, 'target', 'debug', 'frameling')

# format id: (the card's title in Electron, the note)
ALL_FORMATS = {
    'jpeg': ('JPEG picture', 'The Export window with JPEG picture picked: the frame, the size, the background that gets painted in, and the quality slider.'),
    'webp': ('WebP picture', 'The Export window with WebP picture picked: the playback loop, lossless and the quality slider.'),
    'contact': ('Contact sheet', 'The Export window with Contact sheet picked: the page size, pictures per row, light or dark page and the numbers.'),
    'icons': ('App icon set', 'The Export window with App icon set picked: which parts to make, how a drawing that is not square fits.'),
    'favicon': ('Favicon set', 'The Export window with Favicon set picked: what you get in the zip.'),
    'mp4': ('MP4 video', 'The Export window with MP4 video picked (Electron needs a computer whose Chromium can make H.264; where it cannot, the card is greyed there).'),
    'webm': ('WebM video', 'The Export window with WebM video picked: the codec choice and what this computer will make it with.'),
    'sheet:unity': ('Sprite sheet', 'The Export window with Sprite sheet for Unity picked.'),
    'sheet:css': ('Sprite sheet', 'The Export window with Sprite sheet for a web page (CSS) picked.'),
    'sheet:godot': ('Sprite sheet', 'The Export window with Sprite sheet for Godot picked.'),
}
FORMATS = {k: v for k, v in ALL_FORMATS.items() if not os.environ.get('AB_FORMATS') or k in os.environ['AB_FORMATS'].split(',')}


def electron_steps(title, engine=None):
    pick = f"""(() => {{
      const find = () => [...document.querySelectorAll('.ex-card')].find((b) => b.querySelector('.ex-card-title').textContent.trim().startsWith({json.dumps(title)}));
      if (!find()) document.querySelector('.ex-more')?.click();
      return new Promise((r) => setTimeout(() => {{ find()?.click(); r(!!find()); }}, 200));
    }})()"""
    return [{'eval': "__frameling.prefs.set({showWelcome:false, firstDrawn:true}); true"}, {'key': 'Escape'}, {'wait': 700}, {'key': 'Escape'}, {'wait': 700},
            {'eval': f"__framelingIo.openPath({json.dumps(DOC)})"}, {'wait': 1800},
            {'eval': "__frameling.run('file.export'); true"}, {'wait': 1200}, {'eval': pick}, {'wait': 600}] + ([{'eval': f"document.querySelector('[data-testid=\"export.engine.{engine}\"]')?.click(); true"}, {'wait': 500}] if engine else []) + [{'move': [700, 4]}, {'wait': 400}]


def shoot_electron(work, theme):
    for fmt, (title, _) in FORMATS.items():
        f = os.path.join(work, f'e-{fmt}-{theme}.json')
        json.dump(electron_steps(title, fmt.split(':')[1] if ':' in fmt else None), open(f, 'w'))
        env = dict(os.environ, SHOT_SHOW='1', SHOT_W=str(W), SHOT_H=str(H))
        subprocess.run(XVFB + ['npx', 'electron', 'scripts/shoot.cjs', work, f'e-{fmt.replace(chr(58), chr(95))}-{theme}:cosy:{theme}:{f}'], cwd=ROOT, env=env, capture_output=True, text=True, timeout=300)


def shoot_native(work, theme):
    for fmt in FORMATS:
        k = fmt.replace(':', '_')
        steps = os.path.join(work, f'n-{k}-{theme}.sh')
        open(steps, 'w').write(f'pause 3\nmove 5 5\npause 1\nshot n-{k}-{theme}\n')
        cfg = os.path.join(work, f'cfg-{k}-{theme}')
        os.makedirs(cfg, exist_ok=True)
        env = dict(os.environ, OUT=work, SETTLE='2', FRAMELING_THEME=theme, FRAMELING_CONFIG_DIR=cfg, FRAMELING_ELECTRON_DIR=os.path.join(work, 'no-electron'), SIZE=f'{W}x{H}')
        r = subprocess.run([os.path.join(NATIVE, 'scripts', 'capture.sh'), steps, DOC, '--show', f'export:{fmt}'], cwd=NATIVE, env=env, capture_output=True, text=True, timeout=180)
        if r.returncode:
            print('native failed', fmt, r.stderr[-300:])


def label_font():
    fp = '/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf'
    return ImageFont.truetype(fp, 15) if os.path.exists(fp) else ImageFont.load_default()


def side_by_side(left, right, dest, la='Electron', lb='Native'):
    a, b = Image.open(left).convert('RGB'), Image.open(right).convert('RGB')
    gap, head = 12, 28
    out = Image.new('RGB', (a.width + b.width + gap, max(a.height, b.height) + head), (128, 128, 128))
    d = ImageDraw.Draw(out)
    f = label_font()
    d.text((8, 5), la, fill=(255, 255, 255), font=f)
    d.text((a.width + gap + 8, 5), lb, fill=(255, 255, 255), font=f)
    out.paste(a, (0, head))
    out.paste(b, (a.width + gap, head))
    out.save(dest)


def dialogs():
    notes = []
    for theme in THEMES:
        with tempfile.TemporaryDirectory() as work:
            shoot_electron(work, theme)
            shoot_native(work, theme)
            for fmt, (_, note) in FORMATS.items():
                k = fmt.replace(':', '_')
                e, n = os.path.join(work, f'e-{k}-{theme}.png'), os.path.join(work, f'n-{k}-{theme}.png')
                if not (os.path.exists(e) and os.path.exists(n)):
                    print('missing', e if not os.path.exists(e) else n)
                    continue
                fn = f'dialog-{k}-{theme}.png'
                side_by_side(e, n, os.path.join(OUT, fn))
                notes.append(f'{fn}: {note}')
    return notes


# ---------------------------------------------------------------- the files

ELECTRON_EXPORT = r"""
const { app, BrowserWindow } = require('electron');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const root = process.env.AB_ROOT, out = process.env.AB_OUT, doc = process.env.AB_DOC;
const gpu = require(path.join(root, 'scripts/lib/gpu.cjs'));
gpu.use('software', {});
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let win;
const ev = (js) => win.webContents.executeJavaScript(js, true);
(async () => {
  app.setPath('userData', path.join(out, 'userdata'));
  process.env.FRAMELING_DEV_URL = pathToFileURL(path.join(root, 'dist/renderer/index.html')).href + '?debug=1';
  require(path.join(root, 'dist/main/main.cjs'));
  app.on('browser-window-created', (_e, w) => { w.webContents.setBackgroundThrottling(false); });
  await app.whenReady();
  for (let i = 0; i < 100 && !BrowserWindow.getAllWindows().length; i++) await sleep(100);
  win = BrowserWindow.getAllWindows()[0];
  for (let i = 0; i < 200; i++) { try { if (await ev('!!(window.__framelingExport && window.__framelingIo && window.__frameling)')) break; } catch {} await sleep(100); }
  await ev(`__frameling.prefs.set({showWelcome:false, firstDrawn:true})`);
  await ev(`__framelingIo.openPath(${JSON.stringify(doc)})`);
  await sleep(1500);
  const base = await ev('__framelingExport.defaults()');
  const cases = JSON.parse(process.env.AB_CASES);
  const log = {};
  for (const c of cases) {
    const dir = path.join(out, c.name);
    fs.mkdirSync(dir, { recursive: true });
    process.env.FRAMELING_AUTOMATION_DIR = dir;
    await ev(`__framelingExport.setFrame(${c.frame ?? 0})`);
    const settings = { ...base, ...c.settings };
    const t0 = Date.now();
    const r = await ev(`__framelingExport.run(${JSON.stringify(settings)})`);
    log[c.name] = { ...r, wall: Date.now() - t0 };
  }
  fs.writeFileSync(path.join(out, 'log.json'), JSON.stringify(log, null, 1));
  app.exit(0);
})().catch((e) => { console.error(e); app.exit(1); });
"""

SHEET = {'columns': 0, 'padding': 0, 'trim': False, 'pot': False, 'dedupe': True, 'json': False, 'godot': False, 'godotScene': False, 'godotPath': ''}
CASES = [
    {'name': 'jpeg', 'frame': 6, 'settings': {'format': 'jpeg', 'range': 'frame', 'scale': 1}},
    {'name': 'webp', 'frame': 0, 'settings': {'format': 'webp', 'range': 'all', 'scale': 1, 'transparent': False, 'webpLossless': False}},
    {'name': 'contact', 'frame': 0, 'settings': {'format': 'contact', 'range': 'all', 'scale': 1}},
    {'name': 'icons', 'frame': 6, 'settings': {'format': 'icons', 'range': 'frame', 'scale': 1}},
    {'name': 'favicon', 'frame': 6, 'settings': {'format': 'favicon', 'range': 'frame', 'scale': 1}},
    {'name': 'mp4', 'frame': 0, 'settings': {'format': 'mp4', 'range': 'all', 'scale': 1}},
    {'name': 'webm', 'frame': 0, 'settings': {'format': 'webm', 'range': 'all', 'scale': 1}},
    {'name': 'sheet-css', 'frame': 0, 'settings': {'format': 'sheet', 'range': 'all', 'scale': 1, 'transparent': True, 'sheet': {**SHEET, 'engine': 'css'}}},
    {'name': 'sheet-unity', 'frame': 0, 'settings': {'format': 'sheet', 'range': 'all', 'scale': 1, 'transparent': True, 'sheet': {**SHEET, 'engine': 'unity'}}},
    {'name': 'sheet-godot', 'frame': 0, 'settings': {'format': 'sheet', 'range': 'all', 'scale': 1, 'transparent': True, 'sheet': {**SHEET, 'engine': 'godot', 'godot': True, 'godotScene': True}}},
]
ONLY_CASES = [c for c in os.environ.get('AB_CASES_ONLY', '').split(',') if c]
if ONLY_CASES:
    CASES = [c for c in CASES if c['name'] in ONLY_CASES]


def sh(cmd, **kw):
    return subprocess.run(cmd, capture_output=True, text=True, **kw)


def native_exports(work):
    d = os.path.join(work, 'native')
    os.makedirs(d, exist_ok=True)
    env = dict(os.environ, FRAMELING_EXPORT_QUIET='1')
    runs = {
        'jpeg': ['--export', f'{d}/jpeg/kitchen.jpg', '--frame', '7'],
        'webp': ['--export', f'{d}/webp/kitchen.webp', '--lossy'],
        'contact': ['--export', f'{d}/contact/kitchen.png', '--format', 'contact'],
        'icons': ['--export', f'{d}/icons/kitchen.zip', '--format', 'icons', '--frame', '7'],
        'favicon': ['--export', f'{d}/favicon/kitchen.zip', '--format', 'favicon', '--frame', '7'],
        'mp4': ['--export', f'{d}/mp4/kitchen.mp4'],
        'webm': ['--export', f'{d}/webm/kitchen.webm'],
        'sheet-css': ['--export', f'{d}/sheet-css/', '--format', 'sheet', '--engine', 'css', '--no-json', '--transparent'],
        'sheet-unity': ['--export', f'{d}/sheet-unity/', '--format', 'sheet', '--engine', 'unity', '--transparent'],
        'sheet-godot': ['--export', f'{d}/sheet-godot/', '--format', 'sheet', '--engine', 'godot', '--scene', '--no-json', '--transparent'],
    }
    log = {}
    for name, a in runs.items():
        if ONLY_CASES and name not in ONLY_CASES:
            continue
        r = sh([BIN, DOC] + a, env=env)
        log[name] = (r.stdout + r.stderr).strip()
    return d, log


def electron_exports(work):
    d = os.path.join(work, 'electron')
    os.makedirs(d, exist_ok=True)
    script = os.path.join(work, 'export-ab-electron.cjs')
    open(script, 'w').write(ELECTRON_EXPORT)
    env = dict(os.environ, AB_ROOT=ROOT, AB_OUT=d, AB_DOC=DOC, AB_CASES=json.dumps(CASES))
    r = subprocess.run(XVFB + ['npx', 'electron', script], cwd=ROOT, env=env, capture_output=True, text=True, timeout=900)
    if r.returncode:
        print('electron export failed', r.stderr[-600:])
    return d


def first(dirpath, ext):
    if not os.path.isdir(dirpath):
        return None
    for f in sorted(os.listdir(dirpath)):
        if f.lower().endswith(ext):
            return os.path.join(dirpath, f)
    return None


def webp_frames(src, dest):
    """The frames of an animated WebP as numbered PNGs, with the frame rate they were made at."""
    os.makedirs(dest, exist_ok=True)
    im = Image.open(src)
    n, total = 0, 0
    for i in range(getattr(im, 'n_frames', 1)):
        im.seek(i)
        total += im.info.get('duration', 83)
        im.convert('RGBA').save(os.path.join(dest, f'{i:04d}.png'))
        n += 1
    return n, 1000.0 * n / max(total, 1)


def video_pair(e_file, n_file, dest, scale=2):
    """Two videos as one H.264 clip, Electron on the left and native on the right, decoded and put side by side."""
    flt = f'[0:v]scale=iw*{scale}:ih*{scale}:flags=neighbor,pad=iw+6:ih:0:0:gray[a];[1:v]scale=iw*{scale}:ih*{scale}:flags=neighbor[b];[a][b]hstack,pad=ceil(iw/2)*2:ceil(ih/2)*2:color=gray,format=yuv420p'
    r = sh(['ffmpeg', '-y', '-loglevel', 'error', '-i', e_file, '-i', n_file, '-filter_complex', flt, '-t', '6', '-c:v', 'libx264', '-pix_fmt', 'yuv420p', '-movflags', '+faststart', dest])
    return r.returncode == 0


def probe_line(f):
    r = sh(['ffprobe', '-v', 'error', '-show_entries', 'stream=codec_name,width,height,pix_fmt,nb_frames,r_frame_rate:format=duration,size', '-of', 'default=nw=1:nk=0', f])
    return ' '.join(r.stdout.split())


def unzip(z, dest):
    os.makedirs(dest, exist_ok=True)
    sh(['unzip', '-oq', z, '-d', dest])
    out = []
    for root, _, fs in os.walk(dest):
        for f in fs:
            out.append(os.path.relpath(os.path.join(root, f), dest))
    return sorted(out)


def files():
    notes = []
    with tempfile.TemporaryDirectory() as work:
        edir = electron_exports(work)
        ndir, nlog = native_exports(work)
        os.makedirs(OUT, exist_ok=True)
        keep = os.path.join(OUT, 'files')
        shutil.rmtree(keep, ignore_errors=True)
        shutil.copytree(edir, os.path.join(keep, 'electron'), ignore=shutil.ignore_patterns('userdata'))
        shutil.copytree(ndir, os.path.join(keep, 'native'))
        P = lambda *a: os.path.join(OUT, *a)
        # JPEG
        e, n = first(os.path.join(edir, 'jpeg'), '.jpg'), first(os.path.join(ndir, 'jpeg'), '.jpg')
        if e and n:
            side_by_side(e, n, P('file-jpeg.png'))
            notes.append(f'file-jpeg.png: the JPEG of frame 7 at quality 90, written by each app ({os.path.getsize(e)} bytes in Electron, {os.path.getsize(n)} native).')
        # Moving WebP as a clip (lossy, quality 85)
        e, n = first(os.path.join(edir, 'webp'), '.webp'), first(os.path.join(ndir, 'webp'), '.webp')
        if e and n:
            clips = []
            for who, f in (('e', e), ('n', n)):
                frames_dir = os.path.join(work, f'webp-{who}')
                count, fps = webp_frames(f, frames_dir)
                mp = os.path.join(work, f'webp-{who}.mp4')
                sh(['ffmpeg', '-y', '-loglevel', 'error', '-framerate', f'{fps:.3f}', '-i', os.path.join(frames_dir, '%04d.png'), '-vf', 'pad=ceil(iw/2)*2:ceil(ih/2)*2,format=yuv420p', '-c:v', 'libx264', mp])
                clips.append((mp, count))
            if all(os.path.exists(c[0]) for c in clips):
                video_pair(clips[0][0], clips[1][0], P('file-webp.mp4'))
                notes.append(f'file-webp.mp4: the moving WebP (lossy, quality 85) of the whole kitchen sink, Electron left and native right ({os.path.getsize(e)} and {os.path.getsize(n)} bytes; {clips[0][1]} and {clips[1][1]} frames stored, repeats stored once).')
        # Contact sheet
        e, n = first(os.path.join(edir, 'contact'), '.png'), first(os.path.join(ndir, 'contact'), '.png')
        if e and n:
            side_by_side(e, n, P('file-contact.png'))
            notes.append('file-contact.png: the contact sheet of the whole kitchen sink (medium pictures, light page, numbers on); the page words use the font each app carries.')
        # Icons and favicon
        for kind in ('icons', 'favicon'):
            e, n = first(os.path.join(edir, kind), '.zip'), first(os.path.join(ndir, kind), '.zip')
            if e and n:
                ef, nf = unzip(e, os.path.join(work, f'{kind}-e')), unzip(n, os.path.join(work, f'{kind}-n'))
                pick = [x for x in ef if x.endswith('.png')]
                pick = [pick[i] for i in sorted({0, len(pick) // 2, len(pick) - 1})]
                for who, d in (('e', f'{kind}-e'), ('n', f'{kind}-n')):
                    sh(['montage'] + [os.path.join(work, d, p) for p in pick if os.path.exists(os.path.join(work, d, p))] + ['-tile', f'{len(pick)}x1', '-geometry', '+6+6', '-background', '#808080', os.path.join(work, f'{kind}-{who}.png')])
                if os.path.exists(os.path.join(work, f'{kind}-e.png')) and os.path.exists(os.path.join(work, f'{kind}-n.png')):
                    side_by_side(os.path.join(work, f'{kind}-e.png'), os.path.join(work, f'{kind}-n.png'), P(f'file-{kind}.png'))
                notes.append(f'file-{kind}.png: three of the pictures in the {kind} zip ({", ".join(pick)}), each app\'s own; the zips hold {len(ef)} files in Electron and {len(nf)} native, ' + ('the same names.' if ef == nf else 'with these differences: ' + ', '.join(sorted(set(ef) ^ set(nf))) + '.'))
        # Videos
        for kind in ('mp4', 'webm'):
            e, n = first(os.path.join(edir, kind), '.' + kind), first(os.path.join(ndir, kind), '.' + kind)
            if e and n and video_pair(e, n, P(f'file-{kind}.mp4')):
                notes.append(f'file-{kind}.mp4: the {kind.upper()} of the whole kitchen sink, Electron left and native right, decoded and re-encoded as an H.264 clip. Electron: {probe_line(e)}. Native: {probe_line(n)}.')
            elif n and not e:
                notes.append(f'file-{kind}: Electron made no {kind.upper()} here (its encoder is not available under this display); native: {probe_line(n)}.')
        # Sprite sheets for each engine
        for eng in ('css', 'unity', 'godot'):
            e, n = os.path.join(edir, f'sheet-{eng}'), os.path.join(ndir, f'sheet-{eng}')
            ep, np_ = first(e, '.png'), first(n, '.png')
            if ep and np_:
                side_by_side(ep, np_, P(f'file-sheet-{eng}.png'))
                ef = sorted(os.listdir(e)) if os.path.isdir(e) else []
                nf = sorted(os.listdir(n)) if os.path.isdir(n) else []
                same = [f for f in nf if f in ef and f != 'log.json' and not f.endswith('.png') and open(os.path.join(e, f), 'rb').read() == open(os.path.join(n, f), 'rb').read()]
                diff = [f for f in nf if f in ef and not f.endswith('.png') and f not in same]
                notes.append(f'file-sheet-{eng}.png: the sheet picture for {eng}; files {", ".join(nf)}; text files identical byte for byte: {", ".join(same) or "none"}' + (f'; different: {", ".join(diff)}' if diff else '') + '.')
        with open(P('files-log.json'), 'w') as f:
            json.dump({'native': nlog, 'electron': json.load(open(os.path.join(edir, 'log.json'))) if os.path.exists(os.path.join(edir, 'log.json')) else None}, f, indent=1)
    return notes


def main():
    os.makedirs(OUT, exist_ok=True)
    notes = []
    if ONLY in (None, 'dialogs'):
        notes += dialogs()
    if ONLY in (None, 'files'):
        notes += files()
    nf = os.path.join(OUT, 'notes.txt')
    old = open(nf).read().splitlines() if os.path.exists(nf) else []
    keep = [l for l in old[2:] if l and not any(l.startswith(n.split(':')[0] + ':') for n in notes)]
    open(nf, 'w').write('Electron (today) on the left, native on the right, the kitchen sink without effects.\n\n' + '\n'.join(sorted(keep + notes)) + '\n')
    print('\n'.join(notes))


if __name__ == '__main__':
    main()
