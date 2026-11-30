/**
 * Reference files for native/crates/fl-doc (symbols.rs, pose.rs, camera.rs, folders.rs, ease.rs, motion_path.rs,
 * shape_tween.rs, trim_tween.rs, shape_geom.rs, repeats.rs, tween_cut.rs, slice.rs, shared_layers.rs, shape_kinds.rs,
 * layer_kinds.rs): today's TypeScript run over documents and generated inputs, written to native/goldens/pose/.
 *
 * - pure.json.gz: one case per call ({ fn, a: arguments, out }) for the pure functions, with the documents they read in `docs`.
 * - doc-<name>.json.gz: a document and what poseAt (and the functions beside it) give for every layer at every frame.
 *
 * The test kinds (a moving "wobble" shape, a layer binder) stand in for text, particles and the rig, which register their
 * own: setup-kinds.ts registers those, and this file clears them and registers the test ones, so the Rust side can mirror
 * them exactly (tests/pose.rs).
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/pose.gen.test.ts
 */
import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, it, vi } from 'vitest';
import type { Doc, Layer, Shape } from '../../src/core/format';
import { kitchenSinkDoc } from '../../src/export/kitchenSink';
import { loadFile } from '../../src/io/file';
import { TEMPLATES } from '../../src/templates';
import { setUidSource } from '../../src/core/doc';
import { _resetShapeKindsForTests, registerShapeKind } from '../../src/core/shapeKinds';
import { registerLayerBinder } from '../../src/core/layerKinds';
import { setGeometryDoc, flattenSubPath, shapeBounds, instanceBounds, symbolBounds, transformShape, carryRepeat, shapesBounds } from '../../src/canvas/geometry';
import { apply, matrixScale } from '../../src/geometry/matrix';
import * as sym from '../../src/core/symbols';
import * as ease from '../../src/core/ease';
import * as mp from '../../src/core/motionPath';
import * as fol from '../../src/core/folders';
import * as cam from '../../src/core/camera';
import * as cut from '../../src/core/tweenCut';
import * as st from '../../src/core/shape-tween';
import * as tt from '../../src/core/trimTween';
import * as grad from '../../src/core/gradient';
import * as rep from '../../src/core/repeats';
import * as off from '../../src/core/offset';
import * as shared from '../../src/core/sharedLayers';
import { moveForRepeat, shapeCentre } from '../../src/canvas/repeatMove';
import { copyAs } from '../../src/geometry/repeat';
import { runSliced, mayBuild, slicing, runProgressive, unitBegin, unitEnd } from '../../src/core/slice';
import { tileOrigin } from '../../src/core/doc';
import { strokeParts, withTips } from '../../src/core/tips';
import { seeded } from './geomShared';
import { randomBrush, randomTip, strokeOf, TIP_KINDS, wander } from './outlineInputs';
import { docCamera, docDeep, docEditing, docKinds, docMorph, docNested, docOffsets, docRepeats, docTips, docTrim, docTweens, resetIds } from './poseCases';

const OUT = join(__dirname, '../../native/goldens/pose');
let counter = 0;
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

/** What a value is as plain JSON: byte arrays become { bytes, fnv }, a Map its entries as an object. */
function plain<T>(v: T): any {
  const text = JSON.stringify(v, (_k, x) => {
    if (x instanceof Map) return Object.fromEntries(x);
    if (x instanceof Uint8Array || x instanceof Uint8ClampedArray) return { bytes: x.length, fnv: fnv(x) };
    if (x instanceof Float32Array || x instanceof Int32Array || x instanceof Uint32Array) return Array.from(x);
    return x;
  });
  return text === undefined ? null : JSON.parse(text);
}

function write(name: string, value: unknown): void {
  mkdirSync(OUT, { recursive: true });
  writeFileSync(join(OUT, `${name}.json.gz`), gzipSync(JSON.stringify(value) + '\n', { level: 9 }));
}

// ---------------------------------------------------------------- the kinds the test registers (mirrored in tests/pose.rs)

function registerTestKinds(): void {
  _resetShapeKindsForTests();
  registerShapeKind<any>({
    type: 'wobble',
    draw() {},
    extend() {},
    bounds: (s) => ({ x: s.x - s.r, y: s.y - s.r, w: s.r * 2, h: s.r * 2 }),
    hit: () => false,
    transform: (s, m) => {
      const q = apply(m, s.x, s.y);
      return { ...s, x: q.x, y: q.y, r: s.r * matrixScale(m) };
    },
    moving: (s) => !!s.moves,
    pose: (_doc, s, local, env) => {
      const out: any = { ...s, x: s.x + local * 2, y: s.y + Math.sin(local) };
      if (s.sprite) {
        const sy = env.symbol(s.sprite);
        out.sprite = sy ? { length: sy.length, shown: sy.at(local % Math.max(1, sy.length)) } : null;
      }
      return out;
    },
    read: (raw) => raw as any,
  });
  registerLayerBinder((_doc, layer, frame, d) => (d.kind === 'vector' ? { ...d, id: `${d.id}>${layer.id}@${frame}`, bound: (layer as any).bind?.bone } : d));
}

// ---------------------------------------------------------------- documents

function frameList(length: number): number[] {
  const all = Array.from({ length }, (_, i) => i);
  if (length <= 60) return [...all, -1, length, length + 5];
  const keep = new Set<number>([0, 1, 2, 3, length - 1, length - 2, length, -1]);
  for (let i = 0; i < length; i += 7) keep.add(i);
  return [...keep].sort((a, b) => a - b);
}

const live = (d: any, tweak: (s: any, i: number) => any) => ({ ...d, shapes: d.shapes.map(tweak) });

// ---------------------------------------------------------------- the generator

describe.skipIf(!run)('native pose goldens', () => {
  it('writes them', async () => {
    rmSync(OUT, { recursive: true, force: true });
    mkdirSync(OUT, { recursive: true });
    const when = new Date(Date.UTC(2026, 10, 30));
    registerTestKinds();
    vi.spyOn(Math, 'random').mockImplementation(seeded(99));
    vi.spyOn(Date, 'now').mockReturnValue(when.getTime());
    setUidSource((p) => `${p}#${++counter}`);

    // ------------------------------------------------ the documents
    resetIds();
    const docs: { name: string; doc: Doc }[] = [];
    const mk = (name: string, f: () => Doc) => {
      resetIds();
      counter = 0;
      docs.push({ name, doc: f() });
    };
    mk('tweens', docTweens);
    mk('nested', docNested);
    mk('deep', docDeep);
    mk('camera', docCamera);
    mk('morph', docMorph);
    mk('trim', docTrim);
    mk('repeats', docRepeats);
    mk('offsets', docOffsets);
    mk('tips', docTips);
    mk('kinds', docKinds);
    mk('kitchen-sink', kitchenSinkDoc);
    for (const t of TEMPLATES) mk(`template-${t.id}`, () => t.make());
    mk('fixture-pan-fill-gap', () => loadFile(new Uint8Array(readFileSync(join(__dirname, '../fixtures/pan-fill-gap.frameling')))).doc);

    let total = 0;
    for (const { name, doc } of docs) {
      const rec = docRecords(name, doc);
      total += rec.queries.length;
      write(`doc-${name}`, rec);
    }
    console.log(`pose goldens: ${docs.length} documents, ${total} layer-frame queries`);

    // ------------------------------------------------ the pure functions
    counter = 0;
    write('pure', pureCases(docs));
    setGeometryDoc(null);
    setUidSource(null);
    vi.restoreAllMocks();
  });
});

