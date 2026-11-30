// Draws a bake-off scene (the JSON the Rust side writes) with Chromium's Canvas2D: the look the app has today.
const fs = require('fs');

function pathOf(p) {
  if (p._p) return p._p;
  const g = new Path2D();
  let i = 0;
  const n = p.p;
  for (const c of p.c) {
    if (c === 'M') { g.moveTo(n[i], n[i + 1]); i += 2; }
    else if (c === 'L') { g.lineTo(n[i], n[i + 1]); i += 2; }
    else if (c === 'Q') { g.quadraticCurveTo(n[i], n[i + 1], n[i + 2], n[i + 3]); i += 4; }
    else if (c === 'C') { g.bezierCurveTo(n[i], n[i + 1], n[i + 2], n[i + 3], n[i + 4], n[i + 5]); i += 6; }
    else g.closePath();
  }
  Object.defineProperty(p, '_p', { value: g, enumerable: false });
  return g;
}

const css = (c) => `rgba(${Math.round(c[0] * 255)},${Math.round(c[1] * 255)},${Math.round(c[2] * 255)},${c[3]})`;

function paintOf(g, p) {
  if (p.k === 'solid') return css(p.c);
  let gr;
  if (p.k === 'linear') gr = g.createLinearGradient(p.p0[0], p.p0[1], p.p1[0], p.p1[1]);
  else gr = g.createRadialGradient(p.c[0], p.c[1], 0, p.c[0], p.c[1], p.r);
  for (const s of p.stops) gr.addColorStop(s.t, css(s.c));
  return gr;
}

function setM(g, m) { g.setTransform(m[0], m[1], m[2], m[3], m[4], m[5]); }
function mul(a, b) {
  return [a[0] * b[0] + a[2] * b[1], a[1] * b[0] + a[3] * b[1], a[0] * b[2] + a[2] * b[3], a[1] * b[2] + a[3] * b[3],
    a[0] * b[4] + a[2] * b[5] + a[4], a[1] * b[4] + a[3] * b[5] + a[5]];
}

function drawOps(g, ops, ctm, scene, imgs, w, h) {
  for (const op of ops) {
    g.save();
    if (op.op === 'fill') {
      setM(g, mul(ctm, op.xf));
      g.fillStyle = paintOf(g, op.paint);
      g.globalAlpha = op.alpha;
      g.globalCompositeOperation = op.blend;
      g.fill(pathOf(op.path), op.rule);
    } else if (op.op === 'stroke') {
      setM(g, mul(ctm, op.xf));
      g.strokeStyle = paintOf(g, op.paint);
      g.globalAlpha = op.alpha;
      g.globalCompositeOperation = op.blend;
      g.lineWidth = op.width; g.lineCap = op.cap; g.lineJoin = op.join; g.miterLimit = op.miter;
      g.stroke(pathOf(op.path));
    } else if (op.op === 'image') {
      if (op.clip) { setM(g, mul(ctm, op.clip_xf)); g.clip(pathOf(op.clip[0]), op.clip[1]); }
      setM(g, mul(ctm, op.xf));
      g.imageSmoothingEnabled = op.smooth;
      g.globalAlpha = op.alpha;
      g.globalCompositeOperation = op.blend;
      g.drawImage(imgs[op.img], 0, 0);
    } else if (op.op === 'group') {
      const c2 = mul(ctm, op.xf);
      const layer = document.createElement('canvas');
      layer.width = w; layer.height = h;
      const lg = layer.getContext('2d');
      drawOps(lg, op.ops, c2, scene, imgs, w, h);
      if (op.clip) { setM(g, c2); g.clip(pathOf(op.clip[0]), op.clip[1]); }
      g.setTransform(1, 0, 0, 1, 0, 0);
      g.globalAlpha = op.alpha;
      g.globalCompositeOperation = op.blend;
      g.imageSmoothingEnabled = false;
      g.drawImage(layer, 0, 0);
    }
    g.restore();
  }
}

function makeImgs(scene) {
  return scene.images.map((im) => {
    const c = document.createElement('canvas');
    c.width = im.w; c.height = im.h;
    const d = Buffer.from(im.rgba, 'base64');
    c.getContext('2d').putImageData(new ImageData(new Uint8ClampedArray(d.buffer, d.byteOffset, d.length), im.w, im.h), 0, 0);
    return c;
  });
}

