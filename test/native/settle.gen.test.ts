/**
 * Reference runs for the native (Rust) settlers: pairs (src/timeline/pairs.ts), a still gaining frames
 * (src/animation/settle.ts) and text on a path (src/text/onPathSettle.ts). Scripts of edits run through today's Store with
 * all four registered, in the order the app runs them (variations, pairs, animation, then text on a path; variations
 * has its own goldens too), with what the store holds after every action written beside
 * them. The pure functions (stillGainedFrames, mirrorCels, the two recipes, the curve helpers) are also called directly.
 *
 * Ids are made by a counter, so the Rust side makes the same ones in the same order. A pixel drawing's bytes are written
 * as { $fill: [length, seed] } in what goes in, and byte arrays come out as { bytes, fnv }.
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/settle):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/settle.gen.test.ts
 */
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { produce } from 'immer';
import { afterEach, describe, it, vi } from 'vitest';

const OUT = join(__dirname, '../../native/goldens/settle');
const run = process.env.NATIVE_GOLDENS === '1';

type Path = (string | number)[];
type Edit = { set: Path; value: unknown } | { del: Path } | { push: Path; value: unknown } | { splice: Path; at: number; remove: number; insert?: unknown[] };
type Action = { do: 'update'; label: string; edits: Edit[] } | { do: 'undo' } | { do: 'redo' };

// ---------------------------------------------------------------- the same code the app runs, fresh, in the app's order

async function fresh() {
  vi.resetModules();
  const store = await import('../../src/core/store');
  const docm = await import('../../src/core/doc');
  // Variations first, as in the app, so the scripts run the whole line-up (native: add_app_settlers).
  await import('../../src/artboards/variations');
  const pairs = await import('../../src/timeline/pairs');
  const anim = await import('../../src/animation/settle');
  const text = await import('../../src/text/onPathSettle');
  const onPath = await import('../../src/text/onPath');
  const symbols = await import('../../src/core/symbols');
  const { setUidSource } = docm;
  /** A counter for ids, started again for every script and case. */
  const ids = () => {
    let n = 0;
    setUidSource((prefix) => `${prefix}#${++n}`);
  };
  return { store, docm, pairs, anim, text, onPath, symbols, ids };
}

// ---------------------------------------------------------------- bytes in, bytes out

/** FNV-1a, 32 bits, as hex: a short stand-in for a pixel array that the Rust side computes the same way. */
function fnv(bytes: ArrayLike<number>): string {
  let h = 0x811c9dc5;
  for (let i = 0; i < bytes.length; i++) {
    h ^= bytes[i];
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return h.toString(16).padStart(8, '0');
}

const px = (len: number, seed: number) => ({ $fill: [len, seed] });

/** The data a script is written in, with its byte arrays made. */
function mat(v: any): any {
  if (Array.isArray(v)) return v.map(mat);
  if (v && typeof v === 'object') {
    if ('$fill' in v) {
      const [len, seed] = v.$fill as [number, number];
      const a = new Uint8ClampedArray(len);
      for (let i = 0; i < len; i++) a[i] = (i * 31 + seed) & 255;
      return a;
    }
    return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, mat(x)]));
  }
  return v;
}

/** What the store holds as plain JSON: byte arrays become { bytes, fnv }. */
function plain<T>(v: T): T {
  return JSON.parse(JSON.stringify(v, (_k, x) => (x instanceof Uint8ClampedArray || x instanceof Uint8Array ? { bytes: x.length, fnv: fnv(x) } : x instanceof Uint32Array ? Array.from(x) : x)));
}

/**
 * `doc` with every part that holds the same as in `before` being that very object, as it is after a real change (immer
 * keeps what a change did not touch). The settlers ask by identity whether a part changed.
 */
function share(doc: any, before: any): any {
  if (doc === before) return doc;
  const isBytes = (x: unknown) => x instanceof Uint8ClampedArray;
  if (isBytes(doc) && isBytes(before)) return doc.length === before.length && fnv(doc) === fnv(before) ? before : doc;
  if (Array.isArray(doc) && Array.isArray(before)) {
    const out = doc.map((x, i) => share(x, before[i]));
    return out.length === before.length && out.every((x, i) => x === before[i]) ? before : out;
  }
  if (doc && before && typeof doc === 'object' && typeof before === 'object' && !Array.isArray(doc) && !Array.isArray(before) && !isBytes(doc) && !isBytes(before)) {
    const keys = Object.keys(doc);
    const out = Object.fromEntries(keys.map((k) => [k, share(doc[k], before[k])]));
    return keys.length === Object.keys(before).length && keys.every((k) => out[k] === before[k]) ? before : out;
  }
  return doc;
}

function walk(d: any, path: Path): any {
  for (const k of path) d = d?.[k];
  return d;
}

function applyEdit(draft: any, e: Edit): void {
  if ('set' in e) {
    const parent = walk(draft, e.set.slice(0, -1));
    if (parent) parent[e.set[e.set.length - 1]] = mat(e.value);
  } else if ('del' in e) {
    const parent = walk(draft, e.del.slice(0, -1));
    if (parent) delete parent[e.del[e.del.length - 1]];
  } else if ('push' in e) {
    walk(draft, e.push)?.push(mat(e.value));
  } else {
    walk(draft, e.splice)?.splice(e.at, e.remove, ...(mat(e.insert ?? []) as unknown[]));
  }
}

// ---------------------------------------------------------------- documents to start from

const stroke = (id: string, x = 0, origin?: string) => ({ id, type: 'stroke', points: [{ x, y: 0, p: 0.5 }, { x: x + 10, y: 5, p: 0.5 }], color: '#1d1b26', size: 4, ...(origin ? { origin } : {}) });
/** A vector drawing. */
const vd = (id: string, ...shapes: unknown[]) => ({ id, kind: 'vector', shapes: shapes.length ? shapes : [stroke(`${id}s`)] });
/** A pixel drawing with something painted (2 x 2). */
const pd = (id: string, seed: number) => ({ id, kind: 'pixel', width: 2, height: 2, pixels: px(16, seed) });
/** A pixel drawing with nothing painted. */
const blank = (id: string) => ({ id, kind: 'pixel', width: 0, height: 0, pixels: px(0, 0) });
const cel = (id: string, start: number, length: number, drawingId: string, extra: Record<string, unknown> = {}) => ({ id, start, length, drawingId, ...extra });
const vlayer = (id: string, cels: unknown[], extra: Record<string, unknown> = {}) => ({ id, name: id, kind: 'vector', visible: true, locked: false, opacity: 1, cels, ...extra });
const player = (id: string, cels: unknown[], extra: Record<string, unknown> = {}) => ({ id, name: id, kind: 'pixel', pixelSize: 4, visible: true, locked: false, opacity: 1, cels, ...extra });

function baseDoc(layers: unknown[], drawings: unknown[], extra: Record<string, unknown> = {}) {
  return {
    format: 'frameling',
    version: 5,
    lineage: true,
    id: 'd1',
    name: 'Settle run',
    width: 64,
    height: 48,
    fps: 12,
    length: 12,
    background: '#ffffff',
    layers,
    drawings: Object.fromEntries((drawings as { id: string }[]).map((d) => [d.id, d])),
    clips: [],
    markers: [],
    swatches: [{ id: 's1', name: 'Ink', color: '#1d1b26' }],
    ...extra,
  };
}

/** A vector layer V and a pixel layer P, a pair, three keys each, four frames long. */
function pairDoc(opts: { v?: unknown[]; p?: unknown[]; vExtra?: Record<string, unknown>; pExtra?: Record<string, unknown>; drawings?: unknown[]; extra?: Record<string, unknown>; more?: unknown[] } = {}) {
  const v = opts.v ?? [cel('cv1', 0, 4, 'v1'), cel('cv2', 4, 4, 'v2'), cel('cv3', 8, 4, 'v3')];
  const p = opts.p ?? [cel('cp1', 0, 4, 'p1'), cel('cp2', 4, 4, 'p2'), cel('cp3', 8, 4, 'p3')];
  const drawings = opts.drawings ?? [vd('v1'), vd('v2'), vd('v3'), pd('p1', 1), pd('p2', 2), pd('p3', 3)];
  return baseDoc([vlayer('V', v, { pair: 'P', ...opts.vExtra }), player('P', p, { pair: 'V', ...opts.pExtra }), ...(opts.more ?? [])], drawings, opts.extra);
}

