/**
 * Reference runs for the native Recolour window (src/tools/recolour.ts): the colour mapper, which part of the drawing each
 * Where means (scopeOf), the whole recolour (recolourDoc) and the colours a drawing uses (usedColours), on a drawing with
 * every kind of colour in it (strokes, fills, gradients, paths, text, particles, symbol washes, pixels, swatches, the stage,
 * and the colours in layer, folder and symbol effects).
 *
 * A pixel drawing's bytes go in as { $colours: ['#rrggbbaa', ...] } (one colour per pixel) and come out as a hex string.
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/recolour):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/recolour.gen.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, it } from 'vitest';
import { applyRecolour, colourMapper, recolourDoc, scopeOf, usedColours, type RecolourOptions, type RecolourPlace, type RecolourScope, type RecolourWhere } from '../../src/tools/recolour';
import type { Doc } from '../../src/core/format';
import type { Mask } from '../../src/select/mask';

const OUT = join(__dirname, '../../native/goldens/recolour');
const run = process.env.NATIVE_GOLDENS === '1';

// ---------------------------------------------------------------- bytes in, hex out

function bytesOf(colours: string[]): Uint8ClampedArray {
  const out = new Uint8ClampedArray(colours.length * 4);
  colours.forEach((c, i) => {
    const t = c.replace('#', '');
    for (let k = 0; k < 4; k++) out[i * 4 + k] = parseInt(t.slice(k * 2, k * 2 + 2) || 'ff', 16);
  });
  return out;
}

const hexOf = (b: Uint8ClampedArray | Uint8Array): string => [...b].map((x) => x.toString(16).padStart(2, '0')).join('');

/** The data a case is written in, with its pixel arrays made. */
function mat<T>(v: T): T {
  if (Array.isArray(v)) return v.map(mat) as T;
  if (v && typeof v === 'object') {
    if ('$colours' in v) return bytesOf((v as { $colours: string[] }).$colours) as T;
    return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, mat(x)])) as T;
  }
  return v;
}

/** A document as plain JSON: byte arrays become hex strings. */
function plain<T>(v: T): T {
  return JSON.parse(JSON.stringify(v, (_k, x) => (x instanceof Uint8ClampedArray || x instanceof Uint8Array ? hexOf(x) : x)));
}

// ---------------------------------------------------------------- the drawing

const cel = (id: string, start: number, length: number, drawingId: string) => ({ id, start, length, drawingId });
const grad = (a: string, b: string) => ({ kind: 'linear', angle: 0, stops: [{ at: 0, color: a }, { at: 1, color: b }] });
const sq = (x: number) => ({ closed: true, points: [{ x, y: 0 }, { x: x + 10, y: 0 }, { x: x + 10, y: 10 }, { x, y: 10 }] });

const effect = (id: string, kind: string, values: Record<string, number | string>) => ({ id, kind, values });

