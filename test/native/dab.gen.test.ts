/**
 * Reference runs for the native (Rust) dab engine: src/dab/ (the brush as stamped dabs onto a per-pixel surface). The same pen
 * streams go through today's code and what comes out is written beside the inputs, so the Rust side (native/crates/fl-dab/tests/dab.rs)
 * can be held to it:
 *
 *   units.json.gz   the response curve lookup, the papers, the dual dots, a scaled paper and a texture picture's tiles (as checksums),
 *                   the colour maths, every blend mode on a grid of pixels, and the speed meter.
 *   cases.json.gz   whole strokes. Each case: the brush as saved (plain data, so the Rust side reads it the way a file is read), the
 *                   colour and edge, the pen stream (every moveTo: point, size, flow, what the pen senses), the dabs `DabPath` made
 *                   for it (positions, sizes, angles, flow, opacity caps, colour pushes) and the picture the stroke left on a buffer.
 *
 * The cases are today's dab starter brushes (src/brushes/pixelStarters.ts, the ones that are dab brushes), plus the cases the existing
 * dab tests use (test/dab/: blend, wet, taper, grain, dual, mirror, picture tips, dynamics) as brushes of their own.
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/dab):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/dab.gen.test.ts
 */
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, expect, it } from 'vitest';
import { PIXEL_STARTERS, pictureFromRows, softPicture } from '../../src/brushes/pixelStarters';
import { BRUSH_BLENDS, blendPaint } from '../../src/dab/blend';
import { hslToRgb, mixRgb, pickUp, rgbToHsl, shiftColour } from '../../src/dab/colour';
import { curveAt, shape } from '../../src/dab/curve';
import { cleanRoutes, effectsOf, type DynRoute } from '../../src/dab/dynamics';
import { cleanDab, DabPath, DEFAULT_DAB, makeRng, type Dab, type DabBrush, type Sense } from '../../src/dab/maths';
import { SpeedMeter } from '../../src/dab/sense';
import { bufferSurface, DabStroke } from '../../src/dab/stroke';
import { dualTile, grainTile } from '../../src/dab/texture';
import { grainTileFromPicture, pictureFromBytes, scaleTile } from '../../src/dab/texturePicture';
import { paperTile } from '../../src/dry/paper';
import { setTileUi } from '../../src/tiles/state';

const run = process.env.NATIVE_GOLDENS === '1';
const OUT = join(__dirname, '../../native/goldens/dab');

function write(name: string, data: unknown): void {
  writeFileSync(join(OUT, name), gzipSync(Buffer.from(JSON.stringify(data)), { level: 9 }));
}

/** JSON has no undefined, no NaN, no -0: say so out loud rather than lose a value quietly. */
const clean = <T,>(v: T): T => JSON.parse(JSON.stringify(v, (_k, x) => (typeof x === 'number' && !Number.isFinite(x) ? `NONFINITE:${x}` : x)));

const rng = makeRng;
const b64 = (a: ArrayLike<number>): string => Buffer.from(Uint8Array.from(a as ArrayLike<number>)).toString('base64');
const fnv = (a: ArrayLike<number>): number => {
  let h = 0x811c9dc5;
  for (let i = 0; i < a.length; i++) h = Math.imul(h ^ a[i], 0x01000193) >>> 0;
  return h;
};

// ---------------------------------------------------------------------------------------------------------------------

type Pt = { x: number; y: number; size: number; flow: number; sense: Sense };

/** The long sample's wave (src/dab/sample.ts): a slow wave across the box, pressure swelling and easing, a medium speed. */
function wave(w: number, h: number, size: number, flow: number): Pt[] {
  const pad = Math.min(14, w * 0.06);
  return Array.from({ length: 49 }, (_, i) => {
    const t = i / 48;
    return { x: pad + t * (w - pad * 2), y: h / 2 + Math.sin(t * Math.PI * 2) * h * 0.2, size, flow, sense: { pressure: 0.2 + 0.8 * Math.sin(t * Math.PI), speed: 0.4 } };
  });
}