const V = ['layers', 0, 'cels'];
const P = ['layers', 1, 'cels'];
const upd = (label: string, ...edits: Edit[]): Action => ({ do: 'update', label, edits });
const set = (path: Path, value: unknown): Edit => ({ set: path, value });
const del = (path: Path): Edit => ({ del: path });
const push = (path: Path, value: unknown): Edit => ({ push: path, value });
const splice = (path: Path, at: number, remove: number, ...insert: unknown[]): Edit => ({ splice: path, at, remove, insert });
const addDrawing = (d: { id: string }): Edit => set(['drawings', d.id], d);

// ---------------------------------------------------------------- text on a path

/** A wobbly line of n points, the same every time. */
const wobble = (n: number, x0 = 0) => Array.from({ length: n }, (_, i) => ({ x: x0 + i * 0.7, y: 20 + 6 * Math.sin(i / 7) + 0.3 * Math.cos(i * 1.7), p: 0.5 }));
const strokeOf = (id: string, points: { x: number; y: number }[]) => ({ id, type: 'stroke', points: points.map((p) => ({ ...p, p: 0.5 })), color: '#1d1b26', size: 4 });
const T = (x = 0, y = 0, extra: Record<string, number> = {}) => ({ x, y, scaleX: 1, scaleY: 1, rotation: 0, skew: 0, ...extra });
const textOf = (id: string, source: string | undefined, curve: unknown, transform = T(), extra: Record<string, unknown> = {}) => ({
  id,
  type: 'text',
  text: 'Hello',
  transform,
  ...(source !== undefined || curve ? { onPath: { ...(source ? { source } : {}), curve, side: 'outside', start: 0 } } : {}),
  ...extra,
});
const noCurve = { closed: false, points: [{ x: 0, y: 0 }, { x: 1, y: 1 }] };
const pathShape = (id: string, ...paths: unknown[]) => ({ id, type: 'path', paths, color: '#1d1b26', size: 2 });
const fillShape = (id: string, ...paths: unknown[]) => ({ id, type: 'fill', paths, color: '#ffc94a' });
const sp = (closed: boolean, ...pts: unknown[]) => ({ closed, points: pts });
const bez = (x: number, y: number, c1: [number, number], c2: [number, number]) => ({ x, y, c1: { x: c1[0], y: c1[1] }, c2: { x: c2[0], y: c2[1] } });

function textDoc(shapes: unknown[], more: unknown[] = [], extra: Record<string, unknown> = {}) {
  return baseDoc([vlayer('V', [cel('c1', 0, 12, 'v1')])], [{ id: 'v1', kind: 'vector', shapes }, ...more], extra);
}

// ---------------------------------------------------------------- the scripts

interface Script {
  start: unknown;
  actions: Action[];
}

const scripts: Record<string, Script> = {};
const script = (name: string, start: unknown, ...actions: Action[]) => (scripts[name] = { start, actions });

// -- pairs: keys added
script('pair-add-key-vector-leads', pairDoc({ v: [cel('cv1', 0, 4, 'v1'), cel('cv2', 4, 4, 'v2')], p: [cel('cp1', 0, 4, 'p1'), cel('cp2', 4, 4, 'p2')] }),
  upd('Add key', set([...V, 1, 'length'], 2), push(V, cel('cv9', 6, 2, 'v9')), addDrawing(vd('v9'))),
  { do: 'undo' }, { do: 'redo' },
  upd('Add key', push(V, cel('cv10', 8, 4, 'v10')), addDrawing(vd('v10'))),
  { do: 'undo' }, { do: 'undo' }, { do: 'redo' }, { do: 'redo' });
script('pair-add-key-pixel-leads', pairDoc(),
  upd('Add key', set([...P, 2, 'length'], 2), push(P, cel('cp9', 10, 2, 'p9')), addDrawing(pd('p9', 9))),
  { do: 'undo' }, { do: 'redo' });
script('pair-add-key-empty-layers', pairDoc({ v: [], p: [], drawings: [] }),
  upd('Add key', push(P, cel('cp1', 2, 3, 'p1')), addDrawing(pd('p1', 5))),
  upd('Add key', push(V, cel('cv1', 6, 2, 'v1')), addDrawing(vd('v1'))),
  { do: 'undo' }, { do: 'undo' });
script('pair-add-shared-keys', pairDoc({ v: [cel('cv1', 0, 4, 'v1')], p: [cel('cp1', 0, 4, 'p1')], drawings: [vd('v1'), pd('p1', 1)] }),
  upd('Add keys sharing one drawing', push(V, cel('cv2', 4, 2, 'v2')), push(V, cel('cv3', 6, 2, 'v2')), push(V, cel('cv4', 8, 2, 'v3')), addDrawing(vd('v2')), addDrawing(vd('v3'))),
  upd('Add a key on the other side sharing one', push(P, cel('cp5', 10, 2, 'p5')), push(P, cel('cp6', 11, 1, 'p5')), addDrawing(pd('p5', 4))),
  { do: 'undo' });

// -- pairs: keys removed, moved, stretched, held, offset
script('pair-delete-key', pairDoc(),
  upd('Delete key', splice(V, 1, 1)),
  { do: 'undo' }, { do: 'redo' },
  upd('Delete key', splice(P, 0, 1)),
  upd('Delete key', splice(V, 0, 1)),
  { do: 'undo' });
script('pair-move-stretch', pairDoc(),
  upd('Move key', set([...V, 2, 'start'], 9), set([...V, 2, 'length'], 3)),
  upd('Stretch key', set([...P, 0, 'length'], 3), set([...P, 1, 'start'], 3), set([...P, 1, 'length'], 5)),
  { do: 'undo' }, { do: 'undo' }, { do: 'redo' },
  upd('Shorten key', set([...V, 0, 'length'], 2)));
script('pair-hold-and-offset', pairDoc(),
  upd('Hold', set([...V, 0, 'autoHold'], true)),
  upd('Nudge', set([...V, 1, 'offset'], { x: 2, y: 3 })),
  upd('Nudge pixels', set([...P, 2, 'offset'], { x: -4, y: 0 })),
  upd('Nudge back', del([...V, 1, 'offset'])),
  upd('Hold off', del([...V, 0, 'autoHold'])),
  upd('Hold off', set([...P, 0, 'autoHold'], true)),
  { do: 'undo' }, { do: 'undo' }, { do: 'redo' },
  upd('Offset again', set([...V, 1, 'offset'], { x: 1, y: 1 })),
  upd('Offset changed', set([...V, 1, 'offset', 'x'], 7)),
  upd('Hold false', set([...V, 2, 'autoHold'], false)));
script('pair-follower-offset-follows-leader', pairDoc({ p: [cel('cp1', 0, 4, 'p1', { offset: { x: 8, y: 8 } }), cel('cp2', 4, 4, 'p2'), cel('cp3', 8, 4, 'p3')] }),
  upd('Move key', set([...V, 0, 'length'], 3)),
  upd('Nudge', set([...V, 1, 'offset'], { x: 1, y: 2 })));

// -- pairs: drawings
const shared = () => pairDoc({
  v: [cel('cv1', 0, 4, 'v1'), cel('cv2', 4, 4, 'v2'), cel('cv3', 8, 4, 'v2')],
  p: [cel('cp1', 0, 4, 'p1'), cel('cp2', 4, 4, 'p2'), cel('cp3', 8, 4, 'p2')],
  drawings: [vd('v1'), vd('v2'), pd('p1', 1), pd('p2', 2)],
});
script('pair-unshare-pixels-copied', shared(),
  upd('Draw on a key of its own', set([...V, 2, 'drawingId'], 'v9'), addDrawing(vd('v9'))),
  { do: 'undo' }, { do: 'redo' },
  upd('Draw on a key of its own', set([...V, 1, 'drawingId'], 'v8'), addDrawing(vd('v8'))));
