/**
 * Reference runs for the native (Rust) timeline editing: today's TypeScript, written to native/goldens/timeline-edit/.
 *
 * - script-<name>.json.gz: { name, start, ui, choices, steps }. `start` is a document (pixel bytes written as
 *   { $fill: [length, seed] }, byte i is (i * 31 + seed) & 255), `ui` the playhead and active layer to begin with,
 *   `choices` the remembered answers set first, `steps` the actions, each with what the store held after it.
 *   A step is { do: 'op', op, args } (op names are the exported functions of src/timeline/ops.ts, keys.ts, range.ts,
 *   layerExtras.ts, frameClipCommands.ts and src/effects/ops.ts; "$undef" stands for an undefined argument, trailing
 *   undefined ones are left off), { do: 'undo' }, { do: 'redo' }, { do: 'wait', ms } or { do: 'setUi', frame?, activeLayerId?, selection? }.
 *   `after`: { doc, ui: { frame, activeLayerId, selection, picked, clipId }, done, undone, dirty, ret?, clip? }, with the
 *   labels in the order the store lists them (done: oldest first, newest last; undone: the step the next Redo
 *   brings back first, then the ones after it, which is the order they were first done in) and byte arrays as { bytes, fnv }.
 * - core.json.gz: the pure functions called on plain documents: { fn, choices, doc, args, ret, doc_out }. `fn` is
 *   "<module>.<name>"; layers, cels and drawings are named by id in `args` and `ret` where the function takes or gives
 *   the object itself (see the notes beside each one below).
 * - index.json.gz: what is in the folder.
 *
 * Ids made while running come from a counter, `${prefix}#${n}`, started again for every script and case. The documents
 * made by the app (kitchen sink, templates) use `${prefix}~${n}`, so the two never meet. Date.now is a fake clock.
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/timeline-edit):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/timeline-edit.gen.test.ts
 */
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { produce } from 'immer';
import { describe, it, vi } from 'vitest';
import { FORMAT_VERSION } from '../../src/core/format';
import { newPixelDrawing, setUidSource } from '../../src/core/doc';
import { enterSymbol } from '../../src/core/symbols';
import { kitchenSinkDoc } from '../../src/export/kitchenSink';
import { TEMPLATES } from '../../src/templates';
import { newSpriteDoc } from '../../src/pixel/way';
import { seeded } from './geomShared';
import { docCamera, docDeep, docNested, docOffsets, docTweens, resetIds } from './poseCases';

const OUT = join(__dirname, '../../native/goldens/timeline-edit');
const run = process.env.NATIVE_GOLDENS === '1';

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
    // A w x h block that is filled (as $fill is) inside the rectangle and clear outside it.
    if ('$fillIn' in v) {
      const [w, h, seed, x0, y0, x1, y1] = v.$fillIn as number[];
      const a = new Uint8ClampedArray(w * h * 4);
      for (let y = y0; y < y1; y++) for (let x = x0; x < x1; x++) for (let c = 0; c < 4; c++) a[(y * w + x) * 4 + c] = (((y * w + x) * 4 + c) * 31 + seed) & 255;
      return a;
    }
    return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, mat(x)]));
  }
  return v;
}

/** What the store holds as plain JSON: byte arrays become { bytes, fnv }, a set its members. */
function plain<T>(v: T): any {
  const text = JSON.stringify(v, (_k, x) => {
    if (x instanceof Uint8ClampedArray || x instanceof Uint8Array) return { bytes: x.length, fnv: fnv(x) };
    if (x instanceof Uint32Array) return Array.from(x);
    if (x instanceof Set) return [...x];
    if (typeof x === 'number' && !Number.isFinite(x)) return String(x);
    return x;
  });
  return text === undefined ? null : JSON.parse(text);
}

/** A document made by the app as data a script can start from: byte arrays become { $fill }. */
function fillify(v: any, seed = { n: 0 }): any {
  if (v instanceof Uint8ClampedArray || v instanceof Uint8Array) return { $fill: [v.length, (seed.n++ * 37 + 5) & 255] };
  if (v instanceof Uint32Array) return Array.from(v);
  if (Array.isArray(v)) return v.map((x) => fillify(x, seed));
  if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).filter(([, x]) => x !== undefined).map(([k, x]) => [k, fillify(x, seed)]));
  return v;
}

const clone = <T>(v: T): T => JSON.parse(JSON.stringify(v));

// ---------------------------------------------------------------- documents to start from

const stroke = (id: string, x = 0) => ({ id, type: 'stroke', points: [{ x, y: 0, p: 0.5 }, { x: x + 10, y: 5, p: 0.5 }], color: '#1d1b26', size: 4 });
/** A vector drawing with `n` strokes. */
const vd = (id: string, n = 1) => ({ id, kind: 'vector', shapes: Array.from({ length: n }, (_, i) => stroke(`${id}s${i + 1}`, i * 20)) });
/** A pixel drawing of w x h pixels, painted. */
const pd = (id: string, seed: number, w = 8, h = 6) => ({ id, kind: 'pixel', width: w, height: h, pixels: px(w * h * 4, seed) });
const K = (id: string, start: number, length: number, drawingId: string, extra: Record<string, unknown> = {}) => ({ id, start, length, drawingId, ...extra });
const VL = (id: string, name: string, cels: unknown[], extra: Record<string, unknown> = {}) => ({ id, name, kind: 'vector', visible: true, locked: false, opacity: 1, cels, ...extra });
const PL = (id: string, name: string, cels: unknown[], extra: Record<string, unknown> = {}, pixelSize = 8) => ({ id, name, kind: 'pixel', pixelSize, visible: true, locked: false, opacity: 1, cels, ...extra });

function base(name: string, length: number, layers: unknown[], drawings: any[], extra: Record<string, unknown> = {}): any {
  return {
    format: 'frameling',
    version: FORMAT_VERSION,
    lineage: true,
    id: 'd1',
    name,
    width: 64,
    height: 48,
    fps: 12,
    length,
    background: '#ffffff',
    layers,
    drawings: Object.fromEntries(drawings.map((d) => [d.id, d])),
    clips: [],
    markers: [],
    swatches: [{ id: 'sw1', name: 'Ink', color: '#1d1b26' }],
    ...extra,
  };
}

/** Cels that hold, an automatic hold, tweens, offsets, names, an empty layer, a locked one, shared drawings, clips, markers, a play range. */
function hBasic(): any {
  return base('Basic', 24, [
    VL('A', 'Held', [K('A1', 0, 6, 'a1'), K('A2', 6, 3, 'a2', { name: 'Hello' }), K('A3', 9, 5, 'a3', { autoHold: true }), K('A4', 16, 8, 'a4', { offset: { x: 3, y: -2 } })]),
    VL('B', 'Tweens', [K('B1', 0, 4, 'b1', { tween: { ease: 'easeInOut' } }), K('B2', 4, 4, 'b2', { tween: { ease: 'linear' } }), K('B3', 8, 4, 'b3'), K('B4', 12, 12, 'b4', { autoHold: true })], { label: 'red' }),
    VL('C', 'Empty', [], { onion: false }),
    VL('D', 'Locked', [K('D1', 2, 4, 'd1'), K('D2', 10, 2, 'd2')], { locked: true, opacity: 0.5 }),
    VL('E', 'Sparse', [K('E1', 0, 1, 'e1'), K('E2', 5, 1, 'a1'), K('E3', 11, 1, 'e3'), K('E4', 20, 1, 'e4')], { reference: true }),
  ], [vd('a1', 2), vd('a2'), vd('a3', 3), vd('a4'), vd('b1'), vd('b2'), vd('b3'), vd('b4'), vd('d1'), vd('d2'), vd('e1'), vd('e3'), vd('e4')], {
    clips: [{ id: 'k1', name: 'Idle', start: 0, end: 7, loop: true }, { id: 'k2', name: 'Run', start: 8, end: 15, loop: false, repeat: 2, direction: 'reverse' }],
    markers: [{ id: 'm1', name: 'Start', frame: 0 }, { id: 'm2', name: 'Hit', frame: 11 }],
    inOut: { start: 2, end: 18 },
  });
}

/** Two pairs (one side by side, one split apart), a plain vector layer, a plain pixel layer with another pixel size. */
function hPair(): any {
  return base('Pairs', 16, [
    VL('Back', 'Back', [K('bk1', 0, 16, 'bk')]),
    PL('IP', 'Ink (pixels)', [K('P1', 0, 4, 'ip1'), K('P2', 4, 4, 'ip2'), K('P3', 8, 8, 'ip2')], { pair: 'IV' }),
    VL('IV', 'Ink (vectors)', [K('V1', 0, 4, 'iv1'), K('V2', 4, 4, 'iv2'), K('V3', 8, 8, 'iv2')], { pair: 'IP' }),
    VL('Mid', 'Mid', [K('M1', 2, 6, 'm1d')]),
    VL('XV', 'Far (vectors)', [K('XV1', 0, 8, 'xv1'), K('XV2', 8, 8, 'xv2')], { pair: 'XP' }),
    VL('Gap', 'Gap', [K('G1', 0, 3, 'bk')]),
    PL('XP', 'Far (pixels)', [K('XP1', 0, 8, 'xp1'), K('XP2', 8, 8, 'xp2')], { pair: 'XV' }),
    PL('Solo', 'Solo', [K('S1', 0, 8, 'so1'), K('S2', 8, 8, 'so2')], {}, 4),
  ], [vd('bk'), pd('ip1', 1), pd('ip2', 2), vd('iv1'), vd('iv2'), vd('m1d'), vd('xv1'), vd('xv2'), pd('xp1', 4), pd('xp2', 5), pd('so1', 6, 16, 12), pd('so2', 7, 16, 12)]);
}

/** Folders in folders, masks (show and hide), clip to below, a hidden folder and layers on the stage. */
function hFolders(): any {
  const two = (p: string, d1: string, d2: string) => [K(`${p}1`, 0, 6, d1), K(`${p}2`, 6, 6, d2)];
  return base('Folders', 12, [
    VL('Bg', 'Bg', two('Bg', 'bg1', 'bg2')),
    VL('FO', 'In outer', two('FO', 'fo1', 'fo2'), { folder: 'F1' }),
    VL('FA', 'In inner A', two('FA', 'fa1', 'fa2'), { folder: 'F2' }),
    VL('FB', 'In inner B', two('FB', 'fb1', 'fb2'), { folder: 'F2', clipToBelow: true }),
    VL('FM', 'Inner mask', two('FM', 'fm1', 'fm2'), { folder: 'F2', mask: 'show' }),
    VL('O1', 'Other 1', two('O1', 'o11', 'o12'), { folder: 'F3' }),
    VL('O2', 'Other 2', two('O2', 'o21', 'o22'), { folder: 'F3' }),
    VL('St', 'Stage', two('St', 'st1', 'st2')),
    VL('SM', 'Stage mask', two('SM', 'sm1', 'sm2'), { mask: 'hide' }),
    VL('Cl', 'Clipped', two('Cl', 'cl1', 'cl2'), { clipToBelow: true }),
  ], ['bg1', 'bg2', 'fo1', 'fo2', 'fa1', 'fa2', 'fb1', 'fb2', 'fm1', 'fm2', 'o11', 'o12', 'o21', 'o22', 'st1', 'st2', 'sm1', 'sm2', 'cl1', 'cl2'].map((id) => vd(id)), {
    folders: {
      F1: { id: 'F1', name: 'Outer', visible: true, opacity: 0.8 },
      F2: { id: 'F2', name: 'Inner', visible: true, opacity: 1, parent: 'F1' },
      F3: { id: 'F3', name: 'Other', visible: false, opacity: 1 },
    },
  });
}

/** Effect keys, animated values, and effects with no keys. */
function hEffects(): any {
  return base('Effects', 20, [
    VL('Plain', 'Plain', [K('Pl1', 0, 10, 'pl1'), K('Pl2', 10, 10, 'pl2')]),
    VL('Fx', 'Fx', [K('Fx1', 0, 20, 'fx1')], {
      effects: [
        { id: 'fxa', kind: 'blur', on: true, values: { radius: 4 }, keys: [{ frame: 0, values: { radius: 2 } }, { frame: 10, values: { radius: 8.25 } }, { frame: 19, values: { radius: 0 } }] },
        { id: 'fxb', kind: 'blur', on: true, values: { radius: 1 }, keys: [{ frame: 3, values: { radius: 1 } }, { frame: 7, values: { radius: 3 } }] },
        { id: 'fxc', kind: 'glow', on: true, values: {}, keys: [{ frame: 5, values: { radius: 2, amount: 0.5 } }, { frame: 12, values: { radius: 6, amount: 1 } }] },
        { id: 'fxd', kind: 'blur', on: true, values: { radius: 1 } },
      ],
    }),
    VL('Fx2', 'Fx 2', [K('Fy1', 0, 8, 'fy1'), K('Fy2', 12, 8, 'fy2')], { effects: [{ id: 'fxe', kind: 'shadow', on: true, values: { x: 2 }, keys: [{ frame: 2, values: { x: 2 } }, { frame: 4, values: { x: 6 } }, { frame: 18, values: { x: 0 } }] }] }),
  ], [vd('pl1'), vd('pl2'), vd('fx1'), vd('fy1'), vd('fy2')]);
}

/** One layer, a play range on it and a marker at the end: a frame on it is a frame of the whole animation. */
function hSingle(): any {
  return base('Single layer', 10, [VL('Only', 'Only', [K('o1', 0, 3, 'od1'), K('o2', 3, 3, 'od2'), K('o3', 6, 2, 'od3')])], [vd('od1'), vd('od2'), vd('od3')], {
    markers: [{ id: 'm1', name: 'End', frame: 9 }],
    inOut: { start: 2, end: 6 },
  });
}

/** Content that ends long before the animation does, with a marker and a clip in the way. */
function hTail(): any {
  return base('Tail', 30, [
    VL('T1', 'T1', [K('t1', 0, 4, 'ta1'), K('t2', 4, 4, 'ta2'), K('t3', 8, 6, 'ta3')]),
    VL('T2', 'T2', [K('u1', 2, 3, 'tb1'), K('u2', 10, 4, 'tb2')]),
  ], [vd('ta1'), vd('ta2'), vd('ta3'), vd('tb1'), vd('tb2')], {
    markers: [{ id: 'm1', name: 'Mark', frame: 10 }],
    clips: [{ id: 'k1', name: 'Part', start: 0, end: 12, loop: true }],
  });
}

/** A still: one frame, a drawing, an empty layer. */
function hStill(): any {
  return base('Still', 1, [VL('S1', 'Picture', [K('st1', 0, 1, 'sd1')]), VL('S2', 'Empty', [])], [vd('sd1', 2)], {
    markers: [{ id: 'm1', name: 'Only', frame: 0 }],
    clips: [{ id: 'k1', name: 'All', start: 0, end: 0, loop: true }],
  });
}

/** A symbol opened for editing in place: the layers are the symbol's, the scene's are set aside. */
function hEditing(): any {
  const scene = base('Editing', 12, [VL('Scene', 'Scene', [K('sc1', 0, 12, 'scd')])], [vd('scd'), vd('sy1', 2), vd('sy2'), vd('sy3')], {
    clips: [{ id: 'k1', name: 'Scene clip', start: 0, end: 5, loop: true }],
    markers: [{ id: 'm1', name: 'Scene marker', frame: 4 }],
    symbols: { s1: { id: 's1', name: 'Walker', length: 8, origin: { x: 0, y: 0 }, layers: [VL('SY1', 'Body', [K('y1', 0, 4, 'sy1'), K('y2', 4, 4, 'sy2')]), VL('SY2', 'Arm', [K('y3', 0, 8, 'sy3')])] } },
  });
  return produce(scene, (d: any) => void enterSymbol(d, 's1', { frame: 0, activeLayerId: null, matrix: [1, 0, 0, 1, 0, 0] }));
}

/** Frames on boards sharing one stack of layers: the open board's cels on the layer, the other boards' in `content.cels`. */
function hShared(): any {
  const d: any = newSpriteDoc({ way: 'boards', width: 8, height: 6 });
  const grid = { w: Math.ceil(d.width / d.layers[0].pixelSize), h: Math.ceil(d.height / d.layers[0].pixelSize) };
  d.length = 6;
  d.drawings = {};
  let n = 0;
  const add = (): string => {
    const p = newPixelDrawing(grid.w, grid.h);
    p.id = `sp${++n}`;
    p.pixels.fill((n * 41) & 255);
    d.drawings[p.id] = p;
    return p.id;
  };
  d.layers[0].id = 'SL1';
  d.layers[0].cels = [K('sh1', 0, 3, add()), K('sh2', 3, 3, add())];
  d.layers.push(VL('SL2', 'Notes', [K('sh3', 1, 4, (d.drawings.nv = vd('nv')).id)]));
  let c = 0;
  for (const a of d.artboards ?? []) {
    if (!a.content) continue;
    a.content.length = 6;
    a.content.cels = { SL1: [K(`ac${++c}`, 0, 2, add()), K(`ac${++c}`, 2, 4, add())], SL2: [K(`ac${++c}`, 3, 2, 'nv')] };
  }
  return d;
}

/** A symbol instance on a drawing: where it sits, turned, sized, slanted, see-through, tinted. */
const IN = (id: string, symbolId: string, x: number, y: number, o: { rot?: number; sx?: number; sy?: number; skew?: number; op?: number; tint?: { color: string; amount: number }; play?: string; first?: number } = {}) => ({
  id,
  type: 'instance',
  symbolId,
  transform: { x, y, rotation: o.rot ?? 0, scaleX: o.sx ?? 1, scaleY: o.sy ?? 1, skew: o.skew ?? 0 },
  opacity: o.op ?? 1,
  play: o.play ?? 'loop',
  firstFrame: o.first ?? 0,
  ...(o.tint ? { tint: o.tint } : {}),
});
const vdraw = (id: string, shapes: unknown[], extra: Record<string, unknown> = {}) => ({ id, kind: 'vector', shapes, ...extra });
const camDraw = (id: string, x: number, y: number, zoom: number, rotation: number) => ({ id, kind: 'camera', view: { x, y, zoom, rotation } });
const line = (id: string, trim?: Record<string, unknown>) => ({ ...stroke(id), ...(trim ? { trim } : {}) });

/** Rows of their own keys: symbols held and glided, a shared drawing, tints, a line drawing on, bones, a camera, a locked layer. */
function hProps(): any {
  const two = (id: string, a: Parameters<typeof IN>[4], b: Parameters<typeof IN>[4], ax = 10, bx = 80) => vdraw(id, [IN(`${id}a`, 's1', ax, 10, a), IN(`${id}b`, 's1', bx, 10, b)]);
  const bones = [
    { id: 'b1', name: 'Spine', x: 0, y: 0, angle: 0, length: 20 },
    { id: 'b2', name: 'Arm', parent: 'b1', x: 20, y: 0, angle: 0, length: 15 },
  ];
  return base('Props', 30, [
    VL('P', 'Held', [K('p1', 0, 4, 'pd1'), K('p2', 4, 4, 'pd2'), K('p3', 8, 4, 'pd3'), K('p4', 12, 2, 'pd4'), K('p5', 16, 4, 'pd5')]),
    VL('Q', 'Glide', [K('q1', 0, 6, 'qd1', { tween: { ease: 'easeInOut' } }), K('q2', 6, 6, 'qd2', { tween: { ease: 'linear' } }), K('q3', 12, 6, 'qd3'), K('q4', 18, 6, 'qd4', { tween: { ease: 'easeOut' } }), K('q5', 24, 6, 'qd5')]),
    VL('R', 'Shared', [K('r1', 0, 4, 'sh'), K('r2', 4, 4, 'sh'), K('r3', 8, 4, 'rd3'), K('r4', 12, 4, 'sh')]),
    VL('Z', 'Look', [K('z1', 0, 4, 'zd1'), K('z2', 4, 4, 'zd2'), K('z3', 8, 4, 'zd3'), K('z4', 12, 4, 'zd4')]),
    VL('T', 'Draw on', [K('t1', 0, 4, 'td1'), K('t2', 4, 4, 'td2'), K('t3', 8, 4, 'td3'), K('t4', 12, 4, 'td4')]),
    VL('Rig', 'Puppet', [K('g1', 0, 6, 'gd1', { tween: { ease: 'easeInOut' } }), K('g2', 6, 6, 'gd2', { tween: { ease: 'linear' } }), K('g3', 12, 6, 'gd3'), K('g4', 20, 4, 'gd4')], { rig: { bones } }),
    VL('Cam', 'Camera', [K('c1', 0, 6, 'ck1', { tween: { ease: 'easeInOut' } }), K('c2', 6, 6, 'ck2', { tween: { ease: 'linear', spin: 1 } }), K('c3', 12, 6, 'ck3'), K('c4', 18, 4, 'ck4'), K('c5', 24, 4, 'ck5')], { kind: 'camera', onion: false }),
    VL('Lk', 'Locked', [K('lk1', 0, 4, 'lkd1'), K('lk2', 4, 4, 'lkd2')], { locked: true }),
  ], [
    vd('syd'),
    two('pd1', {}, {}),
    two('pd2', { rot: 30 }, {}, 50),
    two('pd3', { rot: 30, op: 0.5 }, { sx: 2 }, 50, 90),
    two('pd4', { rot: 30, op: 0.5 }, { sx: 2 }, 50, 90),
    two('pd5', { rot: 90, skew: 10 }, { sx: 2, sy: 0.5 }, 0, 20),
    vdraw('qd1', [IN('qa', 's1', 10, 10)]),
    vdraw('qd2', [IN('qa', 's1', 60, 30, { rot: 45, op: 0.5 })]),
    vdraw('qd3', [IN('qa', 's1', 60, 30, { rot: 45, op: 0.5 })]),
    vdraw('qd4', [IN('qa', 's1', 100, 10, { rot: 90, sx: 1.5 })]),
    vdraw('qd5', [IN('qa', 's1', 20, 40)]),
    vdraw('sh', [IN('sa', 's1', 5, 5)]),
    vdraw('rd3', [IN('sa', 's1', 60, 5, { rot: 15 })]),
    vdraw('zd1', [IN('za', 's1', 10, 10)]),
    vdraw('zd2', [IN('za', 's1', 10, 10, { tint: { color: '#ff0000', amount: 0.5 } })]),
    vdraw('zd3', [IN('za', 's1', 10, 10, { tint: { color: '#00ff00', amount: 0.5 }, op: 0.25 })]),
    vdraw('zd4', [IN('za', 's1', 10, 10, { op: 0.25 })]),
    vdraw('td1', [line('ln1', { start: 0, end: 30, offset: 0 })]),
    vdraw('td2', [line('ln1', { start: 0, end: 60, offset: 0 })]),
    vdraw('td3', [line('ln1', { start: 10, end: 60, offset: 5, order: 'inOrder' })]),
    vdraw('td4', [line('ln1')]),
    vdraw('gd1', [stroke('gs1')], { pose: { b1: { r: 10 } } }),
    vdraw('gd2', [stroke('gs1')], { pose: { b1: { r: 40 }, b2: { r: -20, x: 2, y: 1, s: 1.5 } } }),
    vdraw('gd3', [stroke('gs1')], { pose: { b1: { r: 40 }, b2: { r: -20, x: 2, y: 1, s: 1.5 } } }),
    vdraw('gd4', [stroke('gs1')], { pose: { b2: { r: 5 } } }),
    camDraw('ck1', 160, 90, 1, 0),
    camDraw('ck2', 100, 60, 2, 30),
    camDraw('ck3', 100, 60, 2, 30),
    camDraw('ck4', 250, 60, 0.5, -45),
    camDraw('ck5', 250, 120, 0.5, -45),
    two('lkd1', {}, {}),
    two('lkd2', { rot: 30 }, {}),
  ], {
    symbols: { s1: { id: 's1', name: 'Square', length: 6, origin: { x: 0, y: 0 }, layers: [VL('SYL', 'Sq', [K('sy1', 0, 6, 'syd')])] } },
  });
}

/** A pixel drawing of w x h pixels at (x, y) on the grid, painted only inside a rectangle of it. */
const pdb = (id: string, seed: number, w: number, h: number, rect: [number, number, number, number], at: { x?: number; y?: number } = {}) => ({ id, kind: 'pixel', ...(at.x ? { x: at.x } : {}), ...(at.y ? { y: at.y } : {}), width: w, height: h, pixels: { $fillIn: [w, h, seed, ...rect] } });

/** A stroke with a brush, the way the drawing tools make one (what a shape's size and bounds are read from). */
const bstroke = (id: string, x = 0) => ({ id, type: 'stroke', points: [{ x, y: 4, p: 0.5 }, { x: x + 10, y: 12, p: 0.6 }, { x: x + 20, y: 6, p: 0.5 }], color: '#1d1b26', opacity: 1, brush: { size: 4, thinning: 0.4, smoothing: 0.5, streamline: 0.5, taperStart: 0, taperEnd: 0, capStart: true, capEnd: true } });
const vdb = (id: string, n = 1) => ({ id, kind: 'vector', shapes: Array.from({ length: n }, (_, i) => bstroke(`${id}s${i + 1}`, i * 12)) });

/** What making in-betweens reads: plain drawings, symbols, a one-frame key, a lone long key, an empty drawing, one drawing on two keys, pixel art, a camera, a skeleton, a locked layer. */
function hTween(): any {
  const bones = [{ id: 'b1', name: 'Spine', x: 0, y: 0, angle: 0, length: 20 }];
  return base('Tweens here', 20, [
    VL('Vec', 'Vec', [K('v1', 0, 4, 'va'), K('v2', 4, 4, 'vb'), K('v3', 10, 3, 'vc')]),
    VL('Sym', 'Sym', [K('s1k', 0, 4, 'sa'), K('s2k', 4, 4, 'sb', { tween: { ease: 'linear', spin: 1 } }), K('s3k', 8, 4, 'sc')]),
    VL('One', 'One', [K('o1', 3, 1, 'oa')]),
    VL('Lone', 'Lone', [K('l1', 0, 6, 'la')]),
    VL('Blank', 'Blank', [K('b1', 0, 4, 'ba')]),
    VL('Same', 'Same', [K('m1', 0, 4, 'ma'), K('m2', 4, 4, 'ma')]),
    PL('Pix', 'Pix', [K('x1', 0, 4, 'xa'), K('x2', 4, 4, 'xb'), K('x3', 10, 3, 'xc')], { onion: false }),
    PL('PixOne', 'PixOne', [K('y1', 0, 6, 'ya')], { opacity: 0.5 }),
    PL('PixBlank', 'PixBlank', [K('z1', 0, 4, 'za'), K('z2', 4, 4, 'zb')]),
    PL('PixShared', 'PixShared', [K('w1', 0, 4, 'wa'), K('w2', 4, 4, 'wa'), K('w3', 8, 4, 'wb')], { paletteLock: true }),
    VL('Cam', 'Camera', [K('c1', 0, 6, 'ck1'), K('c2', 6, 6, 'ck2'), K('c3', 12, 6, 'ck3')], { kind: 'camera', onion: false }),
    VL('Rig', 'Puppet', [K('g1', 0, 6, 'gd1'), K('g2', 6, 6, 'gd2')], { rig: { bones } }),
    VL('Lk', 'Locked', [K('lk1', 0, 4, 'lkd1'), K('lk2', 4, 4, 'lkd2')], { locked: true }),
  ], [
    vdb('va', 2), vdb('vb'), vdb('vc', 3),
    vdraw('sa', [IN('sia', 's1', 10, 10), bstroke('ss1', 30)]), vdraw('sb', [IN('sib', 's1', 40, 20, { rot: 30 })]), vdraw('sc', [IN('sic', 's1', 20, 30)]),
    vdb('oa'), vdb('la', 2), vdraw('ba', []), vdb('ma'),
    pdb('xa', 3, 8, 6, [1, 1, 6, 5]), pdb('xb', 5, 6, 4, [0, 0, 4, 3], { x: 2, y: 1 }), pdb('xc', 7, 8, 6, [2, 2, 5, 4]),
    pdb('ya', 9, 8, 6, [0, 0, 8, 6]),
    { id: 'za', kind: 'pixel', width: 0, height: 0, pixels: px(0, 0) }, pdb('zb', 11, 8, 6, [0, 0, 3, 3]),
    pdb('wa', 13, 4, 4, [0, 0, 4, 4], { x: 3, y: 2 }), pdb('wb', 15, 8, 6, [1, 0, 7, 6]),
    camDraw('ck1', 32, 24, 1, 0), camDraw('ck2', 20, 12, 2, 30), camDraw('ck3', 40, 30, 0.5, -45),
    vdraw('gd1', [bstroke('gs1')], { pose: { b1: { r: 10 } } }), vdraw('gd2', [bstroke('gs1')], { pose: { b1: { r: 40 } } }),
    vdb('lkd1'), vdb('lkd2'), vdb('syd'),
  ], {
    symbols: { s1: { id: 's1', name: 'Square', length: 6, origin: { x: 0, y: 0 }, layers: [VL('SYL', 'Sq', [K('sy1', 0, 6, 'syd')])] } },
    swatches: [{ id: 'sw1', name: 'Ink', color: '#1d1b26' }],
  });
}

