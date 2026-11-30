/**
 * The documents the pose goldens run over (see pose.gen.test.ts): hand-made ones that hit tweens with every easing,
 * nested symbols, every play mode, cameras, folders, shape morphs, trims, repeats, key offsets, tipped lines and the
 * test kinds, beside the kitchen sink, the templates and a fixture. Ids are made by a counter so the files don't churn.
 */
import { newDoc, newPixelDrawing, newPixelLayer, newVectorLayer } from '../../src/core/doc';
import type { Doc, Layer, Shape, StrokeShape } from '../../src/core/format';
import { strokeOf, randomBrush, randomTip, TIP_KINDS, wander } from './outlineInputs';

let n = 0;
export const resetIds = () => {
  n = 0;
};
const id = (p: string) => `${p}${++n}`;

export const T = (x = 0, y = 0, o: Partial<{ scaleX: number; scaleY: number; rotation: number; skew: number }> = {}) => ({ x, y, scaleX: 1, scaleY: 1, rotation: 0, skew: 0, ...o });

export interface InstOpts {
  t?: Partial<{ scaleX: number; scaleY: number; rotation: number; skew: number }>;
  opacity?: number;
  play?: 'loop' | 'once' | 'single';
  first?: number;
  tint?: { color: string; amount: number };
  repeat?: unknown;
  group?: string;
  id?: string;
}

export const inst = (symbolId: string, x: number, y: number, o: InstOpts = {}): any => ({
  id: o.id ?? id('i'),
  type: 'instance',
  symbolId,
  transform: T(x, y, o.t),
  opacity: o.opacity ?? 1,
  play: o.play ?? 'loop',
  firstFrame: o.first ?? 0,
  ...(o.tint ? { tint: o.tint } : {}),
  ...(o.repeat ? { repeat: o.repeat } : {}),
  ...(o.group ? { group: o.group } : {}),
});

const ring = (x: number, y: number, w: number, h: number, curvy = false) => ({
  points: curvy
    ? [
        { x, y: y + h / 2 },
        { x: x + w / 2, y, c1: { x, y: y + h / 4 }, c2: { x: x + w / 4, y } },
        { x: x + w, y: y + h / 2, c1: { x: x + w * 0.75, y }, c2: { x: x + w, y: y + h / 4 } },
        { x: x + w / 2, y: y + h, c1: { x: x + w, y: y + h * 0.75 }, c2: { x: x + w * 0.75, y: y + h } },
        { x, y: y + h / 2, c1: { x: x + w / 4, y: y + h }, c2: { x, y: y + h * 0.75 } },
      ]
    : [{ x, y }, { x: x + w, y }, { x: x + w, y: y + h }, { x, y: y + h }],
  closed: true,
});

export const fillShape = (x: number, y: number, w: number, h: number, color = '#cc3344', extra: Record<string, unknown> = {}, curvy = false): any => ({ id: id('f'), type: 'fill', paths: [ring(x, y, w, h, curvy)], color, opacity: 1, ...extra });

export const pathShape = (x: number, y: number, w: number, h: number, fill: string | null, stroke: any, extra: Record<string, unknown> = {}, curvy = false): any => ({ id: id('p'), type: 'path', paths: [ring(x, y, w, h, curvy)], fill, stroke, opacity: 1, ...extra });

export const lineShape = (pts: [number, number][], color = '#223344', size = 4, extra: Record<string, unknown> = {}): StrokeShape =>
  ({ ...strokeOf(pts.map(([x, y], i) => ({ x, y, p: 0.5 + (i % 3) * 0.1 })), { size, thinning: 0.4, smoothing: 0.5, streamline: 0.5, taperStart: 0, taperEnd: 0, capStart: true, capEnd: true }, { color, ...extra }), id: id('s') }) as StrokeShape;

export const vdraw = (doc: Doc, shapes: Shape[], extra: Record<string, unknown> = {}): any => {
  const d = { id: id('v'), kind: 'vector', shapes, ...extra };
  doc.drawings[d.id] = d as any;
  return d;
};

export const cel = (start: number, length: number, drawingId: string, extra: Record<string, unknown> = {}): any => ({ id: id('c'), start, length, drawingId, ...extra });

export const vlayer = (name: string, cels: any[], extra: Record<string, unknown> = {}): Layer => ({ ...newVectorLayer(name), id: id('l'), cels, ...extra }) as Layer;

export const EASINGS: unknown[] = ['linear', 'easeIn', 'easeOut', 'easeInOut', 'backIn', 'backOut', 'elasticOut', 'bounceOut', [0.25, 0.1, 0.25, 1], [0.3, 1.6, 0.7, -0.4], [0.9, 0, 0.1, 1], [0, 0, 1, 1]];