script('pair-unshare-only-user-keeps-art', shared(),
  upd('Own drawing', set([...V, 0, 'drawingId'], 'v9'), addDrawing(vd('v9'))),
  upd('Own drawing', set([...P, 0, 'drawingId'], 'p9'), addDrawing(pd('p9', 7))));
script('pair-unshare-vector-copied-pixel-leads', shared(),
  upd('Own drawing', set([...P, 2, 'drawingId'], 'p9'), addDrawing(pd('p9', 7))));
script('pair-reshare', shared(),
  upd('Own drawing', set([...V, 2, 'drawingId'], 'v9'), addDrawing(vd('v9'))),
  upd('Share again', set([...V, 2, 'drawingId'], 'v2')));
script('pair-follow-shared-leader', pairDoc({ v: [cel('cv1', 0, 4, 'v1'), cel('cv2', 4, 4, 'v1')], p: [cel('cp1', 0, 4, 'p1'), cel('cp2', 4, 4, 'p2')], drawings: [vd('v1'), pd('p1', 1), pd('p2', 2)] }),
  upd('Share', set([...V, 0, 'length'], 3), push(V, cel('cv3', 8, 2, 'v1'))));

// A vector copy carries text on a curve, the pose, lineage, and drops what a clone drops.
const rich = vd('v2',
  stroke('a', 0),
  { ...stroke('b', 20), origin: 'bb' },
  textOf('t1', 'a', { closed: false, points: [{ x: 0, y: 0 }, { x: 10, y: 5 }] }, T(0, 0)),
  textOf('t2', 'gone', { closed: false, points: [{ x: 3, y: 3 }, { x: 4, y: 4 }] }),
);
(rich as any).pose = { bones: { b1: { rotation: 10 } } };
(rich as any).kept = [{ id: 'k' }];
script('pair-vector-clone-detail', pairDoc({
  v: [cel('cv1', 0, 4, 'v1'), cel('cv2', 4, 4, 'v2'), cel('cv3', 8, 4, 'v2')],
  p: [cel('cp1', 0, 4, 'p1'), cel('cp2', 4, 4, 'p2'), cel('cp3', 8, 4, 'p2')],
  drawings: [vd('v1'), rich, pd('p1', 1), pd('p2', 2)],
}),
  // The pixel half leads, so the vector half is the one copied.
  upd('Own drawing', set([...P, 2, 'drawingId'], 'p9'), addDrawing(pd('p9', 7))),
  upd('Own drawing', set([...P, 1, 'drawingId'], 'p8'), addDrawing(pd('p8', 6))));

// -- pairs: who leads, who is left alone
script('pair-both-changed', pairDoc(),
  upd('Both changed', set([...V, 0, 'length'], 2), set([...P, 0, 'length'], 3)),
  upd('Both changed', push(V, cel('cv9', 10, 1, 'v9')), addDrawing(vd('v9')), splice(P, 2, 1)));
script('pair-both-in-step', pairDoc(),
  upd('Both changed the same', set([...V, 0, 'length'], 2), set([...P, 0, 'length'], 2)),
  upd('Both changed the same, other holds', set([...V, 1, 'autoHold'], true), set([...P, 1, 'start'], 4)));
script('pair-locked-follower', pairDoc({ pExtra: { locked: true } }),
  upd('Move key', set([...V, 0, 'length'], 2)),
  upd('Unlock', set(['layers', 1, 'locked'], false)),
  upd('Move key', set([...V, 0, 'length'], 3)),
  upd('Lock', set(['layers', 0, 'locked'], true)),
  upd('Move key', set([...P, 0, 'length'], 4)));
script('pair-just-made', baseDoc([vlayer('V', [cel('cv1', 0, 4, 'v1')]), player('P', [cel('cp1', 0, 2, 'p1')])], [vd('v1'), pd('p1', 1)]),
  upd('Pair', set(['layers', 0, 'pair'], 'P'), set(['layers', 1, 'pair'], 'V')),
  upd('Move key', set([...V, 0, 'length'], 3)),
  upd('Unpair', del(['layers', 0, 'pair']), del(['layers', 1, 'pair'])),
  upd('Move key', set([...V, 0, 'length'], 2)));
script('pair-pair-made-with-new-keys', baseDoc([vlayer('V', []), player('P', [])], []),
  upd('Pair with keys', set(['layers', 0, 'pair'], 'P'), set(['layers', 1, 'pair'], 'V'), push(V, cel('cv1', 0, 4, 'v1')), addDrawing(vd('v1'))));
script('pair-one-sided-link', pairDoc({ pExtra: { pair: 'nobody' } }),
  upd('Move key', set([...V, 0, 'length'], 2)));
script('pair-two-of-one-kind', baseDoc([vlayer('V', [cel('cv1', 0, 4, 'v1')], { pair: 'W' }), vlayer('W', [cel('cw1', 0, 4, 'v2')], { pair: 'V' })], [vd('v1'), vd('v2')]),
  upd('Move key', set([...V, 0, 'length'], 2)));
script('pair-unrelated-edits', pairDoc({ more: [vlayer('Lone', [cel('cl1', 0, 12, 'v7')])], drawings: [vd('v1'), vd('v2'), vd('v3'), pd('p1', 1), pd('p2', 2), pd('p3', 3), vd('v7')] }),
  upd('Rename', set(['layers', 0, 'name'], 'Ink')),
  upd('Edit shape', set(['drawings', 'v1', 'shapes', 0, 'size'], 6)),
  upd('Edit lone layer', set(['layers', 2, 'cels', 0, 'length'], 6)),
  upd('Reorder layers', splice(['layers'], 0, 2, ...[player('P', [cel('cp1', 0, 4, 'p1'), cel('cp2', 4, 4, 'p2'), cel('cp3', 8, 4, 'p3')], { pair: 'V' }), vlayer('V', [cel('cv1', 0, 4, 'v1'), cel('cv2', 4, 4, 'v2'), cel('cv3', 8, 4, 'v3')], { pair: 'P', name: 'Ink' })])),
  upd('Change by index after the reorder', set([...P, 1, 'length'], 2)));
script('pair-two-pairs-one-edit',
  baseDoc(
    [vlayer('V', [cel('cv1', 0, 4, 'v1')], { pair: 'P' }), player('P', [cel('cp1', 0, 4, 'p1')], { pair: 'V' }), vlayer('W', [cel('cw1', 0, 6, 'w1')], { pair: 'Q' }), player('Q', [cel('cq1', 0, 6, 'q1')], { pair: 'W' })],
    [vd('v1'), pd('p1', 1), vd('w1'), pd('q1', 2)],
  ),
  upd('Both pairs', set([...V, 0, 'length'], 2), push(['layers', 3, 'cels'], cel('cq2', 6, 2, 'q2')), addDrawing(pd('q2', 8))),
  { do: 'undo' });

// -- pairs: glides, names, extra keys
const glide = { frames: 3 };
script('pair-tween', pairDoc({ p: [cel('cp1', 0, 4, 'p1'), cel('cp2', 4, 4, 'p2', { tween: glide, name: 'swoosh' }), cel('cp3', 8, 4, 'p3')] }),
  upd('Same length, new drawing', set([...V, 1, 'drawingId'], 'v9'), addDrawing(vd('v9'))),
  upd('Stretch the key with a glide', set([...V, 1, 'length'], 6), set([...V, 2, 'start'], 10), set([...V, 2, 'length'], 2)),
  upd('Move the key with a glide', set([...V, 0, 'length'], 3), set([...V, 1, 'start'], 3)),
  upd('Add a key on top of the glide', push(V, cel('cv5', 5, 1, 'v5')), addDrawing(vd('v5'))));
script('pair-tween-on-leader', pairDoc({ v: [cel('cv1', 0, 4, 'v1'), cel('cv2', 4, 4, 'v2', { tween: glide, name: 'mine' }), cel('cv3', 8, 4, 'v3')] }),
  upd('Stretch', set([...P, 1, 'length'], 2)),
  upd('Stretch', set([...P, 0, 'length'], 2)));