/** The records for one document: for every layer at every frame, what the pose functions say. */
function docRecords(name: string, doc: Doc): any {
  setGeometryDoc(() => doc);
  const queries: any[] = [];
  const lists: { path: (string | number)[]; layers: Layer[]; length: number }[] = [{ path: ['stage'], layers: doc.layers, length: doc.length }];
  if (name !== 'deep') for (const s of Object.values(doc.symbols ?? {})) lists.push({ path: ['symbol', s.id], layers: s.layers, length: s.length });
  for (const l of lists) {
    l.layers.forEach((layer, li) => {
      for (const frame of frameList(l.length)) {
        const d = sym.poseAt(doc, layer, frame);
        const p = sym.poseAtPlain(doc, layer, frame);
        const cel = layer.cels.find((c) => frame >= c.start && frame < c.start + c.length);
        const stored = cel ? doc.drawings[cel.drawingId] : undefined;
        const sh = sym.shownDrawing(doc, layer, frame);
        const rec: any = {
          path: l.path,
          li,
          frame,
          pose: d === stored ? 'same' : plain(d),
          plain: p === stored ? 'same' : plain(p),
          offset: plain(sym.celOffsetAt(layer, frame)),
          shown: sh === stored ? 'same' : plain(sh),
          inBetween: sym.isInBetween(doc, layer, frame),
        };
        if (stored?.kind === 'vector') {
          const ids = stored.shapes.filter(sym.isInstance).map((s: any) => s.id);
          if (ids.length) rec.instances = Object.fromEntries([...new Set<string>(ids)].map((i) => [i, plain(sym.instanceAt(doc, layer, frame, i))]));
          if (frame % 3 === 0 && l.path[0] === 'stage') {
            const moved = live(stored, (s) => (s.type === 'instance' ? { ...s, transform: { ...s.transform, x: s.transform.x + 10 } } : s));
            const faded = live(stored, (s) => (s.type === 'instance' ? { ...s, opacity: 0.25, symbolId: s.symbolId === 'sq' ? 'bar' : s.symbolId } : s));
            const added = { ...stored, shapes: [...stored.shapes, { id: 'live-new', type: 'instance', symbolId: 'sq', transform: { x: 3, y: 4, scaleX: 1, scaleY: 1, rotation: 0, skew: 0 }, opacity: 1, play: 'loop', firstFrame: 0 }] };
            rec.live = [stored, moved, faded, added].map((x) => ({ live: plain(x), out: plain(sym.poseLive(doc, layer, frame, x)) }));
          }
        }
        queries.push(rec);
      }
    });
  }
  // The camera and the document-wide questions.
  const cams: any[] = [];
  for (const frame of frameList(doc.length)) {
    const view = cam.cameraViewAt(doc, frame);
    cams.push({ frame, view: plain(view), layers: doc.layers.map((l) => plain(cam.layerCameraMatrix(doc, l, view))) });
  }
  const symbols = Object.keys(doc.symbols ?? {});
  const wide = {
    activeCamera: cam.activeCamera(doc)?.id ?? null,
    cameraLayerOf: cam.cameraLayerOf(doc)?.id ?? null,
    symbolUsage: [...sym.symbolUsage(doc).entries()],
    symbolsInside: Object.fromEntries(symbols.map((s) => [s, [...sym.symbolsInside(doc, s)]])),
    symbolContent: Object.fromEntries(symbols.map((s) => [s, plain(sym.symbolContent(doc, s) ? { length: sym.symbolContent(doc, s)!.length, layers: sym.symbolContent(doc, s)!.layers.map((l) => l.id) } : null)])),
    allLayerLists: sym.allLayerLists(doc).map((l) => l.map((x) => x.id)),
    scene: plain({ frame: sym.sceneOf(doc, 3).frame, same: sym.sceneOf(doc, 3).doc === doc }),
    freeNames: [sym.freeSymbolName(doc), sym.freeSymbolName(doc, 'Square'), sym.freeSymbolName(doc, 'Ball')],
    keysInSpan: doc.layers.map((l) => [l.id, sym.keysInSpan(l).map((c) => c.id), sym.keysInSpan(l, l.cels.slice(1, 3).map((c) => c.id)).map((c) => c.id)]),
    stackLook: shared.stackLook(doc.layers),
    tileOrigin: [plain(tileOrigin(doc)), plain(tileOrigin(doc, 3))],
    // (Not for the deep chain: today's bounds cache makes the answer for a symbol nine levels down depend on what was asked before.)
    ...(name === 'deep' ? {} : { symbolBounds: Object.fromEntries(symbols.map((s) => [s, plain(symbolBounds(doc, s))])) }),
  };
  return { name, doc: plain(doc), queries, cameras: cams, wide };
}

// ---------------------------------------------------------------- pure functions