/** A made-up hand: steps of 3 to 25 pixels with turns, a pen that presses, leans and twists, the size moved by the Pen page. */
function scribble(w: number, h: number, size: number, flow: number, seed: number): Pt[] {
  const r = rng(seed);
  let x = w * 0.2;
  let y = h * 0.5;
  let a = 0.2;
  const out: Pt[] = [];
  for (let i = 0; i < 44; i++) {
    out.push({ x, y, size: Math.max(1, Math.min(300, size * (0.75 + 0.5 * r()))), flow: Math.min(1, flow * (0.7 + 0.3 * r())), sense: { pressure: 0.1 + 0.9 * r(), tilt: r(), twist: r() * 360, speed: r() } });
    a += (r() - 0.5) * 1.6;
    const step = 3 + r() * 22;
    x = Math.min(w - 6, Math.max(6, x + Math.cos(a) * step));
    y = Math.min(h - 6, Math.max(6, y + Math.sin(a) * step));
    if (x <= 6 || x >= w - 6) a = Math.PI - a;
    if (y <= 6 || y >= h - 6) a = -a;
  }
  return out;
}

/** A mouse: no pressure, tilt or twist, only a speed. */
function mouse(w: number, h: number, size: number, flow: number): Pt[] {
  return Array.from({ length: 30 }, (_, i) => {
    const t = i / 29;
    return { x: 10 + t * (w - 20), y: h / 2 + Math.sin(t * Math.PI * 3) * h * 0.3, size, flow, sense: { speed: 0.2 + 0.5 * t } };
  });
}

const click = (w: number, h: number, size: number, flow: number): Pt[] => [{ x: w / 2 + 0.3, y: h / 2 - 0.2, size, flow, sense: { pressure: 1, speed: 0.4 } }];

/** A picture under the stroke, so brushes that blend or pick colour up have something to meet: stripes, a ramp and some clear. */
function basePicture(w: number, h: number): Uint8ClampedArray {
  const px = new Uint8ClampedArray(w * h * 4);
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w; x++) {
      const i = (y * w + x) * 4;
      if (x < w * 0.15) continue;
      const band = Math.floor(y / 10) % 3;
      px[i] = band === 0 ? 240 : band === 1 ? 70 + (x % 60) * 2 : 30;
      px[i + 1] = band === 0 ? 220 - (y % 30) : band === 1 ? 160 : 90 + ((x + y) % 80);
      px[i + 2] = band === 0 ? 90 : band === 1 ? 200 - (x % 50) : 220;
      px[i + 3] = y % 17 < 3 ? 140 : 255;
    }
  return px;
}

interface Spec {
  id: string;
  brush: unknown;
  stroke: 'wave' | 'scribble' | 'mouse' | 'click';
  size?: [number, number];
  colour?: [number, number, number, number];
  back?: [number, number, number, number] | null;
  edge?: 'smooth' | 'crisp';
  sheet?: string;
  mirror?: { mode: 'h' | 'v' | 'both'; ax2: number; ay2: number };
  seed?: number;
  wrap?: boolean;
  base?: boolean;
}

const dabOut = (d: Dab) => ({ x: d.x, y: d.y, size: d.size, angle: d.angle, flow: d.flow, cap: d.cap ?? null, at: d.at ?? null, mix: d.mix ?? null, hue: d.hue ?? null, sat: d.sat ?? null, light: d.light ?? null });

function runCase(s: Spec) {
  const [w, h] = s.size ?? [192, 112];
  const plain = JSON.parse(JSON.stringify(s.brush));
  const brush = cleanDab(plain);
  const edge = s.edge ?? (brush.aliased ? 'crisp' : 'smooth');
  const seed = s.seed ?? 7;
  const colour = s.colour ?? [214, 64, 52, 255];
  const back = s.back === undefined ? [colour[0] + (255 - colour[0]) * 0.65, colour[1] + (255 - colour[1]) * 0.65, colour[2] + (255 - colour[2]) * 0.65, 255] : s.back;
  const pts = s.stroke === 'wave' ? wave(w, h, brush.size, brush.flow) : s.stroke === 'scribble' ? scribble(w, h, brush.size, brush.flow, seed + 100) : s.stroke === 'mouse' ? mouse(w, h, brush.size, brush.flow) : click(w, h, brush.size, brush.flow);
  // The dabs the path makes on its own (the same generator seed the stroke starts with).
  const path = new DabPath(brush, makeRng(seed));
  const dabs: Dab[] = [];
  for (const p of pts) dabs.push(...path.to({ x: p.x, y: p.y }, p.size, p.flow, p.sense));
  dabs.push(...path.end());
  // The stroke.
  const base = s.base ? basePicture(w, h) : null;
  const px = new Uint8ClampedArray(w * h * 4);
  if (base) px.set(base);
  setTileUi({ tileMode: !!s.wrap });
  const stroke = new DabStroke(bufferSurface(px, w, h), { brush, color: colour, back: back as [number, number, number, number] | null, edge, sheet: s.sheet as never, mirror: s.mirror, seed });
  for (const p of pts) stroke.moveTo({ x: p.x, y: p.y }, p.size, p.flow, p.sense);
  stroke.finish();
  setTileUi({ tileMode: false });
  return clean({
    id: s.id,
    brush: plain,
    stroke: s.stroke,
    w,
    h,
    colour,
    back,
    edge,
    sheet: s.sheet ?? null,
    mirror: s.mirror ?? null,
    seed,
    wrap: !!s.wrap,
    points: pts,
    dabs: dabs.map(dabOut),
    base: base ? b64(base) : null,
    pixels: b64(px),
  });
}

