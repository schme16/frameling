// Draws documents (plain doc.json files) with today's renderer (src/core/render.ts, real Chromium Canvas2D, software, no GPU) and
// writes each as an RGBA PNG: the picture the native renderer is measured against when the question is "what does today draw here".
//
//   xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/native/render-docs.cjs <docs dir> <out dir> [scale]
//
// Reads every <name>.json in the docs dir and writes <name>.png. Uses dist/ of this checkout, or DIST=<path to a dist/>.
// FRAME=<n> draws that frame (default 0).
// FONTS="Family=path.ttf,Family two=other.ttf" loads those font files under those family names first (colour fonts, for instance).
const { app, BrowserWindow, ipcMain } = require('electron');
const gpu = require('../lib/gpu.cjs');
gpu.use('software', { noGpu: true });
const fs = require('node:fs');
const path = require('node:path');
const zlib = require('node:zlib');
const { installIpcStubs } = require('../ipc-stubs.cjs');


const CRC = (() => {
  const t = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    t[n] = c >>> 0;
  }
  return t;
})();
const crc32 = (buf) => {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i++) c = CRC[(c ^ buf[i]) & 255] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
};
function chunk(type, data) {
  const out = Buffer.alloc(12 + data.length);
  out.writeUInt32BE(data.length, 0);
  out.write(type, 4, 'latin1');
  data.copy(out, 8);
  out.writeUInt32BE(crc32(out.subarray(4, 8 + data.length)), 8 + data.length);
  return out;
}
/** 8-bit RGBA PNG, no filtering, so the bytes depend on nothing but the pixels. */
function png(w, h, rgba) {
  const head = Buffer.alloc(13);
  head.writeUInt32BE(w, 0);
  head.writeUInt32BE(h, 4);
  head[8] = 8;
  head[9] = 6;
  const raw = Buffer.alloc((w * 4 + 1) * h);
  for (let y = 0; y < h; y++) rgba.copy(raw, y * (w * 4 + 1) + 1, y * w * 4, (y + 1) * w * 4);
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', head), chunk('IDAT', zlib.deflateSync(raw, { level: 9 })), chunk('IEND', Buffer.alloc(0))]);
}
function fnv(bytes) {
  let h = 0x811c9dc5;
  for (let i = 0; i < bytes.length; i++) {
    h ^= bytes[i];
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return h.toString(16).padStart(8, '0');
}


const DOCS = path.resolve(process.argv.slice(2).filter((a) => !a.startsWith('-') && !a.endsWith('.cjs'))[0] || '.');
const OUT = path.resolve(process.argv.slice(2).filter((a) => !a.startsWith('-') && !a.endsWith('.cjs'))[1] || DOCS);
const SCALE = Number(process.argv.slice(2).filter((a) => !a.startsWith('-') && !a.endsWith('.cjs'))[2] || 1);
const FRAME = Number(process.env.FRAME || 0);
const DIST = process.env.DIST || path.join(__dirname, '../../dist');

const bail = (e) => {
  console.error('FAIL harness error:', e && e.stack ? e.stack : e);
  app.exit(1);
};
process.on('unhandledRejection', bail);
process.on('uncaughtException', bail);
setTimeout(() => bail(new Error('render docs harness timed out after 300s')), 300000).unref();

/** A .frameling file (a zip with manifest.json and doc.json) of a document, as base64. */
function fileOf(doc) {
  const work = fs.mkdtempSync(path.join(require('node:os').tmpdir(), 'rd-'));
  fs.writeFileSync(path.join(work, 'doc.json'), JSON.stringify(doc));
  fs.writeFileSync(path.join(work, 'manifest.json'), JSON.stringify({ format: 'frameling', version: 5, app: 'render-docs', created: '2026-12-01T00:00:00.000Z', name: 'doc' }));
  require('node:child_process').execFileSync('zip', ['-q', 'out.frameling', 'manifest.json', 'doc.json'], { cwd: work });
  const b = fs.readFileSync(path.join(work, 'out.frameling')).toString('base64');
  fs.rmSync(work, { recursive: true, force: true });
  return b;
}

app.whenReady().then(async () => {
  await gpu.confirmOrExit();
  installIpcStubs(ipcMain);
  const win = new BrowserWindow({ show: false, width: 1280, height: 800, webPreferences: { preload: path.join(DIST, 'preload/preload.cjs'), contextIsolation: true, sandbox: true, backgroundThrottling: false } });
  await win.loadFile(path.join(DIST, 'renderer/index.html'), { query: { debug: '1' } });
  await win.webContents.executeJavaScript(`new Promise((ok, no) => { const t0 = Date.now(); const t = () => (window.__framelingEffects && window.__framelingEffects.renderSaved ? ok() : Date.now() - t0 > 20000 ? no(new Error('debug hooks never appeared')) : setTimeout(t, 50)); t(); })`);
  for (const entry of (process.env.FONTS || '').split(',').filter(Boolean)) {
    const at = entry.indexOf('=');
    const bytes = fs.readFileSync(entry.slice(at + 1)).toString('base64');
    await win.webContents.executeJavaScript(`(async () => { const b = Uint8Array.from(atob(${JSON.stringify(bytes)}), (c) => c.charCodeAt(0)); const f = new FontFace(${JSON.stringify(entry.slice(0, at))}, b.buffer); await f.load(); document.fonts.add(f); return f.status; })()`);
  }
  fs.mkdirSync(OUT, { recursive: true });
  let n = 0;
  for (const f of fs.readdirSync(DOCS).filter((x) => x.endsWith('.json')).sort()) {
    const doc = JSON.parse(fs.readFileSync(path.join(DOCS, f), 'utf8'));
    const r = await win.webContents.executeJavaScript(`window.__framelingEffects.renderSaved(${JSON.stringify(fileOf(doc))}, ${FRAME}, ${SCALE}, {})`);
    const rgba = Buffer.from(r.rgba, 'base64');
    if (rgba.length !== r.width * r.height * 4) throw new Error(`${f}: ${rgba.length} bytes for ${r.width}x${r.height}`);
    fs.writeFileSync(path.join(OUT, f.replace(/\.json$/, '.png')), png(r.width, r.height, rgba));
    n++;
  }
  console.log(`wrote ${n} pictures into ${OUT}`);
  app.exit(0);
}).catch(bail);
