// Measures the Electron timeline header at a run of panel widths and writes native/goldens/timeline/header-widths.json.gz, which
// the native header's test (fl-app, timeline/header_widths.rs) holds the native header to.
//
//   npm run build && xvfb-run -a -s "-screen 0 2200x1000x24" npx electron scripts/native/header-widths.cjs [out.json]
//
// For each state (nothing extra, a play range, a light table, both) and each width, widest first (so the fold level is the one a
// header narrowing in front of you picks), it records every shown child of `.tl-header` with its width, the groups' inner parts,
// the fold the app chose, and the width the header needs at every one of the 12 levels (what `neededWidth` measures, found by
// setting data-folded and data-bare by hand the way the app's own fold search does). The panel is narrowed with max-width on
// `.tl-root`, so each width is exact; the container queries in timeline.css see it as the container.
const { app, BrowserWindow, ipcMain } = require('electron');
const gpu = require('../lib/gpu.cjs');
gpu.use('software', { noGpu: true });
const fs = require('node:fs');
const path = require('node:path');
const { installIpcStubs } = require('../ipc-stubs.cjs');

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const ROOT = path.join(__dirname, '..', '..');
const OUT = process.argv.find((a, i) => i > 1 && a.endsWith('.json') || a.endsWith('.json.gz')) || path.join(ROOT, 'native', 'goldens', 'timeline', 'header-widths.json.gz');
const DOC = path.join(ROOT, 'native', 'goldens', 'render', 'docs', 'kitchen-sink-no-effects.frameling');

// Widest first, with each container query's edge on both sides (1240, 1180, 1040, 960, 860).
const WIDTHS = [1400, 1300, 1241, 1240, 1200, 1181, 1180, 1100, 1041, 1040, 1000, 961, 960, 900, 861, 860, 854, 820, 760, 700];
const STATES = [
  { name: 'plain', setup: '' },
  { name: 'play range', setup: '__frameling.store().update("range", (d) => { d.inOut = { start: 2, end: 9 }; })' },
  { name: 'light table', setup: '__frameling.store().setUi({ lightTable: { frame: 0, opacity: 0.4 } })' },
  { name: 'play range and light table', setup: '__frameling.store().update("range", (d) => { d.inOut = { start: 2, end: 9 }; }); __frameling.store().setUi({ lightTable: { frame: 0, opacity: 0.4 } })' },
];
const FOLD_STEPS = ['pingpong', 'sound', 'clean', 'fit', 'edit', 'hold', 'onion', 'zoom'];
const WORD_STEPS = ["onion", "frame"];

// What to measure, in the page. `level` null reads the header as the app left it.
const MEASURE = `((levels) => {
  const h = document.querySelector('.tl-header');
  const root = document.querySelector('.tl-root');
  const shown = (el) => getComputedStyle(el).display !== 'none';
  const w = (el) => Math.round(el.getBoundingClientRect().width * 100) / 100;
  const key = (el) => el.getAttribute('data-testid') || el.getAttribute('data-step') || el.className || el.tagName;
  const inner = (el) => [...el.querySelectorAll('button, input, .tl-group-label, .tl-counter-frame, .tl-counter-time, .tl-fps span, .tl-chip-long, .tl-chip-short, .tl-btn-text')].filter((c) => {
    for (let p = c; p && p !== h; p = p.parentElement) if (!shown(p)) return false;
    return true;
  }).map((c) => ({ key: key(c), w: w(c) }));
  const children = () => [...h.children].filter(shown).map((c, i) => ({ i, tag: c.tagName.toLowerCase(), cls: c.className, step: c.getAttribute('data-step'), sep: c.getAttribute('data-sep'), testid: c.getAttribute('data-testid'), w: w(c), inner: inner(c) }));
  const cs = getComputedStyle(h);
  const needed = () => {
    let n = 0;
    let sum = (parseFloat(cs.paddingLeft) || 0) + (parseFloat(cs.paddingRight) || 0);
    for (const c of h.children) {
      if (!shown(c)) continue;
      n++;
      if (!c.classList.contains('tl-grow')) sum += c.getBoundingClientRect().width;
    }
    return sum + (parseFloat(cs.columnGap) || 0) * Math.max(0, n - 1);
  };
  const actual = { folded: h.getAttribute('data-folded') || '', bare: h.getAttribute('data-bare') || '' };
  const out = { container: root.getBoundingClientRect().width, client: h.clientWidth, gap: parseFloat(cs.columnGap), padding: [parseFloat(cs.paddingLeft), parseFloat(cs.paddingRight)], actual, children: children(), neededNow: needed() };
  out.needed = levels.map((lv) => {
    h.setAttribute('data-folded', lv.folded);
    h.setAttribute('data-bare', lv.bare);
    return { level: lv.level, needed: Math.round(needed() * 100) / 100, children: children() };
  });
  h.setAttribute('data-folded', actual.folded);
  h.setAttribute('data-bare', actual.bare);
  return out;
})`;

