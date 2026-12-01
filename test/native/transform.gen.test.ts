/**
 * Reference runs for the native Transform tool's pure parts: the box maths (`src/transform/box.ts`) and the pixel resampling
 * (`src/transform/pixels.ts`). The Rust side (native/crates/fl-app app/draw/transform/maths.rs, and fl-pixel resample.rs) is held to them:
 *
 *   units.json.gz   box.* : every function of box.ts over frames that were built the way a session builds them (a few stretches, turns,
 *                   slants and moves chained), with the pointer in many places, every handle, and Shift and Alt;
 *                   pixels.* : the resampler over small pictures and matrices (move, flip, quarter turn, stretch, any turn, slant, flat),
 *                   in both ways (crisp and plain), and the three "is this exact" questions.
 *
 * The end documents of whole sessions (the tool run through the real store) are in `draw.gen.test.ts` (`scenes-transform.json.gz`).
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/transform):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/transform.gen.test.ts
 */
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, expect, it } from 'vitest';
import {
  angleFromPivot,
  arrowStep,
  boxAngle,
  corners,
  frameOf,
  hitBox,
  inverse,
  isIdentity,
  localPoints,
  moveBox,
  movePivot,
  pivotPoint,
  readout,
  rotateKnob,
  skewBox,
  stretchBox,
  toArt,
  turnBox,
  type BoxHandle,
  type EdgeHandle,
  type Frame,
} from '../../src/transform/box';
import { isLossless, isSquare, isWholeMove, resamplePixels } from '../../src/transform/pixels';
import type { Matrix } from '../../src/canvas/geometry';

const OUT = join(__dirname, '../../native/goldens/transform');
const run = process.env.NATIVE_GOLDENS === '1';

