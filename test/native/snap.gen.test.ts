// @vitest-environment jsdom
/**
 * Reference runs for the native (Rust) snapping, native/crates/fl-app/src/app/snap: today's TypeScript (src/canvas/guides.ts
 * and the snap*.ts beside it) run over seeded points, boxes and lines, on a few documents (no guides, with guides, several
 * layers hidden, visible, pixel and bones) under many settings (each target alone, all together, the master switch off,
 * Ctrl held, "All layers" off, a square grid, other distances). Every call is written with what it returned and what it
 * showed (the lines, the equal gaps, the ring and the kinds of the "Snapped to" note).
 *
 *   snap.json.gz   { defaults, docs, cases: [{ name, doc, ui, settings, calls: [{ fn, args, out }] }] }
 *
 * Left out, as in the Rust: perspective guides (the documents have none), plugin lines and the isometric grid.
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/snap):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/snap.gen.test.ts
 */
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, expect, it } from 'vitest';
import type { Doc } from '../../src/core/format';
import { resetStore } from '../../src/core/store';
import { angleSteps, closesLoop, drawSnapOn, findDrawSnap, snapLineEnd, snapMove, snapPt } from '../../src/canvas/guides';
import { getSnapGaps, getSnapLines, getSnapMark, guideDrop, snappedKinds, withGuide } from '../../src/canvas/snap';
import { getViewSettings, setViewSettings } from '../../src/canvas/viewSettings';
import type { Rect } from '../../src/canvas/view';

const OUT = join(__dirname, '../../native/goldens/snap');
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

// ---------------------------------------------------------------------------------------------------------------------
// The documents

const stroke = (id: string, pts: [number, number][]) => ({
  id,
  type: 'stroke',
  points: pts.map(([x, y]) => ({ x, y, p: 0.5 })),
  brush: { size: 8, thinning: 0.6, smoothing: 0.5, streamline: 0.5, taperStart: 0, taperEnd: 0, capStart: true, capEnd: true },
  color: '#1d1b26',
  opacity: 1,
});

const box = (id: string, x: number, y: number, w: number, h: number) => ({
  id,
  type: 'path',
  paths: [{ closed: true, points: [{ x, y }, { x: x + w, y }, { x: x + w, y: y + h }, { x, y: y + h }] }],
  fill: '#ff0000',
  stroke: null,
  opacity: 1,
});

/** A path with a line on it, so its box is a little bigger than its points. */
const inked = (id: string, pts: [number, number][]) => ({
  id,
  type: 'path',
  paths: [{ closed: false, points: pts.map(([x, y]) => ({ x, y })) }],
  fill: null,
  stroke: { color: '#000000', width: 6 },
  opacity: 1,
});

const layer = (id: string, kind: string, drawingId: string | null, extra: Record<string, unknown> = {}) => ({
  id,
  name: id,
  kind,
  visible: true,
  locked: false,
  opacity: 1,
  cels: drawingId ? [{ id: `c-${id}`, start: 0, length: 12, drawingId }, { id: `c2-${id}`, start: 12, length: 12, drawingId: `${drawingId}b` }] : [],
  ...extra,
});