const curvePath = (orient: boolean) => ({ orient, points: [{ x: 20, y: 90 }, { x: 80, y: 20, c1: { x: 30, y: 20 }, c2: { x: 60, y: 10 } }, { x: 150, y: 80, c1: { x: 100, y: 40 }, c2: { x: 120, y: 100 } }] });
const straightPath = (orient: boolean) => ({ orient, points: [{ x: 10, y: 10 }, { x: 70, y: 30 }, { x: 70, y: 90 }] });

/** A doc with a few symbols: a square (animated, with hidden and reference layers), a one-frame bar and a longer one. */
function baseSymbols(doc: Doc): void {
  const sq0 = vdraw(doc, [pathShape(0, 0, 20, 20, '#3366cc', { color: '#111111', width: 2 })]);
  const sq1 = vdraw(doc, [pathShape(0, 0, 24, 16, '#33cc66', { color: '#111111', width: 2 }, {}, true)]);
  const hid = vdraw(doc, [fillShape(2, 2, 6, 6)]);
  const refd = vdraw(doc, [fillShape(4, 4, 6, 6, '#999999')]);
  const sqLayer = vlayer('square', [cel(0, 3, sq0.id), cel(3, 3, sq1.id)], {});
  const hidLayer = vlayer('hidden', [cel(0, 6, hid.id)], { visible: false });
  const refLayer = vlayer('reference', [cel(0, 6, refd.id)], { reference: true });
  const bar = vdraw(doc, [fillShape(0, 0, 30, 6, '#aa5500')]);
  const barLayer = vlayer('bar', [cel(0, 1, bar.id)]);
  const lg = [0, 1, 2, 3].map((k) => vdraw(doc, [pathShape(0, 0, 10 + k * 4, 10, '#8844cc', null)]));
  const pix = newPixelDrawing(2, 2);
  pix.pixels.set([255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 9, 9, 9, 255]);
  doc.drawings[pix.id] = pix;
  const pixLayer = { ...newPixelLayer('pix', 3), id: id('l'), cels: [cel(0, 20, pix.id)] } as Layer;
  const longLayer = vlayer('long', lg.map((d, k) => cel(k * 5, 5, d.id)), { opacity: 0.5 });
  doc.symbols = {
    sq: { id: 'sq', name: 'Square', layers: [refLayer, hidLayer, sqLayer], length: 6, origin: { x: 10, y: 10 } },
    bar: { id: 'bar', name: 'Bar', layers: [barLayer], length: 1, origin: { x: 0, y: 0 } },
    long: { id: 'long', name: 'Long', layers: [longLayer, pixLayer], length: 20, origin: { x: 5, y: 5 } },
  };
}

function blank(name: string, length: number, w = 200, h = 120): Doc {
  const doc = newDoc({ name, width: w, height: h, fps: 12, length });
  doc.layers = [];
  doc.drawings = {};
  return doc;
}