function rng(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const HANDLES: BoxHandle[] = ['nw', 'ne', 'se', 'sw', 'n', 'e', 's', 'w'];
const EDGES: EdgeHandle[] = ['n', 'e', 's', 'w'];

/** Frames the way sessions make them: a box, then a chain of drags that each start from the last one's result. */
function frames(): Frame[] {
  const r = rng(11);
  const out: Frame[] = [];
  const num = (lo: number, hi: number) => lo + (hi - lo) * r();
  for (let i = 0; i < 40; i++) {
    const r0 = { x: Math.round(num(-50, 200)), y: Math.round(num(-50, 150)), w: Math.round(num(4, 220)), h: Math.round(num(4, 160)) };
    let f = frameOf(r0);
    const steps = i % 5;
    for (let k = 0; k < steps; k++) {
      const c = pivotPoint(f);
      const p = { x: c.x + num(-120, 120), y: c.y + num(-120, 120) };
      const pick = Math.floor(r() * 4);
      let m = f.m;
      if (pick === 0) m = moveBox(f, num(-40, 40), num(-40, 40));
      else if (pick === 1) m = turnBox(f, angleFromPivot(f, { x: c.x + 50, y: c.y }), p, r() < 0.3);
      else if (pick === 2) m = stretchBox(f, HANDLES[Math.floor(r() * 8)], p, { shift: r() < 0.3, alt: r() < 0.3 });
      else m = skewBox(f, EDGES[Math.floor(r() * 4)], p, { alt: r() < 0.3, snap: r() < 0.3 });
      f = { ...f, m };
      if (r() < 0.25) f = { ...f, pivot: movePivot(f, p, 1, r() < 0.5) };
    }
    out.push(f);
  }
  // A few awkward ones: a flat box, a flipped one, one squashed to nothing.
  out.push(frameOf({ x: 10, y: 10, w: 0, h: 40 }));
  out.push({ r0: { x: 0, y: 0, w: 100, h: 50 }, m: [-1, 0, 0, 1, 100, 0], pivot: { x: 50, y: 25 } });
  out.push({ r0: { x: 0, y: 0, w: 100, h: 50 }, m: [0, 0, 0, 0, 5, 5], pivot: { x: 50, y: 25 } });
  out.push({ r0: { x: 0, y: 0, w: 3, h: 3 }, m: [1, 0, 0, 1, 0, 0], pivot: { x: 1.5, y: 1.5 } });
  return out;
}

function boxUnits() {
  const r = rng(23);
  const num = (lo: number, hi: number) => lo + (hi - lo) * r();
  const fs = frames();
  const out: Record<string, unknown[]> = { frames: fs, hit: [], stretch: [], skew: [], turn: [], move: [], pivot: [], misc: [], arrow: [], inverse: [], toArt: [] };
  fs.forEach((f, fi) => {
    const c = pivotPoint(f);
    const q = corners(f);
    // Hit tests: the places that matter (every handle, the pivot, the knob, the middle, outside) and some scattered ones.
    for (const zoom of [0.5, 1, 4]) {
      const pts: { x: number; y: number }[] = [c, rotateKnob(f, zoom).knob, ...q, ...Object.values(localPoints(f.r0)).map((p) => ({ x: p.x, y: p.y }))];
      const L = localPoints(f.r0);
      for (const k of Object.keys(L) as (keyof typeof L)[]) {
        const t = { x: f.m[0] * L[k].x + f.m[2] * L[k].y + f.m[4], y: f.m[1] * L[k].x + f.m[3] * L[k].y + f.m[5] };
        pts.push(t, { x: t.x + 3 / zoom, y: t.y - 2 / zoom }, { x: t.x + 20 / zoom, y: t.y + 20 / zoom });
      }
      for (let i = 0; i < 14; i++) pts.push({ x: c.x + num(-150, 150), y: c.y + num(-150, 150) });
      for (const p of pts) out.hit.push({ f: fi, x: p.x, y: p.y, zoom, hit: hitBox(f, p.x, p.y, zoom) });
    }
    for (let i = 0; i < 12; i++) {
      const p = { x: c.x + num(-200, 200), y: c.y + num(-200, 200) };
      for (const h of HANDLES) {
        for (const [shift, alt] of [[false, false], [true, false], [false, true], [true, true]]) out.stretch.push({ f: fi, handle: h, p, shift, alt, m: stretchBox(f, h, p, { shift, alt }) });
      }
      for (const h of EDGES) {
        for (const [alt, snap] of [[false, false], [true, false], [false, true]]) out.skew.push({ f: fi, handle: h, p, alt, snap, m: skewBox(f, h, p, { alt, snap }) });
      }
      const start = angleFromPivot(f, { x: c.x + num(-100, 100), y: c.y + num(-100, 100) });
      for (const snap of [false, true]) out.turn.push({ f: fi, start, p, snap, m: turnBox(f, start, p, snap) });
      out.move.push({ f: fi, dx: num(-60, 60), dy: num(-60, 60) }, { f: fi, dx: 0, dy: 0 });
      out.pivot.push({ f: fi, p, zoom: 1, cling: true, at: movePivot(f, p, 1, true) }, { f: fi, p, zoom: 2, cling: false, at: movePivot(f, p, 2, false) });
    }
    // Clinging: pointers just beside each of the nine places.
    for (const [k, v] of Object.entries(localPoints(f.r0))) {
      const t = { x: f.m[0] * v.x + f.m[2] * v.y + f.m[4] + 3, y: f.m[1] * v.x + f.m[3] * v.y + f.m[5] - 3 };
      out.pivot.push({ f: fi, p: t, zoom: 1, cling: true, at: movePivot(f, t, 1, true), near: k });
    }
    out.misc.push({ f: fi, zoom: 1, knob: rotateKnob(f, 1), knob3: rotateKnob(f, 3), corners: q, pivotPoint: c, angle: boxAngle(f.m), readout: readout(f), identity: isIdentity(f.m) });
    out.inverse.push({ f: fi, inv: inverse(f.m) });
    out.toArt.push({ f: fi, size: 4, m: toArt(f.m, 4) });
  });
  for (const key of ['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Enter', 'a']) out.arrow.push({ key, step: arrowStep(key) });
  return out;
}

// ---------------------------------------------------------------- pixels

const PALETTE = [0, 0xff0000ff, 0xff00ff00, 0xffff0000, 0xff00ffff, 0xff888888];

interface PxCase {
  name: string;
  width: number;
  height: number;
  pixels: Uint8ClampedArray;
  box: { x0: number; y0: number; x1: number; y1: number };
}

function picture(seed: number, w: number, h: number, box: PxCase['box'], density: number): PxCase {
  const r = rng(seed);
  const pixels = new Uint8ClampedArray(w * h * 4);
  const u = new Uint32Array(pixels.buffer);
  for (let y = box.y0; y <= box.y1; y++) for (let x = box.x0; x <= box.x1; x++) if (r() < density) u[y * w + x] = PALETTE[1 + Math.floor(r() * (PALETTE.length - 1))];
  return { name: `p${seed}`, width: w, height: h, pixels, box };
}

const b64 = (a: Uint8ClampedArray | Uint8Array): string => Buffer.from(a.buffer, a.byteOffset, a.byteLength).toString('base64');

function pixelUnits() {
  const pics = [
    picture(1, 24, 20, { x0: 4, y0: 3, x1: 13, y1: 10 }, 0.7),
    picture(2, 30, 30, { x0: 2, y0: 2, x1: 27, y1: 25 }, 0.5),
    picture(3, 16, 16, { x0: 5, y0: 5, x1: 5, y1: 5 }, 1),
    picture(4, 40, 24, { x0: 0, y0: 0, x1: 9, y1: 9 }, 0.9),
  ];
  const rad = (d: number) => (d * Math.PI) / 180;
  const rot = (d: number, cx: number, cy: number): Matrix => {
    const c = Math.cos(rad(d));
    const s = Math.sin(rad(d));
    return [c, s, -s, c, cx - c * cx + s * cy, cy - s * cx - c * cy];
  };
  const mats: { name: string; m: Matrix }[] = [
    { name: 'identity', m: [1, 0, 0, 1, 0, 0] },
    { name: 'move whole', m: [1, 0, 0, 1, 3, -2] },
    { name: 'move half', m: [1, 0, 0, 1, 2.5, 1.25] },
    { name: 'flip across', m: [-1, 0, 0, 1, 18, 0] },
    { name: 'flip down', m: [1, 0, 0, -1, 0, 14] },
    { name: 'quarter', m: [0, 1, -1, 0, 16, 0] },
    { name: 'quarter back', m: [0, -1, 1, 0, 0, 16] },
    { name: 'round', m: [-1, 0, 0, -1, 18, 14] },
    { name: 'bigger', m: [2, 0, 0, 2, -4, -3] },
    { name: 'wider', m: [1.5, 0, 0, 1, 0, 0] },
    { name: 'smaller', m: [0.5, 0, 0, 0.5, 4, 4] },
    { name: 'squashed flip', m: [-0.7, 0, 0, 1.3, 20, 0] },
    { name: 'turn 30', m: rot(30, 9, 7) },
    { name: 'turn 45', m: rot(45, 9, 7) },
    { name: 'turn -77', m: rot(-77, 12, 9) },
    { name: 'turn 90 by sin', m: rot(90, 9, 7) },
    { name: 'slant', m: [1, 0, 0.5, 1, -3, 0] },
    { name: 'slant up', m: [1, 0.4, 0, 1, 0, -2] },
    { name: 'turn and stretch', m: [1.6 * Math.cos(rad(20)), 1.6 * Math.sin(rad(20)), -0.8 * Math.sin(rad(20)), 0.8 * Math.cos(rad(20)), 5, 1] },
    { name: 'flat', m: [0, 0, 0, 0, 3, 3] },
    { name: 'off the edge', m: [1, 0, 0, 1, 30, 30] },
  ];
  const cases: unknown[] = [];
  for (const pic of pics) {
    const img = { width: pic.width, height: pic.height, pixels: pic.pixels };
    for (const { name, m } of mats) {
      for (const how of ['crisp', 'plain'] as const) {
        const out = resamplePixels(img, pic.box, m, how);
        cases.push({ pic: pic.name, matrix: name, m, how, out: b64(out) });
      }
    }
  }
  const questions = mats.flatMap(({ name, m }) => pics.map((pic) => ({ matrix: name, m, pic: pic.name, box: pic.box, square: isSquare(m), whole: isWholeMove(m), lossless: isLossless(m, pic.box) })));
  return { pics: pics.map((p) => ({ name: p.name, width: p.width, height: p.height, box: p.box, pixels: b64(p.pixels) })), cases, questions };
}

function writeGz(name: string, v: unknown) {
  writeFileSync(join(OUT, name), gzipSync(Buffer.from(JSON.stringify(v)), { level: 9 }));
}

describe('native transform goldens', () => {
  it.skipIf(!run)('writes the box and resampling units', () => {
    rmSync(OUT, { recursive: true, force: true });
    mkdirSync(OUT, { recursive: true });
    const box = boxUnits();
    const px = pixelUnits();
    writeGz('units.json.gz', { box, pixels: px });
    expect(box.hit.length).toBeGreaterThan(500);
    expect(px.cases.length).toBeGreaterThan(100);
    // The questions have both answers somewhere, or the check would prove nothing.
    expect(px.questions.some((q) => q.lossless)).toBe(true);
    expect(px.questions.some((q) => !q.lossless)).toBe(true);
  });
});