script('pair-follower-extra-keys', pairDoc({ p: [cel('cp1', 0, 4, 'p1'), cel('cp2', 4, 4, 'p2'), cel('cp4', 9, 2, 'p4', { name: 'extra' })], v: [cel('cv1', 0, 4, 'v1'), cel('cv2', 4, 4, 'v2')], drawings: [vd('v1'), vd('v2'), pd('p1', 1), pd('p2', 2), pd('p4', 4)] }),
  upd('Move key', set([...V, 1, 'length'], 3)),
  upd('Stretch over the extra key', set([...V, 1, 'length'], 6), push(V, cel('cv3', 10, 2, 'v3')), addDrawing(vd('v3'))),
  upd('Add a key before it', push(V, cel('cv4', 12, 1, 'v4')), addDrawing(vd('v4'))));
script('pair-key-names-and-order', pairDoc({ p: [cel('cp1', 0, 4, 'p1', { name: 'one' }), cel('cp2', 4, 4, 'p2'), cel('cp3', 8, 4, 'p3', { name: 'three' })] }),
  upd('Swap keys', splice(V, 0, 2, cel('cv2', 0, 4, 'v2'), cel('cv1', 4, 4, 'v1'))),
  upd('Move key', set([...V, 2, 'start'], 6)));

// -- pairs and the places a drawing can be used from
script('pair-prune-keeps-used-drawings', pairDoc({
  drawings: [vd('v1'), vd('v2'), vd('v3'), pd('p1', 1), pd('p2', 2), pd('p3', 3), vd('s1'), vd('s2'), vd('a1'), vd('a2'), vd('a3'), vd('a4'), vd('o1'), vd('o2'), vd('o3'), vd('t1'), vd('e1'), vd('u1')],
  extra: {
    symbols: { S: { id: 'S', name: 'S', layers: [vlayer('SL', [cel('sc', 0, 1, 's1')])] } },
    editing: [{ layers: [vlayer('EL', [cel('ec', 0, 1, 'e1')])] }],
    activeArtboard: 'A1',
    artboards: [
      { id: 'A1', name: 'One' },
      { id: 'A2', name: 'Two', content: { layers: [vlayer('AL', [cel('ac', 0, 1, 'a1')])], cels: { V: [cel('acv', 0, 1, 'a2')] } } },
      { id: 'A3', name: 'Three', overrides: { layers: { added: [vlayer('N', [cel('nc', 0, 1, 'o1')])], items: { V: { sub: { added: [cel('ac2', 0, 1, 'o2')], items: { cv1: { patch: { set: { drawingId: 'o3' } } } } } } } } } },
    ],
    tileset: { tileWidth: 16, tileHeight: 16, tiles: [{ id: 'tile1', frames: [{ drawingId: 't1' }] }] },
  },
}),
  upd('Delete key', splice(V, 1, 1)),
  upd('Delete key', splice(V, 1, 1)),
  upd('Delete key', splice(V, 0, 1)));

// -- pairs: a variation open leaves them alone
const variationDoc = (active: string) => pairDoc({ extra: { activeArtboard: active, artboards: [{ id: 'A1', name: 'One' }, { id: 'A2', name: 'Two', variationOf: 'A1' }] } });
script('pair-variation-open', variationDoc('A2'),
  upd('Move key', set([...V, 0, 'length'], 2)),
  upd('Add key', push(V, cel('cv9', 10, 2, 'v9')), addDrawing(vd('v9'))));
script('pair-original-open-with-variation', variationDoc('A1'),
  upd('Move key', set([...V, 0, 'length'], 2)));
script('pair-variation-no-active-board', pairDoc({ extra: { artboards: [{ id: 'A1', name: 'One' }, { id: 'A2', name: 'Two', variationOf: 'A1' }] } }),
  upd('Move key', set([...V, 0, 'length'], 2)));
script('pair-variation-first-board-is-the-variation', pairDoc({ extra: { activeArtboard: 'gone', artboards: [{ id: 'A2', name: 'Two', variationOf: 'A1' }, { id: 'A1', name: 'One' }] } }),
  upd('Move key', set([...V, 0, 'length'], 2)));
script('pair-variation-open-board-has-content', pairDoc({ extra: { activeArtboard: 'A2', artboards: [{ id: 'A1', name: 'One' }, { id: 'A2', name: 'Two', variationOf: 'A1', content: { layers: [] } }] } }),
  upd('Move key', set([...V, 0, 'length'], 2)));

// -- the animation settler
const still = (extra: Record<string, unknown> = {}) => baseDoc([vlayer('V', [cel('c1', 0, 1, 'v1')])], [vd('v1')], { animated: false, length: 1, ...extra });
script('animation-still-gains-frames', still(),
  upd('Add frames', set(['length'], 6), push(['layers', 0, 'cels'], cel('c2', 1, 5, 'v2')), addDrawing(vd('v2'))),
  { do: 'undo' }, { do: 'redo' },
  upd('Longer still', set(['length'], 9)));
script('animation-length-only', still(),
  upd('Longer', set(['length'], 4)));
script('animation-one-frame-more-is-not-one-frame', still(),
  upd('Same length', set(['length'], 1)),
  upd('Name', set(['name'], 'Pic')));
script('animation-already-animated', still({ animated: true }),
  upd('Longer', set(['length'], 8)));
script('animation-never-said', baseDoc([vlayer('V', [cel('c1', 0, 1, 'v1')])], [vd('v1')], { length: 1 }),
  upd('Longer', set(['length'], 8)));
script('animation-was-already-long', still({ length: 6 }),
  upd('Longer', set(['length'], 9)),
  upd('Shorter', set(['length'], 1)),
  upd('Longer', set(['length'], 4)));
script('animation-turned-off', baseDoc([vlayer('V', [cel('c1', 0, 4, 'v1')])], [vd('v1')], { animated: true, length: 6 }),
  upd('Animation off', set(['animated'], false)),
  upd('Animation on', set(['animated'], true)));
script('animation-artboard-switch', still({ activeArtboard: 'A1', artboards: [{ id: 'A1', name: 'One' }, { id: 'A2', name: 'Two' }] }),
  upd('Switch board', set(['activeArtboard'], 'A2'), set(['length'], 6)),
  upd('Switch back', set(['activeArtboard'], 'A1'), set(['length'], 1)),
  upd('Switch and add', set(['activeArtboard'], 'A2'), set(['length'], 3)));
script('animation-artboard-added-with-length', still(),
  upd('Add board key', set(['activeArtboard'], 'A2'), set(['length'], 5)),
  upd('Longer', set(['length'], 7)));
script('animation-editing-a-symbol', still({ editing: [{ layers: [] }] }),
  upd('Longer while editing', set(['length'], 6)));
script('animation-editing-ends', still({ editing: [{ layers: [] }] }),
  upd('Leave', del(['editing']), set(['length'], 6)));
script('animation-starts-editing', still(),
  upd('Enter', set(['editing'], [{ layers: [] }]), set(['length'], 6)));
script('animation-pairs-and-animation-together', pairDoc({ extra: { animated: false, length: 1 }, v: [cel('cv1', 0, 1, 'v1')], p: [cel('cp1', 0, 1, 'p1')], drawings: [vd('v1'), pd('p1', 1)] }),
  upd('Add frames', set(['length'], 4), push(V, cel('cv2', 1, 3, 'v2')), addDrawing(vd('v2'))),
  { do: 'undo' }, { do: 'redo' });

// -- the path text settler
const line = (id = 'L') => strokeOf(id, [{ x: 0, y: 0 }, { x: 40, y: 0 }]);
const lineCurve = { closed: false, points: [{ x: 0, y: 0 }, { x: 40, y: 0 }] };
script('text-follows-moved-line', textDoc([line(), textOf('T', 'L', lineCurve)]),
  upd('Move line', set(['drawings', 'v1', 'shapes', 0, 'points'], [{ x: 0, y: 10, p: 0.5 }, { x: 40, y: 10, p: 0.5 }])),
  { do: 'undo' }, { do: 'redo' },
  upd('Reshape line', set(['drawings', 'v1', 'shapes', 0, 'points', 1], { x: 40, y: 30, p: 0.5 })),
  upd('Add a point', push(['drawings', 'v1', 'shapes', 0, 'points'], { x: 60, y: 45, p: 0.5 })));
