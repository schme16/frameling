/**
 * Reference runs for the native (Rust) per-pixel media: src/soft/ (soft paint), src/dry/ (the dry media, their paper and the paper
 * tooth on vector lines). The same inputs go through today's code and what comes out is written beside them, so the Rust side
 * (native/crates/fl-media/tests/media.rs) can be held to it:
 *
 *   units.json.gz   the soft maths (fall off, build up, the dither, every tool's colour on a grid of pixels, mixing, mirror centres, the
 *                   pixels a dab reaches), the dry maths (the nine media, the pit depth, the deposit, the streaks), the paper tooth
 *                   effect (its settings, the width law and the dabs a line makes, pictures of a line for several views, paper on a
 *                   picture), the saved settings cleaners and the sheet's paper logic.
 *   cases.json.gz   whole strokes on a picture: every soft tool on both edges (with a held airbrush, mirror lines, tile mode and a
 *                   locked palette) and every dry medium on every paper, each with the pen stream and the picture it left.
 *
 * The strokes are the starter brushes that use them (src/brushes/pixelStarters.ts: the soft and dry ones, at the sizes the starters
 * give) plus the cases test/soft and test/dry use.
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/media):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/media.gen.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, expect, it } from 'vitest';
import { PIXEL_STARTERS } from '../../src/brushes/pixelStarters';
import { DEFAULT_SOFT, cleanSoft } from '../../src/soft/settings';
import { cleanDry } from '../../src/dry/settings';
import { MEDIA, deposit, mediumInfo, pigmentAt, pitDepth, streakAt, type DryId } from '../../src/dry/maths';
import { PAPERS, paperHeight, type PaperKind } from '../../src/dry/paper';
import { DryStroke } from '../../src/dry/stroke';
import {
  paperGroupMode,
  paperNow,
  paperSaid,
  pickNeedsAnswer,
  pickPaper,
  pinBrush,
  savedPaperDiffers,
  sheetAfterUsing,
  unpinBrush,
  effectivePaper,
} from '../../src/dry/sheet';
import { paperAtPoint, pigment, radiiOf, strokeDabs, toothBytes, toothParams, toothStroke, toothValues, invert, type View, type WidthLaw } from '../../src/dry/tooth';
import { paperTile } from '../../src/dry/paper';
import { buildUp, crispen, dabStep, eachDabPixel, edgeFor, eraseOut, falloff, holdAt, mirrorCentres, mixPixels, mixTowards, multiplyOver, paintOver, pickPixel, softColor, threshold, KIND_INFO, type SoftKind } from '../../src/soft/maths';
import { SmudgeStroke, SoftStroke, type PaintSurface } from '../../src/soft/stroke';
import { getStrokePoints } from 'perfect-freehand';
import { setTileUi } from '../../src/tiles/state';
import type { Doc, PixelLayer, StrokePoint } from '../../src/core/format';

const run = process.env.NATIVE_GOLDENS === '1';
const OUT = join(__dirname, '../../native/goldens/media');

function write(name: string, data: unknown): void {
  writeFileSync(join(OUT, name), gzipSync(Buffer.from(JSON.stringify(data)), { level: 9 }));
}

/** JSON has no undefined, no NaN, no -0: say so out loud rather than lose a value quietly. */
const clean = <T,>(v: T): T => JSON.parse(JSON.stringify(v, (_k, x) => (typeof x === 'number' && !Number.isFinite(x) ? `NONFINITE:${x}` : x)));

const b64 = (a: ArrayLike<number>): string => Buffer.from(Uint8Array.from(a as ArrayLike<number>)).toString('base64');