/** One picture, drawn on one frame: a vector still, and a pixel still (animation can be added to either). */
/** Reference layers: one with two pictures (one from frame 6), one turned and set to show only on some frames, and a plain drawing layer. */
function hReference(): any {
  return base('References', 12, [
    VL('Ref', 'Ref', [K('r1', 0, 12, 'ra')], { reference: true, opacity: 0.6, picture: { x: 10, y: 12, scale: 0.5, shots: [{ picture: 'p1', start: 0 }, { picture: 'p2', start: 6 }] } }),
    VL('Ref2', 'Ref2', [K('r2', 0, 12, 'rb')], { reference: true, opacity: 0.6, visible: false, picture: { x: 30, y: 8, scale: 2, turn: 40, shots: [{ picture: 'p2', start: 0, length: 8 }] } }),
    VL('Art', 'Art', [K('a1', 0, 12, 'aa')]),
  ], [vdb('ra'), vdb('rb'), vdb('aa')], {
    pictures: [{ id: 'p1', name: 'sheet.png', mime: 'image/png', width: 400, height: 200 }, { id: 'p2', name: 'tall.jpg', mime: 'image/jpeg', width: 100, height: 300 }],
  });
}
/** Notes: one of each pin (page, frame, layer), one done, one with an answer; two layers, one that only has drawings on some frames. */
function hNotes(): any {
  return base('Notes here', 12, [VL('Ink', 'Ink', [K('i1', 0, 12, 'ia')]), VL('Late', 'Late', [K('l1', 4, 4, 'ib')])], [vdb('ia'), vdb('ib')], {
    notes: [
      { id: 'n1', x: 10, y: 12, text: 'Page note', by: 'Sam', at: 1000 },
      { id: 'n2', x: 20, y: 8, text: 'Frame four\nsecond line', pin: 'frame', frame: 3, at: 2000, done: true },
      { id: 'n3', x: 5, y: 30, text: 'On the late layer', pin: 'layer', layer: 'Late', at: 3000, replies: [{ id: 'r1', text: 'Seen it', by: 'Ash', at: 3500 }] },
      { id: 'n4', x: 40, y: 20, text: 'Frame nine', pin: 'frame', frame: 8, at: 1500 },
    ],
  });
}
/** Marks over the picture: an arrow on a frame, a ring on the page, words on a layer, a scribble on another frame; two layers, one with drawings on some frames only. */
function hMarks(): any {
  return base('Marks here', 12, [VL('Ink', 'Ink', [K('i1', 0, 12, 'ia')]), VL('Late', 'Late', [K('l1', 4, 4, 'ib')])], [vdb('ia'), vdb('ib')], {
    marks: [
      { id: 'a1', kind: 'arrow', pts: [10, 10, 60, 30], pin: 'frame', frame: 0 },
      { id: 'c1', kind: 'circle', pts: [20, 20, 80, 70], color: '#3b82f6' },
      { id: 't1', kind: 'text', pts: [5, 40], text: 'Too stiff here', w: 5, pin: 'layer', layer: 'Late' },
      { id: 's1', kind: 'scribble', pts: [0, 0, 10, 5, 20, 0, 30, 5], pin: 'frame', frame: 5, color: '#2ec27e' },
    ],
  });
}
function hOnePicture(): any {
  return base('A still', 1, [VL('Line', 'Line', [K('l1', 0, 1, 'la')])], [vdb('la', 2)], { animated: false });
}
function hPixelOnePicture(): any {
  return base('A pixel still', 1, [PL('Pix', 'Pix', [K('x1', 0, 1, 'xa')])], [pdb('xa', 3, 8, 6, [1, 1, 6, 5])]);
}
/** Symbols to make, open, swap and tidy, and in-betweens to ease and take off: the Sym row's symbols, a frame by frame row, a row that shares a drawing, a bones row, a locked row. */
function hSymbols(): any {
  const d = hTween();
  d.name = 'Symbols here';
  d.symbols.s2 = { id: 's2', name: 'Ring', length: 4, origin: { x: 5, y: 5 }, layers: [VL('SY2L', 'Ring', [K('sy2', 0, 4, 'syd2')])] };
  d.symbols.s3 = { id: 's3', name: 'Spare', length: 2, origin: { x: 0, y: 0 }, layers: [VL('SY3L', 'Spare', [K('sy3', 0, 2, 'syd3')])] };
  d.layers.push(
    VL('Anim', 'Anim', [K('a1', 0, 2, 'aa'), K('a2', 2, 2, 'ab', { tween: { ease: 'easeIn' } }), K('a3', 4, 3, 'ac')]),
    VL('Echo', 'Echo', [K('e1', 0, 3, 'ab')]),
    VL('Gaps', 'Gaps', [K('g1', 1, 2, 'ga', { autoHold: true }), K('g2', 6, 2, 'gb')]),
  );
  for (const x of [vdb('aa', 2), vdb('ab', 3), vdb('ac'), vdb('ga'), vdb('gb', 2), vdb('syd2'), vdb('syd3')]) d.drawings[x.id] = x;
  return d;
}

/** The pairs document with strokes made the way the tools make them (a paste across kinds draws them). */
function hCross(): any {
  const d = hPair();
  d.name = 'Across kinds';
  for (const [id, dr] of Object.entries<any>(d.drawings)) if (dr.kind === 'vector') d.drawings[id] = vdb(id, dr.shapes.length);
  return d;
}

interface DocDef {
  name: string;
  start: any;
  /** Small enough for the pure cases, which carry the document in and out. */
  small: boolean;
}
const DOCS: DocDef[] = [];

function buildDocs(): void {
  DOCS.length = 0;
  const when = vi.spyOn(Date, 'now').mockReturnValue(Date.UTC(2026, 10, 30));
  const rnd = vi.spyOn(Math, 'random').mockImplementation(seeded(99));
  const withCounter = (f: () => any): any => {
    let n = 0;
    setUidSource((p) => `${p}~${++n}`);
    resetIds();
    try {
      return fillify(f());
    } finally {
      setUidSource(null);
    }
  };
  const add = (name: string, make: () => any) => {
    const start = withCounter(make);
    const size = JSON.stringify(start).length;
    DOCS.push({ name, start, small: size <= SMALL_BYTES });
  };
  add('kitchen-sink', kitchenSinkDoc);
  for (const t of ['run-cycle', 'sparkle-fx', 'hero-sprites', 'puppet', 'camera-parallax', 'blink']) add(`template-${t}`, () => TEMPLATES.find((x) => x.id === t)!.make());
  add('tweens', docTweens);
  add('offsets', docOffsets);
  add('camera', docCamera);
  add('nested', docNested);
  add('deep', docDeep);
  add('h-basic', hBasic);
  add('h-pair', hPair);
  add('h-folders', hFolders);
  add('h-effects', hEffects);
  add('h-single', hSingle);
  add('h-tail', hTail);
  add('h-still', hStill);
  add('h-editing', hEditing);
  add('h-shared', hShared);
  add('h-props', hProps);
  add('h-tween', hTween);
  add('h-symbols', hSymbols);
  add('h-one-picture', hOnePicture);
  add('h-reference', hReference);
  add('h-notes', hNotes);
  add('h-marks', hMarks);
  add('h-pixel-one-picture', hPixelOnePicture);
  add('h-cross', hCross);
  when.mockRestore();
  rnd.mockRestore();
}

const SMALL_BYTES = 11000;
const docOf = (name: string): any => DOCS.find((d) => d.name === name)!.start;

// ---------------------------------------------------------------- the same code the app runs, fresh, in the app's order

type Env = Awaited<ReturnType<typeof fresh>>;

async function fresh() {
  vi.resetModules();
  const store = await import('../../src/core/store');
  const docm = await import('../../src/core/doc');
  // The settlers, in the order the app registers them.
  await import('../../src/artboards/variations');
  await import('../../src/timeline/pairs');
  await import('../../src/animation/settle');
  await import('../../src/text/onPathSettle');
  const tlops = await import('../../src/timeline/ops');
  await import('../../src/timeline/choices');
  const choices = await import('../../src/core/choices');
  // Where `effects.maskLeavesFolder` and `draw.newLayerMode` are registered.
  await import('../../src/effects/commands');
  await import('../../src/tools/merge-mode');
  const keys = await import('../../src/timeline/keys');
  const effOps = await import('../../src/effects/ops');
  const range = await import('../../src/timeline/range');
  const state = await import('../../src/timeline/state');
  const clipc = await import('../../src/timeline/frameClipCommands');
  const extras = await import('../../src/timeline/layerExtras');
  const core = await import('../../src/timeline/edit-core');
  const offset = await import('../../src/timeline/offset-core');
  const tidy = await import('../../src/timeline/tidyEnd');
  const inout = await import('../../src/timeline/inout');
  const effEdit = await import('../../src/effects/edit');
  const effModel = await import('../../src/effects/model');
  const pairs = await import('../../src/core/pairs');
  const frameClip = await import('../../src/timeline/frameClip');
  const tracks = await import('../../src/timeline/tracks');
  const scope = await import('../../src/core/clipScope');
  const anywhere = await import('../../src/ui/drawAnywhere');
  const mode = await import('../../src/ui/drawingMode');
  const symops = await import('../../src/symbols/ops');
  const motionops = await import('../../src/symbols/motion-ops');
  const trimm = await import('../../src/trim/model');
  const animation = await import('../../src/animation/ops');
  const refm = await import('../../src/reference/model');
  const notem = await import('../../src/notes/model');
  await import('../../src/notes/marksChoices');
  const marksops = await import('../../src/notes/marksOps');
  const marksstate = await import('../../src/notes/marksState');
  const rec = await import('../../src/symbols/recording');
  const toolset = await import('../../src/tools/settings');
  const ids = () => {
    let n = 0;
    docm.setUidSource((prefix) => `${prefix}#${++n}`);
  };
  return { store, docm, choices, state, clipc, core, offset, tidy, inout, effEdit, effModel, pairs, frameClip, tracks, scope, keys, range, ids, tlops, effOps, extras, anywhere, mode, symops, motionops, trimm, animation, refm, notem, marksops, marksstate, rec, toolset };
}

/** Every op a script can name, by name. */
function opTable(E: Env): Record<string, (...a: any[]) => unknown> {
  const t: Record<string, (...a: any[]) => unknown> = {};
  const take = (mod: any, names: string[]) => {
    for (const n of names) {
      if (typeof mod[n] !== 'function') throw new Error(`no op ${n}`);
      t[n] = mod[n];
    }
  };
  take(E.tlops, ['newBlankKey', 'duplicateKey', 'makeOwnDrawing', 'clearKey', 'deleteKey', 'insertFrame', 'removeFrame', 'insertFrameAll', 'removeFrameAll', 'setExposure', 'moveCel', 'resizeCel', 'addVectorLayer', 'addPixelLayer', 'deleteLayer', 'deletePair', 'renamePair', 'unpairLayers', 'duplicateLayer', 'renameLayer', 'reorderLayer', 'stepLayer', 'setLayerVisible', 'setPairVisible', 'setPairLocked', 'swapPairOrder', 'setLayerLocked', 'setLayerOnion', 'setLayerReference', 'toggleLayerReference', 'setLayerOpacity', 'toggleLayerVisible', 'toggleLayerLocked', 'setFps', 'setDocLength', 'addClip', 'duplicateClip', 'renameCel', 'renameClip', 'setClipRange', 'setClipLoop', 'setClipDirection', 'setClipRepeat', 'removeClip', 'addMarker', 'renameMarker', 'moveMarker', 'removeMarker', 'nudgeKey', 'resetKeyOffset', 'setKeyOffset', 'nudgeFolder', 'resetFolderOffset', 'tidyEnd']);
  take(E.keys, ['moveKeys', 'scaleKeys', 'deleteKeys']);
  take(E.effOps, ['addEffect', 'removeEffect', 'moveEffect', 'setEffectOn', 'setEffectValue', 'setEffectAnimated', 'removeEffectKey', 'resetEffect', 'resetLook', 'setBlend', 'setClip', 'setMask', 'useAsMask', 'setMaskOn', 'flipMask', 'addMask', 'makeFolder', 'ungroupFolder', 'renameFolder', 'setFolderVisible', 'setFolderOpacity', 'moveLayerInto', 'moveNode', 'stepNode', 'nestNode', 'outdentNode']);
  take(E.range, ['setIn', 'setOut', 'clearInOut', 'setInOut']);
  take(E.clipc, ['copyKeys', 'cutKeys', 'pasteKeys']);
  take(E.extras, ['toggleSolo']);

  // Draw anywhere, the Pixels | Vectors switch and in-betweens: the app's own functions, by the names they have there.
  t.addHalfNow = () => void E.anywhere.addHalfNow();
  t.beginStroke = (tool: string, layers: string[]) => E.anywhere.beginStroke({ id: tool, layers: layers as never });
  t.pressSide = (side: 'pixel' | 'vector') => void E.mode.pressSide(side);
  t.goToSide = (side: 'pixel' | 'vector') => void E.mode.goToSide(side);
  t.makeMotion = (id: string, layerId?: string, frame?: number) => E.motionops.makeMotion(id as never, layerId, frame);
  t.makeTween = (layerId?: string, frame?: number, kind?: 'classic' | 'shape') => E.symops.makeTween(layerId, frame, kind);
  // The path the in-betweens follow: a line drawn by hand (simplified at the zoom it was drawn at), or the picked line.
  t.drawMotionPath = (pts: { x: number; y: number }[], zoom: number) => E.symops.setMotionPath(E.symops.simplify(pts, 1.5 / zoom));
  t.setMotionPath = (pts: { x: number; y: number }[]) => E.symops.setMotionPath(pts);
  t.pathFromSelection = () => E.symops.pathFromSelection();
  t.clearMotionPath = () => E.symops.clearMotionPath();
  // Lines that draw themselves: the model's own functions inside the same undo steps the Draw on panel and commands make.
  t.drawLine = (way: 'on' | 'off', layerId: string, frame: number, lines: string[], frames: number, order?: 'inOrder') => {
    let out: unknown = null;
    E.store.store().update(way === 'on' ? 'Make the line draw itself' : 'Make the line erase itself', (doc: any) => void (out = E.trimm.drawLineOn(doc, layerId, frame, lines, way, frames, order)));
    return typeof out === 'string' ? out : null;
  };
  t.setTrim = (layerId: string, frame: number, lines: string[], patch: Record<string, unknown>) => {
    let out: unknown = null;
    const part = patch.start !== undefined ? 's' : patch.end !== undefined ? 'e' : patch.offset !== undefined ? 'o' : 'x';
    E.store.store().update('Change how much of the line shows', (doc: any) => void (out = E.trimm.setTrimAt(doc, layerId, frame, lines, patch as never)), { coalesce: `trim-${part}-${frame}-${lines.join(',')}` });
    return typeof out === 'string' ? out : null;
  };
  t.showWhole = (layerId: string, lines: string[]) => {
    E.store.store().update('Show the whole line', (doc: any) => void E.trimm.clearTrims(doc, layerId, lines));
    return null;
  };
  // Reference pictures: the model's own functions, inside the undo steps the commands make (the file reading is the app's).
  const refEdit = (label: string, id: string, fn: (l: any, d: any) => void) =>
    E.store.store().update(label, (d: any) => {
      const l = d.layers.find((x: any) => x.id === id);
      if (l?.picture) fn(l, d);
    });
  t.fitPicture = (id: string, how: 'fit' | 'fill') => {
    refEdit(how === 'fit' ? 'Fit reference to the page' : 'Fill the page with the reference', id, (l, d) => {
      const first = l.picture.shots[0];
      const pic = first ? d.pictures?.find((p: any) => p.id === first.picture) : undefined;
      if (!pic) return;
      const { x, y, scale } = (how === 'fit' ? E.refm.fitPlacement : E.refm.fillPlacement)(pic, d);
      l.picture = E.refm.withPlacement(l.picture, { x, y, scale, turn: 0 });
    });
    return null;
  };
  t.resetPicture = (id: string) => {
    refEdit('Reset reference picture', id, (l, d) => void (l.picture = E.refm.withPlacement(l.picture, { x: d.width / 2, y: d.height / 2, scale: 1, turn: 0 })));
    return null;
  };
  t.showPictureFrom = (id: string, frame: number, pic: any) => {
    refEdit(`Picture from frame ${frame + 1}`, id, (l, d) => {
      if (!d.pictures?.some((x: any) => x.id === pic.id)) (d.pictures ??= []).push(pic);
      l.picture.shots = E.refm.putShot(l.picture.shots, frame, pic.id);
    });
    return null;
  };
  t.removePictureFrom = (id: string, frame: number) => {
    const l = E.store.store().get().doc.layers.find((x: any) => x.id === id);
    if (!l?.picture || l.picture.shots.length < 2 || !l.picture.shots.some((s: any) => s.start === frame)) return false;
    refEdit(`Remove picture at frame ${frame + 1}`, id, (lay) => void (lay.picture.shots = E.refm.dropShot(lay.picture.shots, frame)));
    return true;
  };
  t.toggleReference = () => {
    const layers = E.store.store().get().doc.layers.filter((l: any) => l.picture);
    const hide = layers.some((l: any) => l.visible);
    for (const l of layers) if (l.visible === hide) E.tlops.setLayerVisible(l.id, !hide);
    return null;
  };
  // Marks: the pen's own functions, in the order the Marks tool calls them (down, the moves, up). `pts` is the route the pen took.
  t.markStroke = (kind: 'arrow' | 'circle' | 'scribble', pts: number[], zoom: number, shift?: boolean) => {
    E.marksops.beginStroke(kind, pts[0], pts[1]);
    for (let i = 2; i + 1 < pts.length; i += 2) E.marksops.moveStroke(pts[i], pts[i + 1], { shift: !!shift, zoom });
    E.marksops.finishStroke(zoom);
    return E.marksstate.getMarksState().pending.length;
  };
  t.markWords = (x: number, y: number, text: string) => {
    E.marksops.beginText(x, y);
    E.marksops.typeText(text);
    E.marksops.finishText();
    return null;
  };
  t.markPen = (patch: { color?: string; w?: number }) => void E.marksstate.setMarksSaved(patch);
  t.eraseMark = (x: number, y: number, zoom: number) => E.marksops.eraseAt(x, y, zoom);
  t.eraseMarksAlong = (pts: number[], zoom: number) => pts.reduce((n, _, i) => (i % 2 === 0 && E.marksops.eraseAt(pts[i], pts[i + 1], zoom) ? n + 1 : n), 0);
  t.removeMark = (id: string) => void E.marksops.removeMark(id);
  t.clearMarks = (scope: 'frame' | 'all') => E.marksops.clearMarks(scope);
  // Record a move: what the tool does, in its own order (press, follow the hand live, take that back, make the keys).
  const takeInfo = () => {
    const k = E.rec.getTake();
    return k ? { start: k.start, keys: k.keys, frames: k.frames } : null;
  };
  t.recordMove = (samples: { t: number; x: number; y: number }[], set?: { detail?: number; keep?: string; face?: boolean }) => {
    if (set) E.toolset.setToolSettings({ ...(set.detail !== undefined ? { recordDetail: set.detail } : {}), ...(set.keep !== undefined ? { recordKeep: set.keep } : {}), ...(set.face !== undefined ? { recordFace: set.face } : {}) });
    E.rec.clearTake();
    const w = E.rec.recordWhere();
    if (!w) return 'Add a layer first, then draw something to move.';
    const st = E.store.store();
    const { ui, doc } = st.get();
    const saved = { frame: ui.frame, activeLayerId: ui.activeLayerId, selection: [...ui.selection] };
    const mark = E.rec.historyMark();
    const r = E.rec.beginLive(w);
    if ('why' in r) return r.why;
    st.setUi({ activeLayerId: r.live.layerId, selection: r.live.targets, playing: false });
    for (const s of samples) {
      const f = r.live.start + Math.floor(Math.min(30, s.t) * doc.fps);
      st.setUi({ frame: f, selection: r.live.targets });
      E.rec.moveLive(r.live, s.x - samples[0].x, s.y - samples[0].y, f);
    }
    E.rec.backTo(mark);
    st.setUi({ ...saved, playing: false });
    E.rec.commitTake(samples, w, saved);
    return takeInfo();
  };
  t.retuneRecord = (set: { detail?: number; keep?: string; face?: boolean }) => {
    E.rec.changeRecordSetting({ ...(set.detail !== undefined ? { recordDetail: set.detail } : {}), ...(set.keep !== undefined ? { recordKeep: set.keep } : {}), ...(set.face !== undefined ? { recordFace: set.face } : {}) } as never);
    return takeInfo();
  };
  t.recordAgain = () => void E.rec.recordAgain();
  // Notes: the model's own functions, inside the undo steps the notes commands and panel make (the open card is the app's).
  const noteChange = (id: string, patch: Record<string, unknown>, label: string, coalesce?: string) =>
    E.store.store().update(label, (d: any) => {
      const n = d.notes?.find((x: any) => x.id === id);
      if (!n) return;
      for (const [k, v] of Object.entries(patch)) {
        if (v === undefined) delete n[k];
        else n[k] = v;
      }
    }, coalesce ? { coalesce } : {});
  t.addNote = (note: any) => void E.store.store().update('Add note', (d: any) => void (d.notes ??= []).push(note));
  t.writeNote = (id: string, text: string) => noteChange(id, { text: text.slice(0, E.notem.MAX_TEXT) }, 'Edit note', `note-text:${id}`);
  t.moveNote = (id: string, x: number, y: number) => noteChange(id, { x: Math.round(x * 10) / 10, y: Math.round(y * 10) / 10 }, 'Move note', `note-move:${id}`);
  t.tickNote = (id: string, done: boolean) => noteChange(id, { done: done ? true : undefined }, done ? 'Tick off note' : 'Reopen note');
  t.repinNote = (id: string, pin: 'page' | 'frame' | 'layer', frame: number, layer?: string) => {
    const n = E.store.store().get().doc.notes?.find((x: any) => x.id === id);
    if (!n) return;
    const next = E.notem.repinned(n, pin, { frame, layer });
    noteChange(id, { pin: next.pin, frame: next.frame, layer: next.layer }, 'Pin note');
  };
  t.answerNote = (id: string, text: string, by: string, at: number) => {
    const n = E.store.store().get().doc.notes?.find((x: any) => x.id === id);
    const tx = text.trim().slice(0, E.notem.MAX_TEXT);
    if (!tx || !n || (n.replies?.length ?? 0) >= E.notem.MAX_REPLIES) return false;
    noteChange(id, { replies: [...(n.replies ?? []), { id: E.docm.uid('r'), text: tx, ...(by ? { by } : {}), at }] }, 'Answer note');
    return true;
  };
  t.removeNote = (id: string) =>
    void E.store.store().update('Remove note', (d: any) => {
      if (!d.notes) return;
      d.notes = d.notes.filter((n: any) => n.id !== id);
      if (!d.notes.length) delete d.notes;
    });
  t.clearDoneNotes = () => {
    const n = E.store.store().get().doc.notes?.filter((x: any) => x.done).length ?? 0;
    if (!n) return 0;
    E.store.store().update('Remove finished notes', (d: any) => {
      d.notes = d.notes?.filter((x: any) => !x.done);
      if (!d.notes?.length) delete d.notes;
    });
    return n;
  };
  t.addAnimation = () => void E.animation.addAnimationNow();
  t.hideAnimation = () => void E.animation.hideAnimationNow();
  t.makeMotion = (id: string, layerId?: string, frame?: number) => E.motionops.makeMotion(id as never, layerId, frame);
  t.makeSymbolFromFrames = (layerId?: string, celIds?: string[], name?: string) => E.symops.makeSymbolFromFrames({ layerId, celIds, name });
  t.makeSymbolFromPixels = (layerId?: string, name?: string) => E.symops.makeSymbolFromPixels(layerId, name);
  t.editInstance = (id?: string) => E.symops.editInstance(id);
  t.editSymbol = (id: string) => E.symops.editSymbol(id);
  t.leaveSymbol = (levels?: number) => E.symops.leaveSymbol(levels);
  t.swapSymbol = (to: string) => E.symops.swapSymbol(to);
  t.resetTransform = () => E.symops.resetTransform();
  t.deleteUnused = (id?: string) => E.symops.deleteUnused(id);
  t.removeTween = (layerId?: string, frame?: number) => E.symops.removeTween(layerId, frame);
  t.setEase = (e: unknown) => E.symops.setEase(e as never);
  return t;
}

// ---------------------------------------------------------------- steps and scripts

type Step =
  | { do: 'op'; op: string; args: unknown[] }
  | { do: 'undo' }
  | { do: 'redo' }
  | { do: 'wait'; ms: number }
  | { do: 'setUi'; frame?: number; activeLayerId?: string | null; selection?: string[] };

interface UiStart {
  frame: number;
  activeLayerId: string | null;
}

interface ScriptSpec {
  name: string;
  doc: string;
  ui: UiStart;
  choices: Record<string, string>;
  /** Steps written by hand, or a generator that chooses each from the document as it is. */
  steps?: Step[];
  walk?: { seed: number; count: number; props?: boolean };
}

const U = '$undef';
const op = (name: string, ...args: unknown[]): Step => ({ do: 'op', op: name, args: trimArgs(args) });
const undo: Step = { do: 'undo' };
const redo: Step = { do: 'redo' };
const wait = (ms: number): Step => ({ do: 'wait', ms });
const at = (patch: { frame?: number; activeLayerId?: string | null; selection?: string[] }): Step => ({ do: 'setUi', ...patch });

function trimArgs(args: unknown[]): unknown[] {
  const out = [...args];
  while (out.length && (out[out.length - 1] === U || out[out.length - 1] === undefined)) out.pop();
  return out.map((a) => (a === undefined ? U : a));
}

const unArg = (a: unknown) => (a === U ? undefined : a);

let randomCalls = 0;
let threw = 0;

interface Done {
  file: any;
  steps: number;
}

/**
 * A stand-in for the canvas that draws shapes into pixels on a paste across kinds. A real canvas draws curves a little differently on
 * every machine, so what is held here is everything round the drawing (the grid it is laid on, hardening, trimming, the keys that come
 * out): the stand-in answers with a made-up picture, a function of its size alone, that has solid, clear and part see-through pixels.
 * The Rust side makes the same picture (`StubRaster` in `fl-doc/tests/timeline_edit.rs`).
 */
function stubPicture(w: number, h: number): Uint8ClampedArray {
  const out = new Uint8ClampedArray(w * h * 4);
  for (let i = 0; i < w * h; i++) {
    out[i * 4] = (i * 7) & 255;
    out[i * 4 + 1] = (i * 13 + 5) & 255;
    out[i * 4 + 2] = (i * 29 + 9) & 255;
    out[i * 4 + 3] = (i * 53 + 17) & 255;
  }
  return out;
}
class StubCanvas {
  constructor(
    public width: number,
    public height: number,
  ) {}
  getContext(): unknown {
    const self = this;
    return new Proxy({}, {
      get: (_t, k) => (k === 'getImageData' ? (_x: number, _y: number, w: number, h: number) => ({ data: stubPicture(w, h), width: w, height: h }) : k === 'canvas' ? self : () => undefined),
      set: () => true,
    });
  }
}