function mkDoc(id: string, guides?: { id: string; axis: 'x' | 'y'; at: number }[]): Doc {
  const drawings: Record<string, unknown> = {
    // The open layer: a row of three boxes with equal gaps, a stroke across the top and one with a single point.
    d1: { id: 'd1', kind: 'vector', shapes: [box('b1', 100, 100, 60, 40), box('b2', 200, 100, 60, 40), box('b3', 300, 100, 40, 40), stroke('s1', [[50, 50], [120, 58], [200, 52], [300, 60]]), stroke('s0', [[330, 230]]), inked('i1', [[60, 200], [140, 230], [160, 260]])] },
    // The second frame of that layer is something else.
    d1b: { id: 'd1b', kind: 'vector', shapes: [box('b9', 20, 20, 30, 30)] },
    // Another vector layer.
    d2: { id: 'd2', kind: 'vector', shapes: [stroke('s2', [[250, 200], [280, 250], [360, 270]]), box('b4', 100, 180, 30, 30), box('b5', 150, 180, 30, 30)] },
    d2b: { id: 'd2b', kind: 'vector', shapes: [] },
    // A layer that is switched off.
    d3: { id: 'd3', kind: 'vector', shapes: [box('b6', 330, 20, 50, 50), stroke('s3', [[310, 150], [390, 160]])] },
    d3b: { id: 'd3b', kind: 'vector', shapes: [] },
    // A bones layer: no shapes to snap to.
    d5: { id: 'd5', kind: 'vector', shapes: [box('b7', 10, 250, 20, 20)] },
    d5b: { id: 'd5b', kind: 'vector', shapes: [] },
    // A pixel layer.
    d4: { id: 'd4', kind: 'pixel', width: 400, height: 300, tiles: {} },
    d4b: { id: 'd4b', kind: 'pixel', width: 400, height: 300, tiles: {} },
  };
  return {
    format: 'frameling',
    version: 5,
    lineage: true,
    id,
    name: 'Snap run',
    width: 400,
    height: 300,
    fps: 12,
    length: 24,
    background: '#ffffff',
    layers: [layer('L1', 'vector', 'd1'), layer('L2', 'vector', 'd2'), layer('L3', 'vector', 'd3', { visible: false }), layer('L4', 'pixel', 'd4'), layer('L5', 'vector', 'd5', { rig: 'rigX' })],
    drawings,
    clips: [],
    markers: [],
    swatches: [],
    ...(guides ? { guides } : {}),
  } as unknown as Doc;
}

const DOCS: Record<string, Doc> = {
  plain: mkDoc('d-plain'),
  guided: mkDoc('d-guided', [
    { id: 'g1', axis: 'x', at: 75 },
    { id: 'g2', axis: 'y', at: 210 },
    { id: 'g3', axis: 'x', at: 120 },
    { id: 'g4', axis: 'y', at: 20 },
  ]),
  empty: { ...mkDoc('d-empty'), layers: [], drawings: {} } as unknown as Doc,
  oneLayer: { ...mkDoc('d-one'), layers: [layer('L1', 'vector', 'd1')] } as unknown as Doc,
};

// ---------------------------------------------------------------------------------------------------------------------
// The settings

type Chosen = Record<string, Record<string, boolean>>;
const VECTOR_TARGETS = ['page', 'centre', 'guides', 'grid', 'points', 'shapes', 'spacing', 'perspective', 'plugins'];

/** Vector ticks: only these on (angle steps stay on unless said). */
const only = (on: string[], angles = true): Chosen => ({ vector: { ...Object.fromEntries(VECTOR_TARGETS.map((t) => [t, on.includes(t)])), angles } });

interface Setting {
  snap?: boolean;
  snapDraw?: boolean;
  snapDistance?: number;
  snapDrawDistance?: number;
  snapAllLayers?: boolean;
  guides?: boolean;
  grid?: 'off' | 'square';
  gridSize?: number;
  chosen?: Chosen;
}

const SETTINGS: { name: string; s: Setting }[] = [
  { name: 'default', s: {} },
  ...['page', 'centre', 'guides', 'points', 'shapes', 'spacing'].map((t) => ({ name: `only-${t}`, s: { chosen: only([t]) } })),
  { name: 'only-grid-32', s: { chosen: only(['grid']), grid: 'square' as const, gridSize: 32 } },
  { name: 'only-grid-25', s: { chosen: only(['grid']), grid: 'square' as const, gridSize: 25 } },
  { name: 'only-grid-hidden', s: { chosen: only(['grid']), grid: 'off' as const } },
  { name: 'everything-grid', s: { grid: 'square' as const, gridSize: 20 } },
  { name: 'lines-and-shapes', s: { chosen: only(['page', 'centre', 'guides', 'shapes', 'spacing']) } },
  { name: 'guides-hidden', s: { guides: false, chosen: only(['guides', 'page']) } },
  { name: 'no-snap', s: { snap: false } },
  { name: 'nothing-ticked', s: { chosen: only([]) } },
  { name: 'angles-off', s: { chosen: only(['page', 'points'], false) } },
  { name: 'open-layer-only', s: { snapAllLayers: false } },
  { name: 'far-reach', s: { snapDistance: 14, snapDrawDistance: 20 } },
  { name: 'near-reach', s: { snapDistance: 2, snapDrawDistance: 2 } },
  { name: 'draw-off', s: { snapDraw: false } },
  { name: 'draw-no-points', s: { chosen: { vector: { points: false } } } },
  { name: 'draw-only-page', s: { chosen: only(['page']) } },
];