/** mulberry32, for made-up input that is the same on every run. */
function rng(seed: number): () => number {
  let a = seed | 0;
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

type C = [number, number, number, number];

// ---------------------------------------------------------------------------------------------------------------------
// units

function softUnits() {
  const r = rng(11);
  const falls: number[][] = [];
  for (const radius of [0, 0.5, 1, 3.3, 8, 20.5])
    for (const hard of [-0.2, 0, 0.3, 0.5, 0.9, 1, 1.4])
      for (const minEdge of [0, 0.75])
        for (let i = 0; i < 9; i++) {
          const dist = (radius + 1.5) * (i / 8) * (i === 8 ? 1 : 1.0 + (r() - 0.5) * 0.02);
          falls.push([dist, radius, hard, minEdge, falloff(dist, radius, hard, minEdge)]);
        }
  const steps = [0, 0.2, 0.5, 1, 3, 7.9, 16, 28, 120].map((d) => [d, dabStep(d)]);
  const builds: number[][] = [];
  for (const have of [0, 0.2, 0.5, 0.99, 1]) for (const add of [0, 0.1, 0.35, 0.7, 1]) builds.push([have, add, buildUp(have, add), holdAt(have, add)]);
  const thresholds: number[][] = [];
  for (let y = -5; y < 6; y++) for (let x = -5; x < 6; x++) thresholds.push([x, y, threshold(x, y), crispen(0.5, x, y), crispen(0.03, x, y), crispen(0.97, x, y)]);
  // Every tool's colour on a grid of pixels as they were, a colour and how much of the stroke reached them.
  const bases: C[] = [[0, 0, 0, 0], [255, 255, 255, 255], [20, 30, 40, 255], [200, 100, 50, 128], [90, 180, 220, 7], [250, 10, 10, 200], [128, 128, 128, 1]];
  const colours: C[] = [[220, 40, 40, 255], [30, 200, 90, 180], [255, 255, 0, 255], [0, 0, 0, 40]];
  const colour: unknown[] = [];
  for (const kind of Object.keys(KIND_INFO) as SoftKind[])
    for (const b of bases)
      for (const c of colours)
        for (const cov of [-0.1, 0, 0.001, 0.25, 0.5, 0.77, 1, 1.5]) {
          const out = [9, 9, 9, 9];
          const changed = softColor(kind, b, 0, c, cov, out);
          colour.push({ kind, base: b, colour: c, cov, changed, out });
        }
  const mixes: unknown[] = [];
  for (const a of bases)
    for (const b of bases)
      for (const t of [-1, 0, 0.1, 0.5, 0.9, 1, 2]) {
        const o1 = [0, 0, 0, 0];
        mixPixels(a, b, t, o1);
        const o2 = [0, 0, 0, 0];
        pickPixel(a, b, t, 3, 5, o2);
        const o3 = [0, 0, 0, 0];
        mixTowards(a, b, t, o3);
        mixes.push({ a, b, t, mix: o1, pick: o2, towards: o3 });
      }
  const direct: unknown[] = [];
  for (const b of bases)
    for (const cov of [0.1, 0.5, 1]) {
      const e = [0, 0, 0, 0];
      eraseOut(b, 0, cov, e);
      const m = [0, 0, 0, 0];
      multiplyOver(b, 0, [200, 120, 40, 255], cov, m);
      const p = [0, 0, 0, 0];
      paintOver(b, 0, [200, 120, 40, 255], cov, p);
      direct.push({ base: b, cov, erase: e, multiply: m, over: p });
    }
  const edges: unknown[] = [];
  for (const locked of [false, true]) for (const pixelPerfect of [false, true]) for (const crispAnswer of ['crisp', 'smooth'] as const) edges.push({ locked, pixelPerfect, crispAnswer, out: edgeFor({ locked, pixelPerfect, crispAnswer }) });
  const mirrors: unknown[] = [];
  for (const mode of ['off', 'h', 'v', 'both'] as const) mirrors.push({ mode, ax2: 64, ay2: 48, cx: 10.25, cy: 7.5, out: mirrorCentres(mode, 64, 48, 10.25, 7.5) });
  const dabs: unknown[] = [];
  for (const [cx, cy, d, h, e] of [[10.3, 10.6, 9, 0.4, 0.75], [4, 4, 1, 1, 0], [20.5, 8.5, 16, 0, 0.75], [7.2, 3.9, 0.3, 0.5, 0], [12, 12, 25, 0.8, 0.75]] as number[][]) {
    const emits: number[][] = [];
    eachDabPixel(cx, cy, d, h, e, (x, y, c) => emits.push([x, y, c]));
    dabs.push({ cx, cy, d, h, e, emits });
  }
  const settings = {
    soft: [null, {}, { tools: { airbrush: { size: 400, hardness: -1, flow: 0.001 }, smudge: { size: 7.6, hardness: 0.25, flow: 0.9 } }, holdBuilds: false }, { tools: 5, holdBuilds: 'yes' }].map((raw) => ({ raw, out: cleanSoft(raw) })),
    dry: [null, {}, { medium: 'chalk', paper: 'laid', tools: { chalk: { size: 90, hardness: 2, press: 0 }, crayon: { size: 11.5, hardness: 0.1, press: 0.5 } } }, { medium: 'nope', paper: 7 }].map((raw) => ({ raw, out: cleanDry(raw) })),
    defaults: DEFAULT_SOFT,
  };
  return { falls, steps, builds, thresholds, colour, mixes, direct, edges, mirrors, dabs, settings };
}

function dryUnits() {
  const media = MEDIA.map((m) => ({ ...m }));
  const r = rng(5);
  const pits: number[][] = [];
  for (const h of [0, 0.25, 0.5, 0.75, 1]) for (const pt of [0.55, 0.8, 1]) for (const mt of [0, 0.5, 0.7, 1]) pits.push([h, pt, mt, pitDepth(h, pt, mt)]);
  const deposits: unknown[] = [];
  for (const m of MEDIA)
    for (let i = 0; i < 60; i++) {
      const reach = i % 7 === 0 ? 0 : r() * 1.2;
      const depth = r();
      const have = r() * 1.2 - 0.1;
      deposits.push([m.id, reach, depth, have, deposit(reach, depth, have, m)]);
    }
  const pigments: unknown[] = [];
  for (const m of MEDIA) for (const p of PAPERS) for (const h of [0, 0.3, 0.7, 1]) for (const reach of [0.1, 0.5, 0.9]) pigments.push([m.id, p.id, h, reach, 0.25, pigmentAt(m, p.id, h, reach, 0.25)]);
  const streaks: number[][] = [];
  for (const seed of [0, 1, 7, 12345, 999999999, -5]) for (let i = -30; i <= 30; i++) streaks.push([i * 0.7 - 0.05, seed, streakAt(i * 0.7 - 0.05, seed)]);
  const heights: number[][] = [];
  for (const p of PAPERS) for (const [x, y] of [[0, 0], [255, 255], [256, 0], [-1, -1], [-257, 300], [100, 17], [12345, -999]]) heights.push([x, y, paperHeight(p.id, x, y)]);
  return { media, papers: PAPERS, pits, deposits, pigments, streaks, heights };
}

function pts(seed: number, n: number, w: number, h: number, pressureOn: boolean): StrokePoint[] {
  const r = rng(seed);
  let x = w * 0.15;
  let y = h * 0.5;
  let a = 0;
  const out: StrokePoint[] = [];
  for (let i = 0; i < n; i++) {
    out.push({ x, y, p: pressureOn ? 0.15 + 0.85 * r() : 0.5 });
    a += (r() - 0.5) * 1.2;
    const step = 2 + r() * 14;
    x = Math.min(w - 4, Math.max(4, x + Math.cos(a) * step));
    y = Math.min(h - 4, Math.max(4, y + Math.sin(a) * step));
  }
  return out;
}

const VIEWS: Record<string, View> = {
  identity: { a: 1, b: 0, c: 0, d: 1, e: 0, f: 0 },
  zoom: { a: 2.5, b: 0, c: 0, d: 2.5, e: -13.37, f: 4.2 },
  out: { a: 0.4, b: 0, c: 0, d: 0.4, e: 10.5, f: 3 },
  turned: { a: 1.2 * Math.cos(0.4), b: 1.2 * Math.sin(0.4), c: -1.2 * Math.sin(0.4), d: 1.2 * Math.cos(0.4), e: 40, f: -5 },
  flipped: { a: -1, b: 0, c: 0, d: 1.3, e: 150, f: 2 },
};

function toothUnits() {
  const params = [
    {},
    { press: 30, tooth: 60, edge: 80, soft: 10, cover: 70, streak: 0, paper: 4, grain: 2, seed: 17 },
    { press: 0, tooth: 150, edge: -3, soft: 0, cover: 0, streak: 100, paper: 9, grain: 99, seed: 3.6 },
    { press: '55', paper: -2, grain: 0.1, seed: '12' },
    { press: 'x', tooth: null, paper: 1.5, grain: 0.25 },
  ].map((v) => ({ v, out: toothParams(v as never) }));
  const laws: Record<string, WidthLaw> = {
    pen: { size: 12, thinning: 0.6, streamline: 0.5, simulate: false, taperStart: 20, taperEnd: 20 },
    mouse: { size: 9, thinning: 0.5, streamline: 0.4, simulate: true, taperStart: 0, taperEnd: 12 },
    flat: { size: 6, thinning: 0, streamline: 0.7, simulate: false, taperStart: 0, taperEnd: 0 },
    fat: { size: 30, thinning: -0.3, streamline: 0.3, simulate: false, taperStart: -1, taperEnd: 40 },
  };
  const lines: Record<string, StrokePoint[]> = {
    pen: pts(21, 30, 120, 70, true),
    mouse: pts(22, 24, 120, 70, false),
    flat: pts(23, 18, 120, 70, true),
    fat: pts(24, 14, 120, 70, true),
    dot: [{ x: 30, y: 30, p: 0.5 }],
    two: [{ x: 10, y: 10, p: 0.5 }, { x: 60, y: 40, p: 0.5 }],
  };
  const lawOf: Record<string, string> = { pen: 'pen', mouse: 'mouse', flat: 'flat', fat: 'fat', dot: 'flat', two: 'mouse' };
  const dabLists: unknown[] = [];
  const pictures: unknown[] = [];
  const radii: unknown[] = [];
  for (const [name, points] of Object.entries(lines)) {
    const law = laws[lawOf[name]];
    const sp = getStrokePoints(
      points.map((p) => [p.x, p.y, p.p]),
      { size: law.size, streamline: law.streamline, last: true },
    );
    radii.push({ name, law, points, radii: radiiOf(sp, law) });
    for (const [vn, view] of Object.entries(VIEWS)) {
      const press = 0.8;
      const dabs = strokeDabs(points, law, press, view);
      dabLists.push({ name, view: vn, press, dabs });
      const pv = toothParams({ press: 80, tooth: 100, edge: 30, soft: 42, cover: 98, streak: 35, paper: 2, grain: 1, seed: 4 } as never);
      for (const variant of [
        { v: { press: 80, tooth: 100, edge: 30, soft: 42, cover: 98, streak: 35, paper: 2, grain: 1, seed: 4 }, clip: null },
        { v: { press: 100, tooth: 90, edge: 60, soft: 10, cover: 100, streak: 0, paper: 0, grain: 0.5, seed: 9 }, clip: { w: 90, h: 60 } },
        { v: { press: 50, tooth: 100, edge: 10, soft: 60, cover: 90, streak: 80, paper: 3, grain: 2, seed: 0 }, clip: null },
        { v: { press: 70, tooth: 100, edge: 30, soft: 20, cover: 98, streak: 50, paper: 4, grain: 1.5, seed: 77 }, clip: { w: 70, h: 50 } },
      ]) {
        if (variant.clip && !(name === 'pen' || name === 'mouse')) continue;
        if (!variant.clip && vn !== 'identity' && vn !== 'zoom' && vn !== 'turned' && name !== 'pen') continue;
        const p = toothParams(variant.v as never);
        const pic = toothStroke(strokeDabs(points, law, p.press, view), p, [180, 40, 90], 0.9, view, variant.clip ?? undefined);
        pictures.push({ name, view: vn, v: variant.v, clip: variant.clip, picture: pic ? { x: pic.x, y: pic.y, w: pic.w, h: pic.h, data: b64(pic.data) } : null });
      }
      void pv;
    }
  }
  // Paper on a picture, and the paper at points.
  const bytesCases: unknown[] = [];
  const w = 40;
  const h = 30;
  const src = new Uint8ClampedArray(w * h * 4);
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w; x++) {
      const i = (y * w + x) * 4;
      src[i] = (x * 6) & 255;
      src[i + 1] = (y * 8) & 255;
      src[i + 2] = 90;
      src[i + 3] = x < 4 ? 0 : x > 34 ? 255 : Math.round((y / (h - 1)) * 255);
    }
  for (const [vn, view] of Object.entries(VIEWS))
    for (const v of [{}, { press: 40, paper: 4, grain: 2, seed: 5 }]) {
      const copy = new Uint8ClampedArray(src);
      toothBytes(copy, w, h, toothParams(v as never), view);
      bytesCases.push({ view: vn, v, w, h, src: b64(src), out: b64(copy) });
    }
  const tile = paperTile('medium');
  const atPoints: number[][] = [];
  const r = rng(3);
  for (let i = 0; i < 80; i++) {
    const u = (r() - 0.3) * 600;
    const vv = (r() - 0.3) * 600;
    atPoints.push([u, vv, paperAtPoint(tile, u, vv)]);
  }
  const pigments: number[][] = [];
  for (let i = 0; i < 50; i++) {
    const p = toothParams({ press: 80, tooth: 40 + (i % 7) * 10, soft: 5 + i, cover: 50 + i, paper: i % 5 } as never);
    pigments.push([i % 5, p.tooth, p.soft, p.ceiling, i / 50, (i * 7 % 50) / 50, pigment(p, i / 50, (i * 7 % 50) / 50)]);
  }
  const inverses = Object.entries(VIEWS).map(([name, view]) => ({ name, view, inv: invert(view) }));
  const values = MEDIA.map((m) => ({ id: m.id, a: toothValues(m.id as DryId), b: toothValues(m.id as DryId, 2, 5, 0.2, 'rough'), c: toothValues(m.id as DryId, 1, 0, undefined, 'laid') }));
  return { params, laws, lines, lawOf, radii, dabLists, pictures, bytesCases, atPoints, pigments, inverses, values, views: VIEWS };
}