/** Tweens with every easing, slices, spins, paths, pairing, play modes. */
export function docTweens(): Doc {
  const doc = blank('tweens', 48);
  baseSymbols(doc);
  // L1: eight presets, four curves, a slice, in turn.
  const l1: any[] = [];
  EASINGS.forEach((ease, k) => {
    const d = vdraw(doc, [inst('sq', 10 + k * 12, 20 + (k % 4) * 15, { t: { rotation: k * 30, scaleX: 1 + k * 0.1, scaleY: 1 - k * 0.04, skew: k * 5 }, opacity: 1 - k * 0.05, tint: k % 3 === 0 ? { color: '#ff0000', amount: 0.3 } : undefined, play: (['loop', 'once', 'single'] as const)[k % 3], first: k % 5 })]);
    l1.push(cel(k * 4, 4, d.id, { tween: { ease, ...(k === 5 ? { slice: [0.2, 0.7] } : {}) } }));
  });
  // The twelve keys end at frame 48, so the last tween has no end key to run to.
  doc.layers.push(vlayer('ease', l1));
  // L2: spin, facing, straight and curved paths with and without orient, a one point path.
  const a = vdraw(doc, [inst('sq', 10, 90, { t: { rotation: 10 } })]);
  const b = vdraw(doc, [inst('sq', 150, 80, { t: { rotation: 100 } })]);
  const c = vdraw(doc, [inst('sq', 20, 20, { t: { rotation: -30 }, tint: { color: '#0000ff', amount: 1 } })]);
  const d = vdraw(doc, [inst('sq', 100, 100)]);
  const e = vdraw(doc, [inst('sq', 60, 60, { opacity: 0.5 })]);
  const f = vdraw(doc, [inst('sq', 160, 20)]);
  doc.layers.push(
    vlayer('paths', [
      cel(0, 8, a.id, { tween: { ease: 'easeInOut', spin: 2, facing: 0.25, path: curvePath(true) } }),
      cel(8, 8, b.id, { tween: { ease: 'linear', path: straightPath(false) } }),
      cel(16, 8, c.id, { tween: { ease: 'easeOut', spin: -1, path: { orient: true, points: [{ x: 5, y: 5 }] } } }),
      cel(24, 8, d.id, { tween: { ease: 'backOut', path: curvePath(true), slice: [0.1, 0.9] } }),
      cel(32, 8, e.id, { tween: { ease: [0.3, 1.6, 0.7, -0.4], path: straightPath(true) } }),
      cel(40, 8, f.id),
    ]),
  );
  // L3: pairing by symbol, extra copies on the end key.
  const p0 = vdraw(doc, [inst('sq', 20, 20, { id: 'pa1' }), inst('bar', 40, 60, { id: 'pb1' }), inst('sq', 90, 30, { id: 'pa2' })]);
  const p1 = vdraw(doc, [inst('bar', 100, 80, { id: 'pb2' }), inst('sq', 120, 20, { id: 'pa3' }), inst('long', 30, 100, { id: 'pc1', t: { rotation: 45 } })]);
  const p2 = vdraw(doc, [inst('sq', 5, 5)]);
  doc.layers.push(vlayer('pairs', [cel(0, 12, p0.id, { tween: { ease: 'easeInOut' } }), cel(12, 12, p1.id, { tween: { ease: 'linear' } }), cel(24, 12, p2.id, { tween: { ease: 'easeIn' } }), cel(36, 12, vdraw(doc, []).id)]));
  // L4: an instance and plain shapes, to nothing, and a gap that stops the in-betweens.
  const g0 = vdraw(doc, [fillShape(0, 0, 30, 30), inst('sq', 70, 60, { play: 'once' }), lineShape([[0, 0], [60, 40], [90, 10]])]);
  const g1 = vdraw(doc, [inst('sq', 130, 60, { play: 'once', first: 2 })]);
  doc.layers.push(vlayer('gap', [cel(0, 10, g0.id, { tween: { ease: 'linear' } }), cel(10, 10, g1.id, { tween: { ease: 'linear' } }), cel(24, 10, g0.id, { tween: { ease: 'linear' } }), cel(34, 10, g1.id)]));
  // L5: play modes at the edges.
  const m = (play: 'loop' | 'once' | 'single', first: number) => vdraw(doc, [inst('sq', 20 + first * 10, 20, { play, first })]);
  doc.layers.push(vlayer('modes', [cel(0, 8, m('loop', 0).id), cel(8, 8, m('once', 4).id), cel(16, 8, m('single', 3).id), cel(24, 8, m('loop', 9).id), cel(32, 8, m('once', -3).id), cel(40, 8, m('loop', 2.6).id)]));
  // L6: a hidden layer and a reference layer on the stage show their drawings (poseAt does not look at visibility).
  doc.layers.push(vlayer('hidden', [cel(0, 4, m('loop', 1).id)], { visible: false }));
  return doc;
}