/** Runs a script on a fresh store, and writes down what the store held after every step. */
async function runSpec(spec: ScriptSpec): Promise<Done> {
  vi.stubGlobal('OffscreenCanvas', StubCanvas);
  vi.stubGlobal('Path2D', class { addPath() {} moveTo() {} lineTo() {} quadraticCurveTo() {} bezierCurveTo() {} closePath() {} arc() {} rect() {} ellipse() {} });
  const E = await fresh();
  E.ids();
  let now = 1_000_000;
  const spyNow = vi.spyOn(Date, 'now').mockImplementation(() => now);
  const spyRnd = vi.spyOn(Math, 'random').mockImplementation(() => {
    randomCalls++;
    return 0.5;
  });
  E.store.setHistorySteps(300);
  const ops = opTable(E);
  const start = clone(docOf(spec.doc));
  const steps: any[] = [];
  try {
    for (const [id, v] of Object.entries(spec.choices)) E.choices.setChoice(id, v);
    E.store.resetStore(mat(clone(start)));
    E.store.store().setUi({ frame: spec.ui.frame, activeLayerId: spec.ui.activeLayerId });
    const g = spec.walk ? new Walker(E, spec.walk.seed, !!spec.walk.props) : null;
    const hand = spec.steps ?? [];
    for (let i = 0; g ? i < spec.walk!.count : i < hand.length; i++) {
      const step: Step | null = g ? g.next() : hand[i];
      if (!step) continue;
      let ret: unknown;
      let hasRet = false;
      try {
        if (step.do === 'op') {
          const fn = ops[step.op];
          if (!fn) throw new Error(`no op ${step.op}`);
          ret = fn(...step.args.map(unArg));
          hasRet = true;
        } else if (step.do === 'undo') E.store.store().undo();
        else if (step.do === 'redo') E.store.store().redo();
        else if (step.do === 'wait') now += step.ms;
        else {
          const { do: _do, ...patch } = step;
          E.store.store().setUi(patch);
        }
      } catch (e) {
        // A walk may pick something that throws; it is left out. A written script must not.
        if (!g) throw new Error(`script ${spec.name} step ${i} (${JSON.stringify(step)}): ${(e as Error).message}\n${(e as Error).stack}`);
        threw++;
        continue;
      }
      now += 10;
      const s = E.store.store();
      const st = s.get();
      const { done, undone } = s.historyList();
      const clip = E.clipc.frameClipForTests();
      steps.push({
        ...step,
        after: {
          doc: plain(st.doc),
          ui: { frame: st.ui.frame, activeLayerId: st.ui.activeLayerId, selection: [...st.ui.selection], picked: [...E.state.tl().keys], clipId: E.state.tl().clipId ?? null },
          done: done.map((e) => e.label),
          undone: undone.map((e) => e.label),
          dirty: st.ui.dirty,
          ...(hasRet ? { ret: ret === undefined ? null : plain(ret) } : {}),
          ...(clip ? { clip: plain(clip) } : {}),
        },
      });
      if (g) g.after(step, hasRet ? ret : undefined);
    }
  } finally {
    spyNow.mockRestore();
    spyRnd.mockRestore();
    vi.unstubAllGlobals();
    E.docm.setUidSource(null);
  }
  return { file: { name: spec.name, start, ui: spec.ui, choices: spec.choices, steps }, steps: steps.length };
}

// ---------------------------------------------------------------- random walks

class Walker {
  rnd: () => number;
  E: Env;
  ops: Record<string, (...a: any[]) => unknown>;
  lastOk = true;
  /** Mostly picks and moves a row's own keys (the property walks). */
  props = false;
  constructor(E: Env, seed: number, props = false) {
    this.E = E;
    this.rnd = seeded(seed);
    this.ops = opTable(E);
    this.props = props;
  }
  int(a: number, b: number) {
    return a + Math.floor(this.rnd() * (b - a + 1));
  }
  chance(p: number) {
    return this.rnd() < p;
  }
  pick(list: readonly any[]): any {
    return list[Math.floor(this.rnd() * list.length)];
  }
  get doc(): any {
    return this.E.store.store().get().doc;
  }
  get ui(): any {
    return this.E.store.store().get().ui;
  }
  after(_step: Step, _ret: unknown) {}

  layer(filter: (l: any) => boolean = () => true, missing = 0.04): string {
    const list = this.doc.layers.filter(filter);
    if (!list.length || this.chance(missing)) return 'nope';
    return this.pick(list).id;
  }
  /** The active layer most of the time, or one of the others. */
  layerOrActive(filter: (l: any) => boolean = () => true): string {
    const a = this.doc.layers.find((l: any) => l.id === this.ui.activeLayerId && filter(l));
    return a && this.chance(0.4) ? a.id : this.layer(filter);
  }
  optLayer(filter: (l: any) => boolean = () => true): string {
    return this.chance(0.3) ? U : this.layerOrActive(filter);
  }
  find(id: string): any {
    return this.doc.layers.find((l: any) => l.id === id);
  }
  cel(layerId: string): any {
    const l = this.find(layerId);
    return l?.cels.length ? this.pick(l.cels) : null;
  }
  frame(layerId?: string, missing = 0.06): number {
    const d = this.doc;
    const l = layerId ? this.find(layerId) : null;
    const r = this.rnd();
    if (l?.cels.length && r < 0.55) {
      const c = this.pick(l.cels) as any;
      return c.start + this.int(0, c.length - 1);
    }
    if (r < 0.8) return this.int(0, Math.max(0, d.length - 1));
    if (r < 0.9) return d.length + this.int(0, 3);
    return this.chance(missing * 8) ? -1 : 0;
  }
  optFrame(layerId?: string): number | string {
    return this.chance(0.25) ? U : this.frame(layerId);
  }
  folderId(): string {
    const f = Object.keys(this.doc.folders ?? {});
    return f.length && !this.chance(0.04) ? this.pick(f) : 'nope';
  }
  node(): any {
    if (this.chance(0.3) && Object.keys(this.doc.folders ?? {}).length) return { folder: this.folderId() };
    return { layer: this.layer() };
  }
  /** A row's key on a layer: one the layer draws, or now and then a guess at a drawing key that may not be one. */
  propRef(l: any): string | null {
    const rows = this.E.tracks.layerTracks(this.doc, l).filter((t: any) => t.keys.length && t.keys[0].ref.startsWith('p:'));
    if (rows.length && !this.chance(0.12)) {
      const t = this.pick(rows) as any;
      return this.pick(t.keys as any[]).ref;
    }
    const ids = this.E.tracks.layerRows(l).map((r: any) => r.id);
    if (!ids.length || !l.cels.length) return null;
    return `p:${l.id}:${this.pick(ids)}:${(this.pick(l.cels) as any).id}`;
  }
  keyRefs(max = 3): string[] {
    const out: string[] = [];
    const n = this.int(1, max);
    for (let i = 0; i < n; i++) {
      const l = this.doc.layers[this.int(0, this.doc.layers.length - 1)];
      if (!l) continue;
      if (this.props && this.chance(0.8)) {
        const r = this.propRef(l);
        if (r) {
          out.push(r);
          continue;
        }
      }
      const fxs = (l.effects ?? []).filter((e: any) => e.keys?.length);
      if (fxs.length && this.chance(0.3)) {
        const e = this.pick(fxs) as any;
        out.push(`e:${l.id}:${e.id}:${this.pick(e.keys as any[]).frame}`);
      } else if (l.cels.length) {
        out.push(`c:${l.id}:${(this.pick(l.cels) as any).id}`);
      }
    }
    return [...new Set(out)];
  }

  next(): Step {
    const r = this.rnd();
    const s = this.E.store.store();
    if (r < 0.07 && s.canUndo()) return undo;
    if (r < 0.1 && s.canRedo()) return redo;
    if (r < 0.14) return wait(this.pick([30, 400, 1500, 4000]));
    if (r < 0.2) {
      const patch: { frame?: number; activeLayerId?: string } = {};
      if (this.chance(0.7)) patch.frame = this.int(0, Math.max(0, this.doc.length - 1));
      if (this.chance(0.6) && this.doc.layers.length) patch.activeLayerId = this.pick(this.doc.layers as any[]).id;
      return at(patch);
    }
    const gens = this.props ? PROP_GENS : GENS;
    for (let tries = 0; tries < 12; tries++) {
      const total = gens.reduce((a, g) => a + g.w, 0);
      let x = this.rnd() * total;
      let pickGen = gens[0];
      for (const g of gens) {
        x -= g.w;
        if (x < 0) {
          pickGen = g;
          break;
        }
      }
      const args = pickGen.args(this);
      if (args) return op(pickGen.name, ...args);
    }
    return wait(10);
  }
}

const isVec = (l: any) => l.kind === 'vector';
const unlocked = (l: any) => !l.locked;
const drawKind = (l: any) => l.kind === 'vector' || l.kind === 'pixel';

interface Gen {
  w: number;
  name: string;
  args: (g: Walker) => unknown[] | null;
}

const CLASH = ['push', 'trim'] as const;
const NAMES = ['Ink', 'Colour', '  Trim me  ', '', ' ', 'Back', 'Walk 1', 'A very long name for a layer that goes on and on'];

const GENS: Gen[] = [
  { w: 5, name: 'newBlankKey', args: (g) => { const l = g.optLayer(); return [l, g.optFrame(l), g.chance(0.3)]; } },
  { w: 4, name: 'duplicateKey', args: (g) => { const l = g.optLayer(); return [l, g.optFrame(l)]; } },
  { w: 2, name: 'makeOwnDrawing', args: (g) => { const l = g.optLayer(); return [l, g.optFrame(l)]; } },
  { w: 2, name: 'clearKey', args: (g) => { const l = g.optLayer(); return [l, g.optFrame(l)]; } },
  { w: 3, name: 'deleteKey', args: (g) => { const l = g.optLayer(); return [l, g.optFrame(l)]; } },
  { w: 4, name: 'insertFrame', args: (g) => { const l = g.optLayer(); return [l, g.optFrame(l)]; } },
  { w: 4, name: 'removeFrame', args: (g) => { const l = g.optLayer(); return [l, g.optFrame(l)]; } },
  { w: 2, name: 'insertFrameAll', args: (g) => [g.optFrame()] },
  { w: 2, name: 'removeFrameAll', args: (g) => [g.optFrame()] },
  { w: 4, name: 'setExposure', args: (g) => { const l = g.optLayer(); return [g.int(0, 7), l, g.optFrame(l), g.pick(CLASH)]; } },
  { w: 4, name: 'moveCel', args: (g) => { const l = g.layer(); const c = g.cel(l); if (!c) return null; const to = g.chance(0.3) ? g.layer() : U; return [l, c.id, g.int(-1, g.doc.length + 3), g.pick(CLASH), to]; } },
  { w: 4, name: 'resizeCel', args: (g) => { const l = g.layer(); const c = g.cel(l); if (!c) return null; return [l, c.id, g.int(0, 9), g.pick(CLASH)]; } },
  { w: 2, name: 'addVectorLayer', args: (g) => (g.doc.layers.length > 14 ? null : [g.pick([U, null, g.layer()])]) },
  { w: 2, name: 'addPixelLayer', args: (g) => (g.doc.layers.length > 14 ? null : [g.pick([U, null, g.layer()]), g.pick([U, 4, 8, 16])]) },
  { w: 1, name: 'deleteLayer', args: (g) => (g.doc.layers.length < 3 ? null : [g.optLayer()]) },
  { w: 1, name: 'deletePair', args: (g) => (g.doc.layers.length < 4 ? null : [g.optLayer((l) => !!l.pair)]) },
  { w: 2, name: 'renamePair', args: (g) => [g.layer((l) => !!l.pair), g.pick(NAMES)] },
  { w: 1, name: 'unpairLayers', args: (g) => [g.optLayer((l) => !!l.pair)] },
  { w: 2, name: 'duplicateLayer', args: (g) => (g.doc.layers.length > 12 ? null : [g.optLayer()]) },
  { w: 2, name: 'renameLayer', args: (g) => [g.layer(), g.pick(NAMES)] },
  { w: 3, name: 'reorderLayer', args: (g) => [g.layer(), g.int(-1, g.doc.layers.length + 1)] },
  { w: 4, name: 'stepLayer', args: (g) => [g.pick(['up', 'down']), g.optLayer()] },
  { w: 2, name: 'setLayerVisible', args: (g) => [g.layer(), g.chance(0.5)] },
  { w: 1, name: 'setPairVisible', args: (g) => [g.layer((l) => !!l.pair), g.chance(0.5)] },
  { w: 1, name: 'setPairLocked', args: (g) => [g.layer((l) => !!l.pair), g.chance(0.5)] },
  { w: 1, name: 'swapPairOrder', args: (g) => [g.layer((l) => !!l.pair)] },
  { w: 1, name: 'setLayerLocked', args: (g) => [g.chance(0.5) ? g.layer((l) => l.locked) : g.layer(), g.chance(0.4)] },
  { w: 1, name: 'setLayerOnion', args: (g) => [g.layer(), g.chance(0.5)] },
  { w: 1, name: 'setLayerReference', args: (g) => [g.layer(), g.chance(0.5)] },
  { w: 1, name: 'toggleLayerReference', args: (g) => [g.optLayer()] },
  { w: 2, name: 'setLayerOpacity', args: (g) => { const l = g.layer(); return [l, g.pick([0, 0.25, 0.5, 0.75, 1, 1.5, -1])]; } },
  { w: 1, name: 'toggleLayerVisible', args: (g) => [g.optLayer()] },
  { w: 1, name: 'toggleLayerLocked', args: (g) => [g.chance(0.6) ? g.layer((l) => l.locked) : g.optLayer()] },
  { w: 1, name: 'setFps', args: (g) => [g.pick([0, 1, 8, 12, 24, 30, 60, 120, 300, 12.4])] },
  { w: 2, name: 'setDocLength', args: (g) => [g.pick([0, 1, 4, g.doc.length, g.doc.length + 3, g.doc.length - 3, Math.min(80, g.doc.length * 2), 99999])] },
  { w: 2, name: 'addClip', args: (g) => (g.doc.clips.length > 8 ? null : [g.int(-1, g.doc.length + 2), g.int(-1, g.doc.length + 2), g.pick([U, 'Run', '  ', 'Idle'])]) },
  { w: 1, name: 'duplicateClip', args: (g) => (g.doc.clips.length && g.doc.length < 70 ? [g.pick(g.doc.clips).id] : g.chance(0.2) ? ['nope'] : null) },
  { w: 2, name: 'renameCel', args: (g) => { const l = g.layer(); const c = g.cel(l); if (!c) return null; return [l, c.id, g.pick(['Hello', '  spaced  ', '', 'Pose 2'])]; } },
  { w: 1, name: 'renameClip', args: (g) => (g.doc.clips.length ? [g.pick(g.doc.clips).id, g.pick(NAMES)] : null) },
  { w: 1, name: 'setClipRange', args: (g) => (g.doc.clips.length ? [g.pick(g.doc.clips).id, g.int(-1, g.doc.length + 2), g.int(-1, g.doc.length + 2)] : null) },
  { w: 1, name: 'setClipLoop', args: (g) => (g.doc.clips.length ? [g.pick(g.doc.clips).id, g.chance(0.5)] : null) },
  { w: 1, name: 'setClipDirection', args: (g) => (g.doc.clips.length ? [g.pick(g.doc.clips).id, g.pick(['forward', 'reverse', 'pingpong', 'pingpong-reverse'])] : null) },
  { w: 1, name: 'setClipRepeat', args: (g) => (g.doc.clips.length ? [g.pick(g.doc.clips).id, g.pick(['forever', 1, 2, 3, 0, 0.5, -2])] : null) },
  { w: 1, name: 'removeClip', args: (g) => (g.doc.clips.length ? [g.pick(g.doc.clips).id] : null) },
  { w: 2, name: 'addMarker', args: (g) => (g.doc.markers.length > 8 ? null : [g.optFrame(), g.pick([U, 'Hit', '  '])]) },
  { w: 1, name: 'renameMarker', args: (g) => (g.doc.markers.length ? [g.pick(g.doc.markers).id, g.pick(NAMES)] : null) },
  { w: 1, name: 'moveMarker', args: (g) => (g.doc.markers.length ? [g.pick(g.doc.markers).id, g.int(-1, g.doc.length + 2)] : null) },
  { w: 1, name: 'removeMarker', args: (g) => (g.doc.markers.length ? [g.pick(g.doc.markers).id] : null) },
  { w: 3, name: 'nudgeKey', args: (g) => { const l = g.optLayer(); return [g.int(-3, 3), g.int(-3, 3), l, g.optFrame(l)]; } },
  { w: 1, name: 'resetKeyOffset', args: (g) => { const l = g.optLayer(); return [l, g.optFrame(l)]; } },
  { w: 2, name: 'setKeyOffset', args: (g) => { const l = g.optLayer(); return [g.int(-9, 9), g.int(-9, 9), l, g.optFrame(l)]; } },
  { w: 2, name: 'nudgeFolder', args: (g) => [g.int(-3, 3), g.int(-3, 3), g.optFrame()] },
  { w: 1, name: 'resetFolderOffset', args: (g) => [g.optFrame()] },
  { w: 2, name: 'tidyEnd', args: () => [] },
  { w: 4, name: 'moveKeys', args: (g) => { const refs = g.keyRefs(3); return refs.length ? [refs, g.pick([-3, -2, -1, 1, 2, 3, 4, 0]), ...(g.chance(0.25) ? ['drag'] : [])] : null; } },
  { w: 2, name: 'scaleKeys', args: (g) => { const refs = g.keyRefs(4); return refs.length ? [refs, g.pick([0.5, 0.75, 1.5, 2, 3, 1, -1]), ...(g.chance(0.4) ? [g.int(0, 8)] : [])] : null; } },
  { w: 3, name: 'deleteKeys', args: (g) => { const refs = g.keyRefs(3); return refs.length ? [refs] : null; } },
  { w: 2, name: 'setClip', args: (g) => [g.layer(), g.chance(0.6)] },
  { w: 2, name: 'setMask', args: (g) => [g.layer(), g.pick(['show', 'hide', null])] },
  { w: 2, name: 'useAsMask', args: (g) => [g.layer(), g.pick(['below', 'all']), ...(g.chance(0.5) ? [g.pick(['show', 'hide'])] : [])] },
  { w: 1, name: 'setMaskOn', args: (g) => [g.layer((l) => !!l.mask), g.chance(0.5)] },
  { w: 1, name: 'flipMask', args: (g) => [g.layer((l) => !!l.mask)] },
  { w: 2, name: 'addMask', args: (g) => (g.doc.layers.length > 13 ? null : [g.layer(), g.pick(['show', 'hide'])]) },
  { w: 2, name: 'makeFolder', args: (g) => { const n = g.int(1, 3); const ids: string[] = []; for (let i = 0; i < n; i++) ids.push(g.layer()); return [[...new Set(ids)]]; } },
  { w: 2, name: 'ungroupFolder', args: (g) => [g.folderId()] },
  { w: 1, name: 'renameFolder', args: (g) => [g.folderId(), g.pick(NAMES)] },
  { w: 1, name: 'setFolderVisible', args: (g) => [g.folderId(), g.chance(0.5)] },
  { w: 1, name: 'setFolderOpacity', args: (g) => [g.folderId(), g.pick([0, 0.4, 1, 2])] },
  { w: 2, name: 'moveLayerInto', args: (g) => [g.layer(), g.int(-1, g.doc.layers.length), g.chance(0.4) ? null : g.folderId()] },
  { w: 3, name: 'moveNode', args: (g) => [g.node(), g.node(), g.pick(['above', 'below', 'into', 'into-bottom'])] },
  { w: 3, name: 'stepNode', args: (g) => [g.node(), g.pick(['up', 'down'])] },
  { w: 2, name: 'nestNode', args: (g) => [g.node()] },
  { w: 2, name: 'outdentNode', args: (g) => [g.node()] },
  { w: 1, name: 'setIn', args: (g) => [g.optFrame()] },
  { w: 1, name: 'setOut', args: (g) => [g.optFrame()] },
  { w: 1, name: 'clearInOut', args: () => [] },
  { w: 1, name: 'setInOut', args: (g) => [g.int(-1, g.doc.length + 1), g.int(-1, g.doc.length + 1)] },
  { w: 1, name: 'toggleSolo', args: (g) => [g.layer()] },
  // Copy and paste: vector layers that are not half of a pair, so no key is turned into the other kind.
  { w: 2, name: 'copyKeys', args: (g) => copyArgs(g) },
  { w: 1, name: 'cutKeys', args: (g) => copyArgs(g) },
  { w: 3, name: 'pasteKeys', args: (g) => pasteArgs(g) },
];

/** What the property walks do: move, stretch and delete a row's own keys, and now and then something that reads or reshapes them. */
const PROP_GENS: Gen[] = [
  ...GENS.filter((g) => ['moveKeys', 'scaleKeys', 'deleteKeys'].includes(g.name)).map((g) => ({ ...g, w: g.w * 3 })),
  ...GENS.filter((g) => ['nudgeKey', 'duplicateKey', 'setExposure', 'newBlankKey', 'setLayerLocked', 'moveCel'].includes(g.name)),
];

/** The layers copy and paste may use: vector, and not a pair. */
const plainVec = (g: Walker) => (l: any) => isVec(l) && !l.pair && !g.E.pairs.pairOf(g.doc.layers, l);

function copyArgs(g: Walker): unknown[] | null {
  const ok = plainVec(g);
  if (g.chance(0.5)) {
    const l = g.layer(ok);
    if (l === 'nope') return null;
    return [{ layerId: l, frame: g.frame(l) }];
  }
  const refs: string[] = [];
  for (let i = g.int(1, 3); i > 0; i--) {
    const l = g.layer(ok, 0);
    const c = g.cel(l);
    if (c) refs.push(`c:${l}:${c.id}`);
  }
  return refs.length ? [{ refs: [...new Set(refs)] }] : null;
}

function pasteArgs(g: Walker): unknown[] | null {
  const clip = g.E.clipc.frameClipForTests();
  if (!clip) return null;
  const l = g.layer(plainVec(g), 0);
  if (l === 'nope') return null;
  const o: Record<string, unknown> = { layerId: l, frame: g.frame(l) };
  const r = g.rnd();
  if (r < 0.2) o.inPlace = true;
  else if (r < 0.4) o.atEnd = true;
  // Every layer it lands on has to be a plain vector layer too.
  const t = o.inPlace ? g.E.frameClip.sourceLayers(g.doc, clip) : g.E.frameClip.targetLayers(g.doc, clip, l);
  if (!t.ok || t.layers.some((x: any) => !plainVec(g)(x)) || t.layers.some((x: any) => x.locked)) return g.chance(0.3) ? [o] : null;
  return [o];
}

// ---------------------------------------------------------------- the hand-written scripts

const SCRIPTS: ScriptSpec[] = [];
const S = (name: string, doc: string, ui: { frame?: number; layer?: string | null }, choices: Record<string, string>, steps: Step[]) =>
  SCRIPTS.push({ name, doc, ui: { frame: ui.frame ?? 0, activeLayerId: ui.layer === undefined ? null : ui.layer }, choices, steps });