script('text-follows-text-moved', textDoc([line(), textOf('T', 'L', lineCurve)]),
  upd('Move text', set(['drawings', 'v1', 'shapes', 1, 'transform', 'x'], 15)),
  upd('Turn text', set(['drawings', 'v1', 'shapes', 1, 'transform', 'rotation'], 30)),
  upd('Scale text', set(['drawings', 'v1', 'shapes', 1, 'transform', 'scaleX'], 2), set(['drawings', 'v1', 'shapes', 1, 'transform', 'scaleY'], 0.5)),
  upd('Skew text', set(['drawings', 'v1', 'shapes', 1, 'transform', 'skew'], 20)),
  upd('Mirror text', set(['drawings', 'v1', 'shapes', 1, 'transform', 'scaleX'], -1)));
script('text-flattened-transform', textDoc([line(), textOf('T', 'L', lineCurve, T(5, 5, { scaleX: 0 }))]),
  upd('Touch', set(['drawings', 'v1', 'shapes', 1, 'text'], 'Hi')));
script('text-source-missing-stays', textDoc([line(), textOf('T', 'L', lineCurve, T(3, 4))]),
  upd('Delete the line', splice(['drawings', 'v1', 'shapes'], 0, 1)),
  upd('Move text', set(['drawings', 'v1', 'shapes', 0, 'transform', 'x'], 30)),
  { do: 'undo' });
script('text-source-has-no-line-left', textDoc([line(), textOf('T', 'L', lineCurve)]),
  upd('One point left', set(['drawings', 'v1', 'shapes', 0, 'points'], [{ x: 5, y: 5, p: 0.5 }])),
  upd('Two points on top of each other', set(['drawings', 'v1', 'shapes', 0, 'points'], [{ x: 5, y: 5, p: 0.5 }, { x: 5, y: 5, p: 0.5 }])),
  upd('Not a line any more', set(['drawings', 'v1', 'shapes', 0], { id: 'L', type: 'ellipse', x: 0, y: 0, w: 4, h: 4 })));
script('text-no-source-is-left-alone', textDoc([line(), textOf('T', undefined, { closed: false, points: [{ x: 1, y: 1 }, { x: 2, y: 9 }] })]),
  upd('Move line', set(['drawings', 'v1', 'shapes', 0, 'points', 1, 'y'], 20)));
script('text-small-drift-is-left', textDoc([line(), textOf('T', 'L', { closed: false, points: [{ x: 0.005, y: -0.005 }, { x: 40.01, y: 0 }] })]),
  upd('Touch', set(['drawings', 'v1', 'shapes', 0, 'size'], 5)),
  upd('Move a bit', set(['drawings', 'v1', 'shapes', 0, 'points', 1, 'x'], 40.4)));
script('text-only-touched-drawings', baseDoc([vlayer('V', [cel('c1', 0, 6, 'v1'), cel('c2', 6, 6, 'v2')])], [
  { id: 'v1', kind: 'vector', shapes: [line(), textOf('T', 'L', noCurve)] },
  { id: 'v2', kind: 'vector', shapes: [line(), textOf('T', 'L', noCurve)] },
]),
  upd('Touch the second', set(['drawings', 'v2', 'shapes', 0, 'size'], 5)),
  upd('Touch the first', set(['drawings', 'v1', 'shapes', 0, 'size'], 5)),
  upd('Touch something else', set(['name'], 'Else')));
script('text-two-words-one-line-and-another', textDoc([line(), strokeOf('M', [{ x: 0, y: 30 }, { x: 10, y: 35 }, { x: 25, y: 33 }, { x: 40, y: 45 }]), textOf('T1', 'L', noCurve), textOf('T2', 'L', noCurve, T(10, 10, { rotation: 45 })), textOf('T3', 'M', noCurve, T(-3, 2, { scaleX: 1.5, scaleY: 1.5 }))]),
  upd('Touch', set(['drawings', 'v1', 'shapes', 0, 'size'], 5)),
  upd('Move the second line', set(['drawings', 'v1', 'shapes', 1, 'points', 2], { x: 25, y: 20, p: 0.5 })));
script('text-source-paths', textDoc([
  pathShape('P1', sp(false, bez(0, 0, [0, 0], [0, 0]), bez(30, 10, [10, 0], [20, 10]), bez(60, 0, [40, 10], [50, 0]))),
  pathShape('P2', sp(true, { x: 0, y: 0 }, { x: 20, y: 0 }, { x: 20, y: 20 }, { x: 0, y: 20 })),
  fillShape('F1', sp(true, { x: 0, y: 0 }, { x: 5, y: 0 }, { x: 5, y: 5 }), sp(true, { x: 0, y: 0 }, { x: 50, y: 0 }, { x: 50, y: 50 }, { x: 0, y: 50 }), sp(false, { x: 1, y: 1 })),
  pathShape('P3', sp(false, { x: 3, y: 3 })),
  pathShape('P4', sp(false, { x: 3, y: 3 }, { x: 3, y: 3 })),
  pathShape('P5', sp(false, { x: 0, y: 0 }, { x: 10, y: 0 }), sp(false, { x: 0, y: 5 }, { x: 10, y: 5 })),
  pathShape('P6', sp(false, bez(0, 0, [0, 0], [0, 0]), { x: 30, y: 10, c1: { x: 10, y: 0 } } as never, { x: 60, y: 0 })),
  textOf('T1', 'P1', noCurve), textOf('T2', 'P2', noCurve), textOf('T3', 'F1', noCurve), textOf('T4', 'P3', noCurve), textOf('T5', 'P4', noCurve), textOf('T6', 'P5', noCurve), textOf('T7', 'P6', noCurve, T(9, 9, { rotation: 90 })),
]),
  upd('Touch', set(['drawings', 'v1', 'shapes', 0, 'size'], 5)),
  upd('Move the curve', set(['drawings', 'v1', 'shapes', 0, 'paths', 0, 'points', 1, 'y'], 15.123456)));
script('text-source-is-long-wobbly-line', textDoc([strokeOf('L', wobble(40)), strokeOf('W', wobble(900)), textOf('T', 'L', noCurve, T(2, 3, { rotation: 15 })), textOf('U', 'W', noCurve)]),
  upd('Touch', set(['drawings', 'v1', 'shapes', 0, 'size'], 5)),
  upd('Wobble more', set(['drawings', 'v1', 'shapes', 1, 'points'], wobble(1500, 3).map((p) => ({ ...p, y: p.y * 1.3 })))));
script('text-curve-already-right-stays', textDoc([line(), textOf('T', 'L', lineCurve, T(0, 0))]),
  upd('Touch', set(['drawings', 'v1', 'shapes', 0, 'size'], 5)));
script('text-in-a-pixel-drawing-and-others', baseDoc([vlayer('V', [cel('c1', 0, 6, 'v1')]), player('P', [cel('cp1', 0, 6, 'p1')])], [vd('v1', line(), textOf('T', 'L', noCurve)), pd('p1', 1)]),
  upd('Resize the pixel drawing', set(['drawings', 'p1', 'width'], 3)),
  upd('Touch', set(['drawings', 'v1', 'shapes', 0, 'size'], 5)));
script('text-copied-with-its-line', pairDoc({
  v: [cel('cv1', 0, 4, 'v1'), cel('cv2', 4, 4, 'v2'), cel('cv3', 8, 4, 'v2')],
  p: [cel('cp1', 0, 4, 'p1'), cel('cp2', 4, 4, 'p2'), cel('cp3', 8, 4, 'p2')],
  drawings: [vd('v1'), vd('v2', line(), textOf('T', 'L', noCurve)), pd('p1', 1), pd('p2', 2)],
}),
  upd('Own drawing', set([...P, 2, 'drawingId'], 'p9'), addDrawing(pd('p9', 7))),
  upd('Move the line in the original', set(['drawings', 'v2', 'shapes', 0, 'points', 1, 'y'], 12)));