/** Symbols in symbols, with tweens inside, look layers (blend, mask, folders) and a very deep chain. */
export function docNested(): Doc {
  const doc = blank('nested', 24);
  baseSymbols(doc);
  doc.folders = { fa: { id: 'fa', name: 'A', visible: true, opacity: 1 }, fb: { id: 'fb', name: 'B', visible: false, opacity: 1, parent: 'fa' }, fc: { id: 'fc', name: 'C', visible: true, opacity: 1, parent: 'fa' }, fx: { id: 'fx', name: 'X', visible: true, opacity: 1, parent: 'fy' }, fy: { id: 'fy', name: 'Y', visible: true, opacity: 1, parent: 'fx' } };
  // c holds a tweened square; b holds c twice (one tweened); a holds b.
  const c0 = vdraw(doc, [inst('sq', 0, 0)]);
  const c1 = vdraw(doc, [inst('sq', 30, 10, { t: { rotation: 90 } })]);
  doc.symbols!.c = { id: 'c', name: 'C', layers: [vlayer('c1', [cel(0, 4, c0.id, { tween: { ease: 'easeOut', spin: 1 } }), cel(4, 4, c1.id)])], length: 8, origin: { x: 15, y: 15 } };
  const b0 = vdraw(doc, [inst('c', 10, 10, { first: 2 }), inst('c', 60, 10, { play: 'once', t: { scaleX: 2 } })]);
  const b1 = vdraw(doc, [inst('c', 20, 30), inst('c', 60, 50)]);
  doc.symbols!.b = { id: 'b', name: 'B', layers: [vlayer('b1', [cel(0, 6, b0.id, { tween: { ease: 'linear' } }), cel(6, 6, b1.id)], { blend: 'multiply' })], length: 12, origin: { x: 0, y: 0 } };
  const a0 = vdraw(doc, [inst('b', 5, 5), inst('bar', 20, 90)]);
  const aMask = vdraw(doc, [fillShape(0, 0, 200, 60, '#000000')]);
  doc.symbols!.a = {
    id: 'a',
    name: 'A',
    layers: [
      vlayer('under', [cel(0, 12, a0.id)], { folder: 'fa' }),
      vlayer('masked', [cel(0, 12, vdraw(doc, [fillShape(10, 10, 20, 20)]).id)], { mask: 'show', folder: 'fc' }),
      vlayer('in hidden folder', [cel(0, 12, vdraw(doc, [fillShape(40, 10, 20, 20, '#00aa00')]).id)], { folder: 'fb' }),
      vlayer('looped folder', [cel(0, 12, vdraw(doc, [fillShape(70, 10, 20, 20, '#0000aa')]).id)], { folder: 'fx' }),
      vlayer('clip', [cel(0, 12, aMask.id)], { clipToBelow: true }),
      vlayer('effect', [cel(0, 12, vdraw(doc, [fillShape(100, 10, 20, 20, '#aaaa00')]).id)], { effects: [{ id: 'e1', kind: 'blur', on: true, values: {} }] }),
      vlayer('effect off', [cel(0, 12, vdraw(doc, [fillShape(130, 10, 20, 20, '#aa00aa')]).id)], { effects: [{ id: 'e2', kind: 'blur', on: false, values: {} }] }),
    ] as Layer[],
    length: 12,
    origin: { x: 50, y: 50 },
  };
  const s0 = vdraw(doc, [inst('a', 40, 40, { t: { rotation: 15 } })]);
  const s1 = vdraw(doc, [inst('a', 120, 60, { t: { rotation: 75, scaleX: 0.8 }, first: 5 })]);
  doc.layers.push(vlayer('stage a', [cel(0, 12, s0.id, { tween: { ease: 'easeInOut' } }), cel(12, 12, s1.id)]));
  doc.layers.push(vlayer('in folder', [cel(0, 24, vdraw(doc, [fillShape(1, 1, 5, 5)]).id)], { folder: 'fb' }));
  return doc;
}

/**
 * A chain of symbols fourteen deep, each holding the next, so posing stops at the depth limit. Only the stage is asked:
 * today's pose cache ignores the depth, so a symbol posed first from deep inside gives that cut-short pose back when it is
 * asked for on its own afterwards (see the report on the pose goldens).
 */
export function docDeep(): Doc {
  const doc = blank('deep', 8);
  doc.symbols = {};
  // A chain fourteen deep: each holds the next.
  const depth = 14;
  for (let k = depth; k >= 1; k--) {
    const inner = k === depth ? vdraw(doc, [fillShape(0, 0, 8, 8, '#112233')]) : vdraw(doc, [inst(`d${k + 1}`, 2, 2)]);
    doc.symbols![`d${k}`] = { id: `d${k}`, name: `Deep ${k}`, layers: [vlayer(`d${k}`, [cel(0, 4, inner.id)])], length: 4, origin: { x: 0, y: 0 } };
  }
  doc.layers.push(vlayer('deep', [cel(0, 8, vdraw(doc, [inst('d1', 100, 100)]).id)]));
  return doc;
}

