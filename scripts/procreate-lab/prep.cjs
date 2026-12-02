// Makes the lab's inputs from Procreate files: for each brush, `<safe>.brush` (one brush), `<safe>.pts.json` (the path Procreate drew in its own
// picture of the stroke, traced off it) and `<safe>-pro.png` (that picture over grey). The user's brush files are never copied into the repo;
// this is run by hand on files that live elsewhere.
// usage (from the repo root): node scripts/procreate-lab/prep.cjs <engine.cjs> <out dir> <label> <file.brush|file.brushset>...
// `engine.cjs` is the TypeScript brush reader and dab engine bundled with esbuild (exports readBrushFile, bufferSurface, DabStroke, decodePng,
// encodePng, parsePlist, unarchive: see docs/testing.md). Then: `procreate_lab <out dir> <label>`, `compare.py`, `sheet.py`.
// Draws each brush of a Procreate file along the path Procreate drew in its own thumbnail, and writes one row per brush:
// Procreate's picture, then ours. Usage: node sheet.cjs <engine.cjs> <out dir> <label> <file> [file...]
const fs = require('node:fs');
const path = require('node:path');
const { unzipSync } = require('fflate');
const E = require(process.argv[2]);
if (process.env.HOOK) require(process.env.HOOK);
const OUT = process.argv[3];
const LABEL = process.argv[4];
const FILES = process.argv.slice(5);
fs.mkdirSync(OUT, { recursive: true });

/** The centre line and the press, read column by column off Procreate's own picture of the stroke. */
function trace(thumb) {
  const { width: W, height: H, pixels: px } = thumb; const W0 = W;
  const cols = [];
  for (let x = 0; x < W; x++) {
    let sum = 0, wy = 0, top = -1, bot = -1;
    for (let y = 0; y < H; y++) {
      const a = px[(y * W + x) * 4 + 3] / 255;
      if (a > 0.02) { sum += a; wy += a * y; if (top < 0) top = y; bot = y; }
    }
    cols.push(sum > 0 ? { x, y: wy / sum, ink: sum, span: bot - top + 1 } : null);
  }
  const live = cols.filter(Boolean);
  if (live.length < 8) return null;
  const x0 = live[0].x, x1 = live[live.length - 1].x;
  // Smooth the centre line: a scattered brush wanders, the hand did not.
  const sm = [];
  const R = Math.max(4, Math.round((x1 - x0) / 40));
  for (let x = x0; x <= x1; x++) {
    let s = 0, n = 0;
    for (let k = -R; k <= R; k++) { const c = cols[x + k]; if (c) { s += c.y; n++; } }
    if (n) sm.push([x, s / n, cols[x] ? cols[x].ink : 0]);
  }
  // A short, sparse picture gives a noisy middle line. The preview stroke is a gentle curve, so a short one is fitted with a straight line.
  if (x1 - x0 < 500) {
    // (sheet2) a cubic through the ink centres, weighted by ink: the preview stroke is a gentle S, a straight line lost it.
    const D = 4, A = Array.from({ length: D }, () => new Array(D + 1).fill(0));
    const xm = (x0 + x1) / 2, xs = (x1 - x0) / 2 || 1;
    for (const c of live) { const u = (c.x - xm) / xs, w = c.ink, pw = [1, u, u * u, u * u * u];
      for (let i = 0; i < D; i++) { for (let j = 0; j < D; j++) A[i][j] += w * pw[i] * pw[j]; A[i][D] += w * pw[i] * c.y; } }
    for (let i = 0; i < D; i++) { let p = i; for (let r = i + 1; r < D; r++) if (Math.abs(A[r][i]) > Math.abs(A[p][i])) p = r; [A[i], A[p]] = [A[p], A[i]];
      for (let r = 0; r < D; r++) if (r !== i) { const f = A[r][i] / A[i][i]; for (let k = i; k <= D; k++) A[r][k] -= f * A[i][k]; } }
    const co = A.map((r, i) => r[D] / r[i]);
    for (const q of sm) { const u = (q[0] - xm) / xs; q[1] = co[0] + co[1] * u + co[2] * u * u + co[3] * u * u * u; }
  }
  const maxInk = Math.max(...sm.map((p) => p[2])) || 1;
  // Press: how much ink the column holds against the fattest column, softened, never below a tenth.
  const pts = [];
  for (let i = 0; i < sm.length; i += 2) {
    let s = 0, n = 0;
    for (let k = -R; k <= R; k++) { const q = sm[i + k]; if (q) { s += q[2]; n++; } }
    // (sheet3) the pen's path is fixed on the preview canvas (x 116..937 of a 1060 wide picture, scaled for a 327 one), and the
    // press is a plain half sine over it (the ink agent's correction).
    const k = W0 / 1060, xa = 116 * k, xb = 937 * k;
    if (sm[i][0] < xa || sm[i][0] > xb) continue;
    const t = (sm[i][0] - xa) / (xb - xa);
    pts.push([sm[i][0], sm[i][1], Math.max(0.02, Math.sin(Math.PI * Math.min(1, Math.max(0, t))))]);
  }
  return pts;
}