function applySettings(s: Setting): void {
  setViewSettings({
    snap: s.snap ?? true,
    snapDraw: s.snapDraw ?? true,
    snapDistance: s.snapDistance ?? 6,
    snapDrawDistance: s.snapDrawDistance ?? 8,
    snapAllLayers: s.snapAllLayers ?? true,
    guides: s.guides ?? true,
    grid: s.grid ?? 'off',
    gridSize: s.gridSize ?? 32,
    perspective: true,
    snapChosen: (s.chosen ?? {}) as never,
  });
}

/** What the Rust side needs of the settings. */
function settingsOut() {
  const v = getViewSettings();
  return { snap: v.snap, snapDraw: v.snapDraw, snapDistance: v.snapDistance, snapDrawDistance: v.snapDrawDistance, snapAllLayers: v.snapAllLayers, guides: v.guides, grid: v.grid, gridSize: v.gridSize, snapPicks: v.snapPicks };
}

// ---------------------------------------------------------------------------------------------------------------------
// The calls

type P = { x: number; y: number };
const showOut = () => ({ lines: getSnapLines().map((l) => ({ axis: l.axis, at: l.at, kind: l.kind ?? null })), gaps: getSnapGaps().map((g) => ({ ...g })), mark: getSnapMark(), kinds: snappedKinds() });

/** Places worth aiming at, per document: the page, the guides, the boxes' edges, the strokes' ends, the grid. */
const FEATURE_X = [0, 200, 400, 75, 120, 100, 130, 160, 260, 300, 340, 50, 20, 60, 140, 330, 250, 280, 360, 150, 180, 64, 96, 192];
const FEATURE_Y = [0, 150, 300, 210, 20, 100, 120, 140, 50, 58, 200, 230, 260, 52, 60, 180, 270, 224, 64, 96, 128];

function aim(r: () => number, feats: number[], reach: number): number {
  const base = r() < 0.2 ? r() * (feats === FEATURE_X ? 400 : 300) : feats[Math.floor(r() * feats.length)];
  return Math.round((base + (r() - 0.5) * 2 * reach) * 100) / 100;
}

const BOXES: Rect[] = [
  { x: 300, y: 100, w: 40, h: 40 },
  { x: 60, y: 200, w: 100, h: 60 },
  { x: 220, y: 20, w: 20, h: 20 },
  { x: 10, y: 10, w: 0, h: 0 },
];
const SELECTIONS: string[][] = [[], ['b3'], ['b1', 'b2'], ['s1'], ['b4']];

interface Call {
  fn: string;
  args: unknown;
  out: unknown;
}