function handScripts(): void {
  SCRIPTS.length = 0;
  S('keys-new-blank-until-next', 'h-basic', { frame: 0, layer: 'C' }, {}, [
    op('newBlankKey', 'C', 5), undo, redo,
    op('newBlankKey', 'C', 10),
    op('newBlankKey', 'A', 14),
    op('newBlankKey', 'A', 2),
    op('newBlankKey', 'A', 0),
    op('newBlankKey', 'B', 6),
    op('newBlankKey', 'C', 40),
    op('newBlankKey', 'D', 0),
    op('newBlankKey', 'nope', 0),
    op('newBlankKey', 'A', -1),
    op('newBlankKey', U, U),
    undo, undo, undo, redo,
  ]);
  S('keys-new-blank-one-frame', 'h-basic', { frame: 3, layer: 'C' }, { 'timeline.newKeyHold': 'one-frame' }, [
    op('newBlankKey', 'C', 5), op('newBlankKey', 'C', 10), op('newBlankKey', 'A', 14), op('newBlankKey', 'E', 2),
    op('newBlankKey', U, U), undo, undo, redo, op('newBlankKey', 'C', 30), undo,
  ]);
  S('keys-new-blank-copy', 'h-basic', { frame: 0, layer: 'A' }, {}, [
    op('newBlankKey', 'A', 3, true), op('newBlankKey', 'A', 6, true), op('newBlankKey', 'A', 17, true), op('newBlankKey', 'B', 2, true),
    op('newBlankKey', 'A', 15, true), op('newBlankKey', 'C', 3, true), undo, undo, redo, op('newBlankKey', 'A', 0), undo,
  ]);
  S('keys-duplicate', 'h-basic', { frame: 0, layer: 'A' }, {}, [
    op('duplicateKey', 'A', 0), undo, redo,
    op('duplicateKey', 'A', 8), op('duplicateKey', 'A', 15), op('duplicateKey', 'A', 14), op('duplicateKey', 'B', 7),
    op('duplicateKey', 'C', 3), op('duplicateKey', 'D', 2), op('duplicateKey', 'E', 5), op('duplicateKey', 'A', 23), op('duplicateKey', 'nope', 1), undo, undo,
  ]);
  S('keys-own-clear-delete', 'h-basic', { frame: 5, layer: 'E' }, {}, [
    op('makeOwnDrawing', 'E', 5), op('makeOwnDrawing', 'A', 0), op('makeOwnDrawing', 'E', 5), op('makeOwnDrawing', 'C', 0), op('makeOwnDrawing', 'D', 2), undo, redo,
    op('clearKey', 'A', 7), op('clearKey', 'A', 15), op('clearKey', 'D', 2), op('clearKey', 'nope', 0), undo,
    op('deleteKey', 'A', 10), op('deleteKey', 'A', 14), op('deleteKey', 'B', 5), op('deleteKey', 'E', 20), op('deleteKey', 'D', 3), undo, undo, redo, op('deleteKey', U, U),
  ]);
  S('keys-own-drawing-pair-and-shared', 'h-pair', { frame: 9, layer: 'IV' }, {}, [
    op('makeOwnDrawing', 'IV', 9), undo, redo, op('makeOwnDrawing', 'IP', 5), op('makeOwnDrawing', 'IV', 5), op('makeOwnDrawing', 'Gap', 1), op('makeOwnDrawing', 'Back', 1), op('makeOwnDrawing', 'Back', 1), op('makeOwnDrawing', 'XV', 20),
    op('clearKey', 'IV', 2), op('clearKey', 'IP', 6), op('clearKey', 'Mid', 4), undo, undo,
  ]);
  S('frames-insert-remove', 'h-basic', { frame: 1, layer: 'A' }, {}, [
    op('insertFrame', 'A', 1), op('insertFrame', 'A', 15), op('insertFrame', 'B', 5), op('insertFrame', 'C', 3), op('insertFrame', 'D', 2), op('insertFrame', 'A', -1), op('insertFrame', 'nope', 0),
    undo, undo, redo,
    op('removeFrame', 'A', 1), op('removeFrame', 'E', 5), op('removeFrame', 'A', 15), op('removeFrame', 'C', 3), op('removeFrame', 'E', 21), op('removeFrame', 'B', 11), op('removeFrame', 'D', 2), undo,
  ]);
  S('frames-single-layer-play-range', 'h-single', { frame: 4, layer: 'Only' }, {}, [
    op('insertFrame', U, 1), op('insertFrame', U, 4), op('insertFrame', U, 8), undo, undo, undo,
    op('removeFrame', U, 1), op('removeFrame', U, 4), op('removeFrame', U, 9), undo, undo, redo,
    op('insertFrameAll', 1), op('insertFrameAll', 4), op('insertFrameAll', 20), op('removeFrameAll', 4), op('removeFrameAll', 0), undo, undo,
  ]);
  S('frames-all-layers', 'h-basic', { frame: 3, layer: 'A' }, {}, [
    op('insertFrameAll', 3), op('insertFrameAll', U), undo, redo,
    op('removeFrameAll', 3), op('removeFrameAll', 12), op('removeFrameAll', 30), op('removeFrameAll', U), undo, undo,
  ]);
  S('frames-all-layers-tidy-keep', 'h-tail', { frame: 3, layer: 'T1' }, { 'timeline.tidyEnd': 'keep' }, [
    op('removeFrameAll', 3), op('removeFrameAll', 3), op('insertFrameAll', 0), undo, undo, undo,
  ]);
  S('exposure-push', 'h-basic', { frame: 0, layer: 'A' }, { 'timeline.holdLonger': 'push' }, [
    op('setExposure', 2, 'A', 0), op('setExposure', 4, 'A', 6), op('setExposure', 1, 'A', 6), op('setExposure', 3, 'B', 8, 'push'), op('setExposure', 6, 'B', 4, 'push'),
    op('setExposure', 2, 'C', 0), op('setExposure', 2, 'D', 2), op('setExposure', 2, 'A', 14), op('setExposure', 0, 'A', 0), op('setExposure', 30, 'E', 5), undo, undo, redo,
  ]);
  S('exposure-trim', 'h-basic', { frame: 0, layer: 'A' }, { 'timeline.holdLonger': 'cover' }, [
    op('setExposure', 4, 'A', 0, 'trim'), op('setExposure', 9, 'A', 0, 'trim'), op('setExposure', 6, 'B', 4, 'trim'), op('setExposure', 12, 'B', 0, 'trim'),
    op('setExposure', 3, 'E', 5, 'trim'), op('setExposure', 40, 'A', 16, 'trim'), undo, undo, redo,
  ]);
  S('cel-move-push-trim', 'h-basic', { frame: 0, layer: 'A' }, {}, [
    op('moveCel', 'A', 'A1', 7), op('moveCel', 'A', 'A1', 7), op('moveCel', 'A', 'A2', 0, 'trim'), op('moveCel', 'B', 'B3', 2, 'trim'), op('moveCel', 'B', 'B3', 2, 'push'),
    op('moveCel', 'A', 'A4', 30), op('moveCel', 'E', 'E1', 10, 'push', 'C'), op('moveCel', 'E', 'E3', 3, 'trim', 'B'), op('moveCel', 'A', 'A3', 1, 'push', 'D'), op('moveCel', 'D', 'D1', 0),
    op('moveCel', 'A', 'nocel', 2), op('moveCel', 'nope', 'A1', 2), op('moveCel', 'A', 'A4', -3), undo, undo, undo, redo,
  ]);
  S('cel-move-between-kinds', 'h-pair', { frame: 0, layer: 'Mid' }, {}, [
    op('moveCel', 'Mid', 'M1', 4, 'push', 'IP'), op('moveCel', 'Mid', 'M1', 4, 'push', 'Back'), op('moveCel', 'Mid', 'M1', 12, 'trim', 'Gap'), op('moveCel', 'IP', 'P1', 2, 'push', 'XP'), op('moveCel', 'XV', 'XV1', 3),
    undo, undo,
  ]);
  S('cel-resize-push-trim', 'h-basic', { frame: 0, layer: 'A' }, {}, [
    op('resizeCel', 'A', 'A1', 8), op('resizeCel', 'A', 'A1', 8), op('resizeCel', 'A', 'A2', 1, 'trim'), op('resizeCel', 'B', 'B1', 7, 'trim'), op('resizeCel', 'B', 'B1', 9, 'push'),
    op('resizeCel', 'E', 'E1', 6, 'trim'), op('resizeCel', 'A', 'A4', 40), op('resizeCel', 'D', 'D1', 3), op('resizeCel', 'A', 'A1', 0), op('resizeCel', 'A', 'A1', 2.6), op('resizeCel', 'A', 'none', 2), undo, undo, redo,
  ]);
  S('tidy-end-tidy', 'h-tail', { frame: 5, layer: 'T1' }, { 'timeline.tidyEnd': 'tidy' }, [
    op('deleteKey', 'T1', 9), op('deleteKey', 'T2', 11), undo, redo, op('removeFrame', 'T1', 5), op('moveCel', 'T1', 't2', 7, 'trim'),
    op('resizeCel', 'T2', 'u1', 9), op('removeMarker', 'm1'), op('removeClip', 'k1'), op('newBlankKey', 'T1', 25), op('tidyEnd'), op('tidyEnd'), undo, undo, undo,
  ]);
  S('tidy-end-keep', 'h-tail', { frame: 5, layer: 'T1' }, { 'timeline.tidyEnd': 'keep' }, [
    op('deleteKey', 'T1', 9), op('deleteKey', 'T2', 11), op('removeMarker', 'm1'), op('removeClip', 'k1'), op('tidyEnd'), undo, redo, op('setDocLength', 30), op('tidyEnd'), undo,
  ]);
  S('tidy-end-delete-keys', 'h-tail', { frame: 20, layer: 'T1' }, { 'timeline.tidyEnd': 'tidy' }, [
    op('deleteKeys', ['c:T1:t3']), op('deleteKeys', ['c:T2:u2', 'c:T1:t2']), undo, undo, redo,
    op('moveKeys', ['c:T1:t3'], 5), op('moveKeys', ['c:T1:t3'], -4), op('scaleKeys', ['c:T1:t1', 'c:T1:t2', 'c:T1:t3'], 0.5), undo,
  ]);
  S('tidy-end-play-range', 'h-single', { frame: 4, layer: 'Only' }, { 'timeline.tidyEnd': 'tidy' }, [
    op('deleteKey', 'Only', 7), op('clearInOut'), op('deleteKey', 'Only', 4), op('removeMarker', 'm1'), undo, undo, redo, op('tidyEnd'),
  ]);
  S('layers-add-delete', 'h-basic', { frame: 2, layer: 'B' }, {}, [
    op('addVectorLayer'), op('addVectorLayer', null), op('addVectorLayer', 'A'), op('addVectorLayer', 'nope'), op('addPixelLayer', 'B', 4), op('addPixelLayer'), op('addPixelLayer', null, 16),
    undo, undo, redo,
    op('deleteLayer', 'C'), op('deleteLayer', 'nope'), op('deleteLayer'), op('deleteLayer', 'E'), undo, undo, redo,
  ]);
  S('layers-add-merge-mode', 'h-basic', { frame: 0, layer: 'A' }, { 'draw.newLayerMode': 'merge' }, [
    op('addVectorLayer'), op('addVectorLayer', 'A'), op('addPixelLayer', 'A'), undo, redo,
  ]);
  S('layers-last-layer', 'h-still', { frame: 0, layer: 'S1' }, {}, [
    op('deleteLayer', 'S2'), op('deleteLayer', 'S1'), op('deleteLayer'), op('addVectorLayer'), op('deleteLayer', 'S1'), op('deleteLayer', 'S1'), undo, undo, undo,
  ]);
  S('layers-pairs', 'h-pair', { frame: 2, layer: 'IV' }, {}, [
    op('renamePair', 'IV', 'Fresh'), op('renamePair', 'IP', 'Fresh'), op('renamePair', 'Back', 'Renamed'), op('renamePair', 'IV', '   '), op('renamePair', 'IV', 'Fresh'),
    op('setPairVisible', 'IV', false), op('setPairVisible', 'IP', true), op('setPairVisible', 'Back', false), undo, undo, redo,
    op('setPairLocked', 'IV', true), op('newBlankKey', 'IP', 3), op('insertFrame', 'IV', 2), op('setPairLocked', 'IP', false), op('newBlankKey', 'IP', 3),
    op('swapPairOrder', 'IV'), op('swapPairOrder', 'Back'), op('swapPairOrder', 'XV'), undo, undo, undo,
    op('unpairLayers', 'IV'), op('unpairLayers', 'IV'), op('unpairLayers'), undo, undo,
  ]);
  S('layers-pair-delete-duplicate', 'h-pair', { frame: 2, layer: 'IV' }, {}, [
    op('duplicateLayer', 'IV'), op('duplicateLayer', 'XP'), op('duplicateLayer', 'Back'), op('duplicateLayer', 'nope'), undo, undo, redo,
    op('deletePair', 'IV'), op('deletePair', 'XV'), op('deletePair', 'Back'), op('deletePair', 'nope'), undo, undo, undo, redo,
  ]);
  S('layers-pair-locked', 'h-pair', { frame: 2, layer: 'IV' }, {}, [
    op('setLayerLocked', 'IP', true), op('newBlankKey', 'IV', 2), op('duplicateKey', 'IV', 2), op('clearKey', 'IV', 2), op('deleteKey', 'IV', 2), op('insertFrame', 'IV', 1), op('removeFrame', 'IV', 1),
    op('setExposure', 3, 'IV', 0), op('moveCel', 'IV', 'V1', 1), op('resizeCel', 'IV', 'V1', 2), op('nudgeKey', 1, 1, 'IV', 0), op('resetKeyOffset', 'IV', 0), op('setKeyOffset', 1, 1, 'IV', 0),
    op('makeOwnDrawing', 'IV', 0), op('renameCel', 'IV', 'V1', 'Named'), op('newBlankKey', 'IP', 2), op('setLayerLocked', 'IP', false), op('newBlankKey', 'IV', 2),
  ]);
  S('layers-pair-keys-in-step', 'h-pair', { frame: 2, layer: 'IV' }, {}, [
    op('newBlankKey', 'IV', 2), op('duplicateKey', 'IV', 5), op('insertFrame', 'IV', 9), op('setExposure', 2, 'IP', 0), op('moveCel', 'IV', 'V3', 12, 'trim'), op('clearKey', 'IP', 9), op('deleteKey', 'IV', 5), undo, undo, redo,
    op('newBlankKey', 'XV', 3), op('removeFrame', 'XP', 3),
  ]);
  S('layers-misc', 'h-basic', { frame: 0, layer: 'A' }, {}, [
    op('renameLayer', 'A', 'Renamed'), op('renameLayer', 'A', 'Renamed'), op('renameLayer', 'A', '  '), op('renameLayer', 'nope', 'X'), op('renameLayer', 'D', ' Locked but named '),
    op('reorderLayer', 'A', 3), op('reorderLayer', 'A', 3), op('reorderLayer', 'E', -4), op('reorderLayer', 'C', 99), op('reorderLayer', 'nope', 1), undo, undo, redo,
    op('stepLayer', 'up', 'A'), op('stepLayer', 'down', 'A'), op('stepLayer', 'down', 'A'), op('stepLayer', 'up', 'E'), op('stepLayer', 'up'), op('stepLayer', 'down', 'nope'), undo, undo,
  ]);
  S('layers-flags', 'h-basic', { frame: 0, layer: 'A' }, {}, [
    op('setLayerVisible', 'A', false), op('setLayerVisible', 'A', false), op('setLayerVisible', 'A', true), op('setLayerVisible', 'nope', true),
    op('setLayerOnion', 'A', false), op('setLayerOnion', 'A', false), op('setLayerOnion', 'C', true), op('setLayerOnion', 'C', false),
    op('setLayerReference', 'A', true), op('setLayerReference', 'E', false), op('setLayerReference', 'E', false),
    op('toggleLayerReference', 'A'), op('toggleLayerReference'), op('toggleLayerReference', 'nope'),
    op('toggleLayerVisible', 'B'), op('toggleLayerVisible'), op('toggleLayerVisible', 'nope'),
    op('toggleLayerLocked', 'B'), op('newBlankKey', 'B', 2), op('toggleLayerLocked', 'B'), op('toggleLayerLocked', 'D'), op('setLayerLocked', 'D', false), op('setLayerLocked', 'D', false), op('toggleLayerLocked', 'nope'),
    undo, undo, undo, redo,
  ]);
  S('layers-opacity-coalesce', 'h-basic', { frame: 0, layer: 'A' }, {}, [
    op('setLayerOpacity', 'A', 0.9), op('setLayerOpacity', 'A', 0.8), op('setLayerOpacity', 'A', 0.7), wait(2000), op('setLayerOpacity', 'A', 0.6), op('setLayerOpacity', 'B', 0.3), op('setLayerOpacity', 'B', 0.2),
    op('setLayerOpacity', 'B', 2), op('setLayerOpacity', 'B', -4), op('setLayerOpacity', 'B', 0), op('setLayerOpacity', 'nope', 0.5), undo, undo, undo, redo,
  ]);
  S('layers-folders-step-reorder', 'h-folders', { frame: 0, layer: 'St' }, {}, [
    op('stepLayer', 'down', 'St'), op('stepLayer', 'down', 'St'), op('stepLayer', 'down', 'St'), op('stepLayer', 'up', 'St'), op('stepLayer', 'up', 'FO'), op('stepLayer', 'up', 'FO'), op('stepLayer', 'down', 'FA'),
    op('stepLayer', 'down', 'Bg'), op('stepLayer', 'up', 'Cl'), undo, undo, undo, redo,
    op('reorderLayer', 'Cl', 0), op('reorderLayer', 'FO', 7), op('reorderLayer', 'O1', 3), op('duplicateLayer', 'FA'), op('duplicateLayer', 'FM'), op('deleteLayer', 'FO'), undo, undo,
  ]);
  S('doc-settings', 'h-basic', { frame: 0, layer: 'A' }, {}, [
    op('setFps', 24), op('setFps', 25), op('setFps', 24), op('setFps', 0), op('setFps', 500), op('setFps', 12.6), undo, undo, redo,
    op('setDocLength', 30), op('setDocLength', 36), op('setDocLength', 20), op('setDocLength', 20), op('setDocLength', 0), op('setDocLength', 99999), op('setDocLength', 12.4), wait(2000), op('setDocLength', 24), undo, undo,
  ]);
  S('doc-length-follow-end', 'h-basic', { frame: 20, layer: 'B' }, {}, [
    op('setDocLength', 40), op('setDocLength', 30), op('setDocLength', 12), op('setDocLength', 24), op('setDocLength', 24), undo, undo, undo,
  ]);
  S('clips-markers', 'h-basic', { frame: 4, layer: 'A' }, {}, [
    op('addClip', 3, 9), op('addClip', 9, 3, 'Backwards'), op('addClip', -4, 99, '  Wide  '), op('addClip', 5, 5, ''), undo, undo, redo,
    op('renameClip', 'k1', 'Breathe'), op('renameClip', 'k1', 'Breathe'), op('renameClip', 'k1', ' '), op('renameClip', 'nope', 'X'),
    op('setClipRange', 'k1', 2, 6), op('setClipRange', 'k1', 6, 2), op('setClipRange', 'k1', -3, 400), op('setClipRange', 'nope', 1, 2),
    op('setClipLoop', 'k1', false), op('setClipLoop', 'k1', false), op('setClipLoop', 'k2', true), op('setClipLoop', 'nope', true),
    op('setClipDirection', 'k1', 'pingpong'), op('setClipDirection', 'k1', 'forward'), op('setClipDirection', 'k1', 'forward'), op('setClipDirection', 'k2', 'pingpong-reverse'), op('setClipDirection', 'k2', 'reverse'),
    op('setClipRepeat', 'k1', 'forever'), op('setClipRepeat', 'k1', 3), op('setClipRepeat', 'k1', 1), op('setClipRepeat', 'k1', 1), op('setClipRepeat', 'k2', 2), op('setClipRepeat', 'k2', 0), op('setClipRepeat', 'k2', 'forever'), op('setClipRepeat', 'k2', 0.5),
    undo, undo, undo, redo,
    op('removeClip', 'k2'), op('removeClip', 'k2'), undo,
    op('addMarker', 6), op('addMarker', U, 'Named'), op('addMarker', 300), op('addMarker', -5, '  Spaced '), op('addMarker', 6), op('addMarker'),
    op('renameMarker', 'm1', 'Begin'), op('renameMarker', 'm1', 'Begin'), op('renameMarker', 'm1', ''), op('renameMarker', 'zz', 'x'),
    op('moveMarker', 'm2', 3), op('moveMarker', 'm2', 3), op('moveMarker', 'm2', 99), op('moveMarker', 'm2', -4), op('moveMarker', 'zz', 1),
    op('removeMarker', 'm1'), op('removeMarker', 'm1'), undo, undo, redo,
  ]);
  S('clips-duplicate', 'h-basic', { frame: 0, layer: 'A' }, {}, [
    op('duplicateClip', 'k1'), op('duplicateClip', 'k2'), op('duplicateClip', 'k1'), op('duplicateClip', 'nope'), undo, undo, redo,
    op('setDocLength', 9990), op('duplicateClip', 'k1'), op('duplicateClip', 'k2'), op('setDocLength', 9999), op('duplicateClip', 'k1'),
  ]);
  S('clips-duplicate-pair-markers', 'h-pair', { frame: 0, layer: 'IV' }, {}, [
    op('addClip', 2, 9, 'Mid part'), op('addMarker', 4, 'In the clip'), op('addMarker', 14, 'Outside'), op('duplicateClip', 'k#9'), op('duplicateClip', 'k#1'), op('duplicateClip', 'k#1'), undo, undo,
  ]);
  S('cel-names', 'h-basic', { frame: 0, layer: 'A' }, {}, [
    op('renameCel', 'A', 'A1', 'Pose one'), op('renameCel', 'A', 'A1', 'Pose one'), op('renameCel', 'A', 'A1', ''), op('renameCel', 'A', 'A2', ''), op('renameCel', 'A', 'A2', '  padded  '),
    op('renameCel', 'D', 'D1', 'Locked can be named'), op('renameCel', 'nope', 'A1', 'x'), op('renameCel', 'A', 'none', 'x'), op('renameCel', 'A', 'A3', 'x'.repeat(80)), undo, undo, redo,
  ]);
  S('offsets-nudge-reset', 'h-basic', { frame: 0, layer: 'A' }, {}, [
    op('nudgeKey', 1, 0, 'A', 0), op('nudgeKey', 1, 0, 'A', 0), wait(2000), op('nudgeKey', 0, 2, 'A', 0), op('nudgeKey', 2, 2, 'A', 3), op('nudgeKey', 1, 1, 'A', 7), op('nudgeKey', -1, 0, 'A', 17),
    op('nudgeKey', 1, 1, 'A', 14), op('nudgeKey', 1, 1, 'D', 3), op('nudgeKey', 1, 1, 'C', 3), op('nudgeKey', 1, 1, 'nope', 3), undo, undo, undo, redo,
    op('resetKeyOffset', 'A', 16), op('resetKeyOffset', 'A', 0), op('resetKeyOffset', 'A', 18), op('resetKeyOffset', 'A', 14), op('resetKeyOffset', 'nope', 0), undo,
    op('setKeyOffset', 5, 6, 'A', 0), op('setKeyOffset', 5, 6, 'A', 0), op('setKeyOffset', 5.4, -2.6, 'A', 10), op('setKeyOffset', 0, 0, 'A', 10), op('setKeyOffset', 1, 1, 'B', 2), op('setKeyOffset', 1, 1, 'B', 6), op('setKeyOffset', 1, 1, 'D', 3), undo, undo,
  ]);
  S('offsets-pixel-step', 'h-pair', { frame: 0, layer: 'Solo' }, {}, [
    op('nudgeKey', 1, 1, 'Solo', 0), op('nudgeKey', 1, 1, 'Solo', 3), op('nudgeKey', 1, 1, 'IP', 0), op('setKeyOffset', 5, 5, 'Solo', 9), op('setKeyOffset', 3, 7, 'IP', 5), op('resetKeyOffset', 'Solo', 3), op('nudgeKey', 1, 0, 'IV', 2), undo, undo, undo,
  ]);
  S('offsets-cannot-move', 'camera', { frame: 0, layer: null }, {}, [
    op('nudgeKey', 1, 1), op('nudgeKey', 1, 1, 'nope'), op('resetKeyOffset'), op('setKeyOffset', 1, 1), undo,
  ]);
  S('offsets-kitchen-sink-kinds', 'kitchen-sink', { frame: 0, layer: null }, {}, [
    op('nudgeKey', 1, 1), op('nudgeKey', 2, 0, U, 3), op('nudgeKey', 2, 0, U, 12), op('setKeyOffset', 3, 3), op('resetKeyOffset'), op('nudgeFolder', 1, 1), op('resetFolderOffset'), undo, undo,
  ]);
  S('offsets-folder', 'h-folders', { frame: 2, layer: 'FA' }, {}, [
    op('nudgeFolder', 2, 3), op('nudgeFolder', 2, 3), wait(2000), op('nudgeFolder', 1, 0, 3), op('nudgeFolder', 1, 0, 8), op('resetFolderOffset'), op('resetFolderOffset', 3), op('resetFolderOffset', 20), undo, undo, undo, redo,
    at({ activeLayerId: 'St' }), op('nudgeFolder', 1, 1), op('resetFolderOffset'), at({ activeLayerId: 'O1' }), op('nudgeFolder', 1, 1),
    at({ activeLayerId: 'FO' }), op('nudgeFolder', 4, 4), at({ activeLayerId: 'nope' }), op('nudgeFolder', 1, 1),
  ]);
  S('keys-move-scale-delete', 'h-basic', { frame: 0, layer: 'A' }, {}, [
    op('moveKeys', ['c:A:A4'], -1), op('moveKeys', ['c:A:A4'], 1), op('moveKeys', ['c:A:A4'], 5), op('moveKeys', ['c:A:A1', 'c:A:A2'], 3), op('moveKeys', ['c:A:A2'], -6),
    op('moveKeys', ['c:A:A2', 'c:B:B2'], 2, 'drag'), op('moveKeys', ['c:A:A2', 'c:B:B2'], 1, 'drag'), wait(2000), op('moveKeys', ['c:A:A2'], 1, 'drag'),
    op('moveKeys', [], 2), op('moveKeys', ['c:A:A1'], 0), op('moveKeys', ['c:D:D1'], 1), op('moveKeys', ['c:E:E4'], 5), op('moveKeys', ['c:E:E4'], 30), op('moveKeys', ['c:E:none'], 1), op('moveKeys', ['junk'], 1), undo, undo, undo, redo,
    op('scaleKeys', ['c:E:E1', 'c:E:E2', 'c:E:E3'], 2), op('scaleKeys', ['c:E:E1', 'c:E:E2', 'c:E:E3'], 0.5), op('scaleKeys', ['c:E:E1', 'c:E:E2', 'c:E:E3'], 0.2), op('scaleKeys', ['c:E:E1', 'c:E:E2', 'c:E:E3'], 1.5, 4),
    op('scaleKeys', ['c:E:E1'], 2), op('scaleKeys', ['c:E:E1', 'c:E:E2'], 1), op('scaleKeys', ['c:E:E1', 'c:E:E2'], -1), op('scaleKeys', ['c:D:D1', 'c:D:D2'], 2), op('scaleKeys', ['c:E:E2', 'c:E:E3'], 40), undo, undo,
    op('deleteKeys', ['c:A:A2']), op('deleteKeys', ['c:A:A3', 'c:B:B4']), op('deleteKeys', ['c:E:E1', 'c:E:E2', 'c:E:E3', 'c:E:E4']), op('deleteKeys', ['c:D:D1']), op('deleteKeys', ['c:A:none']), op('deleteKeys', []), undo, undo, redo,
  ]);
  S('effects-stack', 'h-effects', { frame: 5, layer: 'Fx' }, {}, [
    op('addEffect', { layer: 'Fx' }, 'glow'), op('addEffect', { layer: 'Plain' }, 'outline'), op('addEffect', { layer: 'nope' }, 'blur'), op('addEffect', { layer: 'Fx' }, 'motionblur'),
    op('moveEffect', { layer: 'Fx' }, 'fxd', -1), op('moveEffect', { layer: 'Fx' }, 'fxd', -1), op('moveEffect', { layer: 'Fx' }, 'fxd', -1), op('moveEffect', { layer: 'Fx' }, 'fxd', -1), op('moveEffect', { layer: 'Fx' }, 'fxd', -1), op('moveEffect', { layer: 'Fx' }, 'fxd', 1),
    op('setEffectOn', { layer: 'Fx' }, 'fxd', false), op('setEffectOn', { layer: 'Fx' }, 'fxd', false), op('setEffectOn', { layer: 'Fx' }, 'fxd', true), op('setEffectOn', { layer: 'Fx' }, 'nope', false),
    undo, undo, undo, redo,
    op('removeEffect', { layer: 'Fx' }, 'fxd'), op('removeEffect', { layer: 'Fx' }, 'fxd'), op('removeEffect', { layer: 'Plain' }, 'fx#2'), undo, undo, undo, undo, redo,
    op('resetEffect', { layer: 'Fx' }, 'fxa'), op('resetEffect', { layer: 'Fx' }, 'nope'), op('resetLook', { layer: 'Fx' }), op('resetLook', { layer: 'Fx' }), op('resetLook', { layer: 'Plain' }), undo, undo, undo, redo,
  ]);
  S('effects-values', 'h-effects', { frame: 5, layer: 'Fx' }, {}, [
    op('setEffectValue', { layer: 'Fx' }, 'fxd', 'radius', 12), op('setEffectValue', { layer: 'Fx' }, 'fxd', 'radius', 12), op('setEffectValue', { layer: 'Fx' }, 'fxd', 'radius', 13), op('setEffectValue', { layer: 'Fx' }, 'fxd', 'radius', 14), wait(2000),
    op('setEffectValue', { layer: 'Fx' }, 'fxd', 'radius', 99), op('setEffectValue', { layer: 'Fx' }, 'fxd', 'radius', -5), op('setEffectValue', { layer: 'Fx' }, 'fxd', 'nope', 3), op('setEffectValue', { layer: 'Fx' }, 'nope', 'radius', 3), undo, undo, undo, redo,
    op('setEffectValue', { layer: 'Fx' }, 'fxa', 'radius', 20), op('setEffectValue', { layer: 'Fx' }, 'fxa', 'radius', 21), at({ frame: 10 }), op('setEffectValue', { layer: 'Fx' }, 'fxa', 'radius', 3), at({ frame: 4 }), op('setEffectValue', { layer: 'Fx' }, 'fxa', 'radius', 4),
    op('addEffect', { layer: 'Plain' }, 'glow'), op('setEffectValue', { layer: 'Plain' }, 'fx#1', 'color', '#00ff88'), op('setEffectValue', { layer: 'Plain' }, 'fx#1', 'color', '#00ff88'), op('setEffectValue', { layer: 'Plain' }, 'fx#1', 'strength', 2.5), op('setEffectValue', { layer: 'Plain' }, 'fx#1', 'strength', 9),
    undo, undo, undo, undo, undo, redo, redo,
  ]);
  S('effects-animate', 'h-effects', { frame: 8, layer: 'Fx' }, {}, [
    op('setEffectAnimated', { layer: 'Fx' }, 'fxd', true), op('setEffectAnimated', { layer: 'Fx' }, 'fxd', true), at({ frame: 12 }), op('setEffectValue', { layer: 'Fx' }, 'fxd', 'radius', 9), at({ frame: 4 }), op('setEffectValue', { layer: 'Fx' }, 'fxd', 'radius', 2),
    op('removeEffectKey', { layer: 'Fx' }, 'fxd'), op('removeEffectKey', { layer: 'Fx' }, 'fxd'), at({ frame: 8 }), op('removeEffectKey', { layer: 'Fx' }, 'fxd'), op('removeEffectKey', { layer: 'Fx' }, 'fxd'), at({ frame: 12 }), op('removeEffectKey', { layer: 'Fx' }, 'fxd'),
    undo, undo, undo, undo, redo,
    op('setEffectAnimated', { layer: 'Fx' }, 'fxa', false), at({ frame: 3 }), op('setEffectAnimated', { layer: 'Fx' }, 'fxc', false), op('setEffectAnimated', { layer: 'Fx' }, 'fxc', true), op('setEffectAnimated', { layer: 'Fx' }, 'nope', true),
    op('addEffect', { layer: 'Fx2' }, 'grain'), op('setEffectAnimated', { layer: 'Fx2' }, 'fx#1', true), op('setEffectValue', { layer: 'Fx2' }, 'fx#1', 'seed', 7), op('removeEffectKey', { layer: 'Fx2' }, 'fx#1'), undo, undo, undo, undo, undo,
  ]);
  S('effects-blend', 'h-folders', { frame: 0, layer: 'FA' }, {}, [
    op('setBlend', { layer: 'FA' }, 'multiply'), op('setBlend', { layer: 'FA' }, 'multiply'), op('setBlend', { folder: 'F1' }, 'screen'), op('setBlend', { layer: 'FA' }, 'normal'), op('setBlend', { layer: 'nope' }, 'add'),
    op('addEffect', { folder: 'F1' }, 'shadow'), op('setEffectValue', { folder: 'F1' }, 'fx#1', 'softness', 12), op('setEffectAnimated', { folder: 'F1' }, 'fx#1', true), op('resetLook', { folder: 'F1' }), undo, undo, undo, undo, undo, redo,
  ]);
  S('keys-effect-keys', 'h-effects', { frame: 0, layer: 'Fx' }, {}, [
    op('moveKeys', ['e:Fx:fxa:10'], 3), op('moveKeys', ['e:Fx:fxa:10'], 9), op('moveKeys', ['e:Fx:fxa:0'], 10), op('moveKeys', ['e:Fx:fxa:0', 'e:Fx:fxa:10', 'e:Fx:fxa:19'], 1), op('moveKeys', ['e:Fx:fxb:3', 'c:Fx2:Fy1'], 2),
    op('moveKeys', ['e:Fx2:fxe:2', 'e:Fx2:fxe:4'], 3), op('moveKeys', ['e:Fx2:fxe:18'], 5), op('moveKeys', ['e:Fx:fxd:1'], 1), undo, undo, redo,
    op('scaleKeys', ['e:Fx:fxc:5', 'e:Fx:fxc:12'], 0.5), op('scaleKeys', ['e:Fx:fxa:0', 'e:Fx:fxa:10', 'e:Fx:fxa:19'], 0.1), op('scaleKeys', ['e:Fx:fxa:0', 'e:Fx:fxa:10'], 2),
    op('deleteKeys', ['e:Fx:fxa:10']), op('deleteKeys', ['e:Fx:fxb:3']), op('deleteKeys', ['e:Fx:fxb:7']), op('deleteKeys', ['e:Fx2:fxe:2', 'e:Fx2:fxe:4', 'c:Fx2:Fy2']), op('deleteKeys', ['e:Fx:fxc:99']), undo, undo, undo, redo,
  ]);
  S('keys-locked-and-mixed', 'h-basic', { frame: 0, layer: 'A' }, {}, [
    op('moveKeys', ['c:D:D1'], 1), op('scaleKeys', ['c:D:D1', 'c:D:D2'], 2), op('deleteKeys', ['c:D:D1']), op('moveKeys', ['c:A:A1', 'c:D:D1'], 1), op('deleteKeys', ['c:A:A1', 'c:D:D1']),
    op('setLayerLocked', 'A', true), op('moveKeys', ['c:A:A1'], 1), op('setLayerLocked', 'A', false), op('moveKeys', ['c:A:A1'], 1),
  ]);
  S('effects-clip-mask', 'h-folders', { frame: 0, layer: 'St' }, {}, [
    op('setClip', 'St', true), op('setClip', 'St', true), op('setClip', 'Cl', false), op('setClip', 'SM', true), op('setClip', 'nope', true), undo, undo, redo,
    op('setMask', 'St', 'show'), op('setMask', 'St', 'show'), op('setMask', 'St', 'hide'), op('setMask', 'Cl', 'show'), op('setMask', 'St', null), op('setMask', 'St', null), op('setMask', 'nope', 'show'), undo, undo,
    op('setMaskOn', 'SM', false), op('setMaskOn', 'SM', false), op('setMaskOn', 'SM', true), op('setMaskOn', 'St', false), op('flipMask', 'SM'), op('flipMask', 'FM'), op('flipMask', 'St'), undo, undo, undo,
  ]);
  S('effects-use-as-mask', 'h-folders', { frame: 0, layer: 'St' }, {}, [
    op('useAsMask', 'St', 'below'), undo, redo, op('useAsMask', 'Cl', 'all', 'hide'), op('useAsMask', 'FB', 'below'), op('useAsMask', 'FA', 'all'), op('useAsMask', 'Bg', 'below'), op('useAsMask', 'nope', 'all'),
    op('useAsMask', 'O2', 'all', 'show'), undo, undo, undo,
  ]);
  S('effects-add-mask', 'h-folders', { frame: 0, layer: 'St' }, {}, [
    op('addMask', 'St', 'show'), op('addMask', 'Bg', 'hide'), op('addMask', 'FA', 'show'), op('addMask', 'FO', 'hide'), op('addMask', 'SM', 'show'), op('addMask', 'nope', 'show'), undo, undo, redo,
  ]);
  S('effects-add-mask-pixel', 'h-pair', { frame: 0, layer: 'Solo' }, {}, [
    op('addMask', 'Solo', 'show'), op('addMask', 'IP', 'hide'), op('addMask', 'Back', 'show'), undo, undo, undo,
  ]);
  S('folders-make-ungroup', 'h-folders', { frame: 0, layer: 'St' }, {}, [
    op('makeFolder', ['St', 'SM']), op('makeFolder', ['Bg']), op('makeFolder', ['FA', 'FB']), op('makeFolder', ['FA']), op('makeFolder', ['FO', 'O1']), op('makeFolder', []), op('makeFolder', ['nope']), undo, undo, redo,
    op('ungroupFolder', 'F2'), op('ungroupFolder', 'F1'), op('ungroupFolder', 'F3'), op('ungroupFolder', 'nope'), undo, undo, undo, redo,
  ]);
  S('folders-make-pair', 'h-pair', { frame: 0, layer: 'IV' }, {}, [
    op('makeFolder', ['IV']), op('makeFolder', ['Mid', 'Gap']), op('makeFolder', ['XP']), undo, undo, redo,
  ]);
  S('folders-props', 'h-folders', { frame: 0, layer: 'FA' }, {}, [
    op('renameFolder', 'F1', 'Renamed'), op('renameFolder', 'F1', 'Renamed'), op('renameFolder', 'F1', '  '), op('renameFolder', 'nope', 'x'),
    op('setFolderVisible', 'F3', true), op('setFolderVisible', 'F3', true), op('setFolderVisible', 'F1', false), op('setFolderVisible', 'nope', false),
    op('setFolderOpacity', 'F1', 0.5), op('setFolderOpacity', 'F1', 0.4), wait(2000), op('setFolderOpacity', 'F1', 0.3), op('setFolderOpacity', 'F1', 4), op('setFolderOpacity', 'F1', -1), op('setFolderOpacity', 'nope', 0.2),
    undo, undo, undo, redo,
  ]);
  S('folders-move', 'h-folders', { frame: 0, layer: 'FA' }, {}, [
    op('moveLayerInto', 'St', 4, 'F2'), op('moveLayerInto', 'St', 4, null), op('moveLayerInto', 'Bg', 0, null), op('moveLayerInto', 'Bg', 3, 'F1'), op('moveLayerInto', 'O1', 8, null), op('moveLayerInto', 'FA', 99, 'F3'), op('moveLayerInto', 'nope', 1, null), op('moveLayerInto', 'Cl', 5, 'nope'), undo, undo, undo, redo,
    op('moveNode', { layer: 'St' }, { folder: 'F1' }, 'above'), op('moveNode', { layer: 'St' }, { folder: 'F1' }, 'into'), op('moveNode', { layer: 'Bg' }, { folder: 'F2' }, 'into-bottom'), op('moveNode', { folder: 'F3' }, { folder: 'F2' }, 'into'),
    op('moveNode', { folder: 'F1' }, { folder: 'F2' }, 'into'), op('moveNode', { folder: 'F2' }, { folder: 'F3' }, 'below'), op('moveNode', { layer: 'FA' }, { layer: 'FA' }, 'above'), op('moveNode', { layer: 'FA' }, { layer: 'St' }, 'into'), op('moveNode', { layer: 'Cl' }, { layer: 'Bg' }, 'below'),
    op('moveNode', { folder: 'F2' }, { layer: 'St' }, 'above'), undo, undo, undo, redo,
  ]);
  S('folders-step-nest-outdent', 'h-folders', { frame: 0, layer: 'FA' }, {}, [
    op('stepNode', { layer: 'FA' }, 'down'), op('stepNode', { layer: 'FA' }, 'down'), op('stepNode', { layer: 'FM' }, 'up'), op('stepNode', { folder: 'F3' }, 'down'), op('stepNode', { folder: 'F3' }, 'up'), op('stepNode', { folder: 'F2' }, 'down'), op('stepNode', { folder: 'F2' }, 'up'), op('stepNode', { layer: 'Bg' }, 'down'), op('stepNode', { layer: 'Cl' }, 'up'), undo, undo, undo, redo,
    op('nestNode', { layer: 'St' }), op('nestNode', { layer: 'Bg' }), op('nestNode', { folder: 'F3' }), op('nestNode', { layer: 'Cl' }), op('nestNode', { layer: 'nope' }), undo, undo,
    op('outdentNode', { layer: 'FA' }), op('outdentNode', { folder: 'F2' }), op('outdentNode', { layer: 'Bg' }), op('outdentNode', { layer: 'O1' }), op('outdentNode', { folder: 'F1' }), op('outdentNode', { layer: 'FM' }), undo, undo, undo, redo,
  ]);
  S('folders-mask-leaves-keep', 'h-folders', { frame: 0, layer: 'FM' }, { 'effects.maskLeavesFolder': 'keep' }, [
    op('outdentNode', { layer: 'FM' }), op('moveLayerInto', 'FM', 7, null), op('ungroupFolder', 'F2'), op('stepNode', { layer: 'FM' }, 'up'), undo, undo, undo, redo,
  ]);
  S('folders-mask-leaves-plain', 'h-folders', { frame: 0, layer: 'FM' }, { 'effects.maskLeavesFolder': 'plain' }, [
    op('outdentNode', { layer: 'FM' }), undo, redo, op('moveLayerInto', 'FM', 7, null), op('ungroupFolder', 'F2'), op('stepNode', { layer: 'FM' }, 'up'), op('moveNode', { layer: 'SM' }, { folder: 'F3' }, 'into'), op('stepLayer', 'down', 'FM'), undo, undo, undo, undo,
  ]);
  S('folders-mask-leaves-unasked', 'h-folders', { frame: 0, layer: 'FM' }, {}, [
    op('outdentNode', { layer: 'FM' }), op('moveLayerInto', 'FM', 7, null), undo, undo,
  ]);
  S('play-range', 'h-basic', { frame: 5, layer: 'A' }, {}, [
    op('setIn'), op('setOut'), at({ frame: 12 }), op('setOut'), op('setIn', 20), op('setOut', 3), op('setIn', -4), op('setOut', 99), op('clearInOut'), op('clearInOut'), undo, undo, undo,
    op('setInOut', 4, 9), op('setInOut', 9, 4), op('setInOut', 0, 23), op('setInOut', -3, 99), op('setIn', 0), op('setOut', 23), undo, undo, redo,
  ]);
  S('play-range-from-nothing', 'h-effects', { frame: 7, layer: 'Fx' }, {}, [
    op('clearInOut'), op('setIn'), op('setOut', 3), op('setOut', 15), op('setIn', 19), op('setOut', 0), op('clearInOut'), undo, undo, undo, redo,
  ]);
  S('play-range-still', 'h-still', { frame: 0, layer: 'S1' }, {}, [op('setIn'), op('setOut'), op('setInOut', 0, 0), op('clearInOut')]);
  S('copy-paste-keys', 'h-basic', { frame: 0, layer: 'A' }, {}, [
    op('copyKeys', { refs: ['c:A:A1', 'c:A:A2'] }), op('pasteKeys', { layerId: 'A', frame: 14 }), op('pasteKeys', { layerId: 'C', frame: 3 }), op('pasteKeys', { layerId: 'A', frame: 20 }), undo, undo, undo, redo,
    op('pasteKeys', { layerId: 'A', inPlace: true }), op('pasteKeys', { layerId: 'B', atEnd: true }), op('pasteKeys', { layerId: 'D', frame: 0 }), op('pasteKeys', { layerId: 'nope', frame: 0 }), op('pasteKeys', { layerId: 'B', frame: 99999 }), undo, undo,
    op('copyKeys', { layerId: 'B', frame: 9 }), op('pasteKeys', { layerId: 'C', frame: 0 }), op('pasteKeys', { layerId: 'E', frame: 0 }), op('copyKeys', { layerId: 'C', frame: 3 }), op('copyKeys', { refs: ['e:Fx:x:1'] }), op('copyKeys', { refs: [] }),
  ]);
  S('copy-paste-keys-cover', 'h-basic', { frame: 0, layer: 'A' }, { 'timeline.pasteOver': 'cover' }, [
    op('copyKeys', { refs: ['c:A:A1', 'c:A:A2'] }), op('pasteKeys', { layerId: 'A', frame: 3 }), op('pasteKeys', { layerId: 'B', frame: 5 }), undo, undo,
    op('copyKeys', { refs: ['c:B:B1', 'c:B:B2', 'c:A:A1'] }), op('pasteKeys', { layerId: 'E', frame: 6 }), op('pasteKeys', { layerId: 'B', frame: 0 }), op('pasteKeys', { layerId: 'C', frame: 2 }), undo,
  ]);
  S('copy-paste-keys-insert', 'h-basic', { frame: 0, layer: 'A' }, { 'timeline.pasteOver': 'insert' }, [
    op('copyKeys', { refs: ['c:A:A1', 'c:A:A2'] }), op('pasteKeys', { layerId: 'A', frame: 3 }), op('pasteKeys', { layerId: 'B', frame: 5 }), undo, undo,
    op('copyKeys', { refs: ['c:B:B1', 'c:B:B2', 'c:A:A1'] }), op('pasteKeys', { layerId: 'E', frame: 6 }), op('pasteKeys', { layerId: 'B', frame: 0 }), op('pasteKeys', { layerId: 'C', frame: 2 }), undo,
  ]);
  S('cut-paste-keys', 'h-basic', { frame: 0, layer: 'A' }, {}, [
    op('cutKeys', { refs: ['c:A:A2'] }), op('pasteKeys', { layerId: 'C', frame: 4 }), undo, undo, redo,
    op('cutKeys', { layerId: 'B', frame: 5 }), op('pasteKeys', { layerId: 'A', frame: 20 }), op('cutKeys', { refs: ['c:D:D1'] }), op('cutKeys', { layerId: 'C', frame: 0 }), op('cutKeys', { refs: ['c:E:E2', 'c:E:E3'] }), op('pasteKeys', { inPlace: true }),
  ]);
  S('copy-paste-pair-keys', 'h-pair', { frame: 0, layer: 'IV' }, {}, [
    op('copyKeys', { refs: ['c:Mid:M1'] }), op('pasteKeys', { layerId: 'Gap', frame: 6 }), op('pasteKeys', { layerId: 'Back', frame: 2 }), op('pasteKeys', { layerId: 'Mid', inPlace: true }), undo, undo, undo,
    op('copyKeys', { refs: ['c:Back:bk1', 'c:Gap:G1'] }), op('pasteKeys', { layerId: 'Gap', frame: 4 }), op('pasteKeys', { layerId: 'Mid', frame: 8 }), op('pasteKeys', { layerId: 'Back', frame: 0 }),
  ]);
  S('solo-layers', 'h-basic', { frame: 0, layer: 'A' }, {}, [
    op('toggleSolo', 'A'), op('toggleSolo', 'A'), op('toggleSolo', 'B'), op('toggleSolo', 'C'), op('toggleSolo', 'nope'), op('setLayerVisible', 'D', false), op('toggleSolo', 'D'), op('toggleSolo', 'D'), undo, undo, redo,
  ]);
  S('solo-cameras', 'camera', { frame: 0, layer: null }, {}, [op('toggleSolo', 'l1'), op('toggleSolo', 'l2'), op('toggleSolo', 'l2'), undo, undo]);
  S('undo-redo-chains', 'h-basic', { frame: 3, layer: 'A' }, {}, [
    op('newBlankKey', 'C', 2), op('insertFrame', 'A', 2), op('setExposure', 3, 'B', 9), undo, undo, undo, undo, redo, redo, op('addMarker', 3), redo, undo, redo, redo, redo, redo, undo,
    op('renameLayer', 'A', 'One'), op('renameLayer', 'A', 'Two'), undo, undo, undo, redo, redo, redo,
  ]);
  S('in-symbol-refusals', 'h-editing', { frame: 0, layer: 'SY1' }, {}, [
    op('addClip', 0, 3), op('duplicateClip', 'k1'), op('renameClip', 'k1', 'x'), op('setClipRange', 'k1', 0, 2), op('setClipLoop', 'k1', false), op('setClipDirection', 'k1', 'reverse'), op('setClipRepeat', 'k1', 2), op('removeClip', 'k1'),
    op('addMarker', 2), op('renameMarker', 'm1', 'x'), op('moveMarker', 'm1', 2), op('removeMarker', 'm1'),
  ]);
  S('in-symbol-edits', 'h-editing', { frame: 0, layer: 'SY1' }, { 'timeline.tidyEnd': 'tidy' }, [
    op('newBlankKey', 'SY1', 2), op('insertFrame', 'SY2', 3), op('deleteKey', 'SY1', 5), op('setDocLength', 12), op('tidyEnd'), op('setDocLength', 4), op('addVectorLayer'), op('duplicateLayer', 'SY2'), op('deleteLayer', 'SY2'),
    op('moveCel', 'SY1', 'y1', 5), op('nudgeKey', 1, 1, 'SY1', 0), op('deleteKeys', ['c:SY1:y2']), op('setIn', 2), op('copyKeys', { layerId: 'SY1', frame: 0 }), op('pasteKeys', { layerId: 'SY2', frame: 8 }), undo, undo, undo,
  ]);
  S('shared-layers', 'h-shared', { frame: 0, layer: 'SL1' }, {}, [
    op('addVectorLayer'), op('addPixelLayer', 'SL1'), op('duplicateLayer', 'SL1'), op('duplicateLayer', 'SL2'), op('deleteLayer', 'SL1'), op('reorderLayer', 'SL2', 0), undo, undo, undo, redo,
    op('newBlankKey', 'SL1', 4), op('deleteKey', 'SL2', 2), op('setExposure', 2, 'SL1', 0), op('makeOwnDrawing', 'SL1', 0), op('insertFrameAll', 1), op('removeFrameAll', 1),
  ]);
  // A row's own keys: held symbols, glides, a shared drawing, tints, a line drawing on, bones, a camera.
  S('props-move-held', 'h-props', { frame: 0, layer: 'P' }, {}, [
    op('moveKeys', ['p:P:position:p2'], 1), undo, redo, undo,
    op('moveKeys', ['p:P:position:p2'], -1), undo, op('moveKeys', ['p:P:position:p2'], 3), undo,
    op('moveKeys', ['p:P:position:p2'], 4), op('moveKeys', ['p:P:position:p2'], 5), undo,
    op('moveKeys', ['p:P:position:p3'], 4), undo, op('moveKeys', ['p:P:position:p3'], 6), op('moveKeys', ['p:P:position:p5'], -1), op('moveKeys', ['p:P:position:p5'], -2),
    op('moveKeys', ['p:P:position:p1'], 1), op('moveKeys', ['p:P:position:p2'], -40), op('moveKeys', ['p:P:position:p2'], 30),
    op('moveKeys', ['p:P:position:p2', 'p:P:rotation:p2'], 2), undo, op('moveKeys', ['p:P:rotation:p2', 'p:P:opacity:p3'], 1), undo,
    op('moveKeys', ['p:P:position:p2', 'p:P:position:p3'], 1), undo, op('moveKeys', ['p:P:position:p3', 'p:P:position:p2', 'p:P:scale:p3', 'p:P:skew:p5'], 1), undo,
    op('moveKeys', ['p:P:position:p2'], 1, 'drag'), op('moveKeys', ['p:P:position:p3'], 1, 'drag'), wait(2000), op('moveKeys', ['p:P:position:p5'], 1, 'drag'), undo, undo,
    op('moveKeys', ['c:P:p2', 'p:P:position:p3'], 1), op('moveKeys', ['c:P:p2', 'p:P:position:p2'], 1), undo,
    op('moveKeys', ['p:P:position:nope'], 1), op('moveKeys', ['p:P:nothing:p2'], 1), op('moveKeys', ['p:Nope:position:p2'], 1), op('moveKeys', ['p:P:position:p4'], 1),
    op('scaleKeys', ['p:P:position:p2', 'p:P:position:p3'], 2), undo, op('scaleKeys', ['p:P:position:p2', 'p:P:position:p3', 'p:P:position:p5'], 0.5), undo,
    op('scaleKeys', ['p:P:position:p3', 'p:P:position:p5'], 0.5, 4), undo, op('scaleKeys', ['p:P:position:p2', 'p:P:rotation:p5'], 3), op('scaleKeys', ['p:P:position:p2', 'p:P:position:p3'], 0.2),
  ]);
  S('props-delete', 'h-props', { frame: 0, layer: 'P' }, {}, [
    op('deleteKeys', ['p:P:position:p2']), undo, redo, undo, op('deleteKeys', ['p:P:position:p1']), op('deleteKeys', ['p:P:position:p2', 'p:P:position:p3']), undo,
    op('deleteKeys', ['p:P:rotation:p2', 'p:P:opacity:p3', 'p:P:scale:p3']), undo, op('deleteKeys', ['p:P:position:p4']), op('deleteKeys', ['p:P:position:nope']),
    op('deleteKeys', ['c:P:p2', 'p:P:position:p3']), undo, op('deleteKeys', ['p:P:position:p1', 'c:P:p3']), undo, op('deleteKeys', ['c:P:p2', 'p:P:position:p2']), undo,
    op('deleteKeys', ['p:P:position:p5', 'p:P:skew:p5', 'p:P:rotation:p5']), undo, op('deleteKeys', ['p:P:position:p2', 'p:Q:position:q2']), undo,
    op('deleteKeys', ['p:Q:position:q2']), op('deleteKeys', ['p:Q:position:q4']), op('deleteKeys', ['p:Q:rotation:q4', 'p:Q:scale:q4']), undo, undo, undo,
    op('deleteKeys', ['p:P:position:p3', 'p:P:position:p5', 'p:P:rotation:p5']), op('deleteKeys', ['p:P:opacity:p2']),
  ]);
  S('props-glide', 'h-props', { frame: 0, layer: 'Q' }, {}, [
    op('moveKeys', ['p:Q:position:q2'], 2), undo, op('moveKeys', ['p:Q:position:q2'], -2), undo, op('moveKeys', ['p:Q:position:q2'], -5), undo, op('moveKeys', ['p:Q:position:q2'], -6),
    op('moveKeys', ['p:Q:rotation:q2'], 1), undo, op('moveKeys', ['p:Q:position:q4'], 3), undo, op('moveKeys', ['p:Q:position:q4'], -3), undo,
    op('moveKeys', ['p:Q:position:q2', 'p:Q:rotation:q2', 'p:Q:opacity:q2'], 1), undo, op('moveKeys', ['p:Q:position:q2', 'p:Q:position:q4'], 1), undo,
    op('moveKeys', ['p:Q:position:q4'], 6), op('moveKeys', ['p:Q:position:q4'], 7), op('moveKeys', ['p:Q:position:q4'], -1), undo,
    op('scaleKeys', ['p:Q:position:q2', 'p:Q:position:q4'], 0.5), undo, op('scaleKeys', ['p:Q:position:q2', 'p:Q:position:q4'], 1.5), undo, op('scaleKeys', ['p:Q:position:q2', 'p:Q:position:q4'], 2),
  ]);
  S('props-shared-drawings', 'h-props', { frame: 0, layer: 'R' }, {}, [
    op('moveKeys', ['p:R:position:r3'], 1), undo, op('moveKeys', ['p:R:position:r3'], -1), undo, op('moveKeys', ['p:R:position:r4'], -2), undo, op('moveKeys', ['p:R:position:r4'], 2), undo,
    op('deleteKeys', ['p:R:position:r3']), undo, op('deleteKeys', ['p:R:position:r4']), undo, op('deleteKeys', ['p:R:position:r3', 'p:R:position:r4']), undo,
    op('moveKeys', ['p:R:rotation:r3'], 1), op('deleteKeys', ['p:R:rotation:r4']),
  ]);
  S('props-look-and-draw-on', 'h-props', { frame: 0, layer: 'Z' }, {}, [
    op('moveKeys', ['p:Z:tint:z2'], 1), undo, op('moveKeys', ['p:Z:tint:z3'], -1), undo, op('deleteKeys', ['p:Z:tint:z3']), undo, op('deleteKeys', ['p:Z:tint:z2']), undo,
    op('moveKeys', ['p:Z:opacity:z3'], 2), op('deleteKeys', ['p:Z:opacity:z3']), undo, undo, op('deleteKeys', ['p:Z:opacity:z4', 'p:Z:tint:z3']), undo,
    op('scaleKeys', ['p:Z:tint:z2', 'p:Z:tint:z3'], 2), undo,
    op('moveKeys', ['p:T:trim:t2'], 1), undo, op('moveKeys', ['p:T:trim:t3'], -1), undo, op('deleteKeys', ['p:T:trim:t3']), undo, op('deleteKeys', ['p:T:trim:t4']), undo,
    op('deleteKeys', ['p:T:trim:t2', 'p:T:trim:t3', 'p:T:trim:t4']), undo, op('moveKeys', ['p:T:trim:t4'], 2), op('moveKeys', ['p:T:trim:t1'], 1), op('scaleKeys', ['p:T:trim:t2', 'p:T:trim:t4'], 0.5),
  ]);
  S('props-bones', 'h-props', { frame: 0, layer: 'Rig' }, {}, [
    op('moveKeys', ['p:Rig:bone-b1:g2'], 1), undo, op('moveKeys', ['p:Rig:bone-b2:g2'], 2), undo, op('moveKeys', ['p:Rig:bone-b1:g2'], -1), undo,
    op('moveKeys', ['p:Rig:bone-b1:g2', 'p:Rig:bone-b2:g2'], 3), undo, op('moveKeys', ['p:Rig:bone-b2:g4'], -3), undo, op('moveKeys', ['p:Rig:bone-b2:g4'], 1), undo,
    op('moveKeys', ['p:Rig:bone-b2:g4'], -1), op('moveKeys', ['p:Rig:bone-b2:g4'], -6), op('moveKeys', ['p:Rig:bone-b9:g2'], 1),
    op('deleteKeys', ['p:Rig:bone-b1:g2']), undo, op('deleteKeys', ['p:Rig:bone-b2:g4']), undo, op('deleteKeys', ['p:Rig:bone-b2:g2']), undo, op('deleteKeys', ['p:Rig:bone-b1:g1']), op('deleteKeys', ['p:Rig:bone-b1:g2', 'p:Rig:bone-b2:g2', 'p:Rig:bone-b2:g4']),
    undo, op('scaleKeys', ['p:Rig:bone-b1:g2', 'p:Rig:bone-b2:g4'], 0.5), undo, op('scaleKeys', ['p:Rig:bone-b2:g2', 'p:Rig:bone-b2:g4'], 1.5),
  ]);
  S('props-camera', 'h-props', { frame: 0, layer: 'Cam' }, {}, [
    op('moveKeys', ['p:Cam:cam-zoom:c2'], 1), undo, op('moveKeys', ['p:Cam:cam-rotation:c2'], -2), undo, op('moveKeys', ['p:Cam:cam-position:c4'], 2), undo,
    op('moveKeys', ['p:Cam:cam-position:c5'], -3), undo, op('moveKeys', ['p:Cam:cam-position:c5'], -1), op('moveKeys', ['p:Cam:cam-zoom:c2', 'p:Cam:cam-rotation:c2', 'p:Cam:cam-position:c2'], 2), undo,
    op('moveKeys', ['p:Cam:cam-zoom:c2'], 5), undo, op('moveKeys', ['p:Cam:cam-zoom:c4'], 3), undo,
    op('deleteKeys', ['p:Cam:cam-position:c4']), undo, op('deleteKeys', ['p:Cam:cam-zoom:c4']), undo, op('deleteKeys', ['p:Cam:cam-rotation:c2', 'p:Cam:cam-zoom:c2']), undo, op('deleteKeys', ['p:Cam:cam-position:c1']),
    op('scaleKeys', ['p:Cam:cam-position:c2', 'p:Cam:cam-position:c4'], 0.5), undo, op('scaleKeys', ['p:Cam:cam-position:c2', 'p:Cam:cam-position:c4'], 2),
  ]);
  S('props-locked-and-mixed', 'h-props', { frame: 0, layer: 'P' }, {}, [
    op('moveKeys', ['p:Lk:position:lkd2'], 1), op('moveKeys', ['p:Lk:position:lk2'], 1), op('deleteKeys', ['p:Lk:position:lk2']), op('moveKeys', ['p:P:position:p2', 'p:Lk:position:lk2'], 1),
    op('moveKeys', ['p:P:position:p2', 'p:Q:position:q2', 'p:Rig:bone-b1:g2', 'p:Cam:cam-zoom:c2'], 1), undo, op('deleteKeys', ['p:P:position:p2', 'p:Q:position:q2', 'p:Rig:bone-b1:g2', 'p:Cam:cam-zoom:c2']), undo,
    op('setLayerLocked', 'P', true), op('moveKeys', ['p:P:position:p2'], 1), op('deleteKeys', ['p:P:position:p2']), op('setLayerLocked', 'P', false), op('moveKeys', ['p:P:position:p2'], 1), undo,
    op('moveKeys', ['p:P:position:p2', 'c:P:p5'], 1), op('moveKeys', ['p:P:position:p2', 'c:Q:q5'], 1), undo,
  ]);
  S('still-edits', 'h-still', { frame: 0, layer: 'S1' }, {}, [
    op('newBlankKey', 'S2', 0), op('insertFrame', 'S1', 0), op('removeFrame', 'S1', 0), op('removeFrame', 'S1', 0), op('deleteKey', 'S1', 0), op('setDocLength', 4), op('newBlankKey', 'S2', 2), op('tidyEnd'), op('setDocLength', 1), undo, undo, undo,
    op('addMarker', 5), op('addClip', 0, 9), op('setClipRange', 'k1', 0, 3), op('moveMarker', 'm1', 4), undo,
  ]);
  S('kitchen-sink-edits', 'kitchen-sink', { frame: 3, layer: null }, {}, [
    op('newBlankKey', U, 7), op('duplicateKey', U, 2), op('insertFrameAll', 5), op('removeFrameAll', 5), op('tidyEnd'), op('setDocLength', 30), op('addClip', 2, 8), op('addMarker', 4), op('toggleSolo', U), undo, undo, undo, redo,
    op('stepLayer', 'up'), op('stepLayer', 'down'), op('reorderLayer', 'nope', 1), op('duplicateLayer'), op('deleteLayer'), undo,
  ]);
  S('puppet-edits', 'template-puppet', { frame: 4, layer: null }, {}, [
    op('newBlankKey', U, 6), op('duplicateKey'), op('insertFrame'), op('setExposure', 3), op('nudgeKey', 2, 2), op('duplicateLayer'), op('toggleSolo', U), undo, undo, undo, redo,
  ]);
  // ---- the other half of a layer (draw anywhere)
  S('pairs-add-half', 'h-basic', { frame: 0, layer: 'A' }, {}, [
    op('addHalfNow'), undo, redo,
    op('addHalfNow'),
    at({ activeLayerId: 'B' }), op('addHalfNow'),
    at({ activeLayerId: 'C' }), op('addHalfNow'),
    at({ activeLayerId: 'D' }), op('addHalfNow'),
    at({ activeLayerId: 'E' }), op('addHalfNow'), undo, undo, undo,
    op('addHalfNow'),
  ]);
  S('pairs-add-half-pixel-size', 'h-pair', { frame: 0, layer: 'Mid' }, {}, [
    op('addHalfNow'), undo,
    at({ activeLayerId: 'Solo' }), op('addHalfNow'),
    at({ activeLayerId: 'IP' }), op('addHalfNow'),
    at({ activeLayerId: 'Back' }), op('addHalfNow'), undo, redo,
  ]);
  S('pairs-add-half-cannot', 'h-props', { frame: 0, layer: 'Rig' }, {}, [
    op('addHalfNow'), at({ activeLayerId: 'Cam' }), op('addHalfNow'), at({ activeLayerId: 'Lk' }), op('addHalfNow'), at({ activeLayerId: 'P' }), op('addHalfNow'),
  ]);
  S('pairs-stroke-makes-the-half', 'h-pair', { frame: 1, layer: 'Mid' }, {}, [
    op('beginStroke', 'pencil', ['vector', 'pixel']),
    op('pressSide', 'pixel'), op('beginStroke', 'brush', ['vector', 'pixel']), op('newBlankKey', U, 6), undo, redo, undo,
    op('beginStroke', 'shade', ['pixel']), op('beginStroke', 'shade', ['pixel']), op('beginStroke', 'shade', ['pixel']), undo,
    at({ activeLayerId: 'IV' }), op('beginStroke', 'shade', ['pixel']), op('beginStroke', 'spray', ['pixel']),
    at({ activeLayerId: 'IP' }), op('beginStroke', 'rect', ['vector']), op('beginStroke', 'eraser', ['vector', 'pixel']), op('beginStroke', 'select', ['vector', 'pixel']),
  ]);
  S('pairs-stroke-refused', 'h-props', { frame: 0, layer: 'Lk' }, {}, [
    op('beginStroke', 'pencil', ['vector', 'pixel']), op('pressSide', 'pixel'), op('beginStroke', 'pencil', ['vector', 'pixel']),
    at({ activeLayerId: 'Rig' }), op('pressSide', 'pixel'), op('beginStroke', 'brush', ['vector', 'pixel']), op('beginStroke', 'shade', ['pixel']),
    at({ activeLayerId: 'Cam' }), op('beginStroke', 'brush', ['vector', 'pixel']),
    at({ activeLayerId: 'P' }), op('pressSide', 'pixel'), op('beginStroke', 'pencil', ['vector', 'pixel']),
  ]);
  S('pairs-stroke-told-no', 'h-pair', { frame: 0, layer: 'Mid' }, { 'toggle.makeLayer': 'tell' }, [
    op('pressSide', 'pixel'), op('beginStroke', 'brush', ['vector', 'pixel']), op('beginStroke', 'shade', ['pixel']),
    at({ activeLayerId: 'IV' }), op('beginStroke', 'shade', ['pixel']), op('pressSide', 'vector'),
  ]);
  S('pairs-the-switch', 'h-pair', { frame: 0, layer: 'Back' }, {}, [
    op('pressSide', 'pixel'), op('pressSide', 'vector'), op('pressSide', 'pixel'), op('beginStroke', 'pencil', ['vector', 'pixel']), undo,
    at({ activeLayerId: 'IV' }), op('pressSide', 'pixel'), op('pressSide', 'vector'), op('pressSide', 'vector'),
    at({ activeLayerId: 'IP' }), op('pressSide', 'vector'), op('goToSide', 'pixel'), op('goToSide', 'vector'),
    at({ activeLayerId: 'Solo' }), op('pressSide', 'vector'), op('pressSide', 'pixel'),
  ]);
  S('pairs-the-switch-makes-a-layer', 'h-single', { frame: 0, layer: 'Only' }, {}, [
    op('goToSide', 'pixel'), undo, redo, op('goToSide', 'vector'), op('goToSide', 'pixel'),
  ]);
  S('pairs-the-switch-asked-no', 'h-single', { frame: 0, layer: 'Only' }, { 'toggle.makeLayer': 'tell' }, [op('goToSide', 'pixel'), op('pressSide', 'pixel'), op('goToSide', 'vector')]);
  S('pairs-the-switch-from-a-camera', 'h-props', { frame: 0, layer: 'Cam' }, {}, [
    op('pressSide', 'vector'), at({ activeLayerId: 'Cam' }), op('pressSide', 'pixel'), undo, at({ activeLayerId: 'Cam' }), op('goToSide', 'pixel'),
  ]);

  // ---- easing and taking in-betweens off
  S('tween-ease-and-remove-plain', 'h-tween', { frame: 0, layer: 'Sym' }, {}, [
    op('makeTween', 'Sym', 0), op('setEase', 'backOut'), undo, redo, op('setEase', [0.2, 0.4, 0.6, 1]), op('setEase', 'linear'), op('removeTween'), undo, op('removeTween'), op('removeTween'),
    op('setEase', 'bounceOut'), op('removeTween', 'Sym', 4), op('removeTween', 'Vec', 0), op('removeTween', 'nope'),
    at({ activeLayerId: 'Lk', frame: 0 }), op('setEase', 'easeIn'), op('removeTween'),
    at({ activeLayerId: 'Vec', frame: 12 }), op('setEase', 'easeOut'), at({ activeLayerId: 'Vec', frame: 0 }), op('setEase', 'easeInOut'), op('setEase', 'elasticOut'),
  ]);
  // ---- the path to follow
  const wob = (n: number, x0: number, y0: number, x1: number, y1: number, amp: number) => Array.from({ length: n }, (_, i) => ({ x: x0 + ((x1 - x0) * i) / (n - 1), y: y0 + ((y1 - y0) * i) / (n - 1) + Math.sin(i * 0.7) * amp }));
  S('motion-path-drawn', 'h-tween', { frame: 0, layer: 'Sym' }, {}, [
    op('drawMotionPath', wob(40, 10, 40, 200, 90, 14), 1), undo, redo, op('drawMotionPath', wob(40, 10, 40, 200, 90, 14), 4), op('drawMotionPath', [{ x: 5, y: 5 }], 1),
    op('clearMotionPath'), undo, op('clearMotionPath'), op('setMotionPath', [{ x: 0, y: 0 }, { x: 30, y: 40 }, { x: 80, y: 10 }]),
    at({ activeLayerId: 'Lk', frame: 0 }), op('drawMotionPath', wob(20, 0, 0, 90, 90, 5), 1),
    at({ activeLayerId: 'Lone', frame: 2 }), op('drawMotionPath', wob(30, 0, 0, 120, 20, 9), 2),
  ]);
  S('motion-path-from-a-line', 'h-tween', { frame: 0, layer: 'Vec' }, {}, [
    op('pathFromSelection'), at({ selection: ['vas1'] }), op('pathFromSelection'), undo, redo,
    at({ activeLayerId: 'Sym', frame: 0, selection: ['nothing-here'] }), op('pathFromSelection'),
    at({ activeLayerId: 'Vec', frame: 4, selection: ['vbs1'] }), op('pathFromSelection'),
  ]);
  S('motion-path-asks-morph', 'h-tween', { frame: 0, layer: 'Vec' }, { 'tween.plainDrawing': 'morph' }, [op('drawMotionPath', wob(30, 0, 0, 150, 60, 6), 1), undo]);
  S('tween-ease-asks-morph', 'h-tween', { frame: 0, layer: 'Vec' }, { 'tween.plainDrawing': 'morph' }, [op('setEase', 'easeIn'), undo, at({ activeLayerId: 'Vec', frame: 0 }), op('setEase', 'linear')]);
  // ---- reference pictures
  S('reference-fit-fill-and-reset', 'h-reference', { frame: 0, layer: 'Ref' }, {}, [
    op('fitPicture', 'Ref', 'fit'), undo, redo, op('fitPicture', 'Ref', 'fill'), undo, op('resetPicture', 'Ref'), undo,
    op('fitPicture', 'Ref2', 'fit'), op('fitPicture', 'Ref2', 'fill'), op('resetPicture', 'Ref2'), op('fitPicture', 'Art', 'fit'), op('resetPicture', 'nope'),
  ]);
  S('reference-pictures-by-frame', 'h-reference', { frame: 3, layer: 'Ref' }, {}, [
    op('showPictureFrom', 'Ref', 3, { id: 'p3', name: 'new.png', mime: 'image/png', width: 64, height: 64 }), undo, redo,
    op('showPictureFrom', 'Ref', 6, { id: 'p1', name: 'sheet.png', mime: 'image/png', width: 400, height: 200 }),
    op('showPictureFrom', 'Ref2', 4, { id: 'p3', name: 'new.png', mime: 'image/png', width: 64, height: 64 }),
    op('removePictureFrom', 'Ref', 6), undo, op('removePictureFrom', 'Ref', 0), op('removePictureFrom', 'Ref', 2), op('removePictureFrom', 'Ref2', 0), op('removePictureFrom', 'Art', 0),
  ]);
  S('reference-show-and-hide', 'h-reference', { frame: 0, layer: 'Ref' }, {}, [op('toggleReference'), undo, redo, op('toggleReference'), op('toggleReference')]);

  // ---- notes
  S('notes-write-move-and-tick', 'h-notes', { frame: 0, layer: 'Ink' }, {}, [
    op('writeNote', 'n1', 'Page note, reworded'), op('writeNote', 'n1', 'Page note, reworded again'), op('moveNote', 'n1', 11.26, 13.04), op('moveNote', 'n1', 12, 14), undo, undo,
    op('tickNote', 'n1', true), undo, redo, op('tickNote', 'n1', false), op('tickNote', 'n2', false), op('writeNote', 'nope', 'x'), op('tickNote', 'nope', true),
  ]);
  S('notes-add-pin-answer-and-remove', 'h-notes', { frame: 5, layer: 'Late' }, {}, [
    op('addNote', { id: 'n5', x: 1, y: 2, text: 'A new one', by: 'Sam', at: 4000 }), undo, redo,
    op('repinNote', 'n1', 'frame', 5, 'Late'), op('repinNote', 'n4', 'layer', 5, 'Late'), op('repinNote', 'n3', 'page', 5, 'Late'), undo,
    op('answerNote', 'n1', '  Thanks  ', 'Sam', 5000), op('answerNote', 'n1', '   ', 'Sam', 5001), op('answerNote', 'nope', 'hello', 'Sam', 5002),
    op('removeNote', 'n4'), undo, op('removeNote', 'n1'), op('removeNote', 'n2'), op('removeNote', 'n3'), op('removeNote', 'n5'), undo,
  ]);
  S('notes-remove-the-finished-ones', 'h-notes', { frame: 0, layer: 'Ink' }, {}, [
    op('clearDoneNotes'), undo, redo, op('clearDoneNotes'), op('tickNote', 'n1', true), op('tickNote', 'n3', true), op('tickNote', 'n4', true), op('clearDoneNotes'), undo,
  ]);

  // ---- marks
  const route = (n: number, x0: number, y0: number, dx: number, dy: number) => Array.from({ length: n }, (_, i) => [x0 + dx * i, y0 + dy * i + (i % 3) * 0.4]).flat();
  S('marks-draw-each-kind', 'h-marks', { frame: 0, layer: 'Ink' }, {}, [
    op('markStroke', 'arrow', [30, 30, 90, 60], 1), op('markStroke', 'circle', [10, 10, 50, 40], 2), op('markStroke', 'scribble', route(30, 5, 5, 3, 1), 1),
    op('markWords', 12, 14, '  Make this snappier  '), op('markWords', 1, 1, '   '), undo, undo, redo,
    op('markStroke', 'arrow', [5, 5, 6, 5], 1), op('markStroke', 'circle', [5, 5, 5.5, 5.5], 4), op('markStroke', 'scribble', [3, 3, 3.1, 3.1], 1),
  ]);
  S('marks-the-pen-and-shift', 'h-marks', { frame: 2, layer: 'Late' }, {}, [
    op('markPen', { color: '#a855f7', w: 8 }), op('markStroke', 'arrow', [0, 0, 50, 20], 1, true), op('markStroke', 'circle', [0, 0, 40, 25], 1, true), op('markStroke', 'circle', [60, 60, 20, 90], 1, true),
    op('markPen', { color: '#ff3b5c', w: 3 }), op('markStroke', 'arrow', [0, 0, 50, 5], 3, true), op('markPen', { w: 40 }), op('markWords', 4, 4, 'big'), op('markPen', { color: '#12', w: 0 }), op('markWords', 4, 9, 'odd'),
  ]);
  S('marks-belong-to-the-frame', 'h-marks', { frame: 3, layer: 'Late' }, { 'marks.pin': 'frame' }, [op('markStroke', 'arrow', [1, 1, 40, 40], 1), op('markWords', 3, 3, 'here')]);
  S('marks-belong-to-the-page', 'h-marks', { frame: 3, layer: 'Late' }, { 'marks.pin': 'page' }, [op('markStroke', 'arrow', [1, 1, 40, 40], 1), op('markWords', 3, 3, 'here')]);
  S('marks-belong-to-the-layer', 'h-marks', { frame: 3, layer: 'Late' }, { 'marks.pin': 'layer' }, [op('markStroke', 'arrow', [1, 1, 40, 40], 1), op('markWords', 3, 3, 'here'), at({ activeLayerId: null }), op('markStroke', 'circle', [1, 1, 40, 40], 1)]);
  S('marks-rub-out', 'h-marks', { frame: 0, layer: 'Ink' }, {}, [
    op('eraseMark', 300, 300, 1), op('eraseMark', 50, 20, 1), undo, op('eraseMark', 20, 50, 1), op('eraseMark', 80, 45, 2), op('eraseMark', 10, 41, 1), undo, undo, undo,
    op('eraseMarksAlong', [10, 10, 35, 20, 50, 20, 20, 20, 50, 45, 80, 45, 6, 41], 1), undo, redo, op('removeMark', 'c1'), op('removeMark', 'c1'), undo,
  ]);
  S('marks-rub-out-on-another-frame', 'h-marks', { frame: 5, layer: 'Late' }, {}, [op('eraseMark', 10, 5, 1), op('eraseMark', 20, 10, 1), op('eraseMark', 10, 10, 1), op('eraseMark', 12, 8, 4), at({ frame: 6 }), op('eraseMark', 10, 5, 1)]);
  S('marks-clear', 'h-marks', { frame: 0, layer: 'Ink' }, {}, [
    op('clearMarks', 'frame'), undo, redo, op('clearMarks', 'frame'), at({ frame: 5 }), op('clearMarks', 'frame'), op('clearMarks', 'all'), undo, op('clearMarks', 'all'), op('clearMarks', 'all'), undo, undo,
  ]);

  // ---- record a move
  const hand = (n: number, dt: number, at: (u: number) => [number, number]) => Array.from({ length: n }, (_, i) => { const [x, y] = at(i / (n - 1)); return { t: Math.round(i * dt * 1000) / 1000, x: Math.round(x * 100) / 100, y: Math.round(y * 100) / 100 }; });
  const swoop = hand(30, 0.03, (u) => [20 + u * 140, 30 + Math.sin(u * Math.PI) * 60]);
  const wobble = hand(40, 0.025, (u) => [10 + u * 90 + Math.sin(u * 18) * 14, 20 + Math.cos(u * 11) * 20]);
  const paused = hand(36, 0.03, (u) => [u < 0.4 ? u * 300 : u > 0.6 ? 120 + (u - 0.6) * 200 : 120, u * 30]);
  S('record-a-move-on-a-symbol', 'h-tween', { frame: 0, layer: 'Sym' }, {}, [op('recordMove', swoop), undo, redo, op('recordMove', wobble, { detail: 0.9 }), undo, op('recordMove', paused, { detail: 0.2 })]);
  S('record-a-move-as-a-path', 'h-tween', { frame: 0, layer: 'Sym' }, {}, [op('recordMove', swoop, { keep: 'path' }), undo, op('recordMove', wobble, { keep: 'path', face: true }), op('retuneRecord', { detail: 1 }), op('retuneRecord', { keep: 'keys' }), op('recordAgain'), op('recordMove', paused, { keep: 'path', detail: 0 })]);
  S('record-a-move-on-plain-shapes', 'h-tween', { frame: 0, layer: 'Vec' }, {}, [op('recordMove', swoop), undo, at({ frame: 2, selection: ['va1'] }), op('recordMove', wobble), op('recordAgain'), at({ frame: 10 }), op('recordMove', paused, { detail: 0.6 })]);
  S('record-a-move-over-later-keys-replace', 'h-tween', { frame: 0, layer: 'Vec' }, {}, [op('recordMove', hand(60, 0.05, (u) => [u * 200, u * 80]), { detail: 0.3 }), undo, redo]);
  S('record-a-move-over-later-keys-push', 'h-tween', { frame: 0, layer: 'Vec' }, { 'record.room': 'push' }, [op('recordMove', hand(60, 0.05, (u) => [u * 200, u * 80]), { detail: 0.3 }), undo, redo]);
  S('record-a-move-from-the-middle-of-a-hold', 'h-tween', { frame: 2, layer: 'Sym' }, {}, [op('recordMove', swoop), at({ frame: 4 }), op('recordMove', wobble)]);
  S('record-a-move-on-pixel-art', 'h-tween', { frame: 0, layer: 'PixOne' }, {}, [op('recordMove', swoop), undo, redo, at({ activeLayerId: 'Pix', frame: 4 }), op('recordMove', paused)]);
  S('record-a-move-with-nothing-to-move', 'h-tween', { frame: 0, layer: 'Blank' }, {}, [op('recordMove', swoop), at({ activeLayerId: 'Lk' }), op('recordMove', swoop), at({ activeLayerId: 'Cam' }), op('recordMove', swoop), at({ activeLayerId: 'Rig' }), op('recordMove', swoop), at({ activeLayerId: 'Sym' }), op('recordMove', hand(2, 0.001, (u) => [u * 0.1, 0])), op('recordMove', [{ t: 0, x: 5, y: 5 }, { t: 0.5, x: 5, y: 5 }])]);
  S('record-a-move-where-an-inbetween-starts', 'h-tween', { frame: 4, layer: 'Sym' }, {}, [op('recordMove', swoop), undo, at({ frame: 5 }), op('recordMove', swoop)]);

  // ---- animation on and off
  S('animation-on-and-off', 'h-one-picture', { frame: 0, layer: 'Line' }, {}, [
    op('hideAnimation'), op('addAnimation'), undo, redo, op('addAnimation'), op('hideAnimation'), undo, op('hideAnimation'), op('addAnimation'),
  ]);
  S('animation-on-pixel-art', 'h-pixel-one-picture', { frame: 0, layer: 'Pix' }, {}, [op('addAnimation'), undo, redo, op('hideAnimation'), op('addAnimation')]);
  S('animation-off-and-back-with-frames', 'h-tween', { frame: 6, layer: 'Vec' }, {}, [op('addAnimation'), op('hideAnimation'), undo, redo, op('hideAnimation'), op('addAnimation'), undo]);

  // ---- lines that draw themselves
  S('trim-draw-on-and-off', 'h-tween', { frame: 0, layer: 'Vec' }, {}, [
    op('drawLine', 'on', 'Vec', 0, ['vas1'], 12), undo, redo, undo,
    op('drawLine', 'off', 'Vec', 0, ['vas1', 'vas2'], 12), undo,
    op('drawLine', 'on', 'Vec', 2, ['vas1'], 6), undo,
    op('drawLine', 'on', 'Vec', 10, ['vcs1'], 6), undo,
    op('drawLine', 'on', 'Vec', 0, ['vas2'], 4, 'inOrder'), undo,
    op('drawLine', 'on', 'Same', 0, ['mas1'], 4), undo,
    op('drawLine', 'on', 'Sym', 0, ['ss1'], 4),
  ]);
  S('trim-draw-on-refused', 'h-tween', { frame: 0, layer: 'Vec' }, {}, [
    op('drawLine', 'on', 'Lk', 0, ['lkd1s1'], 4), op('drawLine', 'on', 'Pix', 0, ['xas1'], 4), op('drawLine', 'on', 'Blank', 0, ['bas1'], 4),
    op('drawLine', 'on', 'nope', 0, ['vas1'], 4), op('drawLine', 'on', 'Vec', 8, ['vas1'], 4), op('drawLine', 'on', 'Vec', 0, ['nothing'], 4),
  ]);
  S('trim-set-and-show-whole', 'h-tween', { frame: 0, layer: 'Vec' }, {}, [
    op('setTrim', 'Vec', 0, ['vas1'], { end: 40 }), op('setTrim', 'Vec', 0, ['vas1'], { end: 60 }), op('setTrim', 'Vec', 2, ['vas1'], { start: 10 }), undo, undo,
    op('setTrim', 'Vec', 0, ['vas1', 'vas2'], { offset: 25, order: 'inOrder' }), op('showWhole', 'Vec', ['vas1']), undo, op('showWhole', 'Vec', ['vas1', 'vas2']), undo,
    op('setTrim', 'Vec', 8, ['vas1'], { end: 50 }), op('setTrim', 'Lk', 0, ['lkd1s1'], { end: 50 }), op('showWhole', 'Lk', ['lkd1s1']),
  ]);

  // ---- one-click motions
  S('motions-vector-plain-shapes', 'h-tween', { frame: 0, layer: 'Vec' }, {}, [
    op('makeMotion', 'bounce'), undo, redo, undo, op('makeMotion', 'wobble'), undo, op('makeMotion', 'float'), undo, op('makeMotion', 'popIn'), undo, op('makeMotion', 'shake'), undo, op('makeMotion', 'fadeIn'),
  ]);
  S('motions-symbols-and-holds', 'h-tween', { frame: 0, layer: 'Sym' }, {}, [
    op('makeMotion', 'bounce'), undo, op('makeMotion', 'shake', 'Sym', 3), undo, op('makeMotion', 'popIn', 'Sym', 6), op('makeMotion', 'fadeIn', 'Sym', 6), undo,
  ]);
  S('motions-room-squeezed', 'h-tween', { frame: 0, layer: 'Vec' }, { 'motion.room': 'squeeze' }, [op('makeMotion', 'float', 'Vec', 0), undo, op('makeMotion', 'bounce', 'Vec', 5), op('makeMotion', 'wobble', 'Vec', 10)]);
  S('motions-room-pushed', 'h-tween', { frame: 0, layer: 'Vec' }, { 'motion.room': 'push' }, [op('makeMotion', 'float', 'Vec', 0), undo, op('makeMotion', 'bounce', 'Vec', 5), op('makeMotion', 'wobble', 'Vec', 10)]);
  S('motions-shared-and-single-keys', 'h-tween', { frame: 0, layer: 'Same' }, {}, [op('makeMotion', 'bounce', 'Same', 0), undo, op('makeMotion', 'shake', 'Same', 4), undo, op('makeMotion', 'wobble', 'One', 3), undo, op('makeMotion', 'float', 'Lone', 2)]);
  S('motions-pixels', 'h-tween', { frame: 0, layer: 'Pix' }, {}, [op('makeMotion', 'bounce', 'Pix', 0), undo, redo, undo, op('makeMotion', 'popIn', 'Pix', 4), undo, op('makeMotion', 'fadeIn', 'PixOne', 0), op('makeMotion', 'shake', 'PixShared', 0)]);
  S('motions-refused', 'h-tween', { frame: 0, layer: 'Blank' }, {}, [
    op('makeMotion', 'bounce', 'Blank', 0), op('makeMotion', 'bounce', 'Lk', 0), op('makeMotion', 'bounce', 'nope', 0), op('makeMotion', 'bounce', 'Cam', 0), op('makeMotion', 'bounce', 'Rig', 0), op('makeMotion', 'bounce', 'PixBlank', 0),
    op('makeTween', 'Vec', 0), op('makeMotion', 'float', 'Vec', 0), op('makeMotion', 'float', 'Vec', 20),
  ]);

  // ---- in-betweens
  S('tween-plain-vector', 'h-tween', { frame: 0, layer: 'Vec' }, {}, [
    op('makeTween', 'Vec', 0), undo, redo,
    op('makeTween', 'Vec', 5), undo, undo,
    op('makeTween', 'Vec', 10, 'shape'), undo,
    op('makeTween', U, 4, 'shape'), op('makeTween', U, 10),
  ]);
  S('tween-plain-vector-the-active-layer', 'h-tween', { frame: 10, layer: 'Vec' }, {}, [op('makeTween'), op('makeTween', U, 0, 'shape')]);
  S('tween-symbols', 'h-tween', { frame: 0, layer: 'Sym' }, {}, [op('makeTween', 'Sym', 0), op('makeTween', 'Sym', 4), op('makeTween', 'Sym', 8), undo, redo, op('makeTween', 'Sym', 8, 'shape')]);
  S('tween-room-to-move', 'h-tween', { frame: 3, layer: 'One' }, {}, [
    op('makeTween', 'One', 3), undo, op('makeTween', 'One', 3, 'shape'), undo,
    op('makeTween', 'Lone', 2), undo, op('makeTween', 'Lone', 0), undo, op('makeTween', 'Lone', 5, 'shape'),
  ]);
  // ---- symbols and easing
  S('symbols-from-frames', 'h-symbols', { frame: 0, layer: 'Anim' }, {}, [
    op('makeSymbolFromFrames', 'Anim'), undo, redo, undo,
    op('makeSymbolFromFrames', 'Anim', ['a2', 'a3']), undo,
    op('makeSymbolFromFrames', 'Echo'), undo,
    op('makeSymbolFromFrames', 'Gaps'), undo,
    op('makeSymbolFromFrames', 'Gaps', ['g2'], 'Blink'), undo,
    op('makeSymbolFromFrames', 'Rig'), op('makeSymbolFromFrames', 'Lk'), op('makeSymbolFromFrames', 'Blank'), op('makeSymbolFromFrames', 'Cam'), op('makeSymbolFromFrames', 'nope'),
    op('makeSymbolFromFrames'),
  ]);
  S('symbols-from-pixel-art', 'h-symbols', { frame: 0, layer: 'Pix' }, {}, [
    op('makeSymbolFromPixels'), undo, redo, undo, op('makeSymbolFromPixels', 'PixOne', 'Sprite'), undo, op('makeSymbolFromPixels', 'PixBlank'), op('makeSymbolFromPixels', 'Vec'), op('makeSymbolFromPixels', 'nope'),
    at({ frame: 4 }), op('makeSymbolFromPixels', 'PixBlank'), undo, op('makeSymbolFromPixels', 'PixShared'), undo, at({ frame: 5 }), op('makeSymbolFromPixels', 'PixShared'),
    op('makeSymbolFromFrames', 'Pix'), undo, op('makeSymbolFromFrames', 'PixOne'), undo, op('makeSymbolFromFrames', 'PixShared'), undo, op('makeSymbolFromFrames', 'PixBlank'), undo,
    op('makeSymbolFromFrames', 'PixBlank', ['z1']), op('makeSymbolFromFrames', 'Pix', ['x2', 'x3'], 'Run'), undo, redo,
  ]);
  S('symbols-open-and-back-out', 'h-symbols', { frame: 0, layer: 'Sym' }, {}, [
    op('editInstance'), at({ selection: ['sia'] }), op('editInstance'), op('leaveSymbol'), undo, undo,
    at({ selection: ['sia'] }), op('editInstance', 'sia'), op('editInstance', 'sia'), op('editSymbol', 's2'), op('leaveSymbol', 1), op('leaveSymbol', 99), undo, undo, redo,
    op('editSymbol', 'nope'), op('editSymbol', 's3'), op('editSymbol', 's3'), op('leaveSymbol', 99), op('leaveSymbol'),
  ]);
  S('symbols-open-a-moving-one', 'h-symbols', { frame: 6, layer: 'Sym' }, {}, [
    op('makeTween', 'Sym', 4), at({ frame: 6, selection: ['sib'] }), op('editInstance'), op('leaveSymbol'), at({ frame: 2, selection: ['sia'] }), op('editInstance', 'sia'), op('leaveSymbol'),
  ]);
  S('symbols-swap-and-reset', 'h-symbols', { frame: 0, layer: 'Sym' }, {}, [
    op('swapSymbol', 's2'), at({ selection: ['sia'] }), op('swapSymbol', 's2'), undo, redo, op('swapSymbol', 'nope'), op('swapSymbol', 's1'),
    op('resetTransform'), at({ frame: 4, selection: ['sib'] }), op('resetTransform'), undo, at({ selection: [] }), op('resetTransform'),
    at({ selection: ['sib'], activeLayerId: 'Lk' }), op('swapSymbol', 's2'), at({ activeLayerId: 'Sym', selection: ['sia'] }), op('editInstance'), op('swapSymbol', 's1'), op('swapSymbol', 's3'), op('leaveSymbol'),
  ]);
  S('symbols-delete-unused', 'h-symbols', { frame: 0, layer: 'Sym' }, {}, [
    op('deleteUnused', 's3'), undo, op('deleteUnused', 's1'), op('deleteUnused'), undo, redo, op('deleteUnused'), op('deleteUnused', 'nope'),
  ]);
  S('tween-ease-and-remove', 'h-symbols', { frame: 4, layer: 'Sym' }, {}, [
    op('setEase', 'backOut'), undo, redo, op('setEase', [0.2, 0.4, 0.6, 1]), op('setEase', 'linear'), op('removeTween'), undo, op('removeTween'), op('removeTween'),
    at({ frame: 0 }), op('setEase', 'bounceOut'), op('removeTween', 'Sym', 4), op('removeTween', 'Vec', 0), op('removeTween', 'nope'),
    at({ frame: 2, activeLayerId: 'Anim' }), op('setEase', 'elasticOut'), at({ activeLayerId: 'Lk', frame: 0 }), op('setEase', 'easeIn'), op('removeTween'),
    at({ activeLayerId: 'Vec', frame: 12 }), op('setEase', 'easeOut'), at({ activeLayerId: 'Vec', frame: 0 }), op('setEase', 'easeInOut'),
  ]);
  S('tween-same-drawing-on-both-keys', 'h-tween', { frame: 0, layer: 'Same' }, {}, [op('makeTween', 'Same', 0), undo, op('makeTween', 'Same', 0, 'shape'), undo, op('makeTween', 'Same', 4)]);
  S('tween-cannot', 'h-tween', { frame: 0, layer: 'Blank' }, {}, [
    op('makeTween', 'Blank', 0), op('makeTween', 'Lk', 0), op('makeTween', 'nope', 0), op('makeTween', 'Vec', 7), op('makeTween', 'Vec', 15), op('makeTween', 'Pix', 0, 'shape'), op('makeTween', 'PixBlank', 0), op('makeTween', 'PixBlank', 4),
  ]);
  S('tween-camera', 'h-tween', { frame: 0, layer: 'Cam' }, {}, [op('makeTween', 'Cam', 0), op('makeTween', 'Cam', 6, 'shape'), op('makeTween', 'Cam', 12), undo, undo, redo]);
  S('tween-puppet-layer', 'h-tween', { frame: 0, layer: 'Rig' }, {}, [op('makeTween', 'Rig', 0), undo, op('makeTween', 'Rig', 6, 'shape')]);
  S('tween-pixels', 'h-tween', { frame: 0, layer: 'Pix' }, {}, [op('makeTween', 'Pix', 0), undo, redo, undo, op('makeTween', 'Pix', 4), op('makeTween', 'Pix', 10), undo, undo]);
  S('tween-pixels-a-lone-key', 'h-tween', { frame: 0, layer: 'PixOne' }, {}, [op('makeTween', 'PixOne', 0), undo, op('makeTween', 'PixOne', 3), undo, redo]);
  S('tween-pixels-shared-and-locked-palette', 'h-tween', { frame: 0, layer: 'PixShared' }, {}, [op('makeTween', 'PixShared', 0), undo, op('makeTween', 'PixShared', 4), op('makeTween', 'PixShared', 8), undo, undo]);

  // ---- symbols made from a layer's drawings
  S('symbols-frames-vector', 'h-tween', { frame: 0, layer: 'Vec' }, {}, [op('makeSymbolFromFrames'), undo, redo, undo, op('makeSymbolFromFrames', 'Vec', ['v2']), undo, op('makeSymbolFromFrames', 'Vec', ['v1', 'v2'], 'Walk')]);
  S('symbols-frames-vector-keys-with-symbols', 'h-tween', { frame: 0, layer: 'Sym' }, {}, [op('makeSymbolFromFrames'), undo, op('makeSymbolFromFrames', 'Sym', ['s2k', 's3k']), undo]);
  S('symbols-frames-vector-shared-drawing', 'h-tween', { frame: 0, layer: 'Same' }, {}, [op('makeSymbolFromFrames'), undo, op('makeSymbolFromFrames', 'Same', ['m1']), undo, op('makeSymbolFromFrames', 'One'), op('makeSymbolFromFrames', 'Lone')]);
  S('symbols-frames-pixels', 'h-tween', { frame: 0, layer: 'Pix' }, {}, [op('makeSymbolFromFrames'), undo, redo, undo, op('makeSymbolFromFrames', 'Pix', ['x1', 'x2']), undo, op('makeSymbolFromFrames', 'Pix', ['x3']), undo]);
  S('symbols-frames-pixels-one-and-shared', 'h-tween', { frame: 0, layer: 'PixOne' }, {}, [op('makeSymbolFromFrames'), undo, op('makeSymbolFromFrames', 'PixShared'), undo, op('makeSymbolFromFrames', 'PixShared', ['w1']), undo, op('makeSymbolFromFrames', 'PixBlank'), undo]);
  S('symbols-frames-refused', 'h-tween', { frame: 0, layer: 'Blank' }, {}, [op('makeSymbolFromFrames'), op('makeSymbolFromFrames', 'Lk'), op('makeSymbolFromFrames', 'Rig'), op('makeSymbolFromFrames', 'Cam'), op('makeSymbolFromFrames', 'nope')]);
  S('symbols-pixel-drawing', 'h-tween', { frame: 0, layer: 'Pix' }, {}, [op('makeSymbolFromPixels'), undo, op('makeSymbolFromPixels', 'PixOne'), undo, op('makeSymbolFromPixels', 'PixShared', 'Brick'), undo, redo, op('makeSymbolFromPixels', 'PixBlank'), op('makeSymbolFromPixels', 'Vec'), op('makeSymbolFromPixels', 'Lk')]);

  // ---- pasting keys between vector and pixel layers, and between pixel sizes
  S('cross-vector-to-pixel', 'h-cross', { frame: 0, layer: 'Mid' }, {}, [
    op('copyKeys', { layerId: 'Mid', frame: 3 }), op('pasteKeys', { layerId: 'Solo', frame: 2 }), undo, redo,
    op('pasteKeys', { layerId: 'IP', frame: 12 }), op('pasteKeys', { layerId: 'XP', inPlace: true }), undo, undo,
    op('copyKeys', { refs: ['c:Back:bk1', 'c:Mid:M1'] }), op('pasteKeys', { layerId: 'Solo', frame: 1 }), op('pasteKeys', { layerId: 'XP', frame: 4 }), undo,
    op('copyKeys', { refs: ['c:IV:V1', 'c:IV:V2'] }), op('pasteKeys', { layerId: 'Solo', atEnd: true }), op('pasteKeys', { layerId: 'Mid', frame: 9 }),
  ]);
  S('cross-pixel-to-vector', 'h-cross', { frame: 0, layer: 'Solo' }, {}, [
    op('copyKeys', { layerId: 'Solo', frame: 0 }), op('pasteKeys', { layerId: 'Mid', frame: 10 }), undo, redo,
    op('pasteKeys', { layerId: 'Back', frame: 2 }), op('pasteKeys', { layerId: 'Gap', frame: 5 }), undo, undo,
    op('copyKeys', { refs: ['c:XP:XP1', 'c:XP:XP2'] }), op('pasteKeys', { layerId: 'Gap', frame: 8 }), op('pasteKeys', { layerId: 'Back', inPlace: true }),
    op('newBlankKey', 'Solo', 12), op('copyKeys', { layerId: 'Solo', frame: 12 }), op('pasteKeys', { layerId: 'Mid', frame: 12 }), undo,
  ]);
  S('cross-another-pixel-size', 'h-cross', { frame: 0, layer: 'Solo' }, {}, [
    op('copyKeys', { layerId: 'Solo', frame: 0 }), op('pasteKeys', { layerId: 'XP', frame: 0 }), undo, redo, op('pasteKeys', { layerId: 'Solo', frame: 4 }),
    op('copyKeys', { layerId: 'XP', frame: 0 }), op('pasteKeys', { layerId: 'Solo', frame: 8 }), undo,
    op('copyKeys', { refs: ['c:Solo:S1', 'c:XP:XP1', 'c:Back:bk1'] }), op('pasteKeys', { layerId: 'Solo', frame: 3 }), op('pasteKeys', { layerId: 'XP', frame: 6 }),
  ]);
  S('cross-onto-a-pair', 'h-cross', { frame: 0, layer: 'IV' }, {}, [
    op('copyKeys', { layerId: 'Mid', frame: 3 }), op('pasteKeys', { layerId: 'IV', frame: 12 }), undo,
    op('copyKeys', { layerId: 'IP', frame: 4 }), op('pasteKeys', { layerId: 'Mid', frame: 12 }), op('pasteKeys', { layerId: 'Solo', frame: 12 }),
  ]);
}

