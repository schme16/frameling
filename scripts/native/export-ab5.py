#!/usr/bin/env python3
"""The Photoshop and ProRes exports of the native app against the Electron app's, side by side: Electron on the left, native on the right.

    python3 scripts/native/export-ab5.py [outDir] [--only dialogs|files] [--theme dark|light]

Dialogs: the Export window with Photoshop layers and with ProRes video picked, in both themes (the same harness as export-ab2.py).
Files: the kitchen sink without its effects written as PSD by both apps and read back by ImageMagick (a reader that is neither of ours): each
layer's name, blend, opacity, hidden or clipped, and its picture, as a layer sheet in both themes; and the same drawing written as ProRes by
both apps and read by ffprobe (codec, profile, size, frames, pixel format) with the first picture decoded, on a see-through background.
Pictures go to `outDir` (default brand/ab/native-psd-prores), with a note for each in notes.txt. Needs `npm run build`, `cargo build -p fl-app`
in native/, ImageMagick and ffmpeg.
"""
import importlib.util, json, os, re, subprocess, sys, tempfile
from PIL import Image, ImageDraw, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
args = sys.argv[1:]
sys.argv = ['export-ab2.py', '--only', 'none']
spec = importlib.util.spec_from_file_location('ab2', os.path.join(HERE, 'export-ab2.py'))
ab2 = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ab2)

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
OUT = os.path.abspath(positional[0]) if positional else os.path.join(ROOT, 'brand', 'ab', 'native-psd-prores')
ab2.OUT, ab2.THEMES = OUT, themes
os.makedirs(OUT, exist_ok=True)
sh, BIN = ab2.sh, ab2.BIN
NATIVE_DOCS = os.path.join(ab2.NATIVE, 'goldens', 'render', 'docs')
LAYERED = os.path.join(NATIVE_DOCS, os.environ.get('AB_DOC_NAME', 'kitchen-sink-no-effects') + '.frameling')
ab2.DOC = LAYERED
ab2.FORMATS.clear()
ab2.FORMATS.update({
    'psd': ('Photoshop layers', 'The Export window with Photoshop layers picked: what comes across, and the notes under it.'),
    'prores': ('ProRes video', 'The Export window with ProRes video picked: the see-through background and what the file is.'),
})
ab2.CASES[:] = [
    {'name': 'psd', 'frame': 6, 'settings': {'format': 'psd', 'range': 'frame', 'scale': 1}},
    {'name': 'prores', 'frame': 0, 'settings': {'format': 'prores', 'range': 'all', 'scale': 1, 'transparent': True}},
]


def native_exports(work):
    d = os.path.join(work, 'native')
    os.makedirs(d, exist_ok=True)
    env = dict(os.environ, FRAMELING_EXPORT_QUIET='1')
    runs = {
        'psd': [LAYERED, '--export', f'{d}/psd/kitchen.psd', '--format', 'psd', '--frame', '7'],
        'prores': [LAYERED, '--export', f'{d}/prores/kitchen.mov', '--format', 'prores', '--transparent'],
    }
    log = {}
    for name, a in runs.items():
        r = sh([BIN] + a, env=env)
        log[name] = (r.stdout + r.stderr).strip()
    return d, log


def layers_of(psd, tmp):
    """Each layer of a PSD as ImageMagick reads it: (name, width x height + x + y, picture path)."""
    r = sh(['identify', '-format', '%[label]|%wx%h%O|%[opacity]\n', psd])
    rows = []
    for k, line in enumerate(r.stdout.strip().splitlines()):
        if k == 0:
            continue  # the merged picture
        name, geo, _ = (line.split('|') + ['', ''])[:3]
        pic = os.path.join(tmp, f'layer-{k}.png')
        sh(['convert', f'{psd}[{k}]', '-background', 'none', pic])
        rows.append((name, geo, pic if os.path.exists(pic) else None))
    merged = os.path.join(tmp, 'merged.png')
    sh(['convert', f'{psd}[0]', '-background', 'none', merged])
    return rows, merged