function callsFor(seed: number): Call[] {
  const r = rng(seed);
  const calls: Call[] = [];
  const zooms = [1, 2, 0.5, 4];
  const pick = <T>(xs: T[]): T => xs[Math.floor(r() * xs.length)];
  const reach = (z: number) => 14 / z;

  for (let i = 0; i < 40; i++) {
    const zoom = pick(zooms);
    const p: P = { x: aim(r, FEATURE_X, reach(zoom)), y: aim(r, FEATURE_Y, reach(zoom)) };
    const bypass = r() < 0.12;
    const moving = r() < 0.4;
    const from: P | undefined = r() < 0.25 ? { x: aim(r, FEATURE_X, 8), y: aim(r, FEATURE_Y, 8) } : undefined;
    const pt = snapPt(p, zoom, bypass, moving, from);
    calls.push({ fn: 'snapPt', args: { p, zoom, bypass, moving, from: from ?? null }, out: { pt, ...showOut() } });
  }
  for (let i = 0; i < 24; i++) {
    const zoom = pick(zooms);
    const b = pick(BOXES);
    const dx = Math.round((aim(r, FEATURE_X, reach(zoom)) - b.x) * 100) / 100;
    const dy = Math.round((aim(r, FEATURE_Y, reach(zoom)) - b.y) * 100) / 100;
    const bypass = r() < 0.1;
    const useBox = r() < 0.9;
    const out = snapMove(useBox ? b : null, dx, dy, zoom, bypass);
    calls.push({ fn: 'snapMove', args: { box: useBox ? b : null, dx, dy, zoom, bypass }, out: { ...out, ...showOut() } });
  }
  for (let i = 0; i < 24; i++) {
    const zoom = pick(zooms);
    const a: P = { x: aim(r, FEATURE_X, 6), y: aim(r, FEATURE_Y, 6) };
    const b: P = { x: aim(r, FEATURE_X, reach(zoom)), y: aim(r, FEATURE_Y, reach(zoom)) };
    const bypass = r() < 0.1;
    const shift = r() < 0.4;
    const out = snapLineEnd(a, b, zoom, bypass, shift);
    calls.push({ fn: 'snapLineEnd', args: { a, b, zoom, bypass, shift }, out: { ...out, ...showOut() } });
  }
  for (let i = 0; i < 40; i++) {
    const zoom = pick(zooms);
    // Some of them hover on the stroke's own start (50, 50), some of them are the loop closing.
    const own: P | null = r() < 0.35 ? { x: 50, y: 50 } : null;
    const p: P = r() < 0.2 && own ? { x: own.x + (r() - 0.5) * 12, y: own.y + (r() - 0.5) * 12 } : { x: aim(r, FEATURE_X, 12 / zoom), y: aim(r, FEATURE_Y, 12 / zoom) };
    const bypass = r() < 0.08;
    calls.push({ fn: 'findDrawSnap', args: { p, zoom, bypass, own }, out: findDrawSnap(p, zoom, bypass, own) });
  }
  for (const zoom of zooms) for (const travelled of [0, 5, 20, 47.9, 48, 48.1, 100, 400]) calls.push({ fn: 'closesLoop', args: { travelled, zoom }, out: closesLoop(travelled, zoom) });
  calls.push({ fn: 'drawSnapOn', args: {}, out: drawSnapOn() });
  calls.push({ fn: 'angleSteps', args: {}, out: angleSteps() });
  return calls;
}

interface Case {
  name: string;
  doc: string;
  ui: { frame: number; selection: string[]; activeLayerId: string | null };
  settings: ReturnType<typeof settingsOut>;
  calls: Call[];
}

function runCase(name: string, doc: string, ui: Case['ui'], setting: Setting, seed: number): Case {
  applySettings(setting);
  const s = resetStore(structuredClone(DOCS[doc]));
  s.setUi({ frame: ui.frame, selection: ui.selection, activeLayerId: ui.activeLayerId } as never);
  const got = s.get().ui;
  expect(got.frame).toBe(ui.frame);
  expect(got.selection).toEqual(ui.selection);
  expect(got.activeLayerId).toBe(ui.activeLayerId);
  return { name, doc, ui, settings: settingsOut(), calls: callsFor(seed) };
}