function sheetUnits() {
  const papers = PAPERS.map((p) => p.id);
  const group: unknown[] = [];
  for (const tool of ['charcoal', 'pixel-brush', 'brush', 'pencil'])
    for (const grainOn of [false, true])
      for (const tipKind of [null, 'chalk', 'charcoal', 'stamp'])
        for (const tipDry of [false, true]) group.push({ tool, grainOn, tipKind, tipDry, out: paperGroupMode({ tool, grainOn, tipKind, tipDry }) });
  const now: unknown[] = [];
  const picks: unknown[] = [];
  for (const sheet of papers)
    for (const own of [undefined, ...papers] as (PaperKind | undefined)[]) {
      const n = paperNow(sheet, own);
      now.push({ sheet, own: own ?? null, out: n, said: paperSaid(n, sheet), effective: effectivePaper(sheet, own), pin: pinBrush({ sheet, own }), unpin: unpinBrush({ sheet, own }), saved: [savedPaperDiffers(sheet, own), sheetAfterUsing(sheet, own, 'sheet'), sheetAfterUsing(sheet, own, 'keep')] });
      for (const picked of ['smooth', 'rough'] as PaperKind[])
        for (const where of ['sheet', 'brush'] as const) picks.push({ sheet, own: own ?? null, picked, where, out: pickPaper({ sheet, own }, picked, where), needs: pickNeedsAnswer({ sheet, own }, picked) });
    }
  return { group, now, picks };
}

