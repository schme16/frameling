// A drawing full of chalk: `node chalk-file.cjs <lines> <out.frameling> [dark|light]`. Vector brush lines with chalk tips on a dry medium, each
// carrying a Paper tooth effect on its own stick, as the chalk brush draws them, on a 1920 by 1080 page. The same file is opened by both
// apps for the zoom and pan timings and the zoom clips.
const fs = require('node:fs');
const { execFileSync } = require('node:child_process');
const path = require('node:path');
const os = require('node:os');
const [, , n = '1500', out = 'chalk.frameling', theme = 'dark'] = process.argv;
const W = 1920, H = 1080;
let seed = 7;
const r = () => { seed = (seed + 0x6d2b79f5) | 0; let t = Math.imul(seed ^ (seed >>> 15), 1 | seed); t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t; return ((t ^ (t >>> 14)) >>> 0) / 4294967296; };
const MEDIA = { chalk: { press: 70, tooth: 100, edge: 45, soft: 10, cover: 95, streak: 40 }, 'vine-charcoal': { press: 70, tooth: 100, edge: 15, soft: 50, cover: 88, streak: 50 }, 'compressed-charcoal': { press: 80, tooth: 100, edge: 30, soft: 42, cover: 98, streak: 35 } };
const cols = theme === 'dark' ? ['#f4efe6', '#e9c46a', '#8ecae6', '#f4a261', '#b5e48c', '#ffb3c1'] : ['#1d1c21', '#7a3d1f', '#1f5f8b', '#8a3b3b', '#2f6b3a', '#5a2a6a'];
const kinds = Object.keys(MEDIA);
const shapes = [];
for (let i = 0; i < +n; i++) {
  let x = r() * W, y = r() * H, a = r() * 6.28;
  const points = [];
  for (let k = 0; k < 14; k++) { points.push({ x: Math.round(x * 10) / 10, y: Math.round(y * 10) / 10, p: Math.round((0.25 + 0.75 * r()) * 100) / 100 }); a += (r() - 0.5) * 0.9; const s = 5 + r() * 12; x = Math.min(W, Math.max(0, x + Math.cos(a) * s)); y = Math.min(H, Math.max(0, y + Math.sin(a) * s)); }
  const dry = kinds[i % kinds.length];
  shapes.push({ id: `s${i}`, type: 'stroke', points, realPressure: true, brush: { size: Math.round((8 + r() * 18) * 10) / 10, thinning: 0.5, smoothing: 0.5, streamline: 0.5, taperStart: 0, taperEnd: 0, capStart: true, capEnd: true, tip: { kind: 'chalk', dry, amount: 0.75, grain: 1 } }, effects: [{ id: `fx${i}`, kind: 'tooth', values: { ...MEDIA[dry], paper: 2, grain: 1, seed: i % 1000 } }], color: cols[i % cols.length], opacity: 1 });
}
const doc = { format: 'frameling', version: 5, lineage: true, id: 'd_chalk', name: 'Chalk', width: W, height: H, fps: 12, length: 1, background: theme === 'dark' ? '#20242b' : '#f2e9d6', layers: [{ id: 'l1', name: 'Chalk', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [{ id: 'c1', start: 0, length: 1, drawingId: 'd1' }] }], drawings: { d1: { id: 'd1', kind: 'vector', shapes } }, clips: [], markers: [], swatches: [] };
const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'chalk-'));
fs.writeFileSync(path.join(dir, 'doc.json'), JSON.stringify(doc));
fs.writeFileSync(path.join(dir, 'manifest.json'), JSON.stringify({ format: 'frameling', version: 5, app: 'media-ab', created: '2026-12-01T00:00:00.000Z', name: 'Chalk' }));
const abs = path.resolve(out);
try { fs.unlinkSync(abs); } catch {}
execFileSync('zip', ['-q', abs, 'manifest.json', 'doc.json'], { cwd: dir });
fs.rmSync(dir, { recursive: true });
console.log(abs, shapes.length, 'lines');