// ---------------------------------------------------------------- the pure functions

interface PureCase {
  fn: string;
  choices: Record<string, string>;
  doc: any;
  args: unknown[];
  ret: unknown;
  doc_out: any;
}

interface Made {
  args: unknown[];
  call: (d: any) => unknown;
  choices?: Record<string, string>;
  /** Changes the starting document (the data form, before its bytes are made) first, for functions that fix up what is off. */
  prep?: (doc: any) => void;
}
type PureGen = (g: PG, d: any) => Made | null;

/** The picks a pure case makes from the document itself. */
class PG {
  rnd: () => number;
  E: Env;
  constructor(E: Env, seed: number) {
    this.E = E;
    this.rnd = seeded(seed);
  }
  int(a: number, b: number) {
    return a + Math.floor(this.rnd() * (b - a + 1));
  }
  chance(p: number) {
    return this.rnd() < p;
  }
  pick(list: readonly any[]): any {
    return list[Math.floor(this.rnd() * list.length)];
  }
  layer(d: any, f: (l: any) => boolean = () => true): any {
    const list = d.layers.filter(f);
    return list.length ? this.pick(list) : null;
  }
  /** A layer id, or now and then one that is not there. */
  layerId(d: any, f: (l: any) => boolean = () => true): string {
    const l = this.layer(d, f);
    return !l || this.chance(0.04) ? 'nope' : l.id;
  }
  cel(l: any): any {
    return l?.cels.length ? this.pick(l.cels) : null;
  }
  frame(d: any, l?: any): number {
    const r = this.rnd();
    if (l?.cels.length && r < 0.6) {
      const c = this.pick(l.cels) as any;
      return c.start + this.int(0, c.length - 1);
    }
    if (r < 0.8) return this.int(0, Math.max(0, d.length - 1));
    if (r < 0.9) return d.length + this.int(0, 3);
    return this.chance(0.5) ? -1 : 0;
  }
  folderId(d: any): string {
    const f = Object.keys(d.folders ?? {});
    return f.length && !this.chance(0.04) ? this.pick(f) : 'nope';
  }
  node(d: any): any {
    return this.chance(0.3) && Object.keys(d.folders ?? {}).length ? { folder: this.folderId(d) } : { layer: this.layerId(d) };
  }
  /** A row's own keys (ones the layer draws, and now and then a guess), the way the property walks pick them. */
  propRefs(d: any, max = 3): string[] {
    const out = new Set<string>();
    for (let i = this.int(1, max); i > 0; i--) {
      const l = this.layer(d);
      if (!l) continue;
      const rows = this.E.tracks.layerTracks(d, l).filter((t: any) => t.keys.length && t.keys[0].ref.startsWith('p:'));
      const ids = this.E.tracks.layerRows(l).map((r: any) => r.id);
      if (rows.length && !this.chance(0.1)) out.add(this.pick(this.pick(rows).keys as any[]).ref);
      else if (ids.length && l.cels.length) out.add(`p:${l.id}:${this.pick(ids)}:${(this.pick(l.cels) as any).id}`);
      else if (l.cels.length) out.add(`c:${l.id}:${(this.pick(l.cels) as any).id}`);
      if (this.chance(0.1) && l.cels.length) out.add(`c:${l.id}:${(this.pick(l.cels) as any).id}`);
    }
    return [...out];
  }
  refs(d: any, max = 3): string[] {
    const out = new Set<string>();
    for (let i = this.int(1, max); i > 0; i--) {
      const l = this.layer(d);
      if (!l) continue;
      const fxs = (l.effects ?? []).filter((e: any) => e.keys?.length);
      if (fxs.length && this.chance(0.3)) {
        const e = this.pick(fxs) as any;
        out.add(`e:${l.id}:${e.id}:${this.pick(e.keys as any[]).frame}`);
      } else if (l.cels.length) out.add(`c:${l.id}:${(this.pick(l.cels) as any).id}`);
    }
    return [...out];
  }

}

