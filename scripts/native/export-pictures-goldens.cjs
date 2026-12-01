// Today's Lottie and today's .ai for the documents whose layers need pictures drawn by the renderer (effects Lottie has no word for,
// masks, clipping), written in Chromium so there is a canvas to draw with. The native writers (native/crates/fl-export) are held to
// them: the same words and structure, the pictures within what two renderers do. Run through the generator:
//
//   npm run build
//   NATIVE_GOLDENS=1 npx vitest run test/native/export4.gen.test.ts
//
// By hand: xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/native/export-pictures-goldens.cjs [dir]
const { app, BrowserWindow, ipcMain } = require('electron');
const gpu = require('../lib/gpu.cjs');
gpu.use('software', { noGpu: true });
const fs = require('node:fs');
const path = require('node:path');
const zlib = require('node:zlib');
const { installIpcStubs } = require('../ipc-stubs.cjs');

const OUT = path.resolve(process.argv.slice(2).find((a) => !a.startsWith('-') && !a.endsWith('.cjs') && fs.existsSync(a)) || path.join(__dirname, '../../native/goldens/export'));
const RENDER = path.join(__dirname, '../../native/goldens/render');

const bail = (e) => {
  console.error('FAIL harness error:', e && e.stack ? e.stack : e);
  app.exit(1);
};
process.on('unhandledRejection', bail);
process.on('uncaughtException', bail);
setTimeout(() => bail(new Error('export pictures goldens harness timed out after 600s')), 600000).unref();

// The documents that need pictures, and the Lottie options and .ai asks to run over each.
const LOTTIE = [{ pictures: 'balanced' }, { pictures: 'sharp' }, { pictures: 'small' }, { pictures: 'balanced', softAndShadow: 'pictures' }, { pictures: 'sharp', transparent: true, range: { start: 0, end: 2 } }];
const AI = [{ frames: [0], scale: 1, transparent: false }, { frames: [0, 1, 2], scale: 1, transparent: true }];

app.whenReady().then(async () => {
  await gpu.confirmOrExit();
  installIpcStubs(ipcMain);
  const win = new BrowserWindow({ show: false, width: 1280, height: 800, webPreferences: { preload: path.join(__dirname, '../../dist/preload/preload.cjs'), contextIsolation: true, sandbox: true, backgroundThrottling: false } });
  await win.loadFile(path.join(__dirname, '../../dist/renderer/index.html'), { query: { debug: '1' } });
  await win.webContents.executeJavaScript(`new Promise((ok, no) => { const t0 = Date.now(); const t = () => (window.__framelingEffects && window.__framelingEffects.exportsWithPictures ? ok() : Date.now() - t0 > 20000 ? no(new Error('debug hooks never appeared')) : setTimeout(t, 50)); t(); })`);
  const names = JSON.parse(fs.readFileSync(path.join(OUT, 'pictures-docs.json'), 'utf8'));
  const cases = [];
  for (const name of names) {
    const file = fs.readFileSync(path.join(RENDER, 'docs', `${name}.frameling`)).toString('base64');
    let r;
    try {
      r = await win.webContents.executeJavaScript(`window.__framelingEffects.exportsWithPictures(${JSON.stringify(file)}, ${JSON.stringify({ lottie: LOTTIE, ai: AI })})`);
    } catch (e) {
      console.error(`${name}: ${e && e.message}`);
      continue;
    }
    cases.push({ name, doc: name, ...r });
  }
  fs.writeFileSync(path.join(OUT, 'pictures.json.gz'), zlib.gzipSync(JSON.stringify({ about: "Today's Lottie and .ai of the documents that need pictures from the renderer, written in Chromium.", cases })));
  console.log(`wrote pictures.json.gz for ${cases.length} documents into ${OUT}`);
  app.exit(0);
}).catch(bail);