function pureCases(docs: { name: string; doc: Doc }[]): any {
  const rnd = seeded(2026);
  const cases: any[] = [];
  const add = (fn: string, a: unknown[], out: () => unknown, doc?: string) => {
    if (doc) setGeometryDoc(() => docs.find((d) => d.name === doc)!.doc);
    cases.push({ fn, a: plain(a), ...(doc ? { doc } : {}), out: plain(out()) });
  };
  const docNamed = (n: string) => docs.find((d) => d.name === n)!.doc;
  const num = (lo: number, hi: number) => lo + (hi - lo) * rnd();

  // ---- ease
  const easings: any[] = [...['linear', 'easeIn', 'easeOut', 'easeInOut', 'backIn', 'backOut', 'elasticOut', 'bounceOut', 'nonsense'], undefined, [0.25, 0.1, 0.25, 1], [0.3, 1.6, 0.7, -0.4], [0.9, 0, 0.1, 1], [0, 0, 1, 1], [0.5, -2, 0.5, 3], [1, 1, 0, 0], [0.42, 0, 0.58, 1]];
  const ts = [-0.5, -0.0001, 0, 0.001, 0.01, 0.1, 0.2, 0.25, 0.333333, 0.4, 0.5, 0.6, 0.7, 0.75, 0.9, 0.99, 0.999, 1, 1.0001, 1.5];
  for (const e of easings) for (const t of ts) add('ease', [e === undefined ? null : e, t], () => ease.ease(e, t));
  for (const e of easings) for (let k = 0; k < 6; k++) { const t = rnd(); add('ease', [e ?? null, t], () => ease.ease(e, t)); }
  const slices: any[] = [undefined, [0, 1], [0.2, 0.7], [0.5, 0.5], [0.9, 0.1], [0, 0.5], [0.5, 1], [-0.2, 1.2]];
  for (const e of easings.slice(0, 12)) for (const slice of slices) for (const raw of [-0.1, 0, 0.1, 0.5, 0.9, 1, 1.2]) add('tweenEase', [{ ease: e ?? 'linear', ...(slice ? { slice } : {}) }, raw], () => ease.tweenEase({ ease: e ?? 'linear', ...(slice ? { slice } : {}) }, raw));
  for (const slice of slices) for (const at of [0, 0.25, 0.5, 0.75, 1]) add('cutSlice', [slice ? { slice } : {}, at], () => ease.cutSlice(slice ? { slice } : {}, at));
  for (const e of [...easings.filter((x) => x !== undefined), 'zzz']) add('bezierFor', [e], () => ease.bezierFor(e));
  for (const v of ['linear', 'bounceOut', 'nope', 3, null, [1, 2, 3, 4], [1, 2, 3], [1, 2, 3, NaN as any], [1, 2, 3, 'x'], {}, [0, 0, 1, 1]]) add('isEasing', [v], () => ease.isEasing(v));

  // ---- motion paths
  const paths: any[] = [
    { points: [{ x: 0, y: 0 }, { x: 100, y: 0 }] },
    { points: [{ x: 0, y: 0 }, { x: 100, y: 0 }, { x: 100, y: 100 }] },
    { points: [{ x: 10, y: 10 }, { x: 80, y: 20, c1: { x: 30, y: 60 }, c2: { x: 60, y: -20 } }, { x: 150, y: 90, c1: { x: 100, y: 40 }, c2: { x: 130, y: 120 } }] },
    { points: [{ x: 5, y: 5 }, { x: 5, y: 5 }, { x: 50, y: 5 }, { x: 50, y: 5 }] },
    { points: [{ x: 5, y: 5 }] },
    { points: [] },
    { points: [{ x: 0, y: 0 }, { x: 0, y: 0, c1: { x: 0, y: 0 }, c2: { x: 0, y: 0 } }] },
    { points: [{ x: 0, y: 0 }, { x: 50, y: 0, c1: { x: 0, y: 0 }, c2: { x: 50, y: 0 } }, { x: 100, y: 40, c1: { x: 50, y: 0 }, c2: { x: 100, y: 40 } }] },
    { points: [{ x: 0, y: 0 }, { x: 40, y: 0, c1: { x: 100, y: 50 }, c2: { x: -60, y: 50 } }] },
  ];
  for (let k = 0; k < 8; k++) paths.push({ points: Array.from({ length: 2 + (k % 4) }, (_, i) => ({ x: num(0, 200), y: num(0, 200), ...(i > 0 && rnd() < 0.6 ? { c1: { x: num(0, 200), y: num(0, 200) }, c2: { x: num(0, 200), y: num(0, 200) } } : {}) })) });
  for (const p of paths) {
    add('pathTotal', [p], () => mp.tableOf(p).total);
    for (const t of [-0.3, 0, 0.05, 0.25, 0.5, 0.75, 0.999, 1, 1.4]) add('pointOnPath', [p, t], () => sym.pointOnPath(p, t));
    const tab = mp.tableOf(p);
    for (const f of [-5, 0, 0.3, 0.5, 0.9, 1]) { const s = f * tab.total; add('locate', [p, s], () => mp.locate(tab, s)); }
  }

  // ---- matrices
  const mats: number[][] = [[1, 0, 0, 1, 0, 0], [2, 0, 0, 3, 5, -4], [0, 1, -1, 0, 3, 3], [1, 2, 2, 4, 0, 0], [0, 0, 0, 0, 1, 1], [1, 0.5, 0.25, 1, 7, 8], [-1, 0, 0, 1, 10, 0]];
  for (let k = 0; k < 24; k++) mats.push(Array.from({ length: 6 }, () => num(-4, 4)));
  for (let k = 0; k < mats.length; k++) {
    const m = mats[k];
    const m2 = mats[(k * 7 + 3) % mats.length];
    add('mul', [m, m2], () => sym.mul(m, m2));
    add('invert', [m], () => sym.invert(m));
    add('applyMat', [m, 3.5, -2], () => sym.applyMat(m, 3.5, -2));
    for (const origin of [{ x: 0, y: 0 }, { x: 12.5, y: -7 }]) add('decompose', [m, origin], () => sym.decompose(m, origin));
  }
  for (let k = 0; k < 60; k++) {
    const t = { x: num(-100, 100), y: num(-100, 100), scaleX: [1, -1, 0.5, 2, num(-3, 3)][k % 5], scaleY: [1, 1, -2, 0.3, num(-3, 3)][(k * 3) % 5], rotation: [0, 90, 180, 45, -30, num(-720, 720)][k % 6], skew: [0, 0, 10, -20, 60, num(-80, 80)][(k * 5) % 6] };
    for (const origin of [{ x: 0, y: 0 }, { x: num(-20, 20), y: num(-20, 20) }]) {
      add('transformMatrix', [t, origin], () => sym.transformMatrix(t, origin));
      // (through JSON, so a -0 is the 0 the Rust side reads)
      const m = plain(sym.transformMatrix(t, origin));
      add('decompose', [m, origin], () => sym.decompose(m, origin));
    }
  }
  add('identityTransform', [], () => sym.identityTransform());
  add('identityTransform', [3, 4], () => sym.identityTransform(3, 4));

  // ---- instance frames, colours, tweens, pairing
  for (const play of ['loop', 'once', 'single', 'weird'])
    for (const first of [0, 1, 2.4, 2.5, 7, 9, -3, 100])
      for (const local of [-3, 0, 1, 2, 5, 6, 7, 13, 100])
        for (const length of [1, 2, 6, 7, 0])
          add('symbolFrame', [{ play, firstFrame: first }, local, length], () => sym.symbolFrame({ play, firstFrame: first } as any, local, length));
  const colours = ['#000000', '#ffffff', '#336699', '#abc', '#ABCDEF', '#12345', '#1234567', '#ff00ff80', 'red', '', '0x10ff', '#zz1122', '#-12', '12ab', '#fff'];
  for (const a of colours) for (const b of ['#ff0000', '#00ff88', '#369', 'blue']) for (const t of [-1, 0, 0.3, 0.5, 1, 1.7]) add('mixColor', [a, b, t], () => sym.mixColor(a, b, t));

  const tfs = Array.from({ length: 12 }, (_, i) => ({ x: num(0, 100), y: num(0, 100), scaleX: num(0.5, 2), scaleY: num(0.5, 2), rotation: num(-90, 90) + i * 40, skew: num(-20, 20) }));
  const tweens: any[] = [{ ease: 'linear' }, { ease: 'linear', spin: 2 }, { ease: 'linear', facing: 0.25, spin: -1 }, { ease: 'easeIn', path: { orient: true, points: paths[2].points } }, { ease: 'linear', path: { orient: false, points: paths[1].points } }, { ease: 'linear', path: { orient: true, points: [{ x: 1, y: 1 }] } }, { ease: 'linear', path: { orient: true, points: paths[3].points }, spin: 1 }];
  for (const tw of tweens) for (let i = 0; i < tfs.length - 1; i += 2) for (const t of [-0.2, 0, 0.3, 0.5, 0.77, 1, 1.3]) add('tweenTransform', [tfs[i], tfs[i + 1], tw, t], () => sym.tweenTransform(tfs[i], tfs[i + 1], tw, t));
  const insts: any[] = [
    { id: 'a', type: 'instance', symbolId: 'x', transform: tfs[0], opacity: 1, play: 'loop', firstFrame: 0 },
    { id: 'b', type: 'instance', symbolId: 'x', transform: tfs[1], opacity: 0.2, play: 'once', firstFrame: 1, tint: { color: '#ff0000', amount: 0.5 } },
    { id: 'c', type: 'instance', symbolId: 'x', transform: tfs[2], opacity: 0.8, play: 'single', firstFrame: 2, tint: { color: '#0000ff', amount: 1 } },
    { id: 'd', type: 'instance', symbolId: 'x', transform: tfs[3], opacity: 1.5, play: 'loop', firstFrame: 0 },
  ];
  for (const tw of tweens.slice(0, 4)) for (const [i, j] of [[0, 1], [1, 2], [2, 0], [0, 3], [3, 1]]) for (const t of [0, 0.25, 0.5, 1, 1.4, -0.3]) add('tweenInstance', [insts[i], insts[j], tw, t], () => sym.tweenInstance(insts[i], insts[j], tw, t));
  add('tweenInstance', [insts[0], null, tweens[0], 0.5], () => sym.tweenInstance(insts[0], undefined, tweens[0], 0.5));
  const symIds = ['a', 'b', 'c'];
  const mkI = (sid: string, n: number) => ({ id: `i${n}`, type: 'instance', symbolId: sid, transform: tfs[0], opacity: 1, play: 'loop', firstFrame: 0 }) as any;
  for (let k = 0; k < 40; k++) {
    const from = Array.from({ length: Math.floor(rnd() * 5) }, (_, i) => mkI(symIds[Math.floor(rnd() * 3)], i));
    const to = Array.from({ length: Math.floor(rnd() * 5) }, (_, i) => mkI(symIds[Math.floor(rnd() * 3)], 10 + i));
    add('pairInstances', [from, to], () => sym.pairInstances(from, to).map((x) => (x ? to.indexOf(x) : null)));
  }

  // ---- layers and cels
  const lays: any[] = [{ visible: true }, { visible: true, blend: 'normal' }, { visible: true, blend: 'multiply' }, { visible: true, effects: [{ on: false }] }, { visible: true, effects: [{ on: false }, { kind: 'blur' }] }, { visible: true, clipToBelow: true }, { visible: true, mask: 'show' }, { visible: true, folder: 'f' }, { visible: true, effects: [] }, { visible: true, clipToBelow: false, mask: '' }];
  for (const l of lays) add('layersHaveLook', [[l]], () => sym.layersHaveLook([l]));
  add('layersHaveLook', [lays.slice(0, 2)], () => sym.layersHaveLook(lays.slice(0, 2)));
  add('layersHaveLook', [[]], () => sym.layersHaveLook([]));
  for (const s of [{ type: 'instance', posed: { matrix: [1, 0, 0, 1, 0, 0], layers: [] } }, { type: 'instance' }, { type: 'fill', posed: {} }, { type: 'instance', posed: null }]) add('isPosed', [s], () => sym.isPosed(s as any));
  const keyLayer: any = { cels: [{ id: 'c0', start: 0, length: 4, drawingId: 'd', tween: { ease: 'linear' } }, { id: 'c1', start: 4, length: 4, drawingId: 'e', tween: { ease: 'easeIn', slice: [0.2, 0.9] } }, { id: 'c2', start: 9, length: 3, drawingId: 'f', tween: { ease: 'linear' } }, { id: 'c3', start: 12, length: 2, drawingId: 'g' }] };
  for (let i = 0; i < 4; i++) {
    add('nextKey', [keyLayer, i], () => { const n = sym.nextKey(keyLayer, keyLayer.cels[i]); return n ? keyLayer.cels.indexOf(n) : null; });
    for (const frame of [-1, 0, 1, 3, 4, 5, 7, 8, 9, 11, 12, 13, 14]) add('tweenProgress', [keyLayer, i, frame], () => { const tp = sym.tweenProgress(keyLayer, keyLayer.cels[i], frame); return tp ? { t: tp.t, next: keyLayer.cels.indexOf(tp.next) } : null; });
  }
  add('isInstance', [insts[0]], () => sym.isInstance(insts[0]));
  add('isInstance', [{ type: 'fill' }], () => sym.isInstance({ type: 'fill' } as any));

  // ---- folders
  const folders: any = { a: { id: 'a', name: 'A', visible: true }, b: { id: 'b', name: 'B', visible: false, parent: 'a' }, c: { id: 'c', name: 'C', visible: true, parent: 'b' }, d: { id: 'd', name: 'D', visible: true, parent: 'missing' }, x: { id: 'x', name: 'X', visible: true, parent: 'y' }, y: { id: 'y', name: 'Y', visible: true, parent: 'x' } };
  for (let k = 0; k < 10; k++) folders[`n${k}`] = { id: `n${k}`, name: `N${k}`, visible: true, ...(k > 0 ? { parent: `n${k - 1}` } : {}) };
  const fdoc = { folders, layers: [{ id: 'l1', visible: true }, { id: 'l2', visible: true, folder: 'a' }, { id: 'l3', visible: true, folder: 'b' }, { id: 'l4', visible: true, folder: 'c' }, { id: 'l5', visible: false, folder: 'a' }, { id: 'l6', visible: true, folder: 'a' }, { id: 'l7', visible: true, folder: 'd' }, { id: 'l8', visible: true, folder: 'x' }, { id: 'l9', visible: true, folder: 'n9' }, { id: 'l10', visible: true, folder: 'nope' }, { id: 'l11', visible: true }] } as any;
  const ids = (xs: any[]) => xs.map((x) => x.id);
  for (const id of [...Object.keys(folders), 'nope', '', null, undefined]) {
    add('folderChain', [folders, id ?? null], () => ids(fol.folderChain(folders, id)));
    add('folderLevel', [fdoc, id ?? ''], () => fol.folderLevel(fdoc, id as any));
    if (typeof id === 'string') add('folderAndDescendants', [folders, id], () => [...fol.folderAndDescendants(folders, id)]);
    // folderHeight never returns for folders that are each other's parent (a damaged file), so those are left out.
    if (typeof id === 'string' && id !== 'x' && id !== 'y') add('folderHeight', [folders, id ?? ''], () => fol.folderHeight(folders, id as any));
    if (typeof id === 'string') add('layersUnder', [fdoc, id], () => ids(fol.layersUnder(fdoc, id)));
  }
  add('folderChain', [null, 'a'], () => ids(fol.folderChain(undefined, 'a')));
  add('folderAndDescendants', [null, 'a'], () => [...fol.folderAndDescendants(undefined, 'a')]);
  add('folderHeight', [null, 'a'], () => fol.folderHeight(undefined, 'a'));
  for (const l of fdoc.layers) {
    add('layerFolders', [fdoc, l], () => ids(fol.layerFolders(fdoc, l)));
    add('layerLevel', [fdoc, l], () => fol.layerLevel(fdoc, l));
    add('layerShown', [fdoc, l], () => fol.layerShown(fdoc, l));
    for (const f of ['a', 'b', 'c', 'zz']) add('layerIsUnder', [fdoc, l, f], () => fol.layerIsUnder(fdoc, l, f));
  }
  const simple = (nodes: fol.TreeNode[]): any => nodes.map((n) => (n.type === 'layer' ? { t: 'layer', id: n.layer.id, depth: n.depth } : { t: 'folder', id: n.folder.id, depth: n.depth, children: simple(n.children) }));
  for (const order of [fdoc.layers, [...fdoc.layers].reverse(), [fdoc.layers[1], fdoc.layers[3], fdoc.layers[0], fdoc.layers[2], fdoc.layers[1], fdoc.layers[5]]]) {
    const d = { ...fdoc, layers: order };
    add('layerTree', [d], () => simple(fol.layerTree(d)));
    add('walkTree', [d], () => { const out: string[] = []; fol.walkTree(fol.layerTree(d), (n) => out.push(n.type === 'layer' ? `l:${n.layer.id}` : `f:${n.folder.id}`)); return out; });
    add('nodeLayers', [d], () => fol.layerTree(d).map((n) => ids(fol.nodeLayers(n))));
  }

  // ---- camera
  for (const [w, h] of [[320, 180], [100, 100]]) for (let k = 0; k < 24; k++) {
    const view = { x: num(-50, 400), y: num(-50, 300), zoom: [1, 2, 0.5, 0.01, 100, num(0.1, 5), -1, 0][k % 8], rotation: [0, 30, -45, 720, num(-180, 180)][k % 5], ...(k % 4 === 3 ? { fit: { w: 120, h: 70, k: [2, 0, -1, 0.5][k % 3 === 0 ? 0 : k % 3] } } : {}) };
    const doc = { width: w, height: h };
    for (const factor of [1, 0.5, 2, 0.1, 0]) {
      add('cameraMatrix', [doc, view, factor], () => cam.cameraMatrix(doc, view, factor));
      add('depthScale', [view, factor], () => cam.depthScale(view, factor));
      add('depthAnchor', [doc, view, factor], () => cam.depthAnchor(doc, view, factor));
    }
    add('cameraInverse', [doc, view, 1], () => cam.cameraInverse(doc, view, 1));
    add('cameraFrameCorners', [doc, view], () => cam.cameraFrameCorners(doc, view));
    add('mixViews', [view, { x: 0, y: 0, zoom: 3, rotation: 90 }, 0.4, 0.25], () => cam.mixViews(view, { x: 0, y: 0, zoom: 3, rotation: 90 }, 0.4, 0.25));
    add('mixViews', [view, view, 0.5, 0], () => cam.mixViews(view, view, 0.5));
    add('plainView', [doc], () => cam.plainView(doc));
  }
  for (const z of [1, 0, -1, 0.001, 50, 3, NaN, Infinity, undefined]) add('clampZoom', [z ?? null], () => cam.clampZoom(z as number));
  for (const d of [undefined, 0, 1, -0.5, -1, -2, 3, 0.25, NaN]) add('parallaxFactor', [d ?? null], () => cam.parallaxFactor(d as number));
  for (const m of mats.slice(0, 12)) {
    add('matrixScale', [m], () => cam.matrixScale(m));
    add('sizeThroughCamera', [m], () => cam.sizeThroughCamera(m));
    add('isIdentity', [m], () => cam.isIdentity(m));
  }
  add('sizeThroughCamera', [null], () => cam.sizeThroughCamera(undefined));
  add('isIdentity', [[1, 0, 0, 1, 1e-10, -1e-10]], () => cam.isIdentity([1, 0, 0, 1, 1e-10, -1e-10]));
  add('isIdentity', [[1, 0, 0, 1, 1e-8, 0]], () => cam.isIdentity([1, 0, 0, 1, 1e-8, 0]));

  // setCameraKey scripts on the camera document: each step's whole document.
  {
    const base = docs.find((d) => d.name === 'camera')!.doc;
    const camIdx = base.layers.findIndex((l) => l.kind === 'camera');
    const views = [{ x: 10, y: 20, zoom: 1.5, rotation: 15 }, { x: 5, y: 5, zoom: 0, rotation: 0 }, { x: 99, y: 1, zoom: 100, rotation: -10, fit: { w: 3, h: 4, k: 1 } }];
    for (const frame of [0, 3, 8, 10, 12, 16, 20, 24, 25, 26, 30, 34, 36, 39, 40, 45]) for (const vi of [0, 1, 2]) {
      const doc = JSON.parse(JSON.stringify(plain(base))) as Doc;
      counter = 0;
      const id = cam.setCameraKey(doc, doc.layers[camIdx] as any, frame, views[vi]);
      cases.push({ fn: 'setCameraKey', a: plain([camIdx, frame, views[vi]]), doc: 'camera', out: plain({ id, layer: doc.layers[camIdx], drawings: doc.drawings }) });
    }
    counter = 0;
    const dd = JSON.parse(JSON.stringify(plain(base))) as Doc;
    const made = cam.newCameraLayer(dd, 'Cam');
    cases.push({ fn: 'newCameraLayer', a: ['Cam'], doc: 'camera', out: plain(made) });
  }
  // activeCamera and friends through editing frames.
  for (const d of docs.filter((x) => ['camera', 'kitchen-sink', 'tweens'].includes(x.name))) {
    add('cameraLayerAndActive', [], () => ({ active: cam.activeCamera(d.doc)?.id ?? null, any: cam.cameraLayerOf(d.doc)?.id ?? null }), d.name);
  }

  // ---- tween cutting
  const cutTweens: any[] = [{ ease: 'linear' }, { ease: 'easeInOut', spin: 2 }, { ease: 'backOut', facing: 0.3 }, { ease: 'linear', kind: 'shape' }, { ease: 'linear', hints: [{ id: 'h', from: { x: 0, y: 0 }, to: { x: 1, y: 1 } }] },
    { ease: 'linear', path: { orient: true, points: paths[2].points } }, { ease: 'bounceOut', path: { orient: false, points: paths[1].points } }, { ease: 'backOut', path: { orient: true, points: paths[1].points }, spin: 1, facing: 0.25 },
    { ease: 'easeOut', slice: [0.2, 0.8], spin: 1 }, { ease: 'linear', path: { orient: true, points: paths[7].points }, slice: [0.1, 0.6] }, { ease: 'elasticOut', path: { orient: false, points: paths[2].points } }];
  for (const tw of cutTweens) for (const at of [0.1, 0.25, 0.5, 0.75, 0.9]) {
    add('cutProblem', [tw, at, 12], () => cut.cutProblem(tw, at, 12));
    if (!cut.cutProblem(tw, at, 12)) for (const faces of [true, false]) add('cutTween', [tw, at, faces], () => cut.cutTween(tw, at, faces));
  }
  add('cutProblem', [null, 0.5, 10], () => cut.cutProblem(undefined, 0.5, 10));
  for (const p of paths.filter((x) => x.points.length >= 0)) for (const e of [0, 0.2, 0.5, 0.8, 1, -1, 2]) add('splitPath', [p.points, e], () => cut.splitPath(p.points, e));
  {
    const from = { id: 'f', kind: 'vector', shapes: [insts[0], { id: 'x', type: 'fill' }, insts[1], insts[2]] };
    const to = { id: 't', kind: 'vector', shapes: [insts[3], insts[1]] };
    // The arguments are what is shown (the shapes), the key cut, the key after it and the turns.
    const showing = () => JSON.parse(JSON.stringify({ shapes: from.shapes }));
    for (const turns of [0, 1, 2, -1]) add('takeTurns', [from.shapes, from, to, turns], () => { const shown = showing(); cut.takeTurns(shown, from as any, to as any, turns); return shown; });
    add('takeTurns', [from.shapes, from, null, 1], () => { const shown = showing(); cut.takeTurns(shown, from as any, undefined, 1); return shown; });
    add('takeTurns', [from.shapes, null, to, 1], () => { const shown = showing(); cut.takeTurns(shown, undefined, to as any, 1); return shown; });
  }

  // ---- gradients and colours
  const stopsList: any[] = [[{ at: 0, color: '#ff0000' }, { at: 1, color: '#0000ff' }], [{ at: 1, color: '#fff' }, { at: 0, color: '#000' }], [{ at: 0.5, color: '#00ff0080' }], [], [{ at: -1, color: 'nonsense' }, { at: 2, color: '#abcd' }], [{ at: 0.3, color: '#112233' }, { at: 0.3, color: '#ffeedd' }, { at: 0.9, color: '#00000000' }]];
  for (const stops of stopsList) {
    add('sortedStops', [stops], () => grad.sortedStops(stops));
    for (const t of [-0.5, 0, 0.1, 0.3, 0.5, 0.75, 1, 1.5]) add('colorAt', [stops, t], () => grad.colorAt(stops, t));
  }
  const gr = (kind: string, stops: any[], x = 0) => ({ kind, stops, from: { x, y: 0 }, to: { x: x + 10, y: 20 } });
  const grads = [undefined, gr('linear', stopsList[0]), gr('linear', stopsList[1], 5), gr('radial', stopsList[0]), gr('linear', stopsList[5]), gr('linear', stopsList[2])];
  for (const a of grads) for (const b of grads) for (const t of [0.2, 0.5, 0.8]) add('blendGradient', [a ?? null, b ?? null, t], () => grad.blendGradient(a as any, b as any, t));
  for (const a of [null, '#ff0000', '#00ff00ff', '#f00', '#abcd', 'red', '#12345', '', '#ff000040', '#aabbcc00']) for (const b of [null, '#0000ff', '#336699cc', '#ff0000']) for (const t of [-1, 0, 0.3, 0.5, 0.99, 1, 2]) add('mixColors', [a, b, t], () => st.mixColors(a, b, t));

  // ---- shape tween pieces
  const sps: any[] = [
    { closed: true, points: [{ x: 0, y: 0 }, { x: 40, y: 0 }, { x: 40, y: 30 }, { x: 0, y: 30 }] },
    { closed: false, points: [{ x: 0, y: 0 }, { x: 40, y: 10, c1: { x: 10, y: 30 }, c2: { x: 30, y: -10 } }, { x: 80, y: 0 }] },
    { closed: true, points: [{ x: 5, y: 5, c1: { x: 0, y: 5 }, c2: { x: 5, y: 0 } }, { x: 25, y: 5, c1: { x: 15, y: 0 }, c2: { x: 25, y: 0 } }, { x: 15, y: 25 }] },
    { closed: true, points: [{ x: 1, y: 1 }] },
    { closed: false, points: [] },
    { points: [{ x: 0, y: 0 }, { x: 1, y: 1 }, { x: 2, y: 0 }] },
  ];
  for (const sp of sps) {
    add('toSegs', [sp], () => st.toSegs(sp as any).map((s) => ({ ...s })));
    const segs = st.toSegs(sp as any);
    if (segs.length) add('fromSegs', [segs, sp.closed], () => st.fromSegs(segs, !!sp.closed));
  }
  add('fromSegs', [[], true], () => st.fromSegs([], true));
  const rnds = (n: number, closed: boolean, curvy: number) => ({ closed, points: Array.from({ length: n }, (_, i) => ({ x: num(0, 100), y: num(0, 100), ...(i > 0 && rnd() < curvy ? { c1: { x: num(0, 100), y: num(0, 100) }, c2: { x: num(0, 100), y: num(0, 100) } } : {}) })) });
  for (let k = 0; k < 50; k++) {
    const A = Array.from({ length: 1 + (k % 3) }, () => rnds(2 + Math.floor(rnd() * 5), rnd() < 0.7, 0.5));
    const B = Array.from({ length: 1 + ((k * 2) % 3) }, () => rnds(2 + Math.floor(rnd() * 5), rnd() < 0.7, 0.5));
    const hints = k % 3 === 0 ? [] : Array.from({ length: 1 + (k % 4) }, (_, i) => ({ id: `h${i}`, from: { x: num(0, 100), y: num(0, 100) }, to: { x: num(0, 100), y: num(0, 100) } }));
    add('matchOutlines', [A, B, hints], () => st.matchOutlines(A as any, B as any, hints));
  }
  // hinted rings, rings with equal points to hit ties
  const sq = (x: number) => ({ closed: true, points: [{ x, y: 0 }, { x: x + 10, y: 0 }, { x: x + 10, y: 10 }, { x, y: 10 }] });
  add('matchOutlines', [[sq(0)], [sq(50)], []], () => st.matchOutlines([sq(0)] as any, [sq(50)] as any, []));
  add('matchOutlines', [[sq(0)], [sq(50)], [{ id: 'h', from: { x: 10, y: 10 }, to: { x: 50, y: 0 } }, { id: 'i', from: { x: 0, y: 0 }, to: { x: 60, y: 10 } }]], () => st.matchOutlines([sq(0)] as any, [sq(50)] as any, [{ id: 'h', from: { x: 10, y: 10 }, to: { x: 50, y: 0 } }, { id: 'i', from: { x: 0, y: 0 }, to: { x: 60, y: 10 } }]));
  for (let k = 0; k < 20; k++) {
    const pts = Array.from({ length: 1 + (k % 6) }, () => ({ x: num(0, 100), y: num(0, 100), p: num(0, 1) }));
    for (const n of [1, 2, 3, 7, 12]) add('resampleStroke', [pts, n], () => st.resampleStroke(pts as any, n));
  }
  add('resampleStroke', [[], 5], () => st.resampleStroke([], 5));
  const dm = docNamed('morph');
  const morphDrawings = Object.values(dm.drawings).filter((d: any) => d.kind === 'vector') as any[];
  for (let i = 0; i + 1 < morphDrawings.length; i++) {
    const a = morphDrawings[i];
    const b = morphDrawings[i + 1];
    add('morphNotes', [a, b], () => st.morphNotes(a, b));
    for (const p of [{ x: 20, y: 20 }, { x: 70, y: 40 }, { x: 0, y: 0 }]) add('snapHint', [a, p], () => st.snapHint(a, p));
    const tw = { ease: 'linear', kind: 'shape' } as any;
    for (const hints of [[], [{ id: 'h1', from: { x: 10, y: 10 }, to: { x: 20, y: 20 } }, { id: 'h2', from: { x: 50, y: 40 }, to: { x: 40, y: 70 } }]]) for (const t of [0, 0.25, 0.5, 0.75, 1, 1.2, -0.2]) {
      add('morphShapes', [a, b, t, hints], () => st.morphShapes(a, b, t, hints, (x, y, tt) => sym.tweenInstance(x, y, tw, tt), (x, y, tt) => sym.tweenTransform(x, y, tw, tt)));
      add('morphShapes', [b, a, t, hints], () => st.morphShapes(b, a, t, hints, (x, y, tt) => sym.tweenInstance(x, y, tw, tt), (x, y, tt) => sym.tweenTransform(x, y, tw, tt)));
    }
  }
  for (const i of [0, 1, 25, 26, 27, 51]) add('hintLetter', [i], () => st.hintLetter(i));
  for (let k = 0; k < 12; k++) {
    const order = Array.from({ length: 3 + (k % 4) }, (_, i) => `h${i}`);
    const ring = order.map((id, i) => ({ a: { x: i, y: 0 }, b: { x: i, y: 0 }, c: { x: i, y: 0 }, d: { x: i, y: 0 }, ...(rnd() < 0.9 ? { hint: id } : {}) }));
    const shuffled = [...ring].sort(() => rnd() - 0.5);
    add('keepUncrossed', [order, shuffled], () => st.keepUncrossed(order, shuffled as any));
  }

  // ---- trims
  const trimShapes: any[] = [
    { id: 's1', type: 'stroke', trim: { start: 0, end: 50, offset: 0 }, origin: 'o1' },
    { id: 's2', type: 'stroke' },
    { id: 'p1', type: 'path', stroke: { color: '#000', width: 2, trim: { start: 10, end: 90, offset: 5, order: 'inOrder' } } },
    { id: 'p2', type: 'path', stroke: null },
    { id: 'p3', type: 'path', stroke: { color: '#000', width: 2 } },
    { id: 'f1', type: 'fill' },
    { id: 'i1', type: 'instance' },
  ];
  for (const s of trimShapes) {
    add('trimOf', [s], () => tt.trimOf(s));
    add('canTrim', [s], () => tt.canTrim(s));
    add('shapeLine', [s], () => tt.shapeLine(s));
    for (const trim of [undefined, { start: 0, end: 100, offset: 0 }, { start: 20, end: 60, offset: 3 }, { start: 10, end: 90, offset: 5, order: 'inOrder' }]) add('withTrim', [s, trim ?? null], () => tt.withTrim(s, trim as any));
  }
  const td = docNamed('trim');
  const trimDrawings = Object.values(td.drawings).filter((d: any) => d.kind === 'vector') as any[];
  for (const d of trimDrawings) add('hasTrim', [d], () => tt.hasTrim(d));
  for (const a of trimDrawings) for (const b of trimDrawings) for (const t of [0, 0.3, 0.5, 1]) add('trimmedBetween', [a, b, t], () => tt.trimmedBetween(a, b, t));

  // ---- shape geometry
  const dr = docNamed('repeats');
  const kd = docNamed('kitchen-sink');
  const geomShapes: { doc: string; shape: any }[] = [];
  const allShapes = (name: string) => Object.values(docNamed(name).drawings).flatMap((d: any) => (d.kind === 'vector' ? d.shapes : []));
  for (const name of ['repeats', 'kitchen-sink', 'morph', 'tips', 'kinds', 'nested']) for (const s of allShapes(name)) geomShapes.push({ doc: name, shape: s });
  const tf = (x: number, y: number) => [1, 0, 0, 1, x, y];
  const tms = [tf(5, -3), [2, 0, 0, 2, 0, 0], [0, 1, -1, 0, 10, 10], [1, 0.3, 0.2, 1, 0, 0], [-1, 0, 0, 1, 100, 0], [0.5, 0, 0, 0.5, 3, 4]];
  geomShapes.forEach(({ doc, shape }, k) => {
    add('shapeBounds', [shape], () => shapeBounds(shape), doc);
    add('transformShape', [shape, tms[k % tms.length]], () => transformShape(shape, tms[k % tms.length] as any), doc);
    add('transformShape', [shape, tms[(k + 3) % tms.length]], () => transformShape(shape, tms[(k + 3) % tms.length] as any), doc);
    add('carryRepeat', [shape, tms[k % tms.length]], () => carryRepeat(shape, tms[k % tms.length] as any), doc);
    add('shapeCentre', [shape], () => shapeCentre(shape), doc);
  });
  add('shapesBounds', [allShapes('repeats')], () => shapesBounds(allShapes('repeats') as Shape[]), 'repeats');
  add('shapesBounds', [[]], () => shapesBounds([]), 'repeats');
  for (const sp of [...sps, ...rnds(0, true, 0).points.length ? [] : []]) add('flattenSubPath', [sp], () => flattenSubPath(sp as any));
  for (const name of ['nested', 'repeats', 'kitchen-sink', 'tweens', 'kinds'])
    for (const id of Object.keys(docNamed(name).symbols ?? {}).concat(['missing'])) {
      add('symbolBounds', [id], () => symbolBounds(docNamed(name), id), name);
      add('instanceBounds', [{ id: 'x', type: 'instance', symbolId: id, transform: { x: 30, y: 40, scaleX: 1.5, scaleY: 0.5, rotation: 25, skew: 5 }, opacity: 1, play: 'loop', firstFrame: 0 }], () => instanceBounds({ id: 'x', type: 'instance', symbolId: id, transform: { x: 30, y: 40, scaleX: 1.5, scaleY: 0.5, rotation: 25, skew: 5 }, opacity: 1, play: 'loop', firstFrame: 0 } as any, docNamed(name)), name);
    }

  // ---- repeats
  const repDrawings = Object.values(dr.drawings).filter((d: any) => d.kind === 'vector') as any[];
  for (const d of repDrawings) {
    add('withRepeats', [d], () => (rep.withRepeats(d) === d ? 'same' : rep.withRepeats(d)), 'repeats');
    add('drawingRepeats', [d], () => rep.drawingRepeats(d), 'repeats');
    for (const s of d.shapes) {
      add('repeatCopies', [s, d.shapes], () => rep.repeatCopies(s, d.shapes), 'repeats');
      add('repeatCopies', [s], () => rep.repeatCopies(s), 'repeats');
      add('canRepeat', [s], () => rep.canRepeat(s));
    }
  }
  add('drawingRepeats', [null], () => rep.drawingRepeats(undefined));
  {
    const posedInst = sym.poseInstance(dr, dr.symbols!.sq ? ({ id: 'pi', type: 'instance', symbolId: 'sq', transform: { x: 50, y: 60, scaleX: 1, scaleY: 1, rotation: 20, skew: 0 }, opacity: 1, play: 'loop', firstFrame: 1 } as any) : (null as any), 1);
    for (const m of tms) add('moveForRepeat', [posedInst, m], () => moveForRepeat(posedInst, m as any), 'repeats');
    const orig = { id: 'a', type: 'fill', origin: 'o', group: 'g', repeat: { kind: 'grid', cols: 2, rows: 2, dx: 1, dy: 1 }, color: '#000' };
    add('copyAs', [orig, 'zz'], () => copyAs(orig as any, 'zz'));
  }

  // ---- tips and offsets
  const tipDoc = docNamed('tips');
  const tipDrawing = Object.values(tipDoc.drawings).find((d: any) => d.kind === 'vector') as any;
  add('withTips', [tipDrawing], () => (withTips(tipDrawing) === tipDrawing ? 'same' : withTips(tipDrawing)));
  const keptLine: any = { id: 'q', kind: 'vector', shapes: [tipDrawing.shapes[9]] };
  add('withTips', [keptLine], () => (withTips(keptLine) === keptLine ? 'same' : withTips(keptLine)));
  for (const s of tipDrawing.shapes) add('strokeParts', [s], () => (s.type === 'stroke' ? strokeParts(s) : null));
  const od = docNamed('offsets');
  const someDrawing = Object.values(od.drawings)[0] as any;
  for (const o of [{ x: 5, y: -3 }, { x: 0, y: 0 }, undefined, { x: 2.5, y: 1e-3 }, { x: NaN as any, y: 1 }]) for (const ps of [1, 4]) for (const d of [someDrawing, { id: 'tm', kind: 'tilemap', columns: 1, rows: 1, cells: [] }, { id: 'ck', kind: 'camera', view: { x: 0, y: 0, zoom: 1, rotation: 0 } }]) add('offsetDrawing', [d, o ?? null, ps], () => off.offsetDrawing(d as any, o as any, ps));

  // ---- editing in place, shared layers
  {
    const base = docNamed('nested');
    const doc = JSON.parse(JSON.stringify(plain(base))) as any;
    const steps: any[] = [];
    const snap = (what: string) => steps.push({ what, doc: plain(doc), root: plain(sym.rootDoc(JSON.parse(JSON.stringify(doc)))), matrix: sym.editingMatrix(doc), contents: Object.fromEntries(Object.keys(doc.symbols).map((s) => [s, sym.symbolContent(doc, s) ? { length: sym.symbolContent(doc, s)!.length, layers: sym.symbolContent(doc, s)!.layers.map((l: any) => l.id) } : null])), lists: sym.allLayerLists(doc).map((l) => l.map((x: any) => x.id)), unused: undefined });
    snap('start');
    const ok1 = sym.enterSymbol(doc, 'a', { frame: 3, activeLayerId: null, matrix: [1, 0, 0, 1, 10, 20], instanceId: 'x' } as any);
    steps.push({ what: `enter a ${ok1}` });
    snap('in a');
    const ok2 = sym.enterSymbol(doc, 'b', { frame: 1, activeLayerId: 'q', matrix: [2, 0, 0, 2, 5, 5] } as any);
    steps.push({ what: `enter b ${ok2}` });
    snap('in b');
    const ok3 = sym.enterSymbol(doc, 'b', { frame: 1, activeLayerId: null, matrix: [1, 0, 0, 1, 0, 0] } as any);
    steps.push({ what: `enter b again ${ok3}` });
    const ok4 = sym.enterSymbol(doc, 'nope', { frame: 1, activeLayerId: null, matrix: [1, 0, 0, 1, 0, 0] } as any);
    steps.push({ what: `enter nope ${ok4}` });
    steps.push({ what: 'scene', scene: plain(sym.sceneOf(doc, 9)), uses: [...sym.symbolUsage(doc).entries()] });
    // pose while open
    setGeometryDoc(() => doc);
    steps.push({ what: 'poses while open', poses: doc.layers.map((l: any) => [0, 2, 5].map((f) => plain(sym.poseAt(doc, l, f)))), stage: doc.editing[0].layers.map((l: any) => [0, 6].map((f) => plain(sym.poseAt(doc, l, f)))) });
    const deleted = sym.deleteUnusedSymbols(doc);
    steps.push({ what: `delete unused ${deleted}`, symbols: Object.keys(doc.symbols) });
    sym.exitSymbol(doc);
    snap('out of b');
    sym.exitSymbol(doc);
    snap('out of a');
    steps.push({ what: `exit again ${sym.exitSymbol(doc) === undefined}` });
    const deleted2 = sym.deleteUnusedSymbols(doc);
    steps.push({ what: `delete unused 2 ${deleted2}`, symbols: Object.keys(doc.symbols) });
    const deleted3 = sym.deleteUnusedSymbols(doc, 'd3');
    steps.push({ what: `delete one ${deleted3}`, symbols: Object.keys(doc.symbols) });
    cases.push({ fn: 'editing', a: [], doc: 'nested', out: plain(steps) });
    setGeometryDoc(() => base);
  }
  {
    // A closed artboard with shared layers.
    const base = JSON.parse(JSON.stringify(plain(docNamed('tweens')))) as any;
    const second = { id: 'ab2', name: 'two', content: { cels: { [base.layers[0].id]: base.layers[0].cels.slice(0, 2), [base.layers[1].id]: [] } } };
    const third = { id: 'ab3', name: 'three', content: { layers: [base.layers[2]], drawings: {} } };
    base.artboards = [{ id: 'ab1', name: 'one' }, second, third];
    cases.push({
      fn: 'artboards',
      a: [],
      doc: undefined,
      docValue: base,
      out: plain({
        lists: sym.allLayerLists(base).map((l) => l.map((x: any) => [x.id, x.cels.length])),
        boards: base.artboards.map((a: any) => sym.boardLayers(base, a).map((x: any) => [x.id, x.cels.length])),
        cels: shared.celsOfStack(base.layers),
        withCels: plain(shared.layersWithCels(base.layers, second.content.cels)).map((x: any) => [x.id, x.cels.length]),
        look: shared.stackLook(base.layers),
      }),
    });
  }

  // ---- slice
  {
    const scripts: any[] = [
      { clock: [100, 105, 120, 130, 140], ops: ['sliced:10', 'may', 'may', 'may', 'end'] },
      { clock: [0, 50, 51, 52, 60], ops: ['sliced:5', 'may', 'may', 'may', 'may', 'end'] },
      { clock: [1000, 1001, 1002, 1003, 1004, 1005, 1006, 1007, 1008, 1009, 1010], ops: ['progressive:3:0', 'unit', 'unit', 'end_unit', 'end_unit', 'unit', 'end_unit', 'unit', 'end_unit', 'unit', 'endp'] },
      { clock: [10, 11, 12, 13, 14, 15, 16, 17, 18], ops: ['progressive:50:2', 'unit', 'unit', 'unit', 'end_unit', 'unit', 'end_unit', 'endp'] },
      { clock: [0, 10, 20, 30, 40, 50], ops: ['progressive:15:0', 'unit', 'unit', 'unit', 'end_unit', 'unit', 'end_unit', 'unit', 'endp'] },
      { clock: [5, 6], ops: ['may', 'unit', 'slicing', 'sliced:1', 'slicing', 'end', 'slicing'] },
    ];
    for (const sc of scripts) {
      let ci = 0;
      const spy = vi.spyOn(performance, 'now').mockImplementation(() => sc.clock[Math.min(ci++, sc.clock.length - 1)]);
      const log: any[] = [];
      let i = 0;
      const exec = (until: string | null): void => {
        while (i < sc.ops.length) {
          const op: string = sc.ops[i++];
          if (op === until) return;
          if (op.startsWith('sliced:')) {
            const done = runSliced(Number(op.split(':')[1]), () => exec('end'));
            log.push(['sliced', done]);
          } else if (op.startsWith('progressive:')) {
            const [, ms, from] = op.split(':');
            const r = runProgressive(Number(ms), Number(from), () => exec('endp'));
            log.push(['progressive', r]);
          } else if (op === 'may') log.push(['may', mayBuild()]);
          else if (op === 'unit') log.push(['unit', unitBegin()]);
          else if (op === 'end_unit') {
            unitEnd();
            log.push(['end_unit']);
          } else if (op === 'slicing') log.push(['slicing', slicing()]);
        }
      };
      exec(null);
      spy.mockRestore();
      cases.push({ fn: 'slice', a: [sc], out: plain({ log, calls: ci }) });
    }
  }

  // ---- toFixed (the pose names an in-between by its progress to five places; a half goes up, not to even)
  for (const x of [0, -0, 0.5, 1 / 64, 3 / 64, 5 / 64, 63 / 64, 0.015625, 0.000005, 0.000015, 1e-7, -1e-7, 0.1 + 0.2, 1 / 3, 2 / 3, 0.999995, 0.9999949, 1, 1.5, 2.675, -0.5, -1 / 64, 123456.789012345, 0.30000000000000004, 1e-10, 99999.999995, 0.0000049999999999]) {
    for (const digits of [0, 1, 3, 5, 6]) add('toFixed', [x, digits], () => (x as number).toFixed(digits));
  }
  for (let k = 0; k < 200; k++) { const x = rnd() * 3 - 1; add('toFixed', [x, 5], () => x.toFixed(5)); const y = Math.round(rnd() * 640) / 64; add('toFixed', [y, 5], () => y.toFixed(5)); }

  // ---- doc.ts bits
  for (const d of docs.slice(0, 40)) add('tileOrigin', [d.doc.tileset ?? null, 1], () => tileOrigin(d.doc, 1));
  add('tileOrigin', [{ tileWidth: 8, tileHeight: 12, gridX: 3, gridY: 0 }, 3], () => tileOrigin({ tileset: { tileWidth: 8, tileHeight: 12, gridX: 3, gridY: 0 } } as any, 3));
  add('tileOrigin', [{ tileWidth: 8, tileHeight: 12, gridX: 0, gridY: 5 }, 2], () => tileOrigin({ tileset: { tileWidth: 8, tileHeight: 12, gridX: 0, gridY: 5 } } as any, 2));
  add('tileOrigin', [{ tileWidth: 8, tileHeight: 12 }, 1], () => tileOrigin({ tileset: { tileWidth: 8, tileHeight: 12 } } as any));
  add('tileOrigin', [null, 1], () => tileOrigin({} as any));

  return { cases, docs: Object.fromEntries(docs.map((d) => [d.name, plain(d.doc)])) };
}

void docEditing;
void randomBrush;
void randomTip;
void strokeOf;
void TIP_KINDS;
void wander;