const find = (d: any, id: string) => d.layers.find((l: any) => l.id === id);
const nameOf = (x: any) => (x ? x.id : null);

/** One generator per function: it picks arguments from the document (as it is before) and says how to call. */
function pureGens(E: Env): Record<string, PureGen> {
  const C = E.core;
  const O = E.offset;
  const T = E.tidy;
  const I = E.inout;
  const F = E.effEdit;
  const P = E.pairs;
  const FC = E.frameClip;
  const KY = E.keys;
  const layerFrame = (name: keyof typeof C, extra: (g: PG, d: any) => unknown[] = () => []): PureGen => (g, d) => {
    const l = g.layerId(d);
    const f = g.frame(d, find(d, l));
    const rest = extra(g, d);
    return { args: [l, f, ...rest], call: (x) => (C[name] as any)(x, l, f, ...rest), choices: name === 'newBlankKey' ? { 'timeline.newKeyHold': g.pick(['until-next', 'one-frame']) } : undefined };
  };
  const layerOnly = (fnc: (x: any, l: string, ...r: any[]) => unknown, extra: (g: PG, d: any) => unknown[] = () => []): PureGen => (g, d) => {
    const l = g.layerId(d);
    const rest = extra(g, d);
    return { args: [l, ...rest], call: (x) => fnc(x, l, ...rest) };
  };
  /** One layer, a half of a pair most of the time where there is one. */
  const pairLayer = (fnc: (x: any, l: string) => unknown): PureGen => (g, d) => {
    const l = g.chance(0.75) && d.layers.some((y: any) => y.pair) ? g.layerId(d, (y) => !!y.pair) : g.layerId(d);
    return { args: [l], call: (x) => fnc(x, l) };
  };
  // Effect cases: one effect (animated half the time, now and then switched off) is put on a layer or a folder first, then edited.
  const FX_KINDS = ['blur', 'glow', 'shadow', 'adjust', 'outline', 'pixelate', 'grain', 'wave', 'fringe', 'vignette', 'motionblur', 'tooth'];
  const FX_PARAMS: Record<string, { key: string; min: number; max: number; def: number; colour: boolean }[]> = Object.fromEntries(
    FX_KINDS.map((k) => [k, (E.effModel.effectInfo(k as any).params as any[]).map((p) => ({ key: p.key, min: p.type === 'color' ? 0 : p.min, max: p.type === 'color' ? 0 : p.max, def: p.type === 'color' ? 0 : p.default, colour: p.type === 'color' }))]),
  );
  const fxTarget = (g: PG, d: any): any => (g.chance(0.25) && Object.keys(d.folders ?? {}).length ? { folder: g.folderId(d) } : { layer: g.layerId(d) });
  const fxPick = (g: PG, d: any) => {
    const t = fxTarget(g, d);
    const kind = g.pick(FX_KINDS);
    const animated = g.chance(0.5);
    const off = g.chance(0.2);
    const id = 'fxT';
    const prep = (j: any) => {
      const holder = 'layer' in t ? j.layers.find((l: any) => l.id === t.layer) : j.folders?.[t.folder];
      if (!holder) return;
      const nums = FX_PARAMS[kind].filter((p) => !p.colour);
      const fx: any = { id, kind, values: { [nums[0].key]: nums[0].def }, ...(off ? { on: false } : {}) };
      if (animated) fx.keys = [3, 9, 15].map((frame) => ({ frame, values: Object.fromEntries(nums.map((p, i) => [p.key, p.min + ((p.max - p.min) * ((i + frame) % 5)) / 5])) }));
      (holder.effects ??= []).push(fx);
      if (g.chance(0.4)) holder.effects.unshift({ id: 'fxU', kind: 'blur', values: { radius: 3 } });
    };
    return { t, id: g.chance(0.05) ? 'nope' : id, kind, prep };
  };
  const fxGen = (fnc: (x: any, t: any, id: string, ...r: any[]) => unknown, extra: (g: PG, d: any) => unknown[] = () => []): PureGen => (g, d) => {
    const f = fxPick(g, d);
    const rest = extra(g, d);
    return { args: [f.t, f.id, ...rest], call: (x) => fnc(x, f.t, f.id, ...rest), prep: f.prep };
  };
  const clipOf = (d: any, picks: any[]) => E.frameClip.clipFromCels(d, picks);
  /** A clip made from vector layers that are not a pair (so every drawing in it can be stored in the case). */
  const vecClip = (g: PG, d: any) => {
    const ok = (l: any) => l.kind === 'vector' && !P.pairOf(d.layers, l) && l.cels.length > 0;
    const picks: any[] = [];
    for (let i = g.int(1, 3); i > 0; i--) {
      const l = g.layer(d, ok);
      if (!l) break;
      for (let j = g.int(1, 3); j > 0; j--) picks.push({ layerId: l.id, celId: g.pick(l.cels as any[]).id });
    }
    return picks.length ? { clip: clipOf(structuredClone(d), picks), picks } : null;
  };
  const toIds = (x: any) => nameOf(x);
  const targets = (t: any) => (t.ok ? { ok: true, layers: t.layers.map((l: any) => l.id) } : { ok: false, why: t.why });
  const NAMEPOOL = ['Ink', '', '  ', '  Trim me  ', 'Run', 'Run copy', 'Run copy 2', 'Back', 'x'.repeat(70)];
  const g_: Record<string, PureGen> = {
    'edit-core.cloneDrawing': (g, d) => {
      const ids = Object.keys(d.drawings);
      if (!ids.length) return null;
      const id = g.pick(ids);
      return { args: [id], call: (x) => C.cloneDrawing(x.drawings[id]) };
    },
    'edit-core.ensureLength': (g, d) => {
      const n = g.int(0, d.length + 12);
      return { args: [n], call: (x) => void C.ensureLength(x, n) };
    },
    'edit-core.holdsUntilNext': (g) => ({ args: [], call: () => C.holdsUntilNext(), choices: { 'timeline.newKeyHold': g.pick(['until-next', 'one-frame']) } }),
    'edit-core.newKeySpan': (g, d) => {
      const l = g.layerId(d);
      const f = g.frame(d, find(d, l));
      const hold = g.pick([true, false, U]);
      return { args: [l, f, hold], call: (x) => C.newKeySpan(x, find(x, l), f, hold === U ? undefined : (hold as boolean)), choices: { 'timeline.newKeyHold': g.pick(['until-next', 'one-frame']) } };
    },
    'edit-core.autoHeldAt': (g, d) => {
      const held = g.layer(d, (y) => y.cels.some((c: any) => c.autoHold));
      const l = held && g.chance(0.7) ? held : g.layer(d);
      if (!l) return null;
      const c = l.cels.filter((y: any) => y.autoHold);
      const f = c.length && g.chance(0.8) ? (g.pick(c) as any).start + g.int(1, 4) : g.frame(d, l);
      return { args: [l.id, f], call: (x) => toIds(C.autoHeldAt(find(x, l.id), f)) };
    },
    'edit-core.splitAutoHold': (g, d) => {
      const l = g.layer(d, (y) => y.cels.length > 0);
      if (!l) return null;
      const held = l.cels.filter((c: any) => c.autoHold);
      const c = held.length && g.chance(0.8) ? g.pick(held) : g.pick(l.cels);
      const f = g.chance(0.8) ? c.start + g.int(1, Math.max(1, c.length - 1)) : g.frame(d, l);
      const dr = g.pick([...Object.keys(d.drawings), 'newdraw']);
      return { args: [l.id, c.id, f, dr], call: (x) => toIds(C.splitAutoHold(find(x, l.id), find(x, l.id).cels.find((y: any) => y.id === c.id), f, dr)) };
    },
    'edit-core.followEnd': (g, d) => {
      // As it is called: the length has just changed, and `old` is what it was.
      const was = d.length;
      const now = Math.max(1, was + g.int(-3, 6));
      return { args: [was], call: (x) => void C.followEnd(x, was), prep: (j) => void (j.length = now) };
    },
    'edit-core.newBlankKey': (g, d) => {
      const l = g.layerId(d);
      const f = g.frame(d, find(d, l));
      const copy = g.chance(0.3);
      return { args: [l, f, copy], call: (x) => C.newBlankKey(x, l, f, copy), choices: { 'timeline.newKeyHold': g.pick(['until-next', 'one-frame']) } };
    },
    'edit-core.duplicateKey': layerFrame('duplicateKey'),
    'edit-core.copyEarlierKey': layerFrame('copyEarlierKey', () => []),
    'edit-core.clearKey': layerFrame('clearKey'),
    'edit-core.makeOwnDrawing': layerFrame('makeOwnDrawing'),
    'edit-core.deleteKey': layerFrame('deleteKey'),
    'edit-core.insertFrame': layerFrame('insertFrame'),
    'edit-core.removeFrame': layerFrame('removeFrame'),
    'edit-core.setExposure': (g, d) => {
      const l = g.layerId(d);
      const f = g.frame(d, find(d, l));
      const n = g.int(0, 7);
      const clash = g.pick(['push', 'trim', U]);
      return { args: [l, f, n, clash], call: (x) => C.setExposure(x, l, f, n, clash === U ? undefined : (clash as any)) };
    },
    'edit-core.resizeCel': (g, d) => {
      const l = g.layer(d, (y) => y.cels.length > 0);
      if (!l) return null;
      const c = g.pick(l.cels as any[]);
      const n = g.pick([g.int(0, 9), 1, c.length, c.length + 1, 2.6]);
      const clash = g.pick(['push', 'trim', U]);
      const cid = g.chance(0.04) ? 'nocel' : c.id;
      return { args: [l.id, cid, n, clash], call: (x) => C.resizeCel(x, l.id, cid, n, clash === U ? undefined : (clash as any)) };
    },
    'edit-core.moveCel': (g, d) => {
      const l = g.layer(d, (y) => y.cels.length > 0);
      if (!l) return null;
      const c = g.pick(l.cels as any[]);
      const start = g.pick([g.int(-1, d.length + 3), c.start, c.start + 1]);
      const clash = g.pick(['push', 'trim', U]);
      const to = g.chance(0.4) ? g.layerId(d) : U;
      return { args: [l.id, c.id, start, clash, to], call: (x) => C.moveCel(x, l.id, c.id, start, clash === U ? undefined : (clash as any), to === U ? undefined : (to as string)) };
    },
    'edit-core.addVectorLayer': (g, d) => {
      const a = g.pick([U, null, g.layerId(d)]);
      const name = g.pick([U, 'Named', '']);
      return { args: [a, name], call: (x) => C.addVectorLayer(x, a === U ? undefined : (a as any), name === U ? undefined : (name as string)), choices: { 'draw.newLayerMode': g.pick(['object', 'merge']) } };
    },
    'edit-core.defaultPixelSize': (g, d) => {
      const a = g.pick([U, null, g.layerId(d)]);
      return { args: [a], call: (x) => C.defaultPixelSize(x, a === U ? undefined : (a as any)) };
    },
    'edit-core.addPixelLayer': (g, d) => {
      const a = g.pick([U, null, g.layerId(d)]);
      const name = g.pick([U, 'Named']);
      const ps = g.pick([U, 4, 16, 0]);
      return { args: [a, name, ps], call: (x) => C.addPixelLayer(x, a === U ? undefined : (a as any), name === U ? undefined : (name as string), ps === U ? undefined : (ps as number)) };
    },
    'edit-core.deleteLayer': layerOnly((x, l) => C.deleteLayer(x, l)),
    'edit-core.duplicateLayer': layerOnly((x, l) => C.duplicateLayer(x, l)),
    'edit-core.renameLayer': layerOnly((x, l, n) => C.renameLayer(x, l, n), (g) => [g.pick(NAMEPOOL)]),
    'edit-core.reorderLayer': layerOnly((x, l, to) => C.reorderLayer(x, l, to), (g, d) => [g.int(-2, d.layers.length + 2)]),
    'edit-core.stepLayer': layerOnly((x, l, dir) => C.stepLayer(x, l, dir), (g) => [g.pick(['up', 'down'])]),
    'edit-core.setLayerVisible': layerOnly((x, l, v) => C.setLayerVisible(x, l, v), (g) => [g.chance(0.5)]),
    'edit-core.setLayerLocked': layerOnly((x, l, v) => C.setLayerLocked(x, l, v), (g) => [g.chance(0.5)]),
    'edit-core.setLayerOnion': layerOnly((x, l, v) => C.setLayerOnion(x, l, v), (g) => [g.chance(0.5)]),
    'edit-core.setLayerReference': layerOnly((x, l, v) => C.setLayerReference(x, l, v), (g) => [g.chance(0.5)]),
    'edit-core.setLayerOpacity': layerOnly((x, l, v) => C.setLayerOpacity(x, l, v), (g) => [g.pick([0, 0.25, 0.5, 1, 1.5, -1])]),
    'edit-core.setFps': (g) => {
      const n = g.pick([0, 1, 12, 24, 60, 120, 300, 12.4, 12.6, -5]);
      return { args: [n], call: (x) => C.setFps(x, n) };
    },
    'edit-core.setDocLength': (g, d) => {
      const n = g.pick([0, 1, 5, d.length, d.length + 7, d.length - 3, 99999, 12.5]);
      return { args: [n], call: (x) => C.setDocLength(x, n) };
    },
    'edit-core.addClip': (g, d) => {
      const a = g.int(-2, d.length + 3);
      const b = g.int(-2, d.length + 3);
      const name = g.pick([U, 'Run', '  ', ' Spaced ']);
      const loop = g.pick([U, true, false]);
      return { args: [a, b, name, loop], call: (x) => C.addClip(x, a, b, name === U ? undefined : (name as string), loop === U ? undefined : (loop as boolean)) };
    },
    'edit-core.copyName': (g, d) => {
      const n = g.chance(0.5) && d.clips.length ? g.pick(d.clips as any[]).name : g.pick(NAMEPOOL);
      return { args: [n], call: (x) => C.copyName(x, n) };
    },
    'edit-core.duplicateClip': (g, d) => {
      const id = d.clips.length && !g.chance(0.05) ? g.pick(d.clips as any[]).id : 'nope';
      return { args: [id], call: (x) => C.duplicateClip(x, id) };
    },
    'edit-core.renameCel': (g, d) => {
      const l = g.layer(d, (y) => y.cels.length > 0);
      if (!l) return null;
      const c = g.pick(l.cels as any[]);
      const n = g.pick(['Hello', '  spaced  ', '', c.name ?? 'same', 'x'.repeat(80)]);
      return { args: [l.id, c.id, n], call: (x) => C.renameCel(x, l.id, c.id, n) };
    },
    'edit-core.renameClip': (g, d) => {
      const id = d.clips.length ? g.pick(d.clips as any[]).id : 'nope';
      const n = g.pick(NAMEPOOL);
      return { args: [id, n], call: (x) => C.renameClip(x, id, n) };
    },
    'edit-core.setClipRange': (g, d) => {
      const id = d.clips.length ? g.pick(d.clips as any[]).id : 'nope';
      const a = g.int(-2, d.length + 3);
      const b = g.int(-2, d.length + 3);
      return { args: [id, a, b], call: (x) => C.setClipRange(x, id, a, b) };
    },
    'edit-core.setClipLoop': (g, d) => {
      const id = d.clips.length ? g.pick(d.clips as any[]).id : 'nope';
      const v = g.chance(0.5);
      return { args: [id, v], call: (x) => C.setClipLoop(x, id, v) };
    },
    'edit-core.setClipDirection': (g, d) => {
      const id = d.clips.length ? g.pick(d.clips as any[]).id : 'nope';
      const v = g.pick(['forward', 'reverse', 'pingpong', 'pingpong-reverse']);
      return { args: [id, v], call: (x) => C.setClipDirection(x, id, v as any) };
    },
    'edit-core.setClipRepeat': (g, d) => {
      const id = d.clips.length ? g.pick(d.clips as any[]).id : 'nope';
      const v = g.pick(['forever', 1, 2, 3, 0, 0.5, -2, 2.4]);
      return { args: [id, v], call: (x) => C.setClipRepeat(x, id, v as any) };
    },
    'edit-core.removeClip': (g, d) => {
      const id = d.clips.length && !g.chance(0.1) ? g.pick(d.clips as any[]).id : 'nope';
      return { args: [id], call: (x) => C.removeClip(x, id) };
    },
    'edit-core.addMarker': (g, d) => {
      const f = g.int(-2, d.length + 3);
      const n = g.pick([U, 'Hit', '  ']);
      return { args: [f, n], call: (x) => C.addMarker(x, f, n === U ? undefined : (n as string)) };
    },
    'edit-core.renameMarker': (g, d) => {
      const id = d.markers.length ? g.pick(d.markers as any[]).id : 'nope';
      const n = g.pick(NAMEPOOL);
      return { args: [id, n], call: (x) => C.renameMarker(x, id, n) };
    },
    'edit-core.moveMarker': (g, d) => {
      const id = d.markers.length ? g.pick(d.markers as any[]).id : 'nope';
      const f = g.int(-2, d.length + 3);
      return { args: [id, f], call: (x) => C.moveMarker(x, id, f) };
    },
    'edit-core.removeMarker': (g, d) => {
      const id = d.markers.length && !g.chance(0.1) ? g.pick(d.markers as any[]).id : 'nope';
      return { args: [id], call: (x) => C.removeMarker(x, id) };
    },
    // offset-core
    'offset-core.stepOf': layerOnly((x, l) => (find(x, l) ? O.stepOf(find(x, l)) : null)),
    'offset-core.setOffset': (g, d) => {
      const l = g.layerId(d);
      const f = g.frame(d, find(d, l));
      const to = g.pick([U, { x: g.int(-9, 9), y: g.int(-9, 9) }, { x: 0, y: 0 }, { x: 2.5, y: -3.5 }]);
      return { args: [l, f, to], call: (x) => O.setOffset(x, l, f, to === U ? undefined : (to as any)) };
    },
    'offset-core.nudge': (g, d) => {
      const l = g.layerId(d);
      const f = g.frame(d, find(d, l));
      const dx = g.int(-3, 3);
      const dy = g.int(-3, 3);
      return { args: [l, f, dx, dy], call: (x) => O.nudge(x, l, f, dx, dy) };
    },
    'offset-core.folderLayers': (g, d) => {
      const fo = g.folderId(d);
      const f = g.frame(d);
      return { args: [fo, f], call: (x) => O.folderLayers(x, fo, f).map((l: any) => l.id) };
    },
    'offset-core.nudgeFolder': (g, d) => {
      const fo = g.folderId(d);
      const f = g.frame(d);
      const dx = g.int(-3, 3);
      const dy = g.int(-3, 3);
      return { args: [fo, f, dx, dy], call: (x) => O.nudgeFolder(x, fo, f, dx, dy) };
    },
    'offset-core.resetFolder': (g, d) => {
      const fo = g.folderId(d);
      const f = g.frame(d);
      return { args: [fo, f], call: (x) => O.resetFolder(x, fo, f) };
    },
    // tidyEnd
    'tidyEnd.fitLength': () => ({ args: [], call: (x) => T.fitLength(x) }),
    'tidyEnd.endCameIn': (g, d) => {
      const was = g.int(0, d.length + 6);
      return { args: [was], call: (x) => T.endCameIn(x, was) };
    },
    'tidyEnd.emptyTail': () => ({ args: [], call: (x) => T.emptyTail(x) }),
    'tidyEnd.tidyEnd': () => ({ args: [], call: (x) => T.tidyEnd(x) }),
    // inout and the play range
    'inout.inOutRange': () => ({ args: [], call: (x) => I.inOutRange(x) }),
    'inout.shiftInOut': (g, d) => {
      const f = g.int(-1, d.length + 2);
      const delta = g.pick([1, -1, 0, 2]);
      return { args: [f, delta], call: (x) => void I.shiftInOut(x, f, delta) };
    },
    'range.withEnd': (g) => {
      const length = g.int(1, 40);
      const cur = g.pick([U, { start: g.int(0, length), end: g.int(0, length) }, { start: 0, end: length - 1 }]);
      const end = g.pick(['in', 'out']);
      const f = g.pick([g.int(-3, length + 3), 2.5, 0]);
      return { args: [cur, length, end, f], call: () => E.range.withEnd(cur === U ? undefined : (cur as any), length, end as any, f) };
    },
    // keys
    'keys.retimeKeys': (g, d) => {
      const refs = g.refs(d);
      const how = g.chance(0.6) ? { shift: g.pick([-4, -2, -1, 1, 2, 3, 6]) } : { scale: { anchor: g.int(0, 8), factor: g.pick([0.5, 0.75, 1.5, 2, 3, 1]) } };
      const h: any = how;
      const map = 'shift' in h ? (f: number) => f + h.shift : KY.scaleMap(h.scale.anchor, h.scale.factor);
      return { args: [refs, how], call: (x) => KY.retimeKeys(x, refs, map) };
    },
    'keys.removeKeys': (g, d) => {
      const refs = g.refs(d);
      return { args: [refs], call: (x) => KY.removeKeys(x, refs) };
    },
    'keys.canShift': (g, d) => {
      const refs = g.refs(d);
      const by = g.pick([-3, -1, 1, 2, 5, 0]);
      return { args: [refs, by], call: (x) => KY.canShift(x, refs, by) };
    },
    'keys.clampShift': (g, d) => {
      const refs = g.refs(d);
      const by = g.pick([-8, -3, -1, 1, 3, 9, 0]);
      return { args: [refs, by], call: (x) => KY.clampShift(x, refs, by) };
    },
    'keys.firstFrameOf': (g, d) => {
      const refs = [...g.refs(d), ...(g.chance(0.1) ? ['junk', 'c:nope:nope'] : [])];
      return { args: [refs], call: (x) => KY.firstFrameOf(x, refs) ?? null };
    },
    'keys.layersOf': (g, d) => {
      const refs = [...g.refs(d), ...(g.chance(0.1) ? ['junk'] : [])];
      return { args: [refs], call: () => [...KY.layersOf(refs)] };
    },
    'keys.scaleMap': (g) => {
      const anchor = g.int(0, 10);
      const factor = g.pick([0.5, 0.75, 1.5, 2, 3, 1, 0.33]);
      const frames = Array.from({ length: 8 }, () => g.int(0, 20));
      return { args: [anchor, factor, frames], call: () => frames.map(KY.scaleMap(anchor, factor)) };
    },
    // effects: the list on a layer or a folder. The effect is put on first (by `prep`), so there is something to change.
    'effects.addEffect': (g, d) => {
      const t = fxTarget(g, d);
      const kind = g.pick(FX_KINDS);
      return { args: [t, kind], call: (x) => F.addEffect(x, t, kind) };
    },
    'effects.removeEffect': fxGen((x, t, id) => F.removeEffect(x, t, id)),
    'effects.moveEffect': fxGen((x, t, id, dir) => F.moveEffect(x, t, id, dir), (g) => [g.pick([-1, 1])]),
    'effects.setEffectOn': fxGen((x, t, id, on) => F.setEffectOn(x, t, id, on), (g) => [g.chance(0.5)]),
    'effects.setEffectValue': (g, d) => {
      const f = fxPick(g, d);
      const p = g.pick(FX_PARAMS[f.kind]);
      const v = p.colour ? g.pick(['#ff0000', '#00ff88', '#000000']) : g.pick([p.min, p.max, p.max * 3 + 7, (p.min + p.max) / 2, p.def, 3.25, -400]);
      const frame = g.int(0, 24);
      const key = g.chance(0.05) ? 'nope' : p.key;
      return { args: [f.t, f.id, key, v, frame], call: (x) => F.setEffectValue(x, f.t, f.id, key, v, frame), prep: f.prep };
    },
    'effects.setEffectAnimated': fxGen((x, t, id, on, frame) => F.setEffectAnimated(x, t, id, on, frame), (g) => [g.chance(0.6), g.int(0, 24)]),
    'effects.removeEffectKey': fxGen((x, t, id, frame) => F.removeEffectKey(x, t, id, frame), (g) => [g.pick([0, 3, 7, 12, 19, 24])]),
    'effects.resetEffect': fxGen((x, t, id) => F.resetEffect(x, t, id)),
    'effects.resetLook': (g, d) => {
      const f = fxPick(g, d);
      return { args: [f.t], call: (x) => F.resetLook(x, f.t), prep: f.prep };
    },
    // effects: clip, masks, folders
    'effects.setClip': layerOnly((x, l, on) => F.setClip(x, l, on), (g) => [g.chance(0.6)]),
    'effects.setMask': layerOnly((x, l, m) => F.setMask(x, l, m), (g) => [g.pick(['show', 'hide', null])]),
    'effects.useAsMask': layerOnly((x, l, s, m) => F.useAsMask(x, l, s, m), (g) => [g.pick(['below', 'all']), g.pick(['show', 'hide'])]),
    'effects.addMask': layerOnly((x, l, m) => F.addMask(x, l, m), (g) => [g.pick(['show', 'hide'])]),
    'effects.setMaskOn': (g, d) => {
      const l = g.layerId(d, (y) => !!y.mask);
      const on = g.chance(0.5);
      return { args: [l, on], call: (x) => F.setMaskOn(x, l, on) };
    },
    'effects.flipMask': (g, d) => {
      const l = g.layerId(d, (y) => !!y.mask);
      return { args: [l], call: (x) => F.flipMask(x, l) };
    },
    'effects.makeFolder': (g, d) => {
      const ids = [...new Set(Array.from({ length: g.int(1, 3) }, () => g.layerId(d)))];
      const name = g.pick([U, 'Named']);
      return { args: [ids, name], call: (x) => F.makeFolder(x, ids, name === U ? undefined : (name as string)) };
    },
    'effects.ungroupFolder': (g, d) => {
      const f = g.folderId(d);
      return { args: [f], call: (x) => F.ungroupFolder(x, f) };
    },
    'effects.setFolderProps': (g, d) => {
      const f = g.folderId(d);
      const props = g.pick([{ name: 'Renamed' }, { name: '  ' }, { visible: false }, { visible: true }, { opacity: 0.4 }, { opacity: 3 }, { name: 'N', visible: false, opacity: 0.5 }, {}]);
      return { args: [f, props], call: (x) => F.setFolderProps(x, f, props) };
    },
    'effects.moveLayerInto': (g, d) => {
      const l = g.layerId(d);
      const to = g.int(-2, d.layers.length + 2);
      const fo = g.chance(0.4) ? null : g.folderId(d);
      return { args: [l, to, fo], call: (x) => F.moveLayerInto(x, l, to, fo) };
    },
    'effects.moveNode': (g, d) => {
      const a = g.node(d);
      const b = g.node(d);
      const w = g.pick(['above', 'below', 'into', 'into-bottom']);
      return { args: [a, b, w], call: (x) => F.moveNode(x, a, b, w as any) };
    },
    'effects.siblingOf': (g, d) => {
      const n = g.node(d);
      const dir = g.pick(['up', 'down']);
      return { args: [n, dir], call: (x) => F.siblingOf(x, n, dir as any) };
    },
    'effects.stepNode': (g, d) => {
      const n = g.node(d);
      const dir = g.pick(['up', 'down']);
      return { args: [n, dir], call: (x) => F.stepNode(x, n, dir as any) };
    },
    'effects.outdentNode': (g, d) => {
      const n = g.node(d);
      return { args: [n], call: (x) => F.outdentNode(x, n) };
    },
    'effects.nestNode': (g, d) => {
      const n = g.node(d);
      return { args: [n], call: (x) => F.nestNode(x, n) };
    },
    'effects.pruneFolders': (g, d) => {
      const i = g.int(0, d.layers.length - 1);
      const how = g.int(0, 3);
      return {
        args: [],
        call: (x) => void F.pruneFolders(x),
        prep: (j) => {
          if (how === 0 && j.layers[i]) delete j.layers[i].folder;
          if (how === 1) (j.folders ??= {}).ghost = { id: 'ghost', name: 'Ghost', visible: true, opacity: 1 };
          if (how === 2 && j.folders) for (const f of Object.values(j.folders) as any[]) f.parent = f.parent ?? (g.chance(0.5) ? 'missing' : undefined);
        },
      };
    },
    'effects.stepLayerThroughFolders': (g, d) => {
      const l = g.layerId(d);
      const dir = g.pick(['up', 'down']);
      return { args: [l, dir], call: (x) => F.stepLayerThroughFolders(x, l, dir as any) };
    },
    'effects.tidyFolders': (g, d) => {
      const l = g.pick([U, g.layerId(d)]);
      const a = g.int(0, d.layers.length - 1);
      const b = g.int(0, d.layers.length - 1);
      const swap = g.chance(0.75);
      // Now and then two layers trade places first, so a folder is in more than one piece.
      return {
        args: [l],
        call: (x) => void F.tidyFolders(x, l === U ? undefined : (l as string)),
        prep: (j) => {
          if (swap && j.layers[a] && j.layers[b]) [j.layers[a], j.layers[b]] = [j.layers[b], j.layers[a]];
        },
      };
    },
    // pairs
    'pairs.pairOf': pairLayer((x, l) => nameOf(P.pairOf(x.layers, find(x, l)))),
    'pairs.halvesOf': pairLayer((x, l) => {
      const h = P.halvesOf(x.layers, find(x, l));
      return h ? { vector: h.vector.id, pixel: h.pixel.id } : null;
    }),
    'pairs.sitTogether': (g, d) => {
      const a = g.layerId(d);
      const b = g.chance(0.6) ? (find(d, a)?.pair ?? g.layerId(d)) : g.layerId(d);
      return { args: [a, b], call: (x) => (find(x, a) && find(x, b) ? P.sitTogether(x.layers, find(x, a), find(x, b)) : null) };
    },
    'pairs.topAndBottom': (g, d) => {
      const a = g.layerId(d);
      const b = g.chance(0.6) ? (find(d, a)?.pair ?? g.layerId(d)) : g.layerId(d);
      return { args: [a, b], call: (x) => (find(x, a) && find(x, b) ? (({ top, bottom }) => ({ top: top.id, bottom: bottom.id }))(P.topAndBottom(x.layers, find(x, a), find(x, b))) : null) };
    },
    'pairs.allPairs': () => ({ args: [], call: (x) => P.allPairs(x.layers).map(({ top, bottom }: any) => ({ top: top.id, bottom: bottom.id })) }),
    'pairs.siblingName': (g) => {
      const name = g.pick(['Ink', 'Ink (pixels)', 'Ink (vectors)  ', '', '(pixels)', 'Far (VECTORS)', 'a (b) (pixels)']);
      const kind = g.pick(['vector', 'pixel']);
      return { args: [name, kind], call: () => P.siblingName(name, kind as any) };
    },
    'pairs.linkPair': (g, d) => {
      const a = g.layerId(d, (y) => y.kind === 'vector');
      const b = g.chance(0.7) ? g.layerId(d, (y) => y.kind === 'pixel') : g.layerId(d, drawKind);
      return { args: [a, b], call: (x) => (find(x, a) && find(x, b) ? P.linkPair(find(x, a), find(x, b)) : null) };
    },
    'pairs.unlinkPair': (g, d) => {
      const l = g.layerId(d, (y) => !!y.pair);
      return { args: [l], call: (x) => P.unlinkPair(x.layers, l) };
    },
    'pairs.sanitisePairs': (g, d) => {
      const picks = Array.from({ length: g.int(1, 3) }, () => [g.int(0, d.layers.length - 1), g.pick(['gone', 'self', 'other'])] as const);
      const other = g.int(0, d.layers.length - 1);
      return {
        args: [],
        call: (x) => void P.sanitisePairs(x.layers),
        // Links that are not real pairs: a name that is not there, itself, a layer that does not link back.
        prep: (j) => {
          for (const [i, how] of picks) {
            const l = j.layers[i];
            if (!l) continue;
            l.pair = how === 'gone' ? 'gone' : how === 'self' ? l.id : (j.layers[other]?.id ?? 'gone');
          }
        },
      };
    },
    'pairs.withHalf': pairLayer((x, l) => P.withHalf(x.layers, l)),
    'pairs.hasPairs': () => ({ args: [], call: (x) => P.hasPairs(x) }),
    'pairs.halfTogether': pairLayer((x, l) => nameOf(P.halfTogether(x.layers, find(x, l)))),
    'pairs.gatherHalf': (g, d) => {
      const moved = g.layerId(d);
      const other = g.chance(0.7) ? (find(d, moved)?.pair ?? g.layerId(d)) : g.layerId(d);
      const side = g.pick(['below', 'above']);
      return { args: [moved, other, side], call: (x) => void P.gatherHalf(x.layers, moved, other, side as any) };
    },
    // frame clips
    'frameClip.clipFromCels': (g, d) => {
      const picks: any[] = [];
      for (let i = g.int(1, 3); i > 0; i--) {
        const l = g.layer(d, (y) => y.cels.length > 0);
        if (!l) break;
        for (let j = g.int(1, 3); j > 0; j--) picks.push({ layerId: l.id, celId: g.pick(l.cels as any[]).id });
      }
      if (g.chance(0.05)) picks.push({ layerId: 'nope', celId: 'nope' });
      return { args: [picks], call: (x) => FC.clipFromCels(x, picks) };
    },
    'frameClip.clipFromRefs': (g, d) => {
      const refs = [...g.refs(d, 4), ...(g.chance(0.15) ? ['p:L:prop:cel', 'junk'] : [])];
      return { args: [refs], call: (x) => FC.clipFromRefs(x, refs) };
    },
    'frameClip.clipFromFrame': (g, d) => {
      const l = g.layerId(d);
      const f = g.frame(d, find(d, l));
      return { args: [l, f], call: (x) => FC.clipFromFrame(x, l, f) };
    },
    'frameClip.targetLayers': (g, d) => {
      const v = vecClip(g, d);
      if (!v?.clip) return null;
      const start = g.pick([g.layerId(d), U, null]);
      return { args: [v.clip, start], call: (x) => targets(FC.targetLayers(x, structuredClone(v.clip!), start === U ? undefined : (start as any))) };
    },
    'frameClip.sourceLayers': (g, d) => {
      const v = vecClip(g, d);
      if (!v?.clip) return null;
      return { args: [v.clip], call: (x) => targets(FC.sourceLayers(x, structuredClone(v.clip!))) };
    },
    'frameClip.landsOnKeys': (g, d) => {
      const v = vecClip(g, d);
      if (!v?.clip) return null;
      const ids = v.clip.layers.map(() => g.layerId(d, isVecLayer));
      const at = g.int(-1, d.length + 2);
      return { args: [v.clip, ids, at], call: (x) => FC.landsOnKeys(structuredClone(v.clip!), ids.map((i) => find(x, i)).filter(Boolean), at) };
    },
    'frameClip.pasteClip': (g, d) => {
      const v = vecClip(g, d);
      if (!v?.clip) return null;
      const ids: string[] = [];
      const start = d.layers.map((l: any) => l.id).indexOf(g.layerId(d, isVecLayer));
      for (let i = 0; i < v.clip.layers.length; i++) {
        const l = d.layers[start - i];
        if (!l || l.kind !== 'vector') return null;
        ids.push(l.id);
      }
      const at = g.int(-1, d.length + 3);
      const clash = g.pick(['push', 'trim']);
      return { args: [v.clip, ids, at, clash], call: (x) => FC.pasteClip(x, structuredClone(v.clip!), ids.map((i) => find(x, i)), at, clash as any) };
    },
    // a row's own keys (at the end, so the cases before keep their picks)
    'keys.retimePropKeys': (g, d) => {
      const refs = g.propRefs(d);
      const how = g.chance(0.6) ? { shift: g.pick([-4, -2, -1, 1, 2, 3, 6]) } : { scale: { anchor: g.int(0, 8), factor: g.pick([0.5, 0.75, 1.5, 2, 3, 1]) } };
      const h: any = how;
      const map = 'shift' in h ? (f: number) => f + h.shift : KY.scaleMap(h.scale.anchor, h.scale.factor);
      return { args: [refs, how], call: (x) => KY.retimeKeys(x, refs, map) };
    },
    'keys.removePropKeys': (g, d) => {
      const refs = g.propRefs(d);
      return { args: [refs], call: (x) => KY.removeKeys(x, refs) };
    },
    'keys.canShiftProps': (g, d) => {
      const refs = g.propRefs(d);
      const by = g.pick([-3, -1, 1, 2, 5, 0]);
      return { args: [refs, by], call: (x) => KY.canShift(x, refs, by) };
    },
    'keys.clampShiftProps': (g, d) => {
      const refs = g.propRefs(d);
      const by = g.pick([-8, -3, -1, 1, 3, 9, 0]);
      return { args: [refs, by], call: (x) => KY.clampShift(x, refs, by) };
    },
    // what the Drawings panel lists: the distinct pictures of a clip
    'clipScope.keyFrames': (g, d) => {
      const clips: any[] = d.clips ?? [];
      const span = g.chance(0.3) || !clips.length ? (g.chance(0.5) ? undefined : { start: g.int(-1, d.length), end: g.int(0, d.length + 2) }) : (({ start, end }) => ({ start: Math.min(start, end), end: Math.max(start, end) }))(g.pick(clips));
      return { args: [span ?? U], call: () => E.scope.keyFrames(d, span) };
    },
    'clipScope.keyMatches': (g, d) => {
      const query = g.pick(['', 'hello', 'he', 'pose', 'held tw', 'x', '  hello  ', 'back front', 'Hello Held', 'l']);
      const span = undefined;
      return { args: [query], call: () => E.scope.keyFrames(d, span).map((k: any) => E.scope.keyMatches(k, query)) };
    },
    'clipScope.keyLabel': (g, d) => {
      const active = g.pick([null, ...d.layers.map((l: any) => l.id)]);
      return { args: [active], call: () => E.scope.keyFrames(d).map((k: any) => E.scope.keyLabel(k, active)) };
    },
    'clipScope.workingClip': (g, d) => {
      const frame = g.int(0, d.length + 1);
      const picked = g.pick([null, ...(d.clips ?? []).map((c: any) => c.id), 'nope']);
      return { args: [frame, picked], call: () => E.scope.workingClip(d, frame, picked)?.id ?? null };
    },
  };
  return g_;
}

