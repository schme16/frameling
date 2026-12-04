// Draws the bake-off scenes in Chromium's Canvas2D (Electron, on the card under xvfb) and times the stress scene.
//   xvfb-run -a -s "-screen 0 1600x1000x24" env __NV_PRIME_RENDER_OFFLOAD=1 __GLX_VENDOR_LIBRARY_NAME=nvidia \
//     node_modules/.bin/electron native/bakeoff/reference/run.cjs <scenesDir> <outDir>
const { app, BrowserWindow } = require('electron');
const path = require('path');
const fs = require('fs');
const gpu = require('../../../scripts/lib/gpu.cjs');

gpu.use(process.env.GPU_MODE || 'card');
app.commandLine.appendSwitch('disable-frame-rate-limit');
app.commandLine.appendSwitch('disable-gpu-vsync');
const argv = process.argv.slice(process.argv.findIndex((a) => a.endsWith('run.cjs')) + 1).filter((a) => !a.startsWith('--'));
const scenesDir = path.resolve(argv[0] || 'native/bakeoff/out/scenes');
const outDir = path.resolve(argv[1] || 'native/bakeoff/out/canvas2d');

app.whenReady().then(async () => {
  console.log('ready');
  fs.mkdirSync(outDir, { recursive: true });
  const win = new BrowserWindow({ show: true, width: 1200, height: 800, webPreferences: { nodeIntegration: true, contextIsolation: false, backgroundThrottling: false } });
  await win.loadFile(path.join(__dirname, 'canvas2d.html'));
  console.log('loaded');
  let line = 'unknown';
  try { line = (await gpu.confirm()).text || String(line); } catch (e) { line = 'GPU CONFIRM FAILED: ' + e.message; }
  console.log(line);
  const probe = await win.webContents.executeJavaScript(`(() => { const gl = document.createElement('canvas').getContext('webgl2'); const e = gl && gl.getExtension('WEBGL_debug_renderer_info'); return gl ? gl.getParameter(e ? e.UNMASKED_RENDERER_WEBGL : gl.RENDERER) : 'none'; })()`);
  const names = fs.readdirSync(scenesDir).filter((f) => f.endsWith('.json') && !f.startsWith('stress'));
  for (const f of names) {
    const name = f.replace('.json', '');
    await win.webContents.executeJavaScript(`window.refRender(JSON.parse(require('fs').readFileSync(${JSON.stringify(path.join(scenesDir, f))}, 'utf8')), ${JSON.stringify(path.join(outDir, name + '.png'))})`);
    console.log('drew', name);
  }
  if (!process.env.NO_BENCH && fs.existsSync(path.join(scenesDir, 'stress.json'))) {
    const res = await win.webContents.executeJavaScript(`(() => { const fs = require('fs'); const s = JSON.parse(fs.readFileSync(${JSON.stringify(path.join(scenesDir, 'stress.json'))}, 'utf8')); const x = JSON.parse(fs.readFileSync(${JSON.stringify(path.join(scenesDir, 'stress-extra.json'))}, 'utf8')); return window.refBench(s, x, 40, 40); })()`);
    Object.assign(res, await win.webContents.executeJavaScript(`(() => { const fs = require('fs'); const s = JSON.parse(fs.readFileSync(${JSON.stringify(path.join(scenesDir, 'stress.json'))}, 'utf8')); const x = JSON.parse(fs.readFileSync(${JSON.stringify(path.join(scenesDir, 'stress-extra.json'))}, 'utf8')); return window.refBenchRaf(s, x, 40); })()`));
    res.info = `Chromium ${process.versions.chrome} Canvas2D, ${gpu.mode ? gpu.mode() : 'card'}; WebGL renderer: ${probe}; ${line}`;
    fs.writeFileSync(path.join(outDir, 'bench-canvas2d.json'), JSON.stringify(res, null, 2));
    console.log(JSON.stringify(res));
  }
  app.quit();
}).catch((e) => { console.error(e); app.exit(1); });