// ---------------------------------------------------------------------------------------------------------------------
// strokes

/** A picture under the stroke, so brushes that read what is there have something to meet. */
function basePicture(w: number, h: number): Uint8ClampedArray {
  const px = new Uint8ClampedArray(w * h * 4);
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w; x++) {
      const i = (y * w + x) * 4;
      if (x < w * 0.12) continue;
      const band = Math.floor(y / 10) % 3;
      px[i] = band === 0 ? 240 : band === 1 ? 70 + (x % 60) * 2 : 30;
      px[i + 1] = band === 0 ? 220 - (y % 30) : band === 1 ? 160 : 90 + ((x + y) % 80);
      px[i + 2] = band === 0 ? 90 : band === 1 ? 200 - (x % 50) : 220;
      px[i + 3] = y % 17 < 3 ? 140 : 255;
    }
  return px;
}

function surfaceOf(px: Uint8ClampedArray, w: number, h: number, mirror: { mode: 'off' | 'h' | 'v' | 'both'; ax2: number; ay2: number }): PaintSurface {
  const was = px.slice();
  const cell = (src: Uint8ClampedArray, x: number, y: number): C => {
    const i = (y * w + x) * 4;
    return [src[i], src[i + 1], src[i + 2], src[i + 3]];
  };
  return {
    width: w,
    height: h,
    mirror,
    get: (x, y) => cell(px, x, y),
    getBase: (x, y) => cell(was, x, y),
    set(x, y, c) {
      const i = (y * w + x) * 4;
      px[i] = c[0];
      px[i + 1] = c[1];
      px[i + 2] = c[2];
      px[i + 3] = c[3];
    },
  };
}