// ---------------------------------------------------------------------------------------------------------------------

const r = (from: DynRoute['from'], to: DynRoute['to'], amount = 1, invert = false, curve?: [number, number][]): DynRoute => ({ from, to, amount, invert, ...(curve ? { curve } : {}) });
const B = (b: Partial<DabBrush>) => ({ ...DEFAULT_DAB, ...b });
const texture = (side: number, f: (x: number, y: number) => number) => pictureFromBytes(side, Uint8Array.from({ length: side * side }, (_, i) => Math.max(0, Math.min(255, Math.round(f(i % side, Math.floor(i / side)))))));
const THREADS = texture(32, (x, y) => 128 + 90 * Math.sin(x * 0.7) * Math.cos(y * 0.5) + ((x * 7 + y * 13) % 17));
const DOTS = texture(16, (x, y) => ((x * 5 + y * 3) % 7 === 0 ? 20 : 235));
const SCRATCH = texture(64, (x, y) => (Math.sin(x * 0.4 + y * 0.1) > 0.3 ? 40 : 220));
const BLOB = softPicture(40, 40, (x, y) => Math.max(0, 1 - Math.hypot(x - 19.5, y - 19.5) / 20));
const TWO = { w: 5, h: 5, colours: ['#d02020', '#2040d0', '#20a040cc'], cells: [0, 1, 1, 1, 0, 2, 3, 3, 3, 2, 2, 3, 0, 3, 2, 2, 3, 3, 3, 2, 0, 1, 1, 1, 0], keep: true };
const SLASH = pictureFromRows(['...#', '..##', '.##.', '##..', '#...']);