// ---------------------------------------------------------------- running a script

async function runScript(start: unknown, actions: Action[]) {
  const f = await fresh();
  f.ids();
  let now = 1_000_000;
  const spy = vi.spyOn(Date, 'now').mockImplementation(() => now);
  f.store.setHistorySteps(300);
  const s = new f.store.Store(structuredClone(mat(start)));
  const rel = new Map<number, number>();
  const id = (n: number) => {
    if (!rel.has(n)) rel.set(n, rel.size + 1);
    return rel.get(n)!;
  };
  const after: unknown[] = [];
  let last = JSON.stringify(plain(s.get().doc));
  try {
    for (const a of actions) {
      if (a.do === 'update') s.update(a.label, (d) => a.edits.forEach((e) => applyEdit(d, e)));
      else if (a.do === 'undo') s.undo();
      else s.redo();
      now += 10;
      const { done, undone } = s.historyList();
      const doc = plain(s.get().doc);
      const text = JSON.stringify(doc);
      after.push({
        doc: text === last ? null : doc,
        done: done.map((e) => ({ id: id(e.id), label: e.label, at: e.at })),
        undone: undone.map((e) => ({ id: id(e.id), label: e.label, at: e.at })),
        canUndo: s.canUndo(),
        canRedo: s.canRedo(),
        undoLabel: s.undoLabel(),
        redoLabel: s.redoLabel(),
        dirty: s.get().ui.dirty,
      });
      last = text;
    }
  } finally {
    spy.mockRestore();
    f.docm.setUidSource(null);
  }
  return after;
}

// ---------------------------------------------------------------- the pure functions, called directly

type Patch = { op: string; path: (string | number)[] };
const touching = (...paths: Path[]): Patch[] => paths.map((path) => ({ op: 'replace', path }));

/** Runs a recipe the settler gave back on a copy, the way the store does (immer), and says what the document became. */
function applyRecipe(f: Awaited<ReturnType<typeof fresh>>, doc: unknown, recipe: ((d: any) => void) | null) {
  if (!recipe) return null;
  return plain(produce(mat(doc) as any, (d: any) => void recipe(d)));
}

const cases: Record<string, unknown[]> = { animation: [], mirror: [], pairs: [], pathText: [], curves: [] };