type Move = { x: number; y: number; size: number; strength: number } | { hold: true; size: number; strength: number };

function wavePath(w: number, h: number, size: number, strength: number, press: boolean): Move[] {
  const pad = Math.min(14, w * 0.06);
  return Array.from({ length: 49 }, (_, i) => {
    const t = i / 48;
    return { x: pad + t * (w - pad * 2), y: h / 2 + Math.sin(t * Math.PI * 2) * h * 0.2, size, strength: press ? strength * (0.3 + 0.7 * Math.sin(t * Math.PI)) : strength };
  });
}

function scribblePath(w: number, h: number, size: number, strength: number, seed: number): Move[] {
  const r = rng(seed);
  let x = w * 0.2;
  let y = h * 0.5;
  let a = 0.2;
  const out: Move[] = [];
  for (let i = 0; i < 40; i++) {
    out.push({ x, y, size: Math.max(1, size * (0.7 + 0.6 * r())), strength: Math.min(1, strength * (0.5 + 0.5 * r())) });
    a += (r() - 0.5) * 1.6;
    const step = 2 + r() * 18;
    x = Math.min(w - 4, Math.max(4, x + Math.cos(a) * step));
    y = Math.min(h - 4, Math.max(4, y + Math.sin(a) * step));
  }
  return out;
}

