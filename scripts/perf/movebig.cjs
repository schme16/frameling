// Moving a big picked selection in the built Electron app, timed in the page while a real pointer (xdotool, from outside) drags it.
// Driven by native/scripts/move_perf.py, which also runs the native app the same way, so the two are measured alike.
//
//   MOVEBIG_DOC=/abs/move.frameling MOVEBIG_OUT=/abs/result.json [MOVEBIG_THEME=dark|light] [MOVEBIG_DRAGS=3] [GPU_MODE=card|software] \
//     xvfb-run -a npx electron scripts/perf/movebig.cjs
//
// It prints READY when the drawing is open (the driver then finds the page and starts dragging), waits for MOVEBIG_DRAGS drags to be
// let go, and writes for each drag the animation frames' start times, the pointer moves with the time each reached the page, the
// event-timing entries (input to the next paint, only those over 16 ms) and the long animation frames. The card needs the two graphics
// variables of the perf skill in front of the command; GPU_MODE=software is the drawing on the processor with no GPU process (SwiftShader with a GPU process is far slower than any real machine, so it is no measure).
const { app, BrowserWindow, ipcMain } = require('electron');
const gpu = require('../lib/gpu.cjs');
// Software here is what the screenshot harness uses (no GPU process, the page drawn on the processor); the card is the real one.
if (process.env.GPU_MODE === 'software') gpu.use('software', { noGpu: true }); else gpu.use('card');
const fs = require('node:fs');
const path = require('node:path');
const { installIpcStubs } = require('../ipc-stubs.cjs');

const doc = process.env.MOVEBIG_DOC;
const out = process.env.MOVEBIG_OUT;
const theme = process.env.MOVEBIG_THEME || 'dark';
const drags = Number(process.env.MOVEBIG_DRAGS || 3);
const width = Number(process.env.SHOT_W || 1400);
const height = Number(process.env.SHOT_H || 900);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
// A page that is still settling (a reload, a hook not there yet) can fail a script once: try again a few times.
async function run(wc, code) {
  for (let i = 0; ; i++) {
    try { return await wc.executeJavaScript(code); } catch (e) { if (i >= 5) throw e; await sleep(1000); }
  }
}

app.on('window-all-closed', () => {});
app.setPath('userData', fs.mkdtempSync(path.join(require('node:os').tmpdir(), 'frameling-movebig-')));

const INSTRUMENT = `(() => {
  const S = (window.__mp = { drags: [], cur: null, done: 0, ev: [], loaf: [], want: ${drags} });
  const loop = (t) => { if (S.cur) S.cur.raf.push(t); requestAnimationFrame(loop); };
  requestAnimationFrame(loop);
  addEventListener('pointerdown', (e) => { S.cur = { down: e.timeStamp, raf: [], move: [], up: null }; S.drags.push(S.cur); }, true);
  addEventListener('pointermove', (e) => { if (S.cur && e.buttons) S.cur.move.push([e.timeStamp, performance.now()]); }, true);
  addEventListener('pointerup', (e) => {
    const c = S.cur; if (!c) return; c.up = e.timeStamp;
    setTimeout(() => { c.end = performance.now(); if (S.cur === c) S.cur = null; S.done++; if (S.done >= S.want && S.resolve) S.resolve(); }, 600);
  }, true);
  try { new PerformanceObserver((l) => { for (const e of l.getEntries()) S.ev.push([e.name, e.startTime, e.duration, e.processingStart - e.startTime]); }).observe({ type: 'event', durationThreshold: 16, buffered: true }); } catch (e) {}
  try { new PerformanceObserver((l) => { for (const e of l.getEntries()) S.loaf.push([e.startTime, e.duration, e.blockingDuration]); }).observe({ type: 'long-animation-frame', buffered: true }); } catch (e) {}
  return true;
})()`;

app.whenReady().then(async () => {
  await gpu.confirmOrExit();
  installIpcStubs(ipcMain, {
    'files:read': (_e, p) => (typeof p === 'string' && p.endsWith('.frameling') && fs.existsSync(p) ? { bytes: new Uint8Array(fs.readFileSync(p)), path: p } : { error: 'No such file.' }),
  });
  const win = new BrowserWindow({
    width, height, show: true, x: 0, y: 0,
    webPreferences: { preload: path.join(__dirname, '../../dist/preload/preload.cjs'), contextIsolation: true, sandbox: true, additionalArguments: ['--frameling-version=shot'], backgroundThrottling: false },
  });
  const wc = win.webContents;
  wc.on('console-message', (e) => { if (e.level === 'error' || e.level === 3) console.log('LOG', String(e.message ?? e)); });
  await win.loadFile(path.join(__dirname, '../../dist/renderer/index.html'), { query: { debug: '1' } });
  await sleep(1500);
  await wc.executeJavaScript(`localStorage.setItem('frameling.choices.v1', JSON.stringify({'select.vectorScope': 'whole'})); location.reload(); true`).catch(() => {});
  await sleep(3500);
  await run(wc, `new Promise((done) => { const go = (n) => { const p = window.__frameling && window.__frameling.prefs; if (!p) return n > 0 ? setTimeout(() => go(n - 1), 50) : done('no prefs'); p.set({ look: 'cosy', theme: ${JSON.stringify(theme)} }); done('ok'); }; go(80); })`);
  await run(wc, `__frameling.dock.applyWorkspace('draw'); __frameling.blank(true); true`);
  await sleep(1200);
  await run(wc, `__framelingIo.openPath(${JSON.stringify(doc)}); true`);
  await sleep(3500);
  await run(wc, INSTRUMENT);
  console.log('READY');
  const result = await wc.executeJavaScript(`new Promise((done) => { __mp.resolve = () => done(JSON.stringify({ drags: __mp.drags, ev: __mp.ev, loaf: __mp.loaf })); setTimeout(() => done(JSON.stringify({ drags: __mp.drags, ev: __mp.ev, loaf: __mp.loaf, timedOut: true })), 120000); })`);
  const info = await wc.executeJavaScript(`(() => { const gl = document.createElement('canvas').getContext('webgl2'); const x = gl && gl.getExtension('WEBGL_debug_renderer_info'); return gl ? String(gl.getParameter(x ? x.UNMASKED_RENDERER_WEBGL : gl.RENDERER)) : 'no webgl'; })()`);
  fs.writeFileSync(out, JSON.stringify({ renderer: info, ...JSON.parse(result) }));
  console.log('RESULT');
  // (The window stays up: the driver is still watching the screen, and stops this when it is done.)
});