function render(dab, pts, W, H, ink, seed = 7) {
  const px = new Uint8ClampedArray(W * H * 4);
  const surf = E.bufferSurface(px, W, H);
  const s = new E.DabStroke(surf, { brush: dab, color: [...ink, 255], edge: 'smooth', seed });
  let prev = null;
  for (const [x, y, p] of pts) {
    if (prev) { const n = Math.max(1, Math.ceil(Math.hypot(x - prev[0], y - prev[1]) / 1.5));
      for (let k = 1; k <= n; k++) s.moveTo({ x: prev[0] + (x - prev[0]) * k / n, y: prev[1] + (y - prev[1]) * k / n }, dab.size, 1, { pressure: prev[2] + (p - prev[2]) * k / n, speed: 0.1 });
    } else s.moveTo({ x, y }, dab.size, 1, { pressure: p, speed: 0.1 });
    prev = [x, y, p];
  }
  s.finish();
  return px;
}

const BG = [222, 222, 222], INK = [20, 20, 20];
const over = (rgba, W, H) => { const out = new Uint8ClampedArray(W * H * 4);
  for (let i = 0; i < W * H; i++) { const a = rgba[i * 4 + 3] / 255;
    for (let k = 0; k < 3; k++) out[i * 4 + k] = Math.round(BG[k] * (1 - a) + INK[k] * a); out[i * 4 + 3] = 255; } return out; };

const meta = []; const usedSafe = new Set(); const seenThumb = new Set(); const crypto = require('node:crypto');
const { zipSync } = require('fflate');
function brushFolders(zip) {
  // Each brush folder of a set, rebuilt as its own one-brush zip, so a brush and Procreate's picture of it always pair up.
  const dirs = new Set();
  for (const k of Object.keys(zip)) { const m = /^([^/]+)\/Brush\.archive$/.exec(k); if (m) dirs.add(m[1]); }
  if (!dirs.size) return [zip];
  const out = [];
  for (const d of dirs) { const one = {}; for (const k of Object.keys(zip)) if (k.startsWith(d + '/')) one[k.slice(d.length + 1)] = zip[k]; out.push(one); }
  return out;
}
for (const file of FILES) {
  const whole = unzipSync(new Uint8Array(fs.readFileSync(file)));
  for (const one of brushFolders(whole)) {
    if (!one['QuickLook/Thumbnail.png']) continue;
    const bytes = zipSync(one);
    const res = E.readBrushFile(bytes, 'one.brush');
    if (!res.ok) { console.error(file, res.error); continue; }
    const b = res.brushes[0]; if (process.env.ONLY && !new RegExp(process.env.ONLY).test(b.name)) continue;
    { const h = crypto.createHash('md5').update(one['QuickLook/Thumbnail.png']).digest('hex') + b.name; if (seenThumb.has(h)) continue; seenThumb.add(h); }
    const thumb = E.decodePng(new Uint8Array(one['QuickLook/Thumbnail.png']));
    const pts = trace(thumb);
    if (!pts) continue;
    const { width: W, height: H } = thumb;
    let safe = b.name.replace(/[^a-z0-9]+/gi, '_'); { let n = 2; const base = safe; while (usedSafe.has(safe)) safe = base + '_' + n++; usedSafe.add(safe); }
    fs.writeFileSync(path.join(OUT, `${safe}-pro.png`), E.encodePng({ width: W, height: H, pixels: over(thumb.pixels, W, H) }));
    fs.writeFileSync(path.join(OUT, `${safe}.brush`), bytes);
    fs.writeFileSync(path.join(OUT, `${safe}.pts.json`), JSON.stringify({ pts, w: W, h: H, whole: pts[pts.length - 1][0] - pts[0][0] >= 500 * W / 1060, name: b.name }));
    let keys = {}; try { const d = E.unarchive(E.parsePlist(one['Brush.archive'])); for (const [k, v] of Object.entries(d)) if (v === null || typeof v === 'number' || typeof v === 'boolean' || typeof v === 'string') keys[k] = v; else if (v && v.points) keys[k] = { points: v.points }; } catch (e) { keys = { err: String(e) }; }
    meta.push({ keys, orig: file.includes('/brushes/'), whole: pts[pts.length - 1][0] - pts[0][0] >= 500 * W / 1060, x0: pts[0][0], x1: pts[pts.length - 1][0], taper: b.dab.taper || null, file: path.basename(file), name: b.name, safe, size: b.dab.size, spacing: b.dab.spacing, scatter: b.dab.scatter, w: W, h: H });
  }
}
fs.writeFileSync(path.join(OUT, `meta-${LABEL}.json`), JSON.stringify(meta, null, 1));
console.log(meta.map((m) => `${m.name}\t${m.size}px\tsp ${m.spacing.toFixed(3)}\tsc ${m.scatter.toFixed(3)}`).join('\n'));
