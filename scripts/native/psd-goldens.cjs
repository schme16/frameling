// Today's PSD files for the render goldens' documents, written in Chromium so there is a canvas to draw the layers with. The native writer
// (native/crates/fl-export/src/psd.rs) is held to them: the same records, names, blend modes, flags and group markers, the pictures within
// what two renderers do. Run through the generator:
//
//   npm run build
//   NATIVE_GOLDENS=1 npx vitest run test/native/psd.gen.test.ts
//
// By hand: xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/native/psd-goldens.cjs [dir]
const { app, BrowserWindow, ipcMain } = require('electron');
const gpu = require('../lib/gpu.cjs');
gpu.use('software', { noGpu: true });
const fs = require('node:fs');
const path = require('node:path');
const zlib = require('node:zlib');
const { installIpcStubs } = require('../ipc-stubs.cjs');

const OUT = path.resolve(process.argv.slice(2).find((a) => !a.startsWith('-') && !a.endsWith('.cjs') && fs.existsSync(a)) || path.join(__dirname, '../../native/goldens/psd'));
const RENDER = path.join(__dirname, '../../native/goldens/render');

const bail = (e) => {
  console.error('FAIL harness error:', e && e.stack ? e.stack : e);
  app.exit(1);
};
process.on('unhandledRejection', bail);
process.on('uncaughtException', bail);
setTimeout(() => bail(new Error('psd goldens harness timed out after 900s')), 900000).unref();

// What each document is asked for: the first frame on its page. A few that hold layers, folders, masks and clipping are asked for more: the
// first frame see-through, and the second frame at twice the size on white.
const BASE = [{ frame: 0, scale: 1, background: 'doc' }];
const MORE = [{ frame: 0, scale: 1, background: 'none' }, { frame: 1, scale: 2, background: 'white' }];
const MORE_DOCS = ['kitchen-sink', 'kitchen-sink-no-effects', 'tween-classic', 'symbol-static', 'layer-order-and-cels', 'folder-nested', 'folder-opacity', 'folder-hidden', 'blend-mask-show', 'blend-mask-hide', 'blend-clip-to-below', 'fx-folder', 'fx-mask-soft', 'fx-glow', 'tilemap', 'pixel-size-3', 'background-transparent'];

app.whenReady().then(async () => {
  await gpu.confirmOrExit();
  installIpcStubs(ipcMain);
  const win = new BrowserWindow({ show: false, width: 1280, height: 800, webPreferences: { preload: path.join(__dirname, '../../dist/preload/preload.cjs'), contextIsolation: true, sandbox: true, backgroundThrottling: false } });
  await win.loadFile(path.join(__dirname, '../../dist/renderer/index.html'), { query: { debug: '1' } });
  await win.webContents.executeJavaScript(`new Promise((ok, no) => { const t0 = Date.now(); const t = () => (window.__framelingEffects && window.__framelingEffects.psdFiles ? ok() : Date.now() - t0 > 20000 ? no(new Error('debug hooks never appeared')) : setTimeout(t, 100)); t(); })`);
  const cases = JSON.parse(fs.readFileSync(path.join(RENDER, 'cases.json'), 'utf8'));
  const names = [...new Set(Object.keys(cases.docs))].filter((n) => fs.existsSync(path.join(RENDER, 'docs', `${n}.frameling`)));
  const out = [];
  for (const name of names) {
    const file = fs.readFileSync(path.join(RENDER, 'docs', `${name}.frameling`)).toString('base64');
    let r;
    try {
      r = await win.webContents.executeJavaScript(`window.__framelingEffects.psdFiles(${JSON.stringify(file)}, ${JSON.stringify(MORE_DOCS.includes(name) ? [...BASE, ...MORE] : BASE)})`);
    } catch (e) {
      console.error(`${name}: ${e && e.message}`);
      continue;
    }
    r.forEach((x, i) => out.push({ name: `${name}#${x.opts.frame}-${x.opts.background}-${x.opts.scale}`, doc: name, opts: x.opts, psd: x.psd }));
  }
  fs.mkdirSync(OUT, { recursive: true });
  fs.writeFileSync(path.join(OUT, 'files.json.gz'), zlib.gzipSync(JSON.stringify({ about: "Today's PSD files of the render goldens' documents, written in Chromium.", cases: out })));
  console.log(`wrote files.json.gz with ${out.length} files into ${OUT}`);
  app.exit(0);
}).catch(bail);