describe('native snap goldens', () => {
  it.skipIf(!run)('writes the snapping reference runs', () => {
    // Taken first, before anything has been set: today's defaults.
    const defaults = settingsOut();

    const cases: Case[] = [];
    let seed = 1;
    // Every setting on the two main documents, as a plain open-layer run and with a selection being moved.
    for (const doc of ['plain', 'guided']) {
      for (const { name, s } of SETTINGS) {
        cases.push(runCase(`${doc}/${name}`, doc, { frame: 0, selection: [], activeLayerId: 'L1' }, s, seed++));
        cases.push(runCase(`${doc}/${name}/moving`, doc, { frame: 0, selection: SELECTIONS[(seed % 4) + 1], activeLayerId: 'L1' }, s, seed++));
      }
    }
    // Other layers open, the second frame, the pixel layer, a missing open layer, the odd documents.
    const mixed: [string, string, Case['ui'], Setting][] = [
      ['plain/open-L2', 'plain', { frame: 0, selection: [], activeLayerId: 'L2' }, {}],
      ['plain/open-L2-only', 'plain', { frame: 0, selection: ['b4'], activeLayerId: 'L2' }, { snapAllLayers: false }],
      ['plain/open-L3-hidden-only', 'plain', { frame: 0, selection: [], activeLayerId: 'L3' }, { snapAllLayers: false }],
      ['plain/open-L5-bones-only', 'plain', { frame: 0, selection: [], activeLayerId: 'L5' }, { snapAllLayers: false }],
      ['guided/pixel', 'guided', { frame: 0, selection: [], activeLayerId: 'L4' }, {}],
      ['guided/pixel-cells-off', 'guided', { frame: 0, selection: [], activeLayerId: 'L4' }, { chosen: { pixel: { cells: false, page: true, guides: true } } }],
      ['guided/frame-12', 'guided', { frame: 12, selection: [], activeLayerId: 'L1' }, {}],
      ['guided/frame-12-moving', 'guided', { frame: 12, selection: ['b9'], activeLayerId: 'L1' }, { grid: 'square' }],
      ['guided/frame-30', 'guided', { frame: 30, selection: [], activeLayerId: 'L1' }, {}],
      ['guided/no-open-layer', 'guided', { frame: 0, selection: [], activeLayerId: null }, { snapAllLayers: false }],
      ['guided/unknown-layer', 'guided', { frame: 0, selection: [], activeLayerId: 'nope' }, {}],
      ['guided/everything-moving', 'guided', { frame: 0, selection: ['b3'], activeLayerId: 'L1' }, { grid: 'square', gridSize: 50 }],
      ['empty/default', 'empty', { frame: 0, selection: [], activeLayerId: null }, {}],
      ['empty/grid', 'empty', { frame: 0, selection: [], activeLayerId: null }, { grid: 'square' }],
      ['oneLayer/default', 'oneLayer', { frame: 0, selection: ['b2'], activeLayerId: 'L1' }, {}],
    ];
    for (const [name, doc, ui, s] of mixed) cases.push(runCase(name, doc, ui, s, seed++));

    // The little guide edits, pure.
    const g = { id: 'g1', axis: 'x' as const, at: 10 };
    const guideEdits = [
      { drop: [10.456, false, guideDrop(10.456, false)] },
      { drop: [10, true, guideDrop(10, true)] },
      { drop: [Number.NaN, false, guideDrop(Number.NaN, false)] },
      { drop: [-3.005, false, guideDrop(-3.005, false)] },
      { with: [undefined, g, 5, withGuide(undefined, g, 5)] },
      { with: [[g, { id: 'g2', axis: 'y', at: 4 }], { ...g, at: 99 }, 30, withGuide([g, { id: 'g2', axis: 'y', at: 4 }], { ...g, at: 99 }, 30)] },
      { with: [[g, { id: 'g2', axis: 'y', at: 4 }], g, null, withGuide([g, { id: 'g2', axis: 'y', at: 4 }], g, null)] },
    ];

    rmSync(OUT, { recursive: true, force: true });
    mkdirSync(OUT, { recursive: true });
    writeFileSync(join(OUT, 'snap.json.gz'), gzipSync(Buffer.from(JSON.stringify({ defaults, docs: DOCS, cases, guideEdits })), { level: 9 }));

    // Guards: the cases hit things (each kind of snap came up somewhere), so the Rust is held to more than "nothing snapped".
    const all = cases.flatMap((c) => c.calls);
    const kinds = new Set<string>();
    for (const c of all) for (const k of ((c.out as { kinds?: string[] } | null)?.kinds ?? [])) kinds.add(k);
    for (const k of ['page', 'centre', 'guides', 'grid', 'points', 'shapes', 'spacing', 'angles']) expect(kinds.has(k), k).toBe(true);
    expect(all.filter((c) => c.fn === 'findDrawSnap' && c.out).length).toBeGreaterThan(40);
    expect(all.filter((c) => c.fn === 'findDrawSnap' && (c.out as { mark: unknown } | null)?.mark).length).toBeGreaterThan(10);
    expect(all.filter((c) => c.fn === 'snapMove' && (c.out as { gaps: unknown[] }).gaps.length).length).toBeGreaterThan(3);
    expect(all.filter((c) => c.fn === 'snapPt' && (c.out as { gaps: unknown[] }).gaps.length).length).toBeGreaterThan(3);
    expect(all.filter((c) => c.fn === 'snapLineEnd' && (c.out as { constrained: boolean }).constrained).length).toBeGreaterThan(5);
  });
});