const levels = [];
for (let l = 0; l < WORD_STEPS.length + FOLD_STEPS.length + 1; l++) {
  levels.push({ level: l, bare: WORD_STEPS.slice(0, Math.min(l, WORD_STEPS.length)).join(' '), folded: FOLD_STEPS.slice(0, Math.max(0, l - WORD_STEPS.length)).join(' ') });
}

app.setPath('userData', fs.mkdtempSync(path.join(require('node:os').tmpdir(), 'frameling-hw-')));
app.on('window-all-closed', () => {});
app.whenReady().then(async () => {
  await gpu.confirmOrExit();
  installIpcStubs(ipcMain, {
    'files:read': (_e, p) => (typeof p === 'string' && p.endsWith('.frameling') && fs.existsSync(p) ? { bytes: new Uint8Array(fs.readFileSync(p)), path: p } : { error: 'No such file.' }),
  });
  const win = new BrowserWindow({
    width: 2100, height: 900, useContentSize: true, show: true, x: 0, y: 0, paintWhenInitiallyHidden: true,
    webPreferences: { preload: path.join(ROOT, 'dist', 'preload', 'preload.cjs'), contextIsolation: true, sandbox: true, additionalArguments: ['--frameling-version=shot'], backgroundThrottling: false },
  });
  const page = path.join(ROOT, 'dist', 'renderer', 'index.html');
  await win.loadFile(page, { query: { debug: '1' } });
  const js = (code) => win.webContents.executeJavaScript(code);
  await js(`localStorage.clear(); localStorage.setItem('frameling.prefs.v1', ${JSON.stringify(JSON.stringify({ theme: 'dark', look: 'cosy', showWelcome: false, onboarded: true }))}); true`);
  await win.loadFile(page, { query: { debug: '1' } });
  await sleep(1500);
  await js(`__framelingIo.openPath(${JSON.stringify(DOC)})`);
  await sleep(1500);
  await js('__frameling.store().setUi({ frame: 6 }); true');
  const fonts = await js('document.fonts.ready.then(() => [...document.fonts].filter((f) => f.status === "loaded").map((f) => f.family + " " + f.weight))');
  const meta = await js('(() => { const d = __frameling.store().get().doc; return { length: d.length, fps: d.fps, layers: d.layers.length, activeLayer: (d.layers.find((l) => l.id === __frameling.store().get().ui.activeLayerId) || {}).name || null, topLayer: d.layers[d.layers.length - 1].name, holdText: document.querySelector(".tl-hold-menu strong").textContent }; })()');
  const result = { doc: 'kitchen-sink-no-effects', frame: 7, ...meta, fonts, foldSteps: FOLD_STEPS, wordSteps: WORD_STEPS, states: [] };
  for (const st of STATES) {
    await js(`__frameling.store().update("reset", (d) => { delete d.inOut; }); __frameling.store().setUi({ lightTable: null, pingPong: false }); __frameling.prefs.set({ cleanTimeline: false }); document.querySelector('.tl-root').style.maxWidth = ''; true`);
    await sleep(300);
    if (st.setup) await js(st.setup + '; true');
    const widths = [];
    for (const wd of WIDTHS) {
      await js(`document.querySelector('.tl-root').style.maxWidth = '${wd}px'; true`);
      await sleep(350);
      const m = await js(`${MEASURE}(${JSON.stringify(levels)})`);
      widths.push({ width: wd, ...m });
      console.log(`${st.name} ${wd}: container ${m.container} folded [${m.actual.folded}] bare [${m.actual.bare}] needed ${m.neededNow.toFixed(1)}`);
    }
    result.states.push({ name: st.name, widths });
  }
  fs.mkdirSync(path.dirname(OUT), { recursive: true });
  fs.writeFileSync(OUT, OUT.endsWith('.gz') ? require('node:zlib').gzipSync(JSON.stringify(result), { level: 9 }) : JSON.stringify(result));
  console.log(`wrote ${OUT}`);
  app.exit(0);
});