function cases(): Spec[] {
  const out: Spec[] = [];
  // Every starter that is a dab brush: the long wave with a pen, and a hand of fast jumpy steps.
  for (const p of PIXEL_STARTERS) {
    if (p.pixel?.kind !== 'dab') continue;
    const id = p.id.replace('starter:px-', '');
    const wet = p.pixel.dab.wet > 0 || p.pixel.dab.blend !== 'normal';
    out.push({ id: `starter-${id}`, brush: p.pixel.dab, stroke: 'wave', base: wet });
  }
  for (const p of PIXEL_STARTERS) {
    if (p.pixel?.kind !== 'dab') continue;
    const id = p.id.replace('starter:px-', '');
    if (['round6', 'chisel', 'turning-chisel', 'speckle', 'pressure-spray', 'inking-pen', 'dry-ink', 'soft-6b', 'dry-brush', 'canvas-brush', 'chalk-grain', 'sponge', 'spatter', 'bristles', 'rainbow', 'wet-smear', 'soft-round', 'brush-pen', 'tapered', 'leaves', 'paw-prints', 'pixel-stars', 'stars', 'tapered-ink', 'speed-nib'].includes(id)) out.push({ id: `starter-${id}-scribble`, brush: p.pixel.dab, stroke: 'scribble', seed: 21, base: p.pixel.dab.wet > 0 });
  }
  // A mouse, a click and a different colour.
  out.push({ id: 'mouse-soft-round', brush: B({ size: 20, hardness: 0.3, aliased: false, flow: 0.6, spacing: 0.15 }), stroke: 'mouse' });
  out.push({ id: 'mouse-pressure-dynamics-sit-out', brush: B({ size: 14, aliased: false, spacing: 0.1, dynamics: [r('pressure', 'size', 0.8), r('tilt', 'flow', 1), r('twist', 'angle', 1)] }), stroke: 'mouse' });
  out.push({ id: 'click-round', brush: B({ size: 9, hardness: 0.5, aliased: false }), stroke: 'click' });
  out.push({ id: 'click-aliased-even', brush: B({ size: 8 }), stroke: 'click' });
  out.push({ id: 'click-follow-waits', brush: B({ size: 12, tip: 'square', roundness: 0.4, follow: true, aliased: false }), stroke: 'click' });
  out.push({ id: 'click-thin', brush: B({ size: 1, aliased: false }), stroke: 'click' });
  out.push({ id: 'hairline-smooth', brush: B({ size: 1, aliased: false, spacing: 0.5 }), stroke: 'wave' });
  out.push({ id: 'translucent-colour', brush: B({ size: 14, hardness: 0.6, aliased: false, spacing: 0.1 }), stroke: 'wave', colour: [30, 120, 220, 140], base: true });
  // Edges: crisp dither of a soft brush, smooth of an aliased one, hardness.
  out.push({ id: 'crisp-dither-soft', brush: B({ size: 24, hardness: 0.2, aliased: false, flow: 0.5, spacing: 0.12 }), stroke: 'wave', edge: 'crisp' });
  out.push({ id: 'crisp-flow-opacity', brush: B({ size: 18, hardness: 0.7, aliased: false, flow: 0.3, opacity: 0.6, spacing: 0.1 }), stroke: 'scribble', edge: 'crisp', seed: 5 });
  out.push({ id: 'smooth-aliased-brush', brush: B({ size: 12, hardness: 0.5, aliased: true, spacing: 0.2 }), stroke: 'wave', edge: 'smooth' });
  out.push({ id: 'square-rotated-smooth', brush: B({ tip: 'square', size: 16, roundness: 0.5, angle: 33, aliased: false, spacing: 0.1, hardness: 0.8 }), stroke: 'wave' });
  out.push({ id: 'opacity-cap-overlap', brush: B({ size: 22, aliased: false, flow: 0.4, opacity: 0.55, spacing: 0.05 }), stroke: 'scribble', seed: 9 });
  // Size and angle jitter, scatter, following the line.
  out.push({ id: 'jitter-scatter-follow', brush: B({ tip: 'square', size: 10, roundness: 0.6, follow: true, sizeJitter: 0.5, angleJitter: 0.7, scatter: 0.8, spacing: 0.4, aliased: false }), stroke: 'scribble', seed: 33 });
  // Every route: sources and targets, curves, inversion.
  out.push({
    id: 'dynamics-all-sources',
    brush: B({
      size: 16,
      aliased: false,
      spacing: 0.1,
      fadeLength: 120,
      dynamics: [r('pressure', 'size', 0.7), r('tilt', 'flow', 0.6, true), r('twist', 'angle', 0.5), r('speed', 'opacity', 0.4), r('direction', 'hue', 0.3), r('fade', 'lightness', 0.5), r('random', 'saturation', 0.4), r('pressure', 'scatter', 0.3), r('speed', 'mix', 0.8)],
    }),
    stroke: 'scribble',
    seed: 17,
  });
  out.push({ id: 'dynamics-curves', brush: B({ size: 20, aliased: false, spacing: 0.08, dynamics: [r('pressure', 'size', 1, false, [[0, 0], [0.25, 0.6], [1, 1]]), r('pressure', 'flow', 0.8, true, [[0, 0], [0.4, 0.1], [0.7, 0.5], [1, 1]])] }), stroke: 'wave' });
  // Colour: hue, mixing to the back colour, wet at different amounts.
  out.push({ id: 'wet-mix-over-base', brush: B({ size: 16, hardness: 0.7, aliased: false, spacing: 0.1, wet: 0.6 }), stroke: 'scribble', base: true, seed: 3 });
  out.push({ id: 'wet-full-self-smear', brush: B({ size: 14, aliased: false, spacing: 0.05, wet: 1, flow: 0.7 }), stroke: 'scribble', base: true, seed: 11 });
  out.push({ id: 'wet-picture-kept-colours', brush: B({ tip: 'picture', picture: TWO, size: 15, spacing: 0.9, wet: 0.5, aliased: false }), stroke: 'wave', base: true });
  // Blend modes: every one a brush offers, soft round brush over the base picture.
  for (const m of BRUSH_BLENDS) if (m !== 'normal') out.push({ id: `blend-${m}`, brush: B({ size: 18, hardness: 0.5, aliased: false, spacing: 0.1, flow: 0.8, blend: m }), stroke: 'wave', size: [128, 80], base: true, colour: [200, 90, 140, 230] });
  // Taper at the ends, with and without a paper that stops paint, for a short flick too.
  out.push({ id: 'taper-both-ends', brush: B({ size: 14, aliased: false, spacing: 0.05, taper: { start: 3, end: 6, size: 1, opacity: 0.4 } }), stroke: 'wave' });
  out.push({ id: 'taper-start-only', brush: B({ size: 14, aliased: false, spacing: 0.05, taper: { start: 5, end: 0, size: 0.8, opacity: 0, startOpacity: 0.5 } }), stroke: 'wave' });
  out.push({ id: 'taper-gritty-grain', brush: B({ size: 20, aliased: false, spacing: 0.06, flow: 0.6, grain: { paper: 'rough', depth: 0.8, scale: 1, moving: false }, taper: { start: 2, end: 5, size: 1, opacity: 0.6 } }), stroke: 'wave' });
  // A grain that rides along with each dab: the taper's fade thins the flow to the fourth power (Messy Flat Oil's streaky ends).
  out.push({ id: 'taper-moving-grain', brush: B({ size: 20, aliased: false, spacing: 0.02, flow: 1, grain: { paper: 'laid', depth: 0.5, scale: 1, moving: true, thin: true }, taper: { start: 3, end: 3, size: 0, opacity: 1, fade: 2.5 } }), stroke: 'wave' });
  out.push({ id: 'taper-short-flick', brush: B({ size: 12, aliased: false, spacing: 0.1, taper: { start: 4, end: 8, size: 1, opacity: 0 } }), stroke: 'click' });
  out.push({ id: 'taper-dynamics-wet', brush: B({ size: 14, aliased: false, spacing: 0.05, wet: 0.5, taper: { start: 0, end: 5, size: 1, opacity: 0.3 }, dynamics: [r('pressure', 'size', 0.6)] }), stroke: 'scribble', base: true, seed: 2 });
  // Grain: papers, a picture, smooth and scaled, thin, moving, holding back.
  for (const paper of ['smooth', 'fine', 'medium', 'laid', 'rough'] as const) out.push({ id: `grain-paper-${paper}`, brush: B({ size: 24, aliased: false, spacing: 0.1, flow: 0.5, grain: { paper, depth: 0.9, scale: 1, moving: false } }), stroke: 'wave' });
  out.push({ id: 'grain-sheet-paper', brush: B({ size: 24, aliased: false, spacing: 0.1, flow: 0.5, grain: { depth: 0.9, scale: 2, moving: false } }), stroke: 'wave', sheet: 'laid' });
  out.push({ id: 'grain-scale-block', brush: B({ size: 24, spacing: 0.1, flow: 0.7, grain: { paper: 'medium', depth: 1, scale: 3, moving: false } }), stroke: 'wave' });
  out.push({ id: 'grain-smooth-scaled', brush: B({ size: 26, aliased: false, spacing: 0.1, flow: 0.6, grain: { paper: 'medium', depth: 0.8, scale: 2.5, moving: false, smooth: true } }), stroke: 'wave' });
  out.push({ id: 'grain-smooth-shrunk', brush: B({ size: 26, aliased: false, spacing: 0.1, flow: 0.6, grain: { paper: 'fine', depth: 0.8, scale: 0.5, moving: false, smooth: true } }), stroke: 'wave' });
  out.push({ id: 'grain-moving', brush: B({ size: 20, aliased: false, spacing: 0.15, flow: 0.5, grain: { paper: 'rough', depth: 1, scale: 2, moving: true } }), stroke: 'scribble', seed: 4 });
  out.push({ id: 'grain-moving-smooth', brush: B({ size: 20, aliased: false, spacing: 0.15, flow: 0.5, grain: { paper: 'rough', depth: 1, scale: 1.7, moving: true, smooth: true } }), stroke: 'scribble', seed: 4 });
  out.push({ id: 'grain-thin', brush: B({ size: 22, aliased: false, spacing: 0.1, flow: 0.5, grain: { paper: 'laid', depth: 0.7, scale: 1, moving: false, thin: true } }), stroke: 'wave' });
  out.push({ id: 'grain-hold-half', brush: B({ size: 22, aliased: false, spacing: 0.05, flow: 0.4, grain: { paper: 'medium', depth: 0.9, scale: 1, moving: false, hold: 0.5 } }), stroke: 'scribble', seed: 8 });
  out.push({ id: 'grain-picture', brush: B({ size: 26, aliased: false, spacing: 0.1, flow: 0.6, grain: { picture: THREADS, depth: 0.85, scale: 1, moving: false } }), stroke: 'wave' });
  out.push({ id: 'grain-picture-invert-thin-smooth', brush: B({ size: 26, aliased: false, spacing: 0.1, flow: 0.6, grain: { picture: THREADS, invert: true, thin: true, depth: 0.85, scale: 2, moving: false, smooth: true } }), stroke: 'wave' });
  out.push({ id: 'grain-crisp-dither', brush: B({ size: 24, spacing: 0.1, flow: 0.7, aliased: false, grain: { paper: 'fine', depth: 0.6, scale: 1, moving: false } }), stroke: 'wave', edge: 'crisp' });
  // Dual brush: dots (round, square, cut), from a picture, laid along the line.
  out.push({ id: 'dual-dots-round', brush: B({ size: 22, aliased: false, spacing: 0.1, dual: { tip: 'round', size: 3, density: 0.4, cut: false } }), stroke: 'wave' });
  out.push({ id: 'dual-dots-square-cut', brush: B({ size: 22, aliased: false, spacing: 0.1, dual: { tip: 'square', size: 4, density: 0.3, cut: true } }), stroke: 'wave' });
  out.push({ id: 'dual-dots-one-pixel', brush: B({ size: 22, aliased: false, spacing: 0.1, dual: { tip: 'round', size: 1, density: 0.5, cut: false } }), stroke: 'wave' });
  out.push({ id: 'dual-picture-scaled', brush: B({ size: 24, aliased: false, spacing: 0.1, dual: { tip: 'round', size: 3, density: 0.5, cut: false, picture: SCRATCH, scale: 2 } }), stroke: 'wave' });
  out.push({ id: 'dual-picture-inverted-cut', brush: B({ size: 24, aliased: false, spacing: 0.1, dual: { tip: 'round', size: 3, density: 0.4, cut: true, picture: DOTS, invert: true, scale: 4 } }), stroke: 'wave' });
  out.push({ id: 'dual-laid-round', brush: B({ size: 26, aliased: false, spacing: 0.1, dual: { tip: 'round', size: 3, density: 0.4, cut: false, laid: { tip: 'round', size: 0.5, hardness: 0.6, roundness: 1, spacing: 0.4, scatter: 0.5, angleJitter: 0, follow: false } } }), stroke: 'scribble', seed: 6 });
  out.push({ id: 'dual-laid-square-follow', brush: B({ size: 26, aliased: false, spacing: 0.1, dual: { tip: 'round', size: 3, density: 0.4, cut: false, laid: { tip: 'square', size: 0.4, hardness: 1, roundness: 0.5, spacing: 0.3, scatter: 0.2, angleJitter: 0.2, follow: true } } }), stroke: 'wave' });
  out.push({ id: 'dual-laid-picture-mirror', brush: B({ size: 24, aliased: false, spacing: 0.1, dual: { tip: 'round', size: 3, density: 0.4, cut: false, laid: { tip: 'picture', picture: SLASH, size: 0.6, hardness: 1, roundness: 1, spacing: 0.5, scatter: 0.1, angleJitter: 0, follow: false } } }), stroke: 'wave', mirror: { mode: 'v', ax2: 112, ay2: 112 } });
  // Picture tips: sharp, soft, a big one with smaller copies, one with its own colours.
  out.push({ id: 'picture-keep-colours', brush: B({ tip: 'picture', picture: TWO, size: 12, spacing: 1, aliased: false, follow: true }), stroke: 'wave' });
  out.push({ id: 'picture-keep-colours-crisp', brush: B({ tip: 'picture', picture: TWO, size: 10, spacing: 1.1, aliased: true, angle: 20 }), stroke: 'wave' });
  out.push({ id: 'picture-soft-big', brush: B({ tip: 'picture', picture: BLOB, size: 30, spacing: 0.25, aliased: false, flow: 0.6 }), stroke: 'wave' });
  out.push({ id: 'picture-soft-small-uses-copy', brush: B({ tip: 'picture', picture: BLOB, size: 7, spacing: 0.3, aliased: false, flow: 0.6 }), stroke: 'wave' });
  out.push({ id: 'picture-soft-tiny-uses-copy', brush: B({ tip: 'picture', picture: BLOB, size: 3, spacing: 0.5, aliased: false, flow: 0.6 }), stroke: 'wave' });
  out.push({ id: 'picture-sharp', brush: B({ tip: 'picture', picture: BLOB, size: 12, spacing: 0.3, aliased: false, sharp: true, flow: 0.8, roundness: 0.6, angle: 40 }), stroke: 'wave' });
  // Mirror drawing.
  for (const mode of ['h', 'v', 'both'] as const) out.push({ id: `mirror-${mode}-smooth`, brush: B({ size: 14, aliased: false, spacing: 0.1, tip: 'square', roundness: 0.5, angle: 30 }), stroke: 'wave', mirror: { mode, ax2: 192, ay2: 112 } });
  out.push({ id: 'mirror-both-aliased-picture', brush: B({ tip: 'picture', picture: SLASH, size: 10, spacing: 1, aliased: true }), stroke: 'wave', mirror: { mode: 'both', ax2: 191, ay2: 111 } });
  // Tile mode: whatever goes off one edge comes back on the other.
  out.push({ id: 'wrap-tile-mode', brush: B({ size: 30, hardness: 0.6, aliased: false, spacing: 0.1 }), stroke: 'scribble', wrap: true, seed: 12, size: [96, 64] });
  return out;
}