function drawing(): Doc {
  return mat({
    format: 'frameling',
    version: 5,
    id: 'd1',
    name: 'Recolour run',
    width: 64,
    height: 48,
    fps: 12,
    length: 12,
    background: '#ff0000',
    swatches: [
      { id: 'sw1', name: 'Red', color: '#ff0000' },
      { id: 'sw2', name: 'Green', color: '#00ff00' },
      { id: 'sw3', name: 'Near red', color: '#ee1111' },
      { id: 'sw4', name: 'Soft red', color: '#ff000080' },
    ],
    layers: [
      { id: 'L1', name: 'Lines', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [cel('c1', 0, 4, 'd1'), cel('c2', 4, 4, 'd2')], effects: [effect('e1', 'glow', { color: '#ff0000', blur: 4, mode: 'add' }), effect('e1b', 'blur', { amount: 3 })] },
      { id: 'L2', name: 'Pixels', kind: 'pixel', pixelSize: 1, visible: true, locked: false, opacity: 1, cels: [cel('c3', 0, 8, 'p1')], effects: [effect('e2', 'outline', { color: '#fe0101', size: 2 })] },
      { id: 'L3', name: 'Back', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [cel('c4', 2, 4, 'd3')], folder: 'f1' },
    ],
    drawings: {
      d1: {
        id: 'd1',
        kind: 'vector',
        shapes: [
          { id: 'a1', type: 'stroke', points: [{ x: 0, y: 0, p: 0.5 }, { x: 10, y: 5, p: 0.5 }], color: '#ff0000', size: 4 },
          { id: 'a2', type: 'fill', color: '#ff0000', paths: [sq(0)], opacity: 1, gradient: grad('#ff0000', '#ffffff') },
          { id: 'a3', type: 'path', paths: [sq(20)], fill: '#f00', stroke: { color: '#FF0000FF', width: 2 }, fillGradient: grad('#ff0000', '#0000ff'), strokeGradient: grad('#00ff00', '#ff0000'), opacity: 1 },
          { id: 'a4', type: 'path', paths: [sq(40)], fill: null, stroke: null, opacity: 1 },
        ],
      },
      d2: {
        id: 'd2',
        kind: 'vector',
        shapes: [
          { id: 'b1', type: 'text', text: 'Hi', x: 0, y: 0, size: 12, color: '#aa0000' },
          { id: 'b2', type: 'particles', colorStart: '#ff1010', colorEnd: '#ff0000', x: 0, y: 0 },
          { id: 'b3', type: 'instance', symbolId: 'S1', x: 0, y: 0, tint: { color: '#ff0000', amount: 0.5 } },
          { id: 'b4', type: 'instance', symbolId: 'S1', x: 0, y: 0 },
          { id: 'b5', type: 'stroke', points: [{ x: 0, y: 0, p: 0.5 }], color: '#cc2222cc', size: 2 },
        ],
      },
      d3: {
        id: 'd3',
        kind: 'vector',
        shapes: [
          { id: 'c1', type: 'stroke', points: [{ x: 0, y: 0, p: 0.5 }], color: '#00ff00', size: 2 },
          { id: 'c2', type: 'stroke', points: [{ x: 0, y: 0, p: 0.5 }], color: '#ff0000', size: 2 },
        ],
      },
      p1: {
        id: 'p1',
        kind: 'pixel',
        width: 4,
        height: 3,
        x: 2,
        y: 1,
        pixels: {
          $colours: ['#ff0000', '#ff0000', '#00000000', '#fe0101', '#f00000', '#0000ff', '#ff000080', '#ee1111', '#00ff00', '#ff0000', '#ff0000', '#ffffff'],
        },
      },
      p2: { id: 'p2', kind: 'pixel', width: 2, height: 1, pixels: { $colours: ['#ff0000', '#aa0000'] } },
    },
    folders: { f1: { id: 'f1', name: 'Folder', visible: true, opacity: 1, effects: [effect('e3', 'shadow', { color: '#ff0000', blur: 2 })] } },
    symbols: { S1: { id: 'S1', name: 'S1', layers: [{ id: 'SL', name: 'SL', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [], effects: [effect('e4', 'glow', { color: '#ff0000', blur: 1 }), effect('e5', 'glow', { color: '#010101', blur: 1 })] }] } },
  }) as unknown as Doc;
}

const mask = (width: number, height: number, on: [number, number][]): Mask => {
  const bits = new Uint8Array(width * height);
  for (const [x, y] of on) bits[y * width + x] = 1;
  return { width, height, bits };
};

// ---------------------------------------------------------------- what comes out

const scopeJson = (s: RecolourScope | null) =>
  s && {
    drawings: [...s.drawings].map(([id, v]) => [id, v === null ? null : { shapes: v.shapes ? [...v.shapes].sort() : null, mask: v.mask ? v.mask.bits.reduce((n, b) => n + b, 0) : null }]).sort((a, b) => String(a[0]).localeCompare(String(b[0]))),
    layers: [...s.layers].sort(),
  };

const resultJson = (doc: Doc, r: ReturnType<typeof recolourDoc>) => ({
  colours: r.colours,
  pixels: r.pixels,
  drawings: r.drawings,
  swaps: r.swaps,
  inVariation: r.inVariation,
  doc: plain(r.doc),
  // What Recolour writes into the open document (the same function the window calls).
  applied: plain(applyTo(doc, r)),
});

function applyTo(doc: Doc, r: ReturnType<typeof recolourDoc>): Doc {
  const d = structuredClone(doc);
  applyRecolour(d, r);
  return d;
}

const place = (frame: number, layerId: string | null, selection: string[] = [], pixelMask: Mask | null = null): RecolourPlace => ({ frame, layerId, selection, pixelMask });