const isVecLayer = (l: any) => l.kind === 'vector';

/** Functions that only have something to do in some documents get more cases from those. */
function boost(fn: string, doc: string): number {
  const f = fn.replace(/^[^.]*\./, '');
  const m = fn.split('.')[0];
  if (m === 'pairs' || f === 'clipFromCels' || f === 'stepLayer' || f === 'duplicateLayer' || f === 'reorderLayer') return doc === 'h-pair' ? 14 : 0;
  if (m === 'frameClip') return doc === 'h-basic' ? 8 : doc === 'h-pair' ? 4 : 0;
  if (['setMaskOn', 'flipMask', 'setClip', 'setMask', 'useAsMask', 'addMask'].includes(f)) return doc === 'h-folders' ? 14 : doc === 'kitchen-sink' ? 5 : 0;
  if (m === 'effects' || m === 'offset-core') return doc === 'h-folders' ? 16 : doc === 'kitchen-sink' || doc === 'nested' ? 4 : 0;
  if (m === 'keys') return doc === 'h-effects' ? 10 : doc === 'h-basic' ? 6 : 0;
  if (m === 'tidyEnd') return doc === 'h-tail' ? 14 : doc === 'h-single' || doc === 'h-basic' ? 6 : 0;
  if (m === 'inout' || m === 'range') return doc === 'h-single' ? 10 : doc === 'h-basic' ? 8 : 0;
  if (['makeOwnDrawing', 'splitAutoHold', 'newBlankKey', 'autoHeldAt', 'followEnd', 'setExposure', 'resizeCel', 'moveCel'].includes(f)) return doc === 'h-basic' ? 8 : 0;
  if (/Clip|Marker|copyName/.test(f)) return doc === 'h-basic' ? 8 : doc === 'h-editing' ? 2 : 0;
  return 0;
}

