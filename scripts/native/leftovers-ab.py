#!/usr/bin/env python3
"""The native leftovers of 2026-12-03, three across: today's Electron app, the native app before, the native app after.

    python3 scripts/native/leftovers-ab.py <outDir> --before <frameling binary> [--after <binary>] [--only a,b] [--themes dark,light]

It borrows the harness of look-fixes-2-ab.py (hidden X display, throwaway settings, Electron through scripts/shoot.cjs) and swaps in its
own cases. Each case is `esteps` (Electron steps after the drawing opens), native flags, and a crop.
"""
import importlib.util, json, os, sys

HERE = os.path.dirname(os.path.abspath(__file__))
out_dir = sys.argv[1]
rest = sys.argv[2:]
sys.argv = ['look-fixes-2-ab.py', out_dir] + rest
spec = importlib.util.spec_from_file_location('lf2', os.path.join(HERE, 'look-fixes-2-ab.py'))
lf = importlib.util.module_from_spec(spec)
spec.loader.exec_module(lf)

HERO = lf.HERO
RUN = lambda cmd: {'eval': f"__frameling.run({json.dumps(cmd)}); true"}
CLICK_TEXT = lambda sel, text: {'eval': "(() => { const b = [...document.querySelectorAll(%s)].find((e) => e.textContent.trim().startsWith(%s)); b && b.click(); return !!b; })()" % (json.dumps(sel), json.dumps(text))}
CARD = lambda title: CLICK_TEXT('.ex-card', title)
MORE = {'eval': "document.querySelector('.ex-more')?.click(); true"}
SETTLE = [{'wait': 700}, {'move': [700, 5]}, {'wait': 300}]

CASES = {
    'export-each': dict(file=HERO, flags=['--show', 'exportboards:each:png'], crop=(160, 20, 1240, 880), themes=('dark', 'light'),
                        esteps=[RUN('artboards.export'), {'wait': 1200}] + SETTLE),
    'export-joined': dict(file=HERO, flags=['--show', 'exportboards:joined:gif'], crop=(160, 20, 1240, 880), themes=('dark', 'light'),
                          esteps=[RUN('file.export'), {'wait': 1200}, MORE, {'wait': 300}, CARD('Animated GIF'), {'wait': 300}, CLICK_TEXT('.ab-export-modes button', 'All in order'), {'wait': 500}] + SETTLE),
}
extra = os.path.join(HERE, 'leftovers-cases.py')
if os.path.exists(extra):
    exec(open(extra).read())


def electron_steps(c):
    base = [{'eval': "__frameling.prefs.set({showWelcome:false, firstDrawn:true}); true"}, {'key': 'Escape'}, {'wait': 600}]
    if 'file' in c:
        base += [{'eval': f"__framelingIo.openPath({json.dumps(c['file'])})"}, {'wait': 1800}]
    elif 'template' in c:
        base += [{'eval': f"__frameling.template({json.dumps(c['template'])}); true"}, {'wait': 1800}]
    return base + c.get('esteps', [])


lf.CASES.clear()
lf.CASES.update(CASES)
lf.electron_steps = electron_steps
lf.main()