const palette = ['#101010', '#e84a3c', '#f2c14e', '#4aa3df', '#ffffff', '#6a8f3a', '#7a3d8f'];

interface Case {
  id: string;
  family: 'soft' | 'dry';
  kind: string;
  paper?: PaperKind;
  edge: 'smooth' | 'crisp';
  hardness: number;
  colour: C;
  w: number;
  h: number;
  base: boolean;
  path: 'wave' | 'scribble' | 'click';
  size: number;
  strength: number;
  press?: boolean;
  hold?: boolean;
  mirror?: 'h' | 'v' | 'both';
  wrap?: boolean;
  locked?: boolean;
  seed?: number;
}

function runCase(c: Case) {
  const px = new Uint8ClampedArray(c.w * c.h * 4);
  if (c.base) px.set(basePicture(c.w, c.h));
  const mirror = { mode: c.mirror ?? ('off' as const), ax2: c.w, ay2: c.h };
  const session = surfaceOf(px, c.w, c.h, mirror);
  const moves: Move[] = c.path === 'wave' ? wavePath(c.w, c.h, c.size, c.strength, !!c.press) : c.path === 'scribble' ? scribblePath(c.w, c.h, c.size, c.strength, 31) : [{ x: c.w / 2 + 0.3, y: c.h / 2 - 0.2, size: c.size, strength: c.strength }];
  if (c.hold) for (let i = 0; i < 6; i++) moves.push({ hold: true, size: c.size, strength: c.strength });
  setTileUi({ tileMode: !!c.wrap });
  const doc = { palette: { colors: palette } } as unknown as Doc;
  const layer = { paletteLock: !!c.locked } as unknown as PixelLayer;
  if (c.family === 'soft') {
    const kind = c.kind as SoftKind;
    const params = { kind, color: c.colour, hardness: c.hardness, edge: c.edge };
    if (kind === 'smudge') {
      const stroke = new SmudgeStroke(session, params, c.size * 2);
      for (const m of moves) if (!('hold' in m)) stroke.moveTo({ x: m.x, y: m.y }, m.size, m.strength);
    } else {
      const stroke = new SoftStroke(session, doc, layer, params);
      for (const m of moves) {
        if ('hold' in m) stroke.hold(m.size, m.strength);
        else stroke.moveTo({ x: m.x, y: m.y }, m.size, m.strength);
      }
    }
  } else {
    const stroke = new DryStroke(session, doc, layer, { medium: mediumInfo(c.kind as DryId), paper: c.paper ?? 'medium', color: c.colour, hardness: c.hardness, edge: c.edge, seed: c.seed ?? 7 });
    for (const m of moves) if (!('hold' in m)) stroke.moveTo({ x: m.x, y: m.y }, m.size, m.strength);
  }
  setTileUi({ tileMode: false });
  return clean({ ...c, moves, palette, out: b64(px) });
}