// ---------------------------------------------------------------------------------------------------------------------

function unitsGolden() {
  const r1 = rng(5);
  // The response curve lookup, for hand-made curves and some from random points.
  const curves: [number, number][][] = [[[0, 0], [0.25, 0.6], [1, 1]], [[0, 0], [0.4, 0.15], [0.75, 0.5], [1, 1]], [[0, 0.2], [0.3, 0.1], [0.7, 0.9], [1, 0.8]], [[0, 0], [0.2, 0], [1, 1]], [[0, 1], [1, 0]]];
  for (let i = 0; i < 6; i++) {
    const n = 3 + Math.floor(r1() * 5);
    const xs = Array.from({ length: n - 2 }, () => r1()).sort((a, b) => a - b);
    curves.push([[0, r1()], ...xs.map((x) => [x, r1()] as [number, number]), [1, r1()]]);
  }
  const ts = [-0.5, 0, 0.001, 0.1, 0.25, 0.3333333333333333, 0.5, 0.75, 0.999, 1, 1.4, ...Array.from({ length: 25 }, () => r1())];
  const curve = curves.map((c) => ({ points: c, at: ts.map((t) => curveAt(c, t)), shape: ts.map((t) => shape(c, t)) }));
  // Routes read from odd data.
  const odd = [null, 'x', [], [{}], [{ from: 'pressure', to: 'size' }], [{ from: 'nope', to: 'size' }], [{ from: 'speed', to: 'flow', amount: 5, invert: true, curve: [[0, 0.5], [1, 0.5]] }], [{ from: 'random', to: 'hue', amount: 'x', curve: [[1, 1], [0, 0], [0.5, 0.2]] }], Array.from({ length: 20 }, () => ({ from: 'fade', to: 'size', amount: 0.5 }))];
  const routes = odd.map((o) => ({ in: o, out: cleanRoutes(o).map((q) => ({ ...q, curve: q.curve ?? null })) }));
  // Effects over inputs (the random source asks the generator, so the same generator runs on both sides).
  const rts = cleanRoutes([r('pressure', 'size', 0.7), r('tilt', 'flow', 0.5, true), r('twist', 'angle', 0.5), r('speed', 'scatter', 0.4), r('direction', 'hue', 0.5), r('fade', 'opacity', 0.9), r('random', 'saturation', 0.3), r('random', 'lightness', 0.6), r('speed', 'mix', 0.7, false, [[0, 0], [0.5, 0.9], [1, 1]])]);
  const rr = makeRng(99);
  const inputs = Array.from({ length: 20 }, (_, i) => ({ pressure: i % 5 === 0 ? undefined : rr(), tilt: i % 4 === 0 ? undefined : rr(), twist: i % 3 === 0 ? undefined : rr() * 400, speed: rr(), heading: (rr() - 0.5) * 20, travelled: rr() * 400 }));
  const gen = makeRng(123);
  const effects = inputs.map((inp) => effectsOf(rts, { ...inp, random: gen }, 150));
  // The papers, as checksums and a few heights.
  const papers = (['smooth', 'fine', 'medium', 'laid', 'rough'] as const).map((p) => ({ paper: p, hash: fnv(paperTile(p)), sample: [0, 1, 255, 256, 257, 4095, 30000, 65535].map((i) => paperTile(p)[i]) }));
  const dual = [
    { tip: 'round', size: 3, density: 0.4, cut: false },
    { tip: 'square', size: 5, density: 0.25, cut: true },
    { tip: 'round', size: 1, density: 0.5, cut: false },
    { tip: 'round', size: 8, density: 0.9, cut: false },
  ].map((d) => ({ dual: d, hash: fnv(dualTile(d as never)) }));
  const tiles = [
    { name: 'picture grain', hash: fnv(grainTileFromPicture(THREADS, false, false)) },
    { name: 'picture grain inverted as is', hash: fnv(grainTileFromPicture(THREADS, true, true)) },
    { name: 'smooth paper x2.5', hash: fnv(grainTile({ paper: 'medium', depth: 1, scale: 2.5, moving: false, smooth: true }, undefined, false)) },
    { name: 'smooth paper x0.5', hash: fnv(grainTile({ paper: 'fine', depth: 1, scale: 0.5, moving: false, smooth: true }, undefined, false)) },
    { name: 'smooth paper x1.3 sheet', hash: fnv(grainTile({ depth: 1, scale: 1.3, moving: false, smooth: true }, 'rough', false)) },
    { name: 'scaled x4', hash: fnv(scaleTile('k', paperTile('laid'), 4)) },
  ];
  // Colour.
  const cols: [number, number, number][] = [[0, 0, 0], [255, 255, 255], [200, 30, 40], [30, 200, 60], [20, 40, 220], [128, 128, 128], [255, 200, 0], [12, 99, 177]];
  const colour = {
    hsl: cols.map((c) => ({ rgb: c, hsl: rgbToHsl(c[0], c[1], c[2]) })),
    back: [[10, 0.5, 0.5], [200, 0, 0.3], [359.9, 1, 0.9], [-30, 0.7, 0.2], [725, 0.4, 0.6], [90, 1, 0.5]].map((h) => ({ hsl: h, rgb: hslToRgb(h[0], h[1], h[2], [0, 0, 0]) })),
    shift: cols.flatMap((c) => [[40, 0.2, -0.1], [-170, -0.5, 0.4], [0, 0, 0.5]].map((s) => ({ rgb: c, by: s, out: shiftColour(c[0], c[1], c[2], s[0], s[1], s[2], [0, 0, 0]) }))),
    mix: cols.map((c, i) => ({ a: c, b: cols[(i + 3) % cols.length], t: 0.37, out: mixRgb(c, cols[(i + 3) % cols.length], 0.37, [0, 0, 0]) })),
    pick: cols.map((c, i) => {
      const load: [number, number, number] = [200, 30, 40];
      pickUp(load, [c[0], c[1], c[2], 60 + i * 25]);
      return { under: [c[0], c[1], c[2], 60 + i * 25], out: load };
    }),
  };
  // Every blend mode on a grid of base and paint pixels, at several coverages.
  const grid: number[][] = [];
  const gr = makeRng(77);
  for (let i = 0; i < 40; i++) grid.push([Math.floor(gr() * 256), Math.floor(gr() * 256), Math.floor(gr() * 256), i < 6 ? 0 : i < 12 ? 255 : Math.floor(gr() * 256)]);
  grid.push([0, 0, 0, 255], [255, 255, 255, 255], [128, 128, 128, 128], [255, 0, 0, 255], [0, 255, 0, 255]);
  const blend = BRUSH_BLENDS.map((m) => ({
    mode: m,
    out: grid.map((base, i) => {
      const paint = grid[(i * 7 + 3) % grid.length];
      const cov = [0, 0.2, 0.5, 0.75, 1][i % 5];
      const o = new Uint8ClampedArray(4);
      blendPaint(m, base, paint, cov, o);
      return { base, paint, cov, out: Array.from(o) };
    }),
  }));
  // The speed meter.
  const meter = new SpeedMeter();
  const speeds = Array.from({ length: 30 }, (_, i) => {
    const t = i < 12 ? i * 8 : i === 12 ? 8 * 11 : 8 * 11 + (i - 12) * 5;
    const x = i * (i % 4 === 0 ? 3 : 14);
    const y = (i % 3) * 5;
    return { x, y, t, out: meter.push(x, y, t) };
  });
  return clean({ pictures: { threads: THREADS }, curveTs: ts, curve, routes, effects: { routes: rts.map((q) => ({ ...q, curve: q.curve ?? null })), inputs, out: effects }, papers, dual, tiles, colour, blend, speeds });
}

describe.skipIf(!run)('native dab goldens', () => {
  it('writes them', () => {
    rmSync(OUT, { recursive: true, force: true });
    mkdirSync(OUT, { recursive: true });
    write('units.json.gz', unitsGolden());
    const specs = cases();
    const list = specs.map(runCase);
    expect(list.length).toBeGreaterThan(100);
    // Every case must have laid something (a guard that the strokes are not empty), except the ones that lay nothing on purpose.
    for (const c of list) expect((c.dabs as unknown[]).length, c.id).toBeGreaterThan(0);
    write('cases.json.gz', { cases: list });
  });
});