def sheet(psd, title, theme, dest, tmp):
    rows, merged = layers_of(psd, tmp)
    bg, fg, soft = ((24, 24, 28), (235, 235, 240), (140, 140, 150)) if theme == 'dark' else ((246, 246, 248), (30, 30, 36), (110, 110, 120))
    f = ab2.label_font()
    th, pad = 56, 8
    w = 560
    out = Image.new('RGB', (w, 34 + (len(rows) + 1) * (th + pad) + pad), bg)
    d = ImageDraw.Draw(out)
    d.text((10, 8), f'{title}: {len(rows)} layers', fill=fg, font=f)
    y = 34
    for name, geo, pic in [('Merged picture', '', merged)] + rows:
        # A checker under each thumbnail so see-through shows.
        chk = Image.new('RGB', (th, th), (200, 200, 200))
        cd = ImageDraw.Draw(chk)
        for cy in range(0, th, 8):
            for cx in range(0, th, 8):
                if (cx // 8 + cy // 8) % 2:
                    cd.rectangle([cx, cy, cx + 7, cy + 7], fill=(150, 150, 150))
        if pic and os.path.exists(pic):
            im = Image.open(pic).convert('RGBA')
            im.thumbnail((th, th))
            chk.paste(im, ((th - im.width) // 2, (th - im.height) // 2), im)
        out.paste(chk, (10, y))
        d.text((10 + th + 10, y + 8), name or '(no name)', fill=fg, font=f)
        d.text((10 + th + 10, y + 32), geo, fill=soft, font=f)
        y += th + pad
    out.save(dest)


def ffprobe_words(f):
    r = sh(['ffprobe', '-v', 'error', '-count_frames', '-select_streams', 'v:0', '-show_entries', 'stream=codec_name,profile,width,height,pix_fmt,nb_read_frames,r_frame_rate', '-of', 'default=nw=1:nk=0', f])
    return ' '.join(r.stdout.split())


def files():
    notes = []
    with tempfile.TemporaryDirectory() as work:
        ndir, nlog = native_exports(work)
        edir = ab2.electron_exports(work)
        ef, nf = ab2.first(os.path.join(edir, 'psd'), '.psd'), ab2.first(os.path.join(ndir, 'psd'), '.psd')
        if ef and nf:
            for theme in themes:
                tmps = []
                for side, f, title in (('e', ef, 'Electron'), ('n', nf, 'Native')):
                    t = os.path.join(work, f'{side}-{theme}-layers')
                    os.makedirs(t, exist_ok=True)
                    dest = os.path.join(work, f'{side}-psd-{theme}.png')
                    sheet(f, title, theme, dest, t)
                    tmps.append(dest)
                fn = f'file-psd-layers-{theme}.png'
                ab2.side_by_side(tmps[0], tmps[1], os.path.join(OUT, fn))
                notes.append(f'{fn}: the kitchen sink (frame 7) as a PSD from each app, read back by ImageMagick (a reader that is neither of ours): the merged picture and then every layer with its name, size and place. Files {os.path.getsize(ef)} and {os.path.getsize(nf)} bytes.')
            for side, f in (('Electron', ef), ('Native', nf)):
                lt = os.path.join(work, side + '-listing')
                os.makedirs(lt, exist_ok=True)
                notes.append(f'psd {side}: ' + ' / '.join(f'{n} {g}' for n, g, _ in layers_of(f, lt)[0]))
        else:
            print('missing psd', ef, nf)
        em, nm = ab2.first(os.path.join(edir, 'prores'), '.mov'), ab2.first(os.path.join(ndir, 'prores'), '.mov')
        if em and nm:
            for side, f in (('Electron', em), ('Native', nm)):
                notes.append(f'prores {side}: ' + ffprobe_words(f) + f' size={os.path.getsize(f)}')
            ok = ab2.video_pair(em, nm, os.path.join(OUT, 'file-prores.mp4'))
            if ok:
                notes.append('file-prores.mp4: the ProRes of each app decoded and put side by side (Electron left, native right), H.264.')
        else:
            print('missing prores', em, nm)
        json.dump({'native': nlog}, open(os.path.join(OUT, 'files-log.json'), 'w'), indent=1)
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