/** Cameras: keys with pan, zoom and turn, tweens with easing, spin and a path, a hidden camera, depth layers. */
export function docCamera(): Doc {
  const doc = blank('camera', 40, 320, 180);
  const view = (x: number, y: number, zoom: number, rotation: number, fit?: { w: number; h: number; k: number }) => {
    const d = { id: id('k'), kind: 'camera', view: { x, y, zoom, rotation, ...(fit ? { fit } : {}) } };
    doc.drawings[d.id] = d as any;
    return d;
  };
  const world = vdraw(doc, [fillShape(0, 0, 320, 180, '#ddeeff'), fillShape(40, 40, 50, 50), lineShape([[10, 10], [300, 160]])]);
  doc.layers.push(vlayer('far', [cel(0, 40, world.id)], { depth: 1 }));
  doc.layers.push(vlayer('near', [cel(0, 40, vdraw(doc, [fillShape(200, 100, 60, 40, '#44aa44')]).id)], { depth: -0.5 }));
  doc.layers.push(vlayer('mid', [cel(0, 40, vdraw(doc, [fillShape(100, 60, 60, 40, '#aa4444')]).id)], { depth: 0.25 }));
  doc.layers.push(vlayer('extreme', [cel(0, 40, vdraw(doc, [fillShape(10, 10, 6, 6)]).id)], { depth: -5 }));
  const k0 = view(160, 90, 1, 0);
  const k1 = view(100, 60, 2, 30);
  const k2 = view(250, 120, 0.5, -45);
  const k3 = view(160, 90, 1.5, 720, { w: 100, h: 60, k: 2 });
  const k4 = view(40, 40, 100, 0);
  const cam: any = { ...newVectorLayer('Camera'), id: id('l'), kind: 'camera', onion: false, cels: [
    cel(0, 8, k0.id, { tween: { ease: 'easeInOut' } }),
    cel(8, 8, k1.id, { tween: { ease: 'linear', spin: 1, facing: 0.5, path: { orient: false, points: [{ x: 100, y: 60 }, { x: 180, y: 20, c1: { x: 120, y: 20 }, c2: { x: 160, y: 10 } }, { x: 250, y: 120 }] } } }),
    cel(16, 8, k2.id, { tween: { ease: 'backOut', slice: [0.1, 0.8] } }),
    // a gap, then a key whose neighbour does not start at its end
    cel(26, 6, k3.id, { tween: { ease: 'linear' } }),
    cel(34, 6, k4.id),
  ] };
  doc.layers.push(cam);
  // A second, hidden camera above (never in charge) and a camera hidden below.
  doc.layers.push({ ...cam, id: id('l'), name: 'Hidden camera', visible: false, cels: [cel(0, 40, view(0, 0, 3, 10).id)] } as any);
  return doc;
}

/** Shape morphs: fills, paths, strokes, gradients, hints, spare pieces, instances, text and particles. */
export function docMorph(): Doc {
  const doc = blank('morph', 40);
  baseSymbols(doc);
  const grad = (kind: string, a: string, b: string, x: number) => ({ kind, stops: [{ at: 0, color: a }, { at: 1, color: b }], from: { x, y: 0 }, to: { x: x + 40, y: 30 } });
  const m0 = vdraw(doc, [
    fillShape(10, 10, 40, 30, '#ff0000', { gradient: grad('linear', '#ff0000', '#0000ff', 10) }),
    pathShape(60, 10, 30, 30, '#00ff00', { color: '#000000', width: 2 }, { fillGradient: grad('radial', '#00ff00', '#ffffff', 60) }, true),
    lineShape([[10, 80], [40, 60], [70, 90], [100, 70]], '#334455', 6),
    inst('sq', 150, 30),
    { id: 'tx1', type: 'text', text: 'hello', font: 'x', size: 20, weight: 400, italic: false, align: 'left', color: '#112233', opacity: 1, transform: T(10, 100), lineHeight: 1.4, animators: [{ k: 1 }] },
    { id: 'pa1', type: 'particles', emitter: 'point', rate: 5, life: 10, width: 0, height: 0, speed: 3, direction: 90, spread: 20, gravity: 0, wind: 0, drag: 0, sizeStart: 4, sizeEnd: 0, opacityStart: 1, opacityEnd: 0, spin: 0, colorStart: '#ff8800', colorEnd: '#ff000080', seed: 5, opacity: 1, transform: T(150, 100), wobble: 2 },
  ]);
  const m1 = vdraw(doc, [
    fillShape(20, 20, 20, 50, '#00ffff', { gradient: grad('linear', '#00ffff', '#ffff00', 20) }, true),
    pathShape(70, 30, 20, 20, null, { color: '#ff00ff', width: 6 }, { strokeGradient: grad('linear', '#ff00ff', '#ffffff', 70) }),
    lineShape([[10, 90], [60, 60], [100, 100]], '#aabbcc', 12),
    inst('bar', 120, 90, { t: { rotation: 45 } }),
    { id: 'tx2', type: 'text', text: 'hello', font: 'x', size: 40, weight: 700, italic: true, align: 'center', color: '#ffffff', opacity: 0.5, transform: T(30, 80, { rotation: 30 }) },
    { id: 'pa2', type: 'particles', emitter: 'point', rate: 9, life: 20, width: 10, height: 5, speed: 6, direction: 45, spread: 40, gravity: 1, wind: 1, drag: 0.1, sizeStart: 8, sizeEnd: 2, opacityStart: 1, opacityEnd: 0.5, spin: 5, colorStart: '#0088ff', colorEnd: '#00ff00', seed: 9, opacity: 0.5, transform: T(100, 60) },
    // spare shapes on the end key
    fillShape(150, 70, 20, 20, '#8800ff'),
    inst('long', 100, 20),
    { id: 'tx3', type: 'text', text: 'extra', font: 'y', size: 12, weight: 400, color: '#000000', opacity: 1, transform: T(5, 5) },
  ]);
  const hints = [{ id: 'h1', from: { x: 10, y: 10 }, to: { x: 20, y: 20 } }, { id: 'h2', from: { x: 50, y: 40 }, to: { x: 40, y: 70 } }, { id: 'h3', from: { x: 50, y: 10 }, to: { x: 40, y: 20 } }];
  doc.layers.push(vlayer('morph', [cel(0, 16, m0.id, { tween: { kind: 'shape', ease: 'easeInOut', hints, spin: 0 } }), cel(16, 16, m1.id, { tween: { kind: 'shape', ease: 'backOut' } }), cel(32, 8, m0.id)]));
  // Different words: crossfade. A hole and several pieces against one.
  const holes: any = { id: 'fh', type: 'fill', paths: [ring(10, 10, 60, 60), { ...ring(25, 25, 30, 30), closed: true }, ring(100, 10, 10, 10)], color: '#222222', opacity: 1 };
  const one: any = { id: 'fh2', type: 'fill', paths: [ring(20, 20, 80, 50, true)], color: '#2222ff', opacity: 0.5 };
  const open: any = { id: 'op', type: 'path', paths: [{ points: [{ x: 10, y: 100 }, { x: 60, y: 90 }, { x: 90, y: 110, c1: { x: 70, y: 80 }, c2: { x: 80, y: 120 } }], closed: false }], fill: null, stroke: { color: '#ff8800', width: 3 }, opacity: 1 };
  const open2: any = { id: 'op2', type: 'path', paths: [{ points: [{ x: 90, y: 100 }, { x: 40, y: 80 }, { x: 10, y: 110 }], closed: false }], fill: null, stroke: { color: '#0088ff', width: 8 }, opacity: 1 };
  const w0 = vdraw(doc, [holes, open, { id: 'tw', type: 'text', text: 'one', font: 'x', size: 16, weight: 400, color: '#ff0000', opacity: 1, transform: T(10, 10) }]);
  const w1 = vdraw(doc, [one, open2, { id: 'tw2', type: 'text', text: 'two', font: 'x', size: 16, weight: 400, color: '#00ff00', opacity: 1, transform: T(60, 40) }]);
  doc.layers.push(vlayer('holes', [cel(0, 10, w0.id, { tween: { kind: 'shape', ease: 'linear' } }), cel(10, 10, w1.id), cel(20, 10, vdraw(doc, []).id, { tween: { kind: 'shape', ease: 'linear' } }), cel(30, 10, w0.id)]));
  return doc;
}