/** How many cases a function gets from each document (docs are cycled through, so each function sees them all). */
const PER_DOC = 3;

async function pureCases(): Promise<PureCase[]> {
  const out: PureCase[] = [];
  const small = DOCS.filter((d) => d.small);
  const E0 = await fresh();
  const names = Object.keys(pureGens(E0));
  let skipped = 0;
  let fnIndex = 0;
  for (const fn of names) {
    fnIndex++;
    for (const [di, def] of small.entries()) {
      for (let k = 0; k < PER_DOC + boost(fn, def.name); k++) {
        const E = await freshOnce();
        E.choices.resetChoices();
        E.ids();
        const gen = pureGens(E)[fn];
        const g = new PG(E, 1000 * fnIndex + 17 * di + k + 1);
        let pristine = mat(clone(def.start));
        let made: Made | null = null;
        // A few tries: some picks have nothing to work on in this document.
        for (let t = 0; t < 4 && !made; t++) made = gen(g, pristine);
        if (!made) {
          skipped++;
          continue;
        }
        let docJ = def.start;
        if (made.prep) {
          docJ = clone(def.start);
          made.prep(docJ);
          pristine = mat(clone(docJ));
        }
        const choices = made.choices ?? {};
        for (const [id, v] of Object.entries(choices)) E.choices.setChoice(id, v);
        E.ids();
        const work = structuredClone(pristine);
        let ret: unknown;
        try {
          ret = made.call(work);
        } catch (e) {
          skipped++;
          thrown.add(`${fn}: ${(e as Error).message}`);
          continue;
        }
        out.push({ fn, choices, doc: docJ, args: made.args, ret: ret === undefined ? null : plain(ret), doc_out: plain(work) });
      }
    }
  }
  E0.docm.setUidSource(null);
  skipCount = skipped;
  return out;
}

let skipCount = 0;
const thrown = new Set<string>();
let cachedEnv: Env | null = null;
/** One fresh module graph for the whole pure run (the cases do not share state: choices are set each time and ids restart). */
async function freshOnce(): Promise<Env> {
  if (!cachedEnv) cachedEnv = await fresh();
  return cachedEnv;
}

// ---------------------------------------------------------------- walk plan

/** Seeded walks: [document, how many of them]. */
const WALKS: [string, number][] = [
  ['kitchen-sink', 9], ['template-run-cycle', 3], ['template-sparkle-fx', 2], ['template-hero-sprites', 3], ['template-puppet', 2], ['template-camera-parallax', 2], ['template-blink', 2],
  ['tweens', 3], ['offsets', 3], ['camera', 2], ['nested', 2], ['deep', 1],
  ['h-basic', 9], ['h-pair', 8], ['h-folders', 8], ['h-effects', 5], ['h-single', 3], ['h-tail', 3], ['h-still', 2], ['h-editing', 3], ['h-shared', 3],
];

/** The property walks: [document, how many of them]. */
const PROP_WALKS: [string, number][] = [['h-props', 12], ['camera', 3], ['tweens', 3], ['template-puppet', 3], ['template-camera-parallax', 2], ['kitchen-sink', 2]];

const CHOICE_SETS: Record<string, string>[] = [
  {},
  { 'timeline.tidyEnd': 'keep' },
  { 'timeline.tidyEnd': 'tidy', 'timeline.newKeyHold': 'one-frame' },
  { 'timeline.newKeyHold': 'one-frame', 'timeline.pasteOver': 'cover' },
  { 'timeline.holdLonger': 'cover', 'effects.maskLeavesFolder': 'plain' },
  { 'effects.maskLeavesFolder': 'keep', 'draw.newLayerMode': 'merge' },
];

function walkScripts(): ScriptSpec[] {
  const out: ScriptSpec[] = [];
  let seed = 4000;
  for (const [doc, n] of WALKS) {
    const layers: any[] = docOf(doc).layers;
    for (let i = 0; i < n; i++) {
      seed++;
      const r = seeded(seed);
      const active = layers.length ? layers[Math.floor(r() * layers.length)].id : null;
      const frame = Math.floor(r() * Math.max(1, docOf(doc).length));
      const choices = CHOICE_SETS[Math.floor(r() * CHOICE_SETS.length)];
      out.push({ name: `walk-${doc}-${i + 1}`, doc, ui: { frame, activeLayerId: active }, choices, walk: { seed, count: 25 + Math.floor(r() * 16) } });
    }
  }
  seed = 9000;
  for (const [doc, n] of PROP_WALKS) {
    const layers: any[] = docOf(doc).layers;
    for (let i = 0; i < n; i++) {
      seed++;
      const r = seeded(seed);
      const active = layers.length ? layers[Math.floor(r() * layers.length)].id : null;
      const frame = Math.floor(r() * Math.max(1, docOf(doc).length));
      const choices = CHOICE_SETS[Math.floor(r() * CHOICE_SETS.length)];
      out.push({ name: `propwalk-${doc}-${i + 1}`, doc, ui: { frame, activeLayerId: active }, choices, walk: { seed, count: 30 + Math.floor(r() * 21), props: true } });
    }
  }
  return out;
}

// ---------------------------------------------------------------- writing

const write = (file: string, data: unknown) => writeFileSync(join(OUT, `${file}.json.gz`), gzipSync(JSON.stringify(data) + '\n', { level: 9, mtime: 0 } as never));

describe.skipIf(!run)('native timeline editing goldens', () => {
  it('writes them', async () => {
    rmSync(OUT, { recursive: true, force: true });
    mkdirSync(OUT, { recursive: true });
    buildDocs();
    handScripts();
    const all = [...SCRIPTS, ...walkScripts()];
    const index: any = { scripts: [], docs: DOCS.map((d) => ({ name: d.name, bytes: JSON.stringify(d.start).length })) };
    let steps = 0;
    for (const spec of all) {
      const done = await runSpec(spec);
      steps += done.steps;
      write(`script-${spec.name}`, done.file);
      index.scripts.push({ name: spec.name, doc: spec.doc, steps: done.steps, walk: !!spec.walk });
    }
    const cases = await pureCases();
    write('core', cases);
    const perFn: Record<string, number> = {};
    for (const c of cases) perFn[c.fn] = (perFn[c.fn] ?? 0) + 1;
    index.core = perFn;
    write('index', index);
    process.stderr.write(`timeline-edit goldens: ${all.length} scripts (${SCRIPTS.length} written, ${all.length - SCRIPTS.length} walks), ${steps} steps, ${cases.length} pure cases over ${Object.keys(perFn).length} functions, ${skipCount} skipped, ${threw} walk steps threw, Math.random called ${randomCalls} times\nfunctions that threw on some inputs (those cases are left out): ${[...thrown].join(' | ')}\n`);
  }, 1_200_000);
});