function cases() {
  const doc = drawing();
  const out: Record<string, unknown> = {};

  // The mapper alone: every kind of input, at every closeness.
  const rgbs: [number, number, number][] = [[255, 0, 0], [254, 1, 1], [238, 17, 17], [200, 0, 0], [170, 0, 0], [0, 255, 0], [0, 0, 255], [10, 10, 10], [255, 255, 255], [240, 20, 30], [128, 0, 0]];
  const pairs: [string, string][] = [['#ff0000', '#0000ff'], ['#ff0000', '#ff0000'], ['#ff0000', '#00ff00'], ['#fff', '#000'], ['#ff0000', 'nonsense'], ['#336699', '#ffffff80']];
  out.mapper = pairs.flatMap(([from, to]) => [0, 10, 33, 66, 100, 150, -5].map((closeness) => {
    const m = colourMapper(from, to, closeness);
    return { from, to, closeness, out: rgbs.map((c) => m(c)) };
  }));

  // Which part each Where means.
  const sels = [
    ['all', place(2, 'L1')],
    ['layer', place(2, 'L1')],
    ['layer', place(2, 'L2')],
    ['layer', place(2, null)],
    ['layer', place(2, 'gone')],
    ['frame', place(0, 'L1')],
    ['frame', place(3, 'L1')],
    ['frame', place(4, 'L1')],
    ['frame', place(9, 'L1')],
    ['selection', place(0, 'L1', ['a1', 'a3', 'zz'])],
    ['selection', place(5, 'L1', ['b1', 'b5'])],
    ['selection', place(3, 'L2', [], mask(8, 6, [[2, 1], [3, 1], [4, 2]]))],
    ['selection', place(3, 'L2', ['c1'], mask(8, 6, [[2, 1], [5, 3]]))],
    ['selection', place(3, 'L2', [], mask(8, 6, []))],
    ['selection', place(3, 'L1', [], mask(8, 6, [[2, 1]]))],
    ['selection', place(0, 'L1', [])],
  ] as [RecolourWhere, RecolourPlace][];
  out.scopes = sels.map(([where, p]) => ({ where, place: { frame: p.frame, layerId: p.layerId, selection: p.selection, mask: p.pixelMask && { width: p.pixelMask.width, height: p.pixelMask.height, on: [...p.pixelMask.bits] } }, scope: scopeJson(scopeOf(doc, where, p)) }));

  // The whole recolour, for each scope and a few settings.
  const settings: { from: string; to: string; opts: RecolourOptions }[] = [
    { from: '#ff0000', to: '#0000ff', opts: {} },
    { from: '#ff0000', to: '#0000ff', opts: { background: true } },
    { from: '#ff0000', to: '#00ffcc', opts: { closeness: 20 } },
    { from: '#ff0000', to: '#00ffcc', opts: { closeness: 55, background: true } },
    { from: '#ff0000', to: '#ffffff', opts: { closeness: 100 } },
    { from: '#00ff00', to: '#ff00ff', opts: {} },
    { from: '#ff0000', to: '#ff0000', opts: { closeness: 40 } },
    { from: '#123456', to: '#654321', opts: {} },
    { from: '#aa0000', to: '#0a0b0c', opts: { closeness: 30 } },
  ];
  out.recolours = [];
  for (const where of ['all', 'layer', 'frame', 'selection'] as RecolourWhere[]) {
    const ps: RecolourPlace[] = where === 'selection' ? [place(0, 'L1', ['a1', 'a3']), place(3, 'L2', ['a2'], mask(8, 6, [[2, 1], [3, 1], [4, 2], [5, 3], [3, 3]]))] : where === 'all' ? [place(0, 'L1')] : [place(2, 'L1'), place(2, 'L2'), place(5, 'L3')];
    for (const p of ps) {
      for (const s of settings) {
        const scope = scopeOf(doc, where, p);
        const r = recolourDoc(doc, s.from, s.to, { ...s.opts, scope });
        (out.recolours as unknown[]).push({ where, place: { frame: p.frame, layerId: p.layerId, selection: p.selection, mask: p.pixelMask && { width: p.pixelMask.width, height: p.pixelMask.height, on: [...p.pixelMask.bits] } }, from: s.from, to: s.to, opts: s.opts, ...resultJson(doc, r) });
      }
    }
  }

  // What a drawing uses.
  out.used = [];
  for (const where of ['all', 'layer', 'frame', 'selection'] as RecolourWhere[]) {
    const ps: RecolourPlace[] = where === 'selection' ? [place(0, 'L1', ['a1', 'a3']), place(3, 'L2', [], mask(8, 6, [[2, 1], [3, 1], [4, 2], [5, 3]]))] : [place(2, 'L1'), place(2, 'L2'), place(5, 'L3')];
    for (const p of ps) for (const limit of [32, 4, 1]) (out.used as unknown[]).push({ where, place: { frame: p.frame, layerId: p.layerId, selection: p.selection, mask: p.pixelMask && { width: p.pixelMask.width, height: p.pixelMask.height, on: [...p.pixelMask.bits] } }, limit, colours: usedColours(doc, limit, scopeOf(doc, where, p)) });
  }
  return { doc: plain(doc), ...out };
}

describe.skipIf(!run)('native goldens: recolour', () => {
  it('writes the recolour cases', () => {
    mkdirSync(OUT, { recursive: true });
    writeFileSync(join(OUT, 'recolour.json.gz'), gzipSync(JSON.stringify(cases())));
  });
});