function cases(): Case[] {
  const out: Case[] = [];
  const red: C = [220, 40, 40, 255];
  const W = 160;
  const H = 96;
  const soft = (id: string, kind: SoftKind, extra: Partial<Case> = {}): void => {
    const o = DEFAULT_SOFT.tools[kind];
    out.push({ id, family: 'soft', kind, edge: 'smooth', hardness: o.hardness, colour: red, w: W, h: H, base: kind !== 'soft-brush' && kind !== 'airbrush', path: 'wave', size: o.size, strength: o.flow, ...extra });
  };
  // The soft starters, on both edges.
  for (const kind of ['airbrush', 'soft-brush', 'soft-eraser', 'highlighter', 'smudge'] as SoftKind[]) {
    for (const edge of ['smooth', 'crisp'] as const) {
      soft(`soft-${kind}-${edge}`, kind, { edge });
      soft(`soft-${kind}-${edge}-scribble`, kind, { edge, path: 'scribble', colour: [40, 160, 220, 200] });
    }
    soft(`soft-${kind}-click`, kind, { path: 'click', base: true });
  }
  soft('soft-airbrush-hold', 'airbrush', { path: 'scribble', hold: true, size: 20 });
  soft('soft-airbrush-hold-click', 'airbrush', { path: 'click', hold: true });
  soft('soft-brush-hard', 'soft-brush', { hardness: 1, size: 9, strength: 0.4, base: true });
  soft('soft-brush-pressure', 'soft-brush', { press: true, size: 24, base: true, hardness: 0.2 });
  soft('soft-brush-mirror-both', 'soft-brush', { mirror: 'both', path: 'scribble', base: true });
  soft('soft-eraser-mirror-h', 'soft-eraser', { mirror: 'h', path: 'scribble', base: true });
  soft('soft-brush-wrap', 'soft-brush', { wrap: true, path: 'scribble', size: 40, base: true });
  soft('soft-highlighter-wrap-click', 'highlighter', { wrap: true, path: 'click', size: 60, base: true });
  soft('soft-brush-locked-smooth', 'soft-brush', { locked: true, path: 'scribble', base: true, colour: [210, 90, 50, 180] });
  soft('soft-brush-locked-crisp', 'soft-brush', { locked: true, edge: 'crisp', path: 'scribble', base: true });
  soft('soft-brush-big', 'soft-brush', { size: 120, hardness: 0.1, base: true });
  soft('soft-smudge-big', 'smudge', { size: 60, strength: 1, path: 'scribble' });
  soft('soft-smudge-tiny', 'smudge', { size: 1, strength: 0.5 });
  // Every dry medium on the paper the starters use, and the others for chalk.
  for (const m of MEDIA) {
    for (const edge of ['smooth', 'crisp'] as const) out.push({ id: `dry-${m.id}-${edge}`, family: 'dry', kind: m.id, paper: 'medium', edge, hardness: m.hardness, colour: [30, 30, 30, 255], w: W, h: H, base: false, path: 'wave', size: m.size, strength: m.press, press: true });
    out.push({ id: `dry-${m.id}-scribble`, family: 'dry', kind: m.id, paper: 'rough', edge: 'smooth', hardness: m.hardness, colour: [200, 60, 60, 220], w: W, h: H, base: true, path: 'scribble', size: m.size, strength: m.press });
  }
  for (const p of PAPERS) {
    const m = mediumInfo('chalk');
    out.push({ id: `dry-chalk-on-${p.id}`, family: 'dry', kind: 'chalk', paper: p.id, edge: 'smooth', hardness: m.hardness, colour: [235, 235, 220, 255], w: W, h: H, base: false, path: 'wave', size: m.size, strength: m.press, press: true });
  }
  out.push({ id: 'dry-pastel-mirror', family: 'dry', kind: 'soft-pastel', paper: 'laid', edge: 'smooth', hardness: 0.55, colour: [60, 120, 200, 255], w: W, h: H, base: true, path: 'scribble', size: 26, strength: 0.85, mirror: 'both' });
  out.push({ id: 'dry-crayon-wrap', family: 'dry', kind: 'crayon', paper: 'fine', edge: 'smooth', hardness: 0.8, colour: [220, 120, 40, 255], w: W, h: H, base: false, path: 'scribble', size: 30, strength: 0.7, wrap: true, seed: 99 });
  out.push({ id: 'dry-charcoal-locked', family: 'dry', kind: 'compressed-charcoal', paper: 'medium', edge: 'smooth', hardness: 0.3, colour: [30, 30, 30, 255], w: W, h: H, base: true, path: 'scribble', size: 20, strength: 0.8, locked: true });
  out.push({ id: 'dry-click', family: 'dry', kind: 'vine-charcoal', paper: 'smooth', edge: 'smooth', hardness: 0.15, colour: [20, 20, 20, 255], w: W, h: H, base: false, path: 'click', size: 26, strength: 0.7 });
  // The starter brushes that use them, at the sizes the starters give.
  for (const s of PIXEL_STARTERS) {
    const spec = (s as { pixel?: { kind?: string; tool?: string; medium?: string; size?: number; hardness?: number; flow?: number; press?: number } }).pixel;
    if (!spec) continue;
    if (spec.kind === 'soft' && spec.tool && spec.tool !== 'smudge') {
      soft(`starter-${s.id.replace('starter:px-', '')}`, spec.tool as SoftKind, { size: spec.size, hardness: spec.hardness, strength: spec.flow, base: spec.tool === 'highlighter' });
    } else if (spec.kind === 'dry' && spec.medium) {
      const m = mediumInfo(spec.medium as DryId);
      out.push({ id: `starter-${s.id.replace('starter:px-', '')}`, family: 'dry', kind: m.id, paper: 'medium', edge: 'smooth', hardness: spec.hardness ?? m.hardness, colour: [34, 34, 40, 255], w: W, h: H, base: false, path: 'wave', size: spec.size ?? m.size, strength: spec.press ?? m.press, press: true });
    }
  }
  return out;
}

describe.skipIf(!run)('native media goldens', () => {
  it('writes the units', () => {
    mkdirSync(OUT, { recursive: true });
    const units = clean({ soft: softUnits(), dry: dryUnits(), tooth: toothUnits(), sheet: sheetUnits() });
    write('units.json.gz', units);
    expect(units.tooth.pictures.length).toBeGreaterThan(10);
  });
  it('writes the strokes', () => {
    mkdirSync(OUT, { recursive: true });
    const list = cases().map(runCase);
    write('cases.json.gz', { cases: list });
    expect(list.length).toBeGreaterThan(60);
  });
});
