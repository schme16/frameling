// Reads today's text layout, animation looks and SVG for every text shape in native/goldens/text/cases.json, and draws every case
// with today's renderer (Chromium), for native/crates/fl-text to be held to. Run it through the generator:
//
//   npm run build
//   NATIVE_GOLDENS=1 npx vitest run test/native/text.gen.test.ts
//
// TEXT_GOLDENS=exports writes only exports.json.gz (today's Lottie, moving SVG and PDF of each text document).
// By hand: xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/native/text-goldens.cjs [dir]
const { app, BrowserWindow, ipcMain } = require('electron');
const gpu = require('../lib/gpu.cjs');
gpu.use('software', { noGpu: true });
const fs = require('node:fs');
const path = require('node:path');
const zlib = require('node:zlib');
const { installIpcStubs } = require('../ipc-stubs.cjs');

const DIR = path.resolve(process.argv.slice(2).find((a) => !a.startsWith('-') && !a.endsWith('.cjs') && fs.existsSync(a)) || path.join(__dirname, '../../native/goldens/text'));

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


const bail = (e) => {
  console.error('FAIL harness error:', e && e.stack ? e.stack : e);
  app.exit(1);
};
process.on('unhandledRejection', bail);
process.on('uncaughtException', bail);
setTimeout(() => bail(new Error('text goldens harness timed out after 300s')), 300000).unref();

const FRAMES = [0, 3, 6, 10, 16];

app.whenReady().then(async () => {
  await gpu.confirmOrExit();
  installIpcStubs(ipcMain);
  const win = new BrowserWindow({ show: false, width: 1280, height: 800, webPreferences: { preload: path.join(__dirname, '../../dist/preload/preload.cjs'), contextIsolation: true, sandbox: true, backgroundThrottling: false } });
  await win.loadFile(path.join(__dirname, '../../dist/renderer/index.html'), { query: { debug: '1' } });
  await win.webContents.executeJavaScript(`new Promise((ok, no) => { const t0 = Date.now(); const t = () => (window.__framelingEffects && window.__framelingEffects.renderSaved && window.__framelingText ? ok() : Date.now() - t0 > 20000 ? no(new Error('debug hooks never appeared')) : setTimeout(t, 50)); t(); })`);
  const index = JSON.parse(fs.readFileSync(path.join(DIR, 'cases.json'), 'utf8'));
  // Fonts first, so nothing is measured or drawn with a stand-in.
  await win.webContents.executeJavaScript(`window.__framelingText.load(${JSON.stringify(index.shapes.map((x) => x.shape))})`);
  const exportsOnly = process.env.TEXT_GOLDENS === 'exports';
  for (const c of exportsOnly ? [] : index.cases) {
    const file = fs.readFileSync(path.join(DIR, index.docs[c.doc])).toString('base64');
    const r = await win.webContents.executeJavaScript(`window.__framelingEffects.renderSaved(${JSON.stringify(file)}, ${c.frame}, 1, {})`);
    const rgba = Buffer.from(r.rgba, 'base64');
    fs.writeFileSync(path.join(DIR, `${c.name}.png`), png(r.width, r.height, rgba));
    c.width = r.width;
    c.height = r.height;
    c.png = `${c.name}.png`;
  }
  for (const s of exportsOnly ? [] : index.shapes) {
    const r = await win.webContents.executeJavaScript(`(() => { const t = window.__framelingText; const s = ${JSON.stringify(s.shape)}; return { ...t.layout(s), looks: (s.animators && s.animators.length) ? t.looks(s, ${JSON.stringify(FRAMES)}) : [] }; })()`);
    Object.assign(s, r);
  }
  // Today's Lottie, moving SVG and PDF of every text document, with a canvas so the text is written (the native writers are held to these).
  const exportsOut = [];
  for (const [name, file] of Object.entries(index.docs)) {
    if (name === 'emoji') continue; // colour pictures: today's trace of them is a black blob
    const b64 = fs.readFileSync(path.join(DIR, file)).toString('base64');
    const r = await win.webContents.executeJavaScript(`window.__framelingText.exportsOf(${JSON.stringify(b64)}, ${name.startsWith('anim-') ? '[0, 8, 16]' : '[0]'})`);
    exportsOut.push({ name, doc: file, ...r });
  }
  fs.writeFileSync(path.join(DIR, 'exports.json.gz'), zlib.gzipSync(JSON.stringify({ about: "Today's Lottie, moving SVG and PDF of each text document, written in Chromium (text needs a canvas to be traced).", cases: exportsOut })));
  if (!exportsOnly) fs.writeFileSync(path.join(DIR, 'cases.json'), JSON.stringify(index, null, 1) + '\n');
  console.log(exportsOnly ? `wrote exports.json.gz into ${DIR}` : `wrote ${index.cases.length} pictures and ${index.shapes.length} layouts into ${DIR}`);
  app.exit(0);
}).catch(bail);
