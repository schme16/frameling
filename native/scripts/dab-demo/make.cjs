// Writes the scripts the pixel brush's pictures and timing run from (see native/crates/fl-app/src/app/draw/dab/demo.rs):
//   node native/scripts/dab-demo/make.cjs <out dir>
//   perf-4k.json   a long fast stroke with a big soft brush on a 4K page, for the frame times
//   perf-4k-after.json  a big first stroke that fills a 4K page, then three short ones on the full drawing: the frames after each pen lift
//   ab.json        the same four strokes with four of today's dab starter brushes, one frame a step, for the side by side clip
//   ab-events.json the same strokes' samples and brushes, for the Electron side (scripts/docs/ab-native-dab/dab.cjs)
// The brushes are the ones the goldens hold (native/goldens/dab/cases.json.gz), so both apps are given exactly the same numbers.
const fs = require('node:fs');
const path = require('node:path');
const zlib = require('node:zlib');

const out = process.argv[2] || '.';
fs.mkdirSync(out, { recursive: true });
const cases = JSON.parse(zlib.gunzipSync(fs.readFileSync(path.join(__dirname, '../../goldens/dab/cases.json.gz')))).cases;
const brush = (id) => cases.find((c) => c.id === `starter-${id}`).brush;

// The pen's samples along control points, one every `eventMs`, `speed` pixels a millisecond (the same walk as demo.rs).
function samples(pts, speed, eventMs) {
  const seg = pts.slice(1).map((p, i) => Math.hypot(p[0] - pts[i][0], p[1] - pts[i][1]));
  const total = seg.reduce((a, b) => a + b, 0);
  const dur = total / speed;
  const at = (d) => {
    for (let i = 0; i < seg.length; i++) {
      if (d <= seg[i] || i === seg.length - 1) {
        const k = seg[i] > 0 ? Math.min(1, Math.max(0, d / seg[i])) : 0;
        const [a, b] = [pts[i], pts[i + 1]];
        return [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k];
      }
      d -= seg[i];
    }
    return pts[pts.length - 1];
  };
  const ev = [];
  for (let t = 0; t < dur; t += eventMs) ev.push([t, ...at(t * speed)]);
  const l = pts[pts.length - 1];
  ev.push([dur, l[0], l[1], l[2]]);
  return ev;
}

// ---------------------------------------------------------------- the timing: a long fast stroke, a big soft brush, 4K
{
  const W = 3840;
  const H = 2160;
  const pts = [];
  // Sweeps across the page from side to side, down a little each time: about 36,000 pixels of line.
  for (let row = 0; row < 9; row++) {
    const y = 160 + row * 230;
    const [x0, x1] = row % 2 ? [W - 160, 160] : [160, W - 160];
    for (let i = 0; i <= 24; i++) {
      const t = i / 24;
      pts.push([x0 + (x1 - x0) * t, y + 90 * Math.sin(t * Math.PI * 3 + row), 0.35 + 0.6 * Math.abs(Math.sin(t * Math.PI * 2 + row))]);
    }
  }
  const big = { size: 300, hardness: 0.15, aliased: false, spacing: 0.1, flow: 0.6, opacity: 1, dynamics: [{ from: 'pressure', to: 'size', amount: 0.5, invert: false }] };
  fs.writeFileSync(path.join(out, 'perf-4k.json'), JSON.stringify({ doc: { width: W, height: H, pixelSize: 1, background: '#ffffff' }, brush: big, colour: '#3b6fd8', back: '#ffc94a', eventMs: 4, strokes: [{ path: pts, speed: 4 }] }));
}

// ---------------------------------------------------------------- the frames after the pen lifts: a full 4K drawing, then short strokes on it
{
  const W = 3840;
  const H = 2160;
  const pts = [];
  for (let row = 0; row < 9; row++) {
    const y = 160 + row * 230;
    const [x0, x1] = row % 2 ? [W - 160, 160] : [160, W - 160];
    for (let i = 0; i <= 24; i++) {
      const t = i / 24;
      pts.push([x0 + (x1 - x0) * t, y + 90 * Math.sin(t * Math.PI * 3 + row), 0.35 + 0.6 * Math.abs(Math.sin(t * Math.PI * 2 + row))]);
    }
  }
  // Corner marks, so the first stroke's block covers the page and later strokes do not grow it.
  const corners = [[2, 2], [W - 3, 2], [2, H - 3], [W - 3, H - 3]].map(([x, y]) => [x, y, 0.5]);
  const big = { size: 300, hardness: 0.15, aliased: false, spacing: 0.1, flow: 0.6, opacity: 1, dynamics: [{ from: 'pressure', to: 'size', amount: 0.5, invert: false }] };
  const small = { size: 40, hardness: 0.8, aliased: false, spacing: 0.1, flow: 1, opacity: 1, dynamics: [] };
  const short = (x, y, c) => ({ path: [[x, y, 0.5], [x + 260, y + 80, 0.8], [x + 520, y - 40, 0.6]], speed: 1.5, brush: small, colour: c });
  const first = [...pts, ...corners];
  fs.writeFileSync(
    path.join(out, 'perf-4k-after.json'),
    JSON.stringify({ doc: { width: W, height: H, pixelSize: 1, background: '#ffffff' }, brush: big, colour: '#3b6fd8', back: '#ffc94a', eventMs: 4, strokes: [{ path: first, speed: 6 }, short(900, 700, '#d64034'), short(2200, 1300, '#1d1b26'), short(1500, 1800, '#2e9d5b'), short(300, 400, '#d64034'), short(3000, 900, '#3b6fd8')] }),
  );
}

// ---------------------------------------------------------------- the clip: four brushes, the same four strokes
{
  const W = 560;
  const H = 500;
  const names = [['inking-pen', 'Inking pen'], ['soft-6b', 'Soft 6B pencil'], ['canvas-brush', 'Canvas brush'], ['rainbow', 'Rainbow trail']];
  const strokes = names.map(([id], k) => {
    const y = 70 + k * 120;
    const pts = Array.from({ length: 49 }, (_, i) => {
      const t = i / 48;
      return [60 + t * 440, y + 26 * Math.sin(t * Math.PI * 2 + k * 0.7), 0.15 + 0.85 * Math.sin(t * Math.PI)];
    });
    return { id, label: names[k][1], brush: brush(id), events: samples(pts, 1.2, 4) };
  });
  const colours = ['#1d1b26', '#4a3f35', '#2e5fbf', '#d64034'];
  fs.writeFileSync(
    path.join(out, 'ab.json'),
    JSON.stringify({ doc: { width: W, height: H, pixelSize: 1, background: '#f2e9d6' }, colour: '#1d1b26', back: '#ffc94a', eventMs: 4, frameMs: 1000 / 60, zoom: 1, strokes: strokes.map((s, k) => ({ events: s.events, brush: s.brush, colour: colours[k] })) }),
  );
  fs.writeFileSync(path.join(out, 'ab-events.json'), JSON.stringify({ doc: { width: W, height: H }, eventMs: 4, frameMs: 1000 / 60, colours, strokes }));
}
console.log('wrote', fs.readdirSync(out).join(', '));