/** Lines that draw themselves: trims on strokes and on path outlines, blended between keys. */
export function docTrim(): Doc {
  const doc = blank('trim', 24);
  baseSymbols(doc);
  const trimmed = (x: number, trim: any, origin?: string) => lineShape([[x, 10], [x + 40, 50], [x + 80, 20]], '#224466', 5, { trim, ...(origin ? { origin } : {}) });
  const t0 = vdraw(doc, [trimmed(10, { start: 0, end: 0, offset: 0 }, 'ln1'), pathShape(10, 60, 40, 30, null, { color: '#cc0000', width: 3, trim: { start: 0, end: 10, offset: 0 } }, { origin: 'pp1' }), fillShape(100, 60, 20, 20), inst('sq', 150, 60)]);
  const t1 = vdraw(doc, [trimmed(10, { start: 0, end: 100, offset: 0 }, 'ln1'), pathShape(10, 60, 40, 30, null, { color: '#cc0000', width: 3, trim: { start: 20, end: 100, offset: 30, order: 'inOrder' } }, { origin: 'pp1' }), lineShape([[0, 0], [10, 10]], '#000000', 2, { origin: 'ln9' })]);
  const t2 = vdraw(doc, [trimmed(10, { start: 0, end: 100, offset: 0 }, 'ln1')]);
  doc.layers.push(vlayer('trims', [cel(0, 8, t0.id, { tween: { ease: 'easeInOut' } }), cel(8, 8, t1.id, { tween: { ease: 'linear' } }), cel(16, 8, t2.id)]));
  // only the end key has a trim
  const u0 = vdraw(doc, [trimmed(10, undefined, 'ln1')]);
  const u1 = vdraw(doc, [trimmed(10, { start: 10, end: 60, offset: 5 }, 'ln1')]);
  doc.layers.push(vlayer('trims end only', [cel(0, 12, u0.id, { tween: { ease: 'linear' } }), cel(12, 12, u1.id)]));
  return doc;
}

