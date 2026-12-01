#!/usr/bin/env python3
"""The native Export window and what it writes, against the Electron app's, side by side: Electron on the left, native on the right.

    python3 scripts/native/export-ab.py [outDir] [--only dialogs|files] [--theme dark|light]

Dialogs: the Export window for each format this version makes (GIF, animated PNG, PNG picture, PNG sequence, SVG, sprite sheet), in both
themes, 1400 x 900, the cosy look, on hidden X displays (never the desktop someone is using). Both open the same drawing, the kitchen
sink without its effects (native/goldens/render/docs/kitchen-sink-no-effects.frameling).
Files: that drawing exported by both apps (Electron through its real exporter, native through `frameling --export`), then put side by
side: the PNG of one frame, the SVG drawn by rsvg-convert, the GIF and the animated PNG as H.264 clips, the PNG sequence as a contact
sheet and the sprite sheet with its data file compared. The pictures go to `outDir` (default brand/ab/native-export-1) with a note for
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
OUT = os.path.abspath(positional[0]) if positional else os.path.join(ROOT, 'brand', 'ab', 'native-export-1')
W, H = 1400, 900
XVFB = ['xvfb-run', '-a', '-s', f'-screen 0 {W}x{H}x24']
DOC = os.path.join(NATIVE, 'goldens', 'render', 'docs', 'kitchen-sink-no-effects.frameling')
BIN = os.path.join(NATIVE, 'target', 'debug', 'frameling')

# format id: (the card's title in Electron, the note)
ALL_FORMATS = {
    'gif': ('Animated GIF', 'The Export window with Animated GIF picked: Playback, dither and the 256 colours note.'),
    'apng': ('Animated PNG', 'The Export window with Animated PNG picked (it sits under More formats, so the list is open).'),
    'png': ('PNG picture', 'The Export window with PNG picture picked (More formats open): one frame, the size and the background.'),
    'pngseq': ('PNG sequence', 'The Export window with PNG sequence picked: what to export, size and background.'),
    'svg': ('SVG drawing', 'The Export window with SVG drawing picked (More formats open): one frame as vector shapes.'),
    'sheet': ('Sprite sheet', 'The Export window with Sprite sheet picked: where it is going, what is on it, the layout fields.'),
}
FORMATS = {k: v for k, v in ALL_FORMATS.items() if not os.environ.get('AB_FORMATS') or k in os.environ['AB_FORMATS'].split(',')}
GREYED = {'unity', 'godot', 'css'}


def electron_steps(title):
    pick = f"""(() => {{
      const find = () => [...document.querySelectorAll('.ex-card')].find((b) => b.querySelector('.ex-card-title').textContent.trim().startsWith({json.dumps(title)}));
      if (!find()) document.querySelector('.ex-more')?.click();
      return new Promise((r) => setTimeout(() => {{ find()?.click(); r(!!find()); }}, 200));
    }})()"""
    return [{'eval': "__frameling.prefs.set({showWelcome:false, firstDrawn:true}); true"}, {'key': 'Escape'}, {'wait': 700}, {'key': 'Escape'}, {'wait': 700},
            {'eval': f"__framelingIo.openPath({json.dumps(DOC)})"}, {'wait': 1800},
            {'eval': "__frameling.run('file.export'); true"}, {'wait': 1200}, {'eval': pick}, {'wait': 600}, {'move': [700, 4]}, {'wait': 400}]


def shoot_electron(work, theme):
    for fmt, (title, _) in FORMATS.items():
        f = os.path.join(work, f'e-{fmt}-{theme}.json')
        json.dump(electron_steps(title), open(f, 'w'))
        env = dict(os.environ, SHOT_SHOW='1', SHOT_W=str(W), SHOT_H=str(H))
        subprocess.run(XVFB + ['npx', 'electron', 'scripts/shoot.cjs', work, f'e-{fmt}-{theme}:cosy:{theme}:{f}'], cwd=ROOT, env=env, capture_output=True, text=True, timeout=300)


def shoot_native(work, theme):
    for fmt in FORMATS:
        steps = os.path.join(work, f'n-{fmt}-{theme}.sh')
        open(steps, 'w').write(f'pause 3\nmove 5 5\npause 1\nshot n-{fmt}-{theme}\n')
        cfg = os.path.join(work, f'cfg-{fmt}-{theme}')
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
                e, n = os.path.join(work, f'e-{fmt}-{theme}.png'), os.path.join(work, f'n-{fmt}-{theme}.png')
                if not (os.path.exists(e) and os.path.exists(n)):
                    print('missing', e if not os.path.exists(e) else n)
                    continue
                fn = f'dialog-{fmt}-{theme}.png'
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

CASES = [
    {'name': 'png', 'frame': 6, 'settings': {'format': 'png', 'range': 'frame', 'scale': 1}},
    {'name': 'svg', 'frame': 6, 'settings': {'format': 'svg', 'range': 'frame', 'scale': 1}},
    {'name': 'gif', 'frame': 0, 'settings': {'format': 'gif', 'range': 'all', 'scale': 1}},
    {'name': 'apng', 'frame': 0, 'settings': {'format': 'apng', 'range': 'all', 'scale': 1}},
    {'name': 'pngseq', 'frame': 0, 'settings': {'format': 'pngseq', 'range': 'all', 'scale': 1}},
    {'name': 'sheet', 'frame': 0, 'settings': {'format': 'sheet', 'range': 'all', 'scale': 1, 'transparent': True}},
]


def sh(cmd, **kw):
    r = subprocess.run(cmd, capture_output=True, text=True, **kw)
    return r


def native_exports(work):
    d = os.path.join(work, 'native')
    os.makedirs(d, exist_ok=True)
    env = dict(os.environ, FRAMELING_EXPORT_QUIET='1')
    runs = {
        'png': ['--export', f'{d}/png/kitchen.png', '--frame', '7'],
        'svg': ['--export', f'{d}/svg/kitchen.svg', '--frame', '7'],
        'gif': ['--export', f'{d}/gif/kitchen.gif'],
        'apng': ['--export', f'{d}/apng/kitchen.png', '--format', 'apng'],
        'pngseq': ['--export', f'{d}/pngseq/kitchen.zip'],
        'sheet': ['--export', f'{d}/sheet/', '--format', 'sheet', '--transparent'],
    }
    log = {}
    for name, a in runs.items():
        r = sh([BIN, DOC] + a, env=env)
        log[name] = (r.stdout + r.stderr).strip()
    return d, log


def electron_exports(work):
    d = os.path.join(work, 'electron')
    os.makedirs(d, exist_ok=True)
    script = os.path.join(work, 'export-ab-electron.cjs')
    open(script, 'w').write(ELECTRON_EXPORT)
    env = dict(os.environ, AB_ROOT=ROOT, AB_OUT=d, AB_DOC=DOC, AB_CASES=json.dumps(CASES))
    r = subprocess.run(XVFB + ['npx', 'electron', script], cwd=ROOT, env=env, capture_output=True, text=True, timeout=600)
    if r.returncode:
        print('electron export failed', r.stderr[-600:])
    return d


def first(dirpath, ext):
    for f in sorted(os.listdir(dirpath)):
        if f.lower().endswith(ext):
            return os.path.join(dirpath, f)
    return None


def to_png_from_svg(svg, png, width):
    sh(['rsvg-convert', '-w', str(width), '-o', png, svg])


def clip_pair(e_file, n_file, dest, scale=2):
    """Two animated files as one H.264 clip, Electron on the left and native on the right, at the same pace."""
    flt = f'[0:v]scale=iw*{scale}:ih*{scale}:flags=neighbor,pad=iw+6:ih:0:0:gray[a];[1:v]scale=iw*{scale}:ih*{scale}:flags=neighbor[b];[a][b]hstack,pad=ceil(iw/2)*2:ceil(ih/2)*2:color=gray,format=yuv420p'
    sh(['ffmpeg', '-y', '-loglevel', 'error', '-ignore_loop', '0', '-i', e_file, '-ignore_loop', '0', '-i', n_file, '-filter_complex', flt, '-t', '6', '-c:v', 'libx264', '-pix_fmt', 'yuv420p', '-movflags', '+faststart', dest])


def files():
    notes = []
    with tempfile.TemporaryDirectory() as work:
        edir = electron_exports(work)
        ndir, nlog = native_exports(work)
        os.makedirs(OUT, exist_ok=True)
        # The same files, kept next to the pictures.
        keep = os.path.join(OUT, 'files')
        shutil.rmtree(keep, ignore_errors=True)
        shutil.copytree(edir, os.path.join(keep, 'electron'), ignore=shutil.ignore_patterns('userdata'))
        shutil.copytree(ndir, os.path.join(keep, 'native'))
        # PNG of one frame.
        e, n = first(os.path.join(edir, 'png'), '.png'), first(os.path.join(ndir, 'png'), '.png')
        if e and n:
            side_by_side(e, n, os.path.join(OUT, 'file-png.png'))
            notes.append('file-png.png: the PNG of frame 7 of the kitchen sink (no effects), written by each app.')
        # SVG, drawn by rsvg-convert at 2x.
        e, n = first(os.path.join(edir, 'svg'), '.svg'), first(os.path.join(ndir, 'svg'), '.svg')
        if e and n:
            ep, np_ = os.path.join(work, 'e.svg.png'), os.path.join(work, 'n.svg.png')
            to_png_from_svg(e, ep, 640)
            to_png_from_svg(n, np_, 640)
            side_by_side(ep, np_, os.path.join(OUT, 'file-svg.png'))
            notes.append('file-svg.png: the SVG of frame 7 drawn by rsvg-convert at twice the size; the sleeve bent by bones is a picture in Electron and the same bend as clipped vector triangles natively (the test's SVG generator has no canvas, so its picture is missing there).')
        # GIF and animated PNG as clips.
        e, n = first(os.path.join(edir, 'gif'), '.gif'), first(os.path.join(ndir, 'gif'), '.gif')
        if e and n:
            clip_pair(e, n, os.path.join(OUT, 'file-gif.mp4'))
            notes.append('file-gif.mp4: the GIF of the whole kitchen sink, Electron left and native right, as an H.264 clip (the arm bends in both).')
        e, n = first(os.path.join(edir, 'apng'), '.png'), first(os.path.join(ndir, 'apng'), '.png')
        if e and n:
            clip_pair(e, n, os.path.join(OUT, 'file-apng.mp4'))
            notes.append('file-apng.mp4: the animated PNG of the whole kitchen sink, Electron left and native right, as an H.264 clip.')
        # PNG sequence: the zips unpacked into a contact sheet of the first, middle and last frames.
        for who, d in (('electron', edir), ('native', ndir)):
            z = first(os.path.join(d, 'pngseq'), '.zip')
            if z:
                dest = os.path.join(work, f'seq-{who}')
                os.makedirs(dest, exist_ok=True)
                sh(['unzip', '-oq', z, '-d', dest])
        for who in ('electron', 'native'):
            dest = os.path.join(work, f'seq-{who}')
            pngs = sorted(f for f in os.listdir(dest)) if os.path.isdir(dest) else []
            if pngs:
                pick = [pngs[0], pngs[len(pngs) // 2], pngs[-1]]
                sh(['montage'] + [os.path.join(dest, p) for p in pick] + ['-tile', '3x1', '-geometry', '+4+4', '-background', '#808080', os.path.join(work, f'seq-{who}.png')])
        if os.path.exists(os.path.join(work, 'seq-electron.png')) and os.path.exists(os.path.join(work, 'seq-native.png')):
            side_by_side(os.path.join(work, 'seq-electron.png'), os.path.join(work, 'seq-native.png'), os.path.join(OUT, 'file-pngseq.png'))
            notes.append('file-pngseq.png: the PNG sequence zips unpacked, frames 1, 13 and 24 of each (' + str(len(os.listdir(os.path.join(work, 'seq-native')))) + ' files in the native zip).')
        # Sprite sheet: the pictures side by side, and the data files compared.
        e, n = os.path.join(edir, 'sheet'), os.path.join(ndir, 'sheet')
        ep, np_ = first(e, '.png'), first(n, '.png')
        if ep and np_:
            side_by_side(ep, np_, os.path.join(OUT, 'file-sheet.png'))
            ej, nj = first(e, '.json'), first(n, '.json')
            same = ej and nj and json.load(open(ej)) == json.load(open(nj))
            notes.append('file-sheet.png: the sprite sheet picture (default settings, any engine JSON); the JSON files are ' + ('identical.' if same else 'not identical (see files/).'))
        with open(os.path.join(OUT, 'files-log.json'), 'w') as f:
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