async function pureCases() {
  const f = await fresh();
  const setUp = () => f.ids();
  // stillGainedFrames: every way the five facts can fall
  const patch = { animation: [] as unknown[] };
  for (const [animated, beforeAnimated] of [[false, false], [false, true], [true, false], [undefined, false], [false, undefined], [false, null]] as const)
    for (const [length, beforeLength] of [[6, 1], [1, 1], [0, 1], [6, 6], [6, 2], [2, 1], [1, 6], [undefined, 1], [6, undefined], [3, 0]] as const)
      for (const [editing, beforeEditing] of [[undefined, undefined], [[], undefined], [undefined, [{ layers: [] }]], [null, undefined], [false, undefined]] as const)
        for (const paths of [[['length']], [['activeArtboard'], ['length']], [['artboards', 0, 'name'], ['activeArtboard', 'x']], [['drawings', 'v1']]] as Path[][]) {
          const doc: any = { length, animated, editing };
          const before: any = { length: beforeLength, animated: beforeAnimated, editing: beforeEditing };
          for (const o of [doc, before]) for (const k of Object.keys(o)) if (o[k] === undefined) delete o[k];
          const patches = touching(...paths);
          const want = f.anim.stillGainedFrames(doc, { patches, before } as never);
          const recipe = f.anim.settleAnimation(doc, { patches, before } as never);
          patch.animation.push({ doc, before, patches, want, settled: applyRecipe(f, doc, recipe), isNull: recipe === null });
        }
  patch.animation.push({ doc: { length: 6, animated: false }, before: { length: 1, animated: false }, patches: [], want: f.anim.stillGainedFrames({ length: 6, animated: false } as never, undefined), noContext: true, settled: null });
  cases.animation = patch.animation;

  // mirrorCels: leader and follower before and after, with ids from a counter
  const mirror = (name: string, doc: any, lead: any, follow: any, was: { lead: any; follow: any }) => {
    setUp();
    const d = mat(doc);
    const out = f.pairs.mirrorCels(d, mat(lead), mat(follow), mat(was));
    cases.mirror.push({ name, doc, lead, follow, was, want: plain(out) });
  };
  const vEmpty = (cels: unknown[], extra = {}) => vlayer('V', cels, { pair: 'P', ...extra });
  const pEmpty = (cels: unknown[], extra = {}) => player('P', cels, { pair: 'V', ...extra });
  const docFor = (...ds: unknown[]) => baseDoc([], ds);
  const D = () => docFor(vd('v1'), vd('v2'), vd('v3'), pd('p1', 1), pd('p2', 2), pd('p3', 3));
  const three = (kind: 'v' | 'p', extra: Record<string, Record<string, unknown>> = {}) => [0, 1, 2].map((i) => cel(`c${kind}${i + 1}`, i * 4, 4, `${kind}${i + 1}`, extra[i] ?? {}));
  mirror('no change', D(), vEmpty(three('v')), pEmpty(three('p')), { lead: vEmpty(three('v')), follow: pEmpty(three('p')) });
  mirror('lead lengthened', D(), vEmpty([cel('cv1', 0, 6, 'v1'), cel('cv2', 6, 2, 'v2'), cel('cv3', 8, 4, 'v3')]), pEmpty(three('p')), { lead: vEmpty(three('v')), follow: pEmpty(three('p')) });
  mirror('lead has a new key', D(), vEmpty([...three('v'), cel('cv4', 12, 2, 'v4')]), pEmpty(three('p')), { lead: vEmpty(three('v')), follow: pEmpty(three('p')) });
  mirror('lead has a new key, follow is pixel with many', D(), vEmpty([...three('v'), cel('cv4', 12, 2, 'v4'), cel('cv5', 14, 2, 'v4')]), pEmpty(three('p')), { lead: vEmpty(three('v')), follow: pEmpty(three('p')) });
  mirror('lead lost a key', D(), vEmpty([three('v')[0], three('v')[2]]), pEmpty(three('p')), { lead: vEmpty(three('v')), follow: pEmpty(three('p')) });
  mirror('lead lost every key', D(), vEmpty([]), pEmpty(three('p')), { lead: vEmpty(three('v')), follow: pEmpty(three('p')) });
  mirror('lead had no keys', D(), vEmpty(three('v')), pEmpty([]), { lead: vEmpty([]), follow: pEmpty([]) });
  mirror('lead offset', D(), vEmpty(three('v', { 1: { offset: { x: 3, y: 4 } } })), pEmpty(three('p')), { lead: vEmpty(three('v')), follow: pEmpty(three('p')) });
  mirror('lead autoHold and its offset gone', D(), vEmpty(three('v', { 0: { autoHold: true } })), pEmpty(three('p', { 1: { offset: { x: 1, y: 1 } } })), { lead: vEmpty(three('v')), follow: pEmpty(three('p', { 1: { offset: { x: 1, y: 1 } } })) });
  mirror('lead drawing swapped, follow art shared', docFor(vd('v1'), vd('v2'), vd('v9'), pd('p1', 1), pd('p2', 2)), vEmpty([cel('cv1', 0, 4, 'v1'), cel('cv2', 4, 4, 'v9'), cel('cv3', 8, 4, 'v2')]), pEmpty([cel('cp1', 0, 4, 'p1'), cel('cp2', 4, 4, 'p2'), cel('cp3', 8, 4, 'p2')]), { lead: vEmpty([cel('cv1', 0, 4, 'v1'), cel('cv2', 4, 4, 'v2'), cel('cv3', 8, 4, 'v2')]), follow: pEmpty([cel('cp1', 0, 4, 'p1'), cel('cp2', 4, 4, 'p2'), cel('cp3', 8, 4, 'p2')]) });
  mirror('lead drawing swapped, follow art not shared', D(), vEmpty([cel('cv1', 0, 4, 'v9'), cel('cv2', 4, 4, 'v2'), cel('cv3', 8, 4, 'v3')]), pEmpty(three('p')), { lead: vEmpty(three('v')), follow: pEmpty(three('p')) });
  mirror('lead drawing swapped, follow shares one drawing in a missing source', docFor(vd('v1')), vEmpty([cel('cv1', 0, 4, 'v9'), cel('cv2', 4, 4, 'v9')]), pEmpty([cel('cp1', 0, 4, 'p1'), cel('cp2', 4, 4, 'p1')]), { lead: vEmpty([cel('cv1', 0, 4, 'v1'), cel('cv2', 4, 4, 'v1')]), follow: pEmpty([cel('cp1', 0, 4, 'p1'), cel('cp2', 4, 4, 'p1')]) });
  mirror('lead moved', D(), vEmpty([cel('cv1', 1, 3, 'v1'), cel('cv2', 4, 4, 'v2'), cel('cv3', 9, 3, 'v3')]), pEmpty(three('p')), { lead: vEmpty(three('v')), follow: pEmpty(three('p')) });
  mirror('lead moved onto where another key was', D(), vEmpty([cel('cv1', 4, 4, 'v1'), cel('cv3', 8, 4, 'v3')]), pEmpty(three('p')), { lead: vEmpty(three('v')), follow: pEmpty(three('p')) });
  mirror('follow glide kept when lead stretches', D(), vEmpty([cel('cv1', 0, 4, 'v1'), cel('cv2', 4, 6, 'v2'), cel('cv3', 10, 2, 'v3')]), pEmpty(three('p', { 1: { tween: { frames: 2 }, name: 'g' } })), { lead: vEmpty(three('v')), follow: pEmpty(three('p', { 1: { tween: { frames: 2 }, name: 'g' } })) });
  mirror('follow glide kept when a lead key lands on it', D(), vEmpty([cel('cv1', 0, 6, 'v1'), cel('cv2', 6, 2, 'v2'), cel('cv3', 8, 4, 'v3')]), pEmpty(three('p', { 1: { tween: { frames: 2 } } })), { lead: vEmpty(three('v')), follow: pEmpty(three('p', { 1: { tween: { frames: 2 } } })) });
  mirror('follow glide stays when same length', D(), vEmpty(three('v', { 1: { autoHold: true } })), pEmpty(three('p', { 1: { tween: { frames: 2 }, name: 'g' } })), { lead: vEmpty(three('v')), follow: pEmpty(three('p', { 1: { tween: { frames: 2 }, name: 'g' } })) });
  mirror('follow has keys the lead never had', D(), vEmpty([cel('cv1', 0, 6, 'v1')]), pEmpty([cel('cp1', 0, 4, 'p1'), cel('cp2', 5, 2, 'p2'), cel('cp3', 8, 4, 'p3')]), { lead: vEmpty([cel('cv1', 0, 4, 'v1')]), follow: pEmpty([cel('cp1', 0, 4, 'p1'), cel('cp2', 5, 2, 'p2'), cel('cp3', 8, 4, 'p3')]) });
  mirror('lead keys with the same id on two starts', D(), vEmpty([cel('cv1', 0, 4, 'v1'), cel('cv1', 4, 4, 'v2')]), pEmpty(three('p')), { lead: vEmpty(three('v')), follow: pEmpty(three('p')) });
  mirror('follow keys on one start twice', D(), vEmpty(three('v')), pEmpty([cel('cpa', 0, 4, 'p1'), cel('cpb', 0, 4, 'p2')]), { lead: vEmpty(three('v')), follow: pEmpty([cel('cpa', 0, 4, 'p1'), cel('cpb', 0, 4, 'p2')]) });
  mirror('the other way: pixel leads, vector follows, new key', D(), pEmpty([...three('p'), cel('cp4', 12, 2, 'p4')]), vEmpty(three('v')), { lead: pEmpty(three('p')), follow: vEmpty(three('v')) });
  mirror('the other way: pixel leads and unshares, vector copied', docFor(vd('v1'), vd('v2', stroke('a'), textOf('t', 'a', noCurve)), pd('p1', 1), pd('p2', 2), pd('p9', 9)), pEmpty([cel('cp1', 0, 4, 'p1'), cel('cp2', 4, 4, 'p2'), cel('cp3', 8, 4, 'p9')]), vEmpty([cel('cv1', 0, 4, 'v1'), cel('cv2', 4, 4, 'v2'), cel('cv3', 8, 4, 'v2')]), { lead: pEmpty([cel('cp1', 0, 4, 'p1'), cel('cp2', 4, 4, 'p2'), cel('cp3', 8, 4, 'p2')]), follow: vEmpty([cel('cv1', 0, 4, 'v1'), cel('cv2', 4, 4, 'v2'), cel('cv3', 8, 4, 'v2')]) });
  mirror('follow art gone from the document', docFor(vd('v1')), vEmpty([cel('cv1', 0, 4, 'v9'), cel('cv2', 4, 4, 'v9')]), pEmpty([cel('cp1', 0, 4, 'p1'), cel('cp2', 4, 4, 'p1')]), { lead: vEmpty([cel('cv1', 0, 4, 'v1'), cel('cv2', 4, 4, 'v1')]), follow: pEmpty([cel('cp1', 0, 4, 'p1'), cel('cp2', 4, 4, 'p1')]) });
  mirror('follow is a tilemap layer', baseDoc([], [vd('v1')], { tileset: { tileWidth: 8, tileHeight: 8, gridX: 3, gridY: 5, tiles: [] } }), vEmpty([cel('cv1', 0, 4, 'v1')]), { id: 'T', name: 'T', kind: 'tilemap', pixelSize: 2, visible: true, locked: false, opacity: 1, cels: [] }, { lead: vEmpty([]), follow: { id: 'T', name: 'T', kind: 'tilemap', pixelSize: 2, visible: true, locked: false, opacity: 1, cels: [] } });
  mirror('follow is a camera layer', baseDoc([], [vd('v1')]), vEmpty([cel('cv1', 0, 4, 'v1')]), { id: 'K', name: 'K', kind: 'camera', visible: true, locked: false, opacity: 1, cels: [] }, { lead: vEmpty([]), follow: { id: 'K', name: 'K', kind: 'camera', visible: true, locked: false, opacity: 1, cels: [] } });
  mirror('copy of a tilemap and a camera drawing', baseDoc([], [{ id: 't1', kind: 'tilemap', columns: 2, rows: 2, cells: [1, 2, 3, 4] }, { id: 'k1', kind: 'camera', view: { x: 1, y: 2, zoom: 1, rotation: 0 }, ext: { a: 1 } }]), vEmpty([cel('cv1', 0, 4, 'v1'), cel('cv2', 4, 4, 'v2')]), pEmpty([cel('cp1', 0, 4, 't1'), cel('cp2', 4, 4, 't1'), cel('cp3', 8, 4, 'k1'), cel('cp4', 12, 4, 'k1')]), { lead: vEmpty([cel('cv1', 0, 4, 'v1'), cel('cv1b', 8, 4, 'v1'), cel('cv2', 4, 4, 'v2'), cel('cv3', 12, 4, 'v2')]), follow: pEmpty([cel('cp1', 0, 4, 't1'), cel('cp2', 4, 4, 't1'), cel('cp3', 8, 4, 'k1'), cel('cp4', 12, 4, 'k1')]) });

  // The two recipes, run straight on a document with the patches a change would have had.
  const pairsCase = (name: string, before: any, doc: any, paths: Path[]) => {
    setUp();
    const patches = touching(...paths);
    const was = mat(before);
    const now = share(mat(doc), was);
    const recipe = f.pairs.settlePairs(now, { patches, before: was } as never);
    cases.pairs.push({ name, before, doc, patches, want: plain(produce(now, (d: any) => void recipe?.(d))), settled: !!recipe });
  };
  const b = pairDoc();
  const moved = pairDoc({ v: [cel('cv1', 0, 2, 'v1'), cel('cv2', 4, 4, 'v2'), cel('cv3', 8, 4, 'v3')] });
  pairsCase('a key shortened', b, moved, [['layers', 0, 'cels', 0, 'length']]);
  pairsCase('nothing under layers', b, { ...b, name: 'Other' }, [['name']]);
  pairsCase('no change in the cels', b, b, [['layers', 0, 'cels', 0, 'length']]);
  pairsCase('both halves changed alike', b, pairDoc({ v: [cel('cv1', 0, 2, 'v1'), cel('cv2', 4, 4, 'v2'), cel('cv3', 8, 4, 'v3')], p: [cel('cp1', 0, 2, 'p1'), cel('cp2', 4, 4, 'p2'), cel('cp3', 8, 4, 'p3')] }), [['layers']]);
  pairsCase('no pairs in the document', baseDoc([vlayer('V', [cel('cv1', 0, 4, 'v1')])], [vd('v1')]), baseDoc([vlayer('V', [cel('cv1', 0, 2, 'v1')])], [vd('v1')]), [['layers']]);
  pairsCase('the layers were replaced whole', b, moved, [['layers']]);

  // The curve helpers, called one by one
  const strokes = [
    strokeOf('s', [{ x: 0, y: 0 }]),
    strokeOf('s', [{ x: 0, y: 0 }, { x: 0, y: 0 }]),
    strokeOf('s', [{ x: 0, y: 0 }, { x: 3, y: 4 }]),
    strokeOf('s', [{ x: 0.004, y: 0.005 }, { x: 3.14159, y: 4.2681 }, { x: 8, y: 0.001 }]),
    strokeOf('s', wobble(6)),
    strokeOf('s', wobble(300)),
    strokeOf('s', wobble(2000)),
    strokeOf('s', Array.from({ length: 800 }, (_, i) => ({ x: i * 0.01, y: (i % 2) * 0.4 + (i % 7) * 0.2 }))),
    pathShape('s', sp(false, bez(0, 0, [0, 0], [0, 0]), bez(30, 10, [10, 0], [20, 10]), bez(60, 0, [40, 10], [50, 0]))),
    pathShape('s', sp(true, { x: 0.123, y: 0.456 }, { x: 20.999, y: 0.001 }, { x: 20, y: 20 })),
    fillShape('s', sp(true, { x: 0, y: 0 }, { x: 5, y: 0 }, { x: 5, y: 5 }), sp(true, { x: 0, y: 0 }, { x: 50, y: 0 }, { x: 50, y: 50 })),
    fillShape('s', sp(false, { x: 0, y: 0 }, { x: 5, y: 0 }), sp(false, { x: 0, y: 0 }, { x: 0, y: 5 })),
    pathShape('s'),
    { id: 's', type: 'ellipse' },
    { id: 's', type: 'text' },
  ];
  const curveOut = strokes.map((s) => ({ shape: s, want: f.onPath.curveOfShape(s as never) }));
  cases.curves.push({ fn: 'curveOfShape', cases: plain(curveOut) });
  const mats = [[1, 0, 0, 1, 0, 0], [1, 0, 0, 1, 5.5, -3.25], [0, 1, -1, 0, 2, 2], [2, 0, 0, 0.5, 1, 1], [0.8, 0.6, -0.6, 0.8, 10, 20], [1, 0, 0, 0, 3, 3], [0, 0, 0, 0, 1, 1], [1, 0.5, 0.25, 1, 0.1, 0.2], [-1, 0, 0, 1, 4, 0]];
  const ci: unknown[] = [];
  for (const sh of [strokes[2], strokes[3], strokes[8], strokes[9]]) {
    const c = f.onPath.curveOfShape(sh as never)!;
    for (const m of mats) ci.push({ curve: c, mat: m, want: f.onPath.curveInTextSpace(c, m), inverse: f.symbols.invert(m) });
  }
  cases.curves.push({ fn: 'curveInTextSpace', cases: plain(ci) });
  const tm: unknown[] = [];
  for (const rotation of [0, 15, 30, 45, 90, 180, 270, -33.3, 360, 720.5])
    for (const skew of [0, 10, 25, -40, 89])
      for (const [scaleX, scaleY] of [[1, 1], [2, 0.5], [-1, 1], [0, 3], [1.5, -1.5]])
        tm.push({ t: { x: 7.25, y: -3, scaleX, scaleY, rotation, skew }, want: f.symbols.transformMatrix({ x: 7.25, y: -3, scaleX, scaleY, rotation, skew }, { x: 0, y: 0 }) });
  cases.curves.push({ fn: 'transformMatrix', cases: plain(tm) });
  const base = { closed: false, points: [{ x: 0, y: 0 }, { x: 10, y: 10 }] };
  const sc: [unknown, unknown][] = [
    [base, base],
    [base, { ...base, closed: true }],
    [base, { closed: undefined, points: base.points }],
    [base, { closed: false, points: [{ x: 0.01, y: 0 }, { x: 10, y: 10.011 }] }],
    [base, { closed: false, points: [{ x: 0.0111, y: 0 }, { x: 10, y: 10 }] }],
    [base, { closed: false, points: [base.points[0]] }],
    [base, { closed: false, points: [base.points[0], { x: 10, y: 10, c1: { x: 1, y: 1 }, c2: { x: 2, y: 2 } }] }],
    [{ closed: false, points: [base.points[0], { x: 10, y: 10, c1: { x: 1, y: 1 }, c2: { x: 2, y: 2 } }] }, { closed: false, points: [base.points[0], { x: 10, y: 10, c1: { x: 1.005, y: 1 }, c2: { x: 2, y: 2.011 } }] }],
    [{ closed: false, points: [base.points[0], { x: 10, y: 10, c1: { x: 1, y: 1 } }] }, { closed: false, points: [base.points[0], { x: 10, y: 10, c1: { x: 1, y: 1 } }] }],
    [{ closed: false, points: [base.points[0], { x: 10, y: 10, c1: { x: 1, y: 1 } }] }, { closed: false, points: [base.points[0], { x: 10, y: 10 }] }],
  ];
  cases.curves.push({ fn: 'sameCurve', cases: sc.map(([a, b2]) => ({ a, b: b2, want: f.onPath.sameCurve(a as never, b2 as never) })) });
  // settlePathText straight on a document with chosen patches
  const ptDoc = textDoc([line(), textOf('T', 'L', noCurve)], [{ id: 'v2', kind: 'vector', shapes: [line(), textOf('T', 'L', noCurve)] }, pd('p1', 1)]);
  for (const [name, paths] of [
    ['the drawing', [['drawings', 'v1', 'shapes', 0, 'size']]],
    ['the other drawing', [['drawings', 'v2']]],
    ['both', [['drawings', 'v1'], ['drawings', 'v2', 'shapes', 1]]],
    ['a pixel drawing', [['drawings', 'p1']]],
    ['a missing drawing', [['drawings', 'zzz']]],
    ['not a drawing', [['layers', 0, 'name'], ['drawings']]],
    ['nothing', []],
  ] as [string, Path[]][]) {
    const patches = touching(...paths);
    const recipe = f.text.settlePathText(mat(ptDoc), { patches, before: mat(ptDoc) } as never);
    cases.pathText.push({ name, doc: ptDoc, patches, want: applyRecipe(f, ptDoc, recipe), settled: !!recipe });
  }
  f.docm.setUidSource(null);
}

const write = (file: string, data: unknown) => writeFileSync(join(OUT, `${file}.json.gz`), gzipSync(JSON.stringify(data), { level: 9, mtime: 0 } as never));

describe.skipIf(!run)('native settlers', () => {
  afterEach(() => vi.restoreAllMocks());

  it('writes the scripts', async () => {
    rmSync(OUT, { recursive: true, force: true });
    mkdirSync(OUT, { recursive: true });
    for (const [name, s] of Object.entries(scripts)) {
      const after = await runScript(s.start, s.actions);
      write(`script-${name}`, { start: s.start, actions: s.actions, after });
    }
  }, 300_000);

  it('writes the pure cases', async () => {
    await pureCases();
    for (const [name, list] of Object.entries(cases)) write(`pure-${name}`, list);
  }, 300_000);
});