/** Repeats: grid, ring (upright and turning, with groups), mirror, on drawn shapes, instances and text. */
export function docRepeats(): Doc {
  const doc = blank('repeats', 12, 320, 200);
  baseSymbols(doc);
  const grid = { kind: 'grid', cols: 3, rows: 2, dx: 30, dy: 25 };
  const ringT = { kind: 'ring', count: 5, cx: 100, cy: 100 };
  const ringU = { kind: 'ring', count: 6, cx: 100, cy: 100, turn: false };
  const mirror = { kind: 'mirror', x: 160, y: 0, angle: 90 };
  const mirrorA = { kind: 'mirror', x: 160, y: 100, angle: 30 };
  const fan = { kind: 'ring', count: 4, cx: 50, cy: 50, sweep: 120, turn: false };
  const d0 = vdraw(doc, [
    fillShape(10, 10, 14, 14, '#ff0000', { repeat: grid }),
    lineShape([[20, 120], [40, 140], [60, 120]], '#000000', 4, { repeat: ringT }),
    pathShape(120, 20, 20, 20, '#00ff00', { color: '#000000', width: 2 }, { repeat: mirror, group: 'g1' }, true),
    fillShape(200, 30, 10, 10, '#0000ff', { repeat: ringU, group: 'g2' }),
    fillShape(215, 40, 10, 10, '#ff00ff', { repeat: ringU, group: 'g2' }),
    inst('sq', 250, 100, { repeat: mirrorA }),
    inst('bar', 40, 180, { repeat: ringU }),
    { id: 'txr', type: 'text', text: 'hi', font: 'x', size: 12, weight: 400, color: '#000000', opacity: 1, transform: T(10, 190), repeat: grid },
    fillShape(260, 160, 12, 12, '#ffaa00', { repeat: fan }),
  ]);
  doc.layers.push(vlayer('repeats', [cel(0, 12, d0.id)]));
  const d1 = vdraw(doc, [inst('sq', 60, 60, { repeat: grid }), inst('sq', 120, 60, { repeat: ringU, t: { rotation: 30, scaleX: 2 } })]);
  const d2 = vdraw(doc, [inst('sq', 90, 70, { repeat: grid, t: { rotation: 90 } }), inst('sq', 150, 90, { repeat: ringU })]);
  doc.layers.push(vlayer('repeating instances', [cel(0, 6, d1.id, { tween: { ease: 'easeInOut' } }), cel(6, 6, d2.id)]));
  return doc;
}

/** Key offsets: still, tweened, on vector and pixel layers, on a camera layer (ignored). */
export function docOffsets(): Doc {
  const doc = blank('offsets', 24);
  baseSymbols(doc);
  const a = vdraw(doc, [fillShape(10, 10, 30, 30)]);
  const b = vdraw(doc, [fillShape(10, 10, 30, 30, '#00aa00')]);
  doc.layers.push(vlayer('moved', [cel(0, 6, a.id, { offset: { x: 5, y: -3 }, tween: { ease: 'easeInOut' } }), cel(6, 6, b.id, { offset: { x: 25.5, y: 10.25 }, tween: { ease: 'linear' } }), cel(12, 6, a.id, { tween: { ease: 'linear' } }), cel(18, 6, b.id, { offset: { x: 0, y: 0 } })]));
  const pd = newPixelDrawing(4, 4);
  pd.pixels.fill(200);
  doc.drawings[pd.id] = pd;
  doc.layers.push({ ...newPixelLayer('pix', 4), id: id('l'), cels: [cel(0, 12, pd.id, { offset: { x: 8, y: 4 } }), cel(12, 12, pd.id, { offset: { x: 12, y: -4 }, tween: { ease: 'linear' } })] } as Layer);
  // a moved instance layer: the offset wraps the posed drawing
  const i0 = vdraw(doc, [inst('sq', 50, 50)]);
  const i1 = vdraw(doc, [inst('sq', 150, 70)]);
  doc.layers.push(vlayer('moved instances', [cel(0, 12, i0.id, { offset: { x: 3, y: 3 }, tween: { ease: 'linear' } }), cel(12, 12, i1.id, { offset: { x: -3, y: 9 } })]));
  return doc;
}

