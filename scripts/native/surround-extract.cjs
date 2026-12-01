// Pulls the theme surround patterns (camo, seeds, socks) out of src/canvas/canvas.css into the data file the native app draws
// from: for each pattern, its layers' tile size, offset and shapes (a path or an ellipse, with the transform of its group applied).
//   node scripts/native/surround-extract.cjs
const fs = require('fs');
const path = require('path');
const css = fs.readFileSync(path.join(__dirname, '../../src/canvas/canvas.css'), 'utf8');
const out = {};
const re = /:root\[data-surround='(\w+)'\] \.cv-surround::(before|after) \{([^}]*)\}/g;
let m;
const num = (s) => parseFloat(s);
function matrix(t) {
  // translate(x y) rotate(deg) scale(k), in that order, as the tiles write them.
  let M = [1, 0, 0, 1, 0, 0];
  const mul = (a, b) => [a[0] * b[0] + a[2] * b[1], a[1] * b[0] + a[3] * b[1], a[0] * b[2] + a[2] * b[3], a[1] * b[2] + a[3] * b[3], a[0] * b[4] + a[2] * b[5] + a[4], a[1] * b[4] + a[3] * b[5] + a[5]];
  for (const [, fn, args] of t.matchAll(/(\w+)\(([^)]*)\)/g)) {
    const v = args.trim().split(/[\s,]+/).map(num);
    if (fn === 'translate') M = mul(M, [1, 0, 0, 1, v[0], v[1] ?? 0]);
    else if (fn === 'rotate') { const a = (v[0] * Math.PI) / 180; M = mul(M, [Math.cos(a), Math.sin(a), -Math.sin(a), Math.cos(a), 0, 0]); }
    else if (fn === 'scale') M = mul(M, [v[0], 0, 0, v[1] ?? v[0], 0, 0]);
  }
  return M;
}
while ((m = re.exec(css))) {
  const [, name, which, body] = m;
  const url = /mask-image: url\("data:image\/svg\+xml,([^"]*)"\)/.exec(body);
  if (!url) continue;
  const svg = decodeURIComponent(url[1]);
  const [, w, h] = /width='(\d+)' height='(\d+)'/.exec(svg);
  const pos = /mask-position: (\d+)px (\d+)px/.exec(body);
  const shapes = [];
  for (const g of svg.matchAll(/<g transform='([^']*)'>(.*?)<\/g>/g)) {
    const mx = matrix(g[1]).map((x) => Math.round(x * 1e6) / 1e6);
    for (const p of g[2].matchAll(/<path d='([^']*)'\/>/g)) shapes.push({ m: mx, d: p[1] });
    for (const e of g[2].matchAll(/<ellipse cx='([-\d.]+)' cy='([-\d.]+)' rx='([-\d.]+)' ry='([-\d.]+)'\/>/g)) shapes.push({ m: mx, e: [num(e[1]), num(e[2]), num(e[3]), num(e[4])] });
  }
  (out[name] ??= { layers: [] }).layers.push({ which, w: +w, h: +h, at: pos ? [+pos[1], +pos[2]] : [0, 0], shapes });
}
fs.writeFileSync(path.join(__dirname, '../../native/crates/fl-app/assets/surround.json'), JSON.stringify(out) + '\n');
console.log(Object.entries(out).map(([k, v]) => `${k}: ${v.layers.map((l) => `${l.w}x${l.h} at ${l.at} ${l.shapes.length} shapes`).join(', ')}`).join('\n'));
