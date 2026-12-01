// How long today's renderer (Canvas2D) takes to draw frames of a saved document: the first frame (which makes the pictures it keeps
// between frames, like a bent layer's) and the average of the rest, with the frames cycled the way playback does.
//
//   xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/native/puppet-time.cjs <file.frameling> [frames e.g. 6,12,18] [laps]
//
// Software drawing with no GPU process, as the render goldens are (scripts/lib/gpu.cjs). Uses dist/ of this checkout, or DIST=<dist/>.
const { app, BrowserWindow, ipcMain } = require('electron');
const gpu = require('../lib/gpu.cjs');
gpu.use('software', { noGpu: true });
const fs = require('node:fs');
const path = require('node:path');
const { installIpcStubs } = require('../ipc-stubs.cjs');

const args = process.argv.slice(2).filter((a) => !a.startsWith('-') && !a.endsWith('.cjs'));
const FILE = path.resolve(args[0]);
const FRAMES = (args[1] || '6,12,18').split(',').map(Number);
const LAPS = Number(args[2] || 12);
const DIST = process.env.DIST || path.join(__dirname, '../../dist');
const bail = (e) => {
  console.error('FAIL harness error:', e && e.stack ? e.stack : e);
  app.exit(1);
};
process.on('unhandledRejection', bail);
process.on('uncaughtException', bail);
setTimeout(() => bail(new Error('puppet time harness timed out after 300s')), 300000).unref();

app.whenReady().then(async () => {
  await gpu.confirmOrExit();
  installIpcStubs(ipcMain);
  const win = new BrowserWindow({ show: false, width: 1280, height: 800, webPreferences: { preload: path.join(DIST, 'preload/preload.cjs'), contextIsolation: true, sandbox: true, backgroundThrottling: false } });
  await win.loadFile(path.join(DIST, 'renderer/index.html'), { query: { debug: '1' } });
  await win.webContents.executeJavaScript(`new Promise((ok, no) => { const t0 = Date.now(); const t = () => (window.__framelingEffects && window.__framelingEffects.renderSavedMs ? ok() : Date.now() - t0 > 20000 ? no(new Error('debug hooks never appeared')) : setTimeout(t, 50)); t(); })`);
  const b64 = fs.readFileSync(FILE).toString('base64');
  const r = await win.webContents.executeJavaScript(`window.__framelingEffects.renderSavedMs(${JSON.stringify(b64)}, ${JSON.stringify(FRAMES)}, ${LAPS}, 1)`);
  console.log(`${path.basename(FILE)}: first draw ${r.first.toFixed(2)} ms, then ${r.warm.toFixed(2)} ms a frame on average and ${r.best.toFixed(2)} ms at best (frames ${FRAMES.join(',')}, ${LAPS} laps)`);
  app.exit(0);
}).catch(bail);