/** Tipped lines (swapped for their shapes) and lines with effects of their own (kept). */
export function docTips(): Doc {
  const doc = blank('tips', 8, 300, 200);
  let seed = 7;
  const rnd = () => {
    seed = (seed * 1103515245 + 12345) & 0x7fffffff;
    return seed / 0x7fffffff;
  };
  const shapes: Shape[] = [];
  TIP_KINDS.forEach((kind, i) => {
    const pts = wander(rnd, 14, i, 'varied');
    shapes.push({ ...strokeOf(pts, { ...randomBrush(rnd), size: 10, tip: randomTip(rnd, kind) } as any), id: `tip${i}` } as Shape);
  });
  const withFx = { ...strokeOf(wander(rnd, 10, 2, 'mid'), { ...randomBrush(rnd), tip: randomTip(rnd, 'stamp') } as any), id: 'tipfx', effects: [{ id: 'f1', kind: 'blur', on: true, values: {} }] };
  const tooth = { ...strokeOf(wander(rnd, 10, 3, 'mid'), { ...randomBrush(rnd), tip: randomTip(rnd, 'chalk') } as any), id: 'tiptooth', effects: [{ id: 'f2', kind: 'tooth', on: true, values: {} }] };
  const toothOff = { ...strokeOf(wander(rnd, 10, 4, 'mid'), { ...randomBrush(rnd), tip: randomTip(rnd, 'nib') } as any), id: 'tipoff', effects: [{ id: 'f3', kind: 'tooth', on: false, values: {} }] };
  const plain = { ...strokeOf(wander(rnd, 10, 5, 'mid'), randomBrush(rnd)), id: 'plain' };
  const repeated = { ...strokeOf(wander(rnd, 10, 6, 'mid'), { ...randomBrush(rnd), tip: randomTip(rnd, 'edged') } as any), id: 'tiprep', repeat: { kind: 'grid', cols: 2, rows: 2, dx: 40, dy: 40 } };
  shapes.push(withFx as Shape, tooth as Shape, toothOff as Shape, plain as Shape, repeated as Shape);
  const d = vdraw(doc, shapes);
  doc.layers.push(vlayer('tips', [cel(0, 8, d.id)]));
  return doc;
}

/** The kinds the test registers: moving shapes (with a symbol sprite) and bound layers. */
export function docKinds(): Doc {
  const doc = blank('kinds', 16);
  baseSymbols(doc);
  const wob = (x: number, y: number, o: Record<string, unknown> = {}): any => ({ id: id('w'), type: 'wobble', x, y, r: 6, moves: true, ...o });
  const d0 = vdraw(doc, [wob(30, 30), wob(60, 30, { sprite: 'sq' }), wob(90, 30, { sprite: 'missing' }), wob(120, 30, { moves: false }), fillShape(10, 80, 10, 10)]);
  const d1 = vdraw(doc, [wob(30, 60, { sprite: 'long' }), wob(100, 100, { repeat: { kind: 'ring', count: 3, cx: 100, cy: 60, turn: false } })]);
  doc.layers.push(vlayer('wobbles', [cel(0, 8, d0.id), cel(8, 8, d1.id)]));
  // moving shapes alongside instances, with a tween
  const e0 = vdraw(doc, [inst('sq', 20, 20), wob(80, 80, { sprite: 'sq' })]);
  const e1 = vdraw(doc, [inst('sq', 120, 20), wob(80, 100)]);
  doc.layers.push(vlayer('mixed', [cel(0, 8, e0.id, { tween: { ease: 'easeInOut' } }), cel(8, 8, e1.id)]));
  // (A shape tween over a shape of another registered kind is not made: morphShapes only knows outlines, text and emitters.)
  // a wobble inside a symbol
  doc.symbols!.holder = { id: 'holder', name: 'Holder', layers: [vlayer('h', [cel(0, 4, vdraw(doc, [wob(0, 0, { sprite: 'bar' })]).id)])], length: 4, origin: { x: 0, y: 0 } };
  doc.layers.push(vlayer('holds wobble', [cel(0, 16, vdraw(doc, [inst('holder', 100, 100)]).id)]));
  // bound layers
  doc.layers.push(vlayer('bound', [cel(0, 16, vdraw(doc, [fillShape(0, 0, 10, 10)]).id)], { bind: { rig: 'r', bone: 'b' } }));
  doc.layers.push(vlayer('bound symbol host', [cel(0, 16, vdraw(doc, [inst('bar', 10, 10)]).id)], { bind: { rig: 'r', bone: 'b2' } }));
  // key offsets and repeats on a bound layer
  doc.layers.push(vlayer('bound offset', [cel(0, 16, vdraw(doc, [fillShape(0, 0, 10, 10, '#123456', { repeat: { kind: 'grid', cols: 2, rows: 1, dx: 12, dy: 0 } })]).id, { offset: { x: 4, y: 5 } })], { bind: { rig: 'r', bone: 'b3' } }));
  return doc;
}

/** A document with a symbol open for editing (and one inside it), to read what the pose does with `editing`. */
export function docEditing(): Doc {
  const doc = docNested();
  return doc;
}