function frame(g, scene, view, imgs) {
  g.setTransform(1, 0, 0, 1, 0, 0);
  g.globalAlpha = 1; g.globalCompositeOperation = 'source-over';
  g.fillStyle = css(scene.bg);
  g.fillRect(0, 0, scene.w, scene.h);
  drawOps(g, scene.ops, view, scene, imgs, scene.w, scene.h);
}

const I = [1, 0, 0, 1, 0, 0];
window.refRender = function (scene, outPng) {
  const c = document.createElement('canvas');
  c.width = scene.w; c.height = scene.h;
  const g = c.getContext('2d');
  frame(g, scene, I, makeImgs(scene));
  const url = c.toDataURL('image/png');
  fs.writeFileSync(outPng, Buffer.from(url.split(',')[1], 'base64'));
};

function stats(v) {
  v = v.slice().sort((a, b) => a - b);
  const n = v.length;
  return { median_ms: n % 2 ? v[(n - 1) / 2] : (v[n / 2 - 1] + v[n / 2]) / 2, p95_ms: v[Math.min(n - 1, Math.ceil(n * 0.95) - 1)], min_ms: v[0], max_ms: v[n - 1], runs: n };
}

// Times draw + a one pixel readback (the only way to make Canvas2D finish on the card), median and p95.
window.refBench = function (scene, extra, runs, budgetS) {
  const c = document.createElement('canvas');
  c.width = scene.w; c.height = scene.h;
  document.body.appendChild(c);
  const g = c.getContext('2d');
  const imgs = makeImgs(scene);
  // Warm every Path2D so building them is not in the frame time (the app caches its outlines too).
  for (const op of scene.ops) if (op.path) pathOf(op.path);
  pathOf(extra.path);
  const done = () => g.getImageData(0, 0, 1, 1);
  const measure = (f) => {
    for (let i = 0; i < 3; i++) { f(1000 + i); done(); }
    const t0 = performance.now();
    const ts = [];
    for (let i = 0; i < runs; i++) {
      const t = performance.now();
      f(i); done();
      ts.push(performance.now() - t);
      if ((performance.now() - t0) / 1000 > budgetS && ts.length >= 8) break;
    }
    return stats(ts);
  };
  const out = {};
  out.full_frame = measure(() => frame(g, scene, I, imgs));
  // Draw many frames back to back with one readback at the end: what the card does when the CPU is not waiting on it.
  {
    const n = 12;
    const t = performance.now();
    for (let i = 0; i < n; i++) frame(g, scene, I, imgs);
    done();
    out.full_frame_pipelined = { median_ms: (performance.now() - t) / n, note: `${n} frames, one readback` };
  }
  out.pan = measure((i) => frame(g, scene, [1, 0, 0, 1, -(i * 37.3) % 900, -(i * 11.1) % 400], imgs));
  frame(g, scene, I, imgs); done();
  out.add_one_cached = measure(() => drawOps(g, [extra], I, scene, imgs, scene.w, scene.h));
  document.body.removeChild(c);
  return out;
};

// What a person sees: the canvas is on screen, each frame is drawn and then we wait for the browser to show it.
// Frame to frame time includes drawing, the card's work and presenting, and never reads the canvas back, so Chromium
// keeps it on the card (a getImageData every frame makes it switch the canvas to software).
window.refBenchRaf = async function (scene, extra, frames) {
  const c = document.createElement('canvas');
  c.width = scene.w; c.height = scene.h;
  c.style.cssText = 'position:fixed;left:0;top:0;width:1200px;height:675px';
  document.body.appendChild(c);
  const g = c.getContext('2d');
  const imgs = makeImgs(scene);
  for (const op of scene.ops) if (op.path) pathOf(op.path);
  pathOf(extra.path);
  const raf = () => new Promise((r) => requestAnimationFrame(r));
  const run = async (draw) => {
    for (let i = 0; i < 4; i++) { draw(1000 + i); await raf(); }
    const ts = [];
    let last = performance.now();
    for (let i = 0; i < frames; i++) {
      draw(i);
      await raf();
      const now = performance.now();
      ts.push(now - last);
      last = now;
    }
    return stats(ts);
  };
  const out = {};
  out.full_frame_raf = await run(() => frame(g, scene, I, imgs));
  out.pan_raf = await run((i) => frame(g, scene, [1, 0, 0, 1, -(i * 37.3) % 900, -(i * 11.1) % 400], imgs));
  frame(g, scene, I, imgs); await raf();
  out.add_one_raf = await run(() => drawOps(g, [extra], I, scene, imgs, scene.w, scene.h));
  document.body.removeChild(c);
  return out;
};
