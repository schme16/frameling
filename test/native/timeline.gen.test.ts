/**
 * Reference files for native/crates/fl-app (src/app/timeline): today's timeline maths run over the kitchen sink, the test
 * documents and the templates, written to native/goldens/timeline/.
 *
 * - docs.json.gz: the extra documents made here (pairs, shared drawings, effect keys, a cut tween, bones) so the Rust side reads
 *   exactly what the TypeScript did. The other documents are the pose goldens' (native/goldens/pose/doc-<name>.json.gz).
 * - rows.json.gz: the timeline's rows, with folders open and shut, and pairs folded.
 * - layout.json.gz: the row layout for both looks, with layers opened up, and the lookups on it (row at a y, the rows to draw).
 * - tracks.json.gz: every layer's property rows (keys, spans, words) and the key references.
 * - pure.json.gz: geometry, zoom, header folding, fit height, play range ends, chip boxes, solo, blanks, slots.
 * - shared.json.gz: the drawings shown in more than one place.
 * - effects.json: the effect kinds' names, which the track words use (embedded in the app).
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/timeline.gen.test.ts
 */
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { gunzipSync, gzipSync } from 'node:zlib';
import { join } from 'node:path';
import { describe, it } from 'vitest';
import type { Doc, Layer } from '../../src/core/format';
import { newDoc, newPixelDrawing, newPixelLayer } from '../../src/core/doc';
import { tweenEase } from '../../src/core/ease';
import { EFFECTS } from '../../src/effects/model';
import { collapsedFolders, foldPairs, rowOfLayer, timelineRows, toggleFolderCollapsed } from '../../src/effects/rows';
import { sharedDrawings, sharedWords } from '../../src/core/sharedDrawings';
import * as geo from '../../src/timeline/geometry';
import * as lay from '../../src/timeline/layout';
import * as trk from '../../src/timeline/tracks';
import * as hf from '../../src/timeline/headerFold';
import * as st from '../../src/timeline/state';
import * as rg from '../../src/timeline/range';
import * as mt from '../../src/timeline/matters';
import * as cl from '../../src/timeline/clipLayout';
import * as le from '../../src/timeline/layerExtras';
import * as sl from '../../src/timeline/slots';
import { fittedSize } from '../../src/timeline/fitHeight';
import { resetStore } from '../../src/core/store';
import { cel, fillShape, inst, lineShape, pathShape, resetIds, vdraw, vlayer } from './poseCases';
import { seeded } from './geomShared';

const run = process.env.NATIVE_GOLDENS === '1';
const ROOT = join(__dirname, '../..');
const POSE = join(ROOT, 'native/goldens/pose');
const OUT = join(ROOT, 'native/goldens/timeline');

/** Writes a gzipped JSON file (numbers JSON cannot hold become strings). */
function write(name: string, body: unknown): void {
  mkdirSync(OUT, { recursive: true });
  const text = JSON.stringify(body, (_k, x) => (typeof x === 'number' && !Number.isFinite(x) ? String(x) : x));
  writeFileSync(join(OUT, `${name}.json.gz`), gzipSync(text + '\n', { level: 9 }));
}

const poseDoc = (name: string): Doc => JSON.parse(gunzipSync(readFileSync(join(POSE, `doc-${name}.json.gz`))).toString()).doc;
const pick = <T,>(rnd: () => number, list: readonly T[]): T => list[Math.floor(rnd() * list.length)];
const between = (rnd: () => number, a: number, b: number) => a + rnd() * (b - a);

/** The documents the pose goldens hold that matter here, then the ones made below. */
const POSE_DOCS = ['kitchen-sink', 'tweens', 'nested', 'deep', 'camera', 'morph', 'trim', 'offsets', 'kinds', 'fixture-pan-fill-gap', 'template-puppet', 'template-walk-cycle', 'template-hero-sprites', 'template-explosion-fx', 'template-sparkle-fx', 'template-bouncing-ball', 'template-camera-parallax', 'template-lip-sync'];

/** A document with pairs, folders in folders, shared drawings, effect keys, a cut tween and bones. */
function extrasDoc(): Doc {
  resetIds();
  const doc = newDoc({ name: 'extras', width: 200, height: 120, fps: 12, length: 40 });
  doc.layers = [];
  doc.drawings = {};
  const a = vdraw(doc, [fillShape(0, 0, 10, 10)]);
  const b = vdraw(doc, [fillShape(5, 5, 10, 10)]);
  // A pair: a pixel layer and a vector layer sitting side by side, and one split apart from its other half.
  const pairV = vlayer('Ink (vectors)', [cel(0, 10, a.id), cel(10, 10, b.id)], { pair: 'lp1' });
  const pairP = { ...newPixelLayer('Ink (pixels)', 4), id: 'lp1', cels: [] as any[], pair: pairV.id } as Layer;
  const px = newPixelDrawing(4, 4);
  doc.drawings[px.id] = px;
  pairP.cels.push(cel(0, 20, px.id));
  doc.layers.push(pairP, pairV);
  const lonely = vlayer('Loner (vectors)', [cel(0, 5, a.id)], { pair: 'gone' });
  doc.layers.push(lonely);
  // Folders in folders, with a layer in each, and one layer beside them on the stage.
  doc.folders = {
    fa: { id: 'fa', name: 'Outer', visible: true, opacity: 1 },
    fb: { id: 'fb', name: 'Inner', visible: true, opacity: 1, parent: 'fa' },
    fc: { id: 'fc', name: 'Other', visible: false, opacity: 1 },
  } as any;
  doc.layers.push(vlayer('In outer', [cel(0, 8, a.id)], { folder: 'fa', label: 'red' }));
  doc.layers.push(vlayer('In inner', [cel(0, 8, b.id), cel(8, 8, a.id)], { folder: 'fb', label: 'purple' }));
  doc.layers.push(vlayer('In inner too', [cel(0, 4, b.id)], { folder: 'fb' }));
  doc.layers.push(vlayer('In other', [cel(0, 4, b.id)], { folder: 'fc' }));
  doc.layers.push(vlayer('Stage', [cel(2, 4, a.id)], { locked: true }));
  // A symbol key slid along two keys, with a tween cut in two: the middle key sits on the curve for one row, off it for the other.
  const sq = vdraw(doc, [fillShape(0, 0, 4, 4)]);
  doc.symbols = { s1: { id: 's1', name: 'S', layers: [vlayer('sl', [cel(0, 6, sq.id), cel(6, 3, a.id)])], length: 9, origin: { x: 0, y: 0 } } } as any;
  const ease = 'easeInOut';
  const e = tweenEase({ ease, slice: [0, 1] } as any, 0.5);
  const at = (x0: number, x1: number) => x0 + (x1 - x0) * e;
  const start = vdraw(doc, [inst('s1', 10, 20)]);
  const mid = vdraw(doc, [inst('s1', at(10, 90), at(20, 60), { t: { rotation: at(0, 90), scaleX: 1.5 }, opacity: 0.2 })]);
  const end = vdraw(doc, [inst('s1', 90, 60, { t: { rotation: 90 } })]);
  doc.layers.push(vlayer('Cut tween', [cel(0, 4, start.id, { tween: { ease, slice: [0, 0.5] } }), cel(4, 4, mid.id, { tween: { ease, slice: [0.5, 1] } }), cel(8, 4, end.id)]));
  const mid2 = vdraw(doc, [inst('s1', 40, 50)]);
  doc.layers.push(vlayer('Cut tween moved', [cel(0, 4, start.id, { tween: { ease, slice: [0, 0.5] } }), cel(4, 4, mid2.id, { tween: { ease, slice: [0.5, 1] } }), cel(8, 4, end.id)]));
  // Effect keys: two of one kind (numbered), another kind, an unknown setting name, an effect with no keys.
  doc.layers.push(vlayer('Effects', [cel(0, 20, a.id)], {
    effects: [
      { id: 'fx1', kind: 'blur', on: true, values: { radius: 4 }, keys: [{ frame: 0, values: { radius: 2 } }, { frame: 10, values: { radius: 8.25 } }, { frame: 22, values: { radius: 0 } }] },
      { id: 'fx2', kind: 'blur', on: true, values: { radius: 1 }, keys: [{ frame: 3, values: { radius: 1 } }, { frame: 7, values: { radius: 3 } }] },
      { id: 'fx3', kind: 'glow', on: true, values: {}, keys: [{ frame: 5, values: { nothing: 1, radius: 2, amount: 0.5, extra: 9 } }] },
      { id: 'fx4', kind: 'blur', on: true, values: { radius: 1 } },
    ],
  } as any));
  // A bone layer: poses on three keys.
  const rig = { bones: [{ id: 'b1', name: 'Arm', x: 0, y: 0, length: 10, angle: 0 }, { id: 'b2', name: 'Hand', parent: 'b1', x: 10, y: 0, length: 5, angle: 0 }] };
  const p0 = vdraw(doc, [lineShape([[0, 0], [10, 10]])], { pose: { b1: { r: 0 } } });
  const p1 = vdraw(doc, [lineShape([[0, 0], [10, 10]])], { pose: { b1: { r: 30, x: 2, y: 3, s: 1.5 }, b2: { r: 10 } } });
  const p2 = vdraw(doc, [lineShape([[0, 0], [10, 10]])], { pose: { b1: { r: 30, x: 2, y: 3, s: 1.5 } } });
  doc.layers.push(vlayer('Bones', [cel(0, 4, p0.id, { tween: { ease: 'linear' } }), cel(4, 4, p1.id), cel(8, 4, p2.id)], { rig } as any));
  // A path outline with a trim that changes.
  const t0 = vdraw(doc, [pathShape(0, 0, 20, 20, null, { color: '#000000', width: 2, trim: { start: 0, end: 50, offset: 0 } })]);
  const t1 = vdraw(doc, [pathShape(0, 0, 20, 20, null, { color: '#000000', width: 2, trim: { start: 10, end: 100, offset: 20 } })]);
  doc.layers.push(vlayer('Trimmed', [cel(0, 6, t0.id, { tween: { ease: 'easeOut' } }), cel(6, 6, t1.id)]));
  // The same drawing on two layers and twice in one, and one in a symbol and on a board.
  doc.layers.push(vlayer('Shared again', [cel(0, 3, a.id), cel(10, 3, a.id), cel(20, 3, b.id)]));
  doc.artboards = [
    { id: 'ab1', name: 'Walk', width: 200, height: 120, content: { layers: [vlayer('Board layer', [cel(0, 4, b.id)])], cels: { l9: [cel(0, 2, a.id)] } } },
    { id: 'ab2', name: 'Run', width: 200, height: 120, variationOf: 'ab1', content: { layers: [vlayer('Variation layer', [cel(0, 4, b.id)])] } },
  ] as any;
  doc.inOut = { start: 4, end: 20 };
  return doc;
}

/** A tiny document with a few drawings of each kind, for the "has anything in it" questions. */
function blankCases(): any[] {
  const out: any[] = [];
  const px = (bytes: number[], ext?: unknown) => ({ id: 'p', kind: 'pixel', width: 2, height: 2, pixels: bytes, ...(ext ? { ext } : {}) });
  out.push({ d: null, out: mt.drawingIsBlank(undefined) });
  const list: any[] = [
    { id: 'v0', kind: 'vector', shapes: [] },
    { id: 'v1', kind: 'vector', shapes: [{ id: 's', type: 'fill', paths: [] }] },
    { id: 'v2', kind: 'vector', shapes: [], pose: { b: { r: 3 } } },
    { id: 'v3', kind: 'vector', shapes: [], kept: [] },
    { id: 'v4', kind: 'vector', shapes: [], kept: [{ id: 'k' }] },
    { id: 'c1', kind: 'camera', view: { x: 0, y: 0, zoom: 1, rotation: 0 } },
    px([0, 0, 0, 0, 255, 0, 0, 0, 1, 2, 3, 0, 9, 9, 9, 0]),
    px([0, 0, 0, 0, 255, 0, 0, 0, 1, 2, 3, 0, 9, 9, 9, 7]),
    px([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], { x: 1 }),
    px([0, 0, 0, 0]),
    { id: 't0', kind: 'tiles', cells: [0, 0, 0, 0] },
    { id: 't1', kind: 'tiles', cells: [0, 0, 5, 0] },
    { id: 't2', kind: 'tiles', cells: [0, 0, 0, 0], ext: { x: 1 } },
  ];
  for (const d of list) {
    const clone = JSON.parse(JSON.stringify(d));
    const real = d.kind === 'pixel' ? { ...d, pixels: Uint8ClampedArray.from(d.pixels) } : d.kind === 'tiles' ? { ...d, cells: Uint16Array.from(d.cells) } : d;
    out.push({ d: clone, out: mt.drawingIsBlank(real) });
  }
  return out;
}

const describeRow = (r: any) =>
  r.type === 'folder'
    ? { type: 'folder', id: r.folder.id, layerIds: r.layerIds, collapsed: r.collapsed, depth: r.depth, parent: r.parent ?? null }
    : { type: 'layer', id: r.layer.id, half: r.half?.id ?? null, inFolder: r.inFolder, depth: r.depth };

const describeLayout = (l: lay.Layout) => ({
  height: l.height,
  rows: l.rows.map((r) =>
    r.kind === 'folder'
      ? { kind: 'folder', key: r.key, y: r.y, h: r.h, id: r.row.folder.id }
      : r.kind === 'layer'
        ? { kind: 'layer', key: r.key, y: r.y, h: r.h, id: r.layer.id, half: r.half?.id ?? null, inFolder: r.inFolder, depth: r.depth, tracks: r.tracks.map((t) => t.id), open: r.open }
        : { kind: 'prop', key: r.key, y: r.y, h: r.h, id: r.layer.id, depth: r.depth, track: r.track.id, last: r.last },
  ),
});

const describeTrack = (t: trk.Track) => ({
  id: t.id,
  label: t.label,
  icon: t.icon,
  keys: t.keys.map((k) => ({ frame: k.frame, ref: k.ref, value: k.value })),
  spans: t.spans.map((s) => ({ from: s.from, to: s.to, kind: s.kind, ease: s.ease ?? null, slice: s.slice ?? null })),
});

describe.skipIf(!run)('timeline goldens', () => {
  it('writes them', () => {
    resetStore();
    const extras = extrasDoc();
    const docs: { name: string; doc: Doc }[] = [...POSE_DOCS.map((name) => ({ name, doc: poseDoc(name) })), { name: 'extras', doc: extras }];
    write('docs', { docs: [{ name: 'extras', doc: extras }] });

    // ---- rows
    const rowCases: any[] = [];
    for (const { name, doc } of docs) {
      const folders = Object.keys(doc.folders ?? {});
      const sets: string[][] = [[], folders.slice(0, 1), folders.slice(-1), folders];
      for (const shut of sets) {
        const rows = timelineRows(doc, new Set(shut));
        rowCases.push({ doc: name, shut, rows: rows.map(describeRow), folded: foldPairs(rows).map(describeRow) });
      }
      const rows = timelineRows(doc, new Set());
      rowCases.push({ doc: name, shut: [], of: doc.layers.map((l) => [l.id, rowOfLayer(rows, l.id)]).concat([['nope', rowOfLayer(rows, 'nope')], ['none', rowOfLayer(rows, null)]]) });
    }
    // The session's shut folders (toggleFolderCollapsed).
    toggleFolderCollapsed('fa');
    toggleFolderCollapsed('fx', true);
    toggleFolderCollapsed('fa');
    const shutNow = [...collapsedFolders()];
    toggleFolderCollapsed('fx', false);
    write('rows', { cases: rowCases, session: { shut: shutNow, after: [...collapsedFolders()] } });

    // ---- tracks and layout
    const trackCases: any[] = [];
    const layoutCases: any[] = [];
    const rnd = seeded(77);
    for (const { name, doc } of docs) {
      const per: any[] = [];
      for (const layer of doc.layers) {
        const tracks = trk.layerTracks(doc, layer);
        per.push({ id: layer.id, tracks: tracks.map(describeTrack), refs: trk.layerKeyRefs(layer), kinds: trk.layerRows(layer).map((r) => r.id) });
      }
      // Key frames for refs: good ones, a cel gone, an effect key off its frame.
      const refs: [string, number | null][] = [];
      for (const layer of doc.layers) {
        for (const ref of trk.layerKeyRefs(layer).slice(0, 3)) refs.push([ref, trk.keyFrame(doc, ref) ?? null]);
        for (const t of trk.layerTracks(doc, layer)) for (const k of t.keys.slice(0, 2)) refs.push([k.ref, trk.keyFrame(doc, k.ref) ?? null]);
      }
      for (const ref of ['c:nope:nope', 'p:x:y', 'e:a:b:1', 'e:a:b:x', 'zzz', 'c:a', '']) refs.push([ref, trk.keyFrame(doc, ref) ?? null]);
      trackCases.push({ doc: name, layers: per, refs });

      for (const style of ['clean', 'detailed'] as const) {
        const rows = timelineRows(doc, new Set());
        const openSets = style === 'clean' ? [[]] : [[], doc.layers.map((l) => l.id), doc.layers.filter((_, i) => i % 2 === 0).map((l) => l.id)];
        for (const open of openSets) {
          const layout = lay.buildLayout(rows, style, new Set(open), (l) => trk.layerTracks(doc, l));
          const ys: number[] = [-5, 0, 1, layout.height / 2, layout.height - 1, layout.height, layout.height + 50];
          for (let k = 0; k < 12; k++) ys.push(between(rnd, -10, layout.height + 20));
          for (const r of layout.rows.slice(0, 40)) ys.push(r.y, r.y + r.h - 0.5, r.y + r.h);
          const windows: [number, number][] = [[-50, 100], [0, 0], [100, 400], [layout.height - 20, layout.height + 300], [-1000, 5000]];
          for (let k = 0; k < 6; k++) {
            const top = between(rnd, -100, layout.height);
            windows.push([top, top + between(rnd, 0, 500)]);
          }
          layoutCases.push({
            doc: name,
            style,
            open,
            layout: describeLayout(layout),
            at: ys.map((y) => [y, lay.rowAtY(layout, y)?.key ?? null]),
            windows: windows.map(([t, b]) => [t, b, lay.rowWindow(layout, t, b)]),
            of: doc.layers.map((l) => [l.id, lay.rowOfLayerIn(layout, l.id)?.key ?? null]).concat([['nope', lay.rowOfLayerIn(layout, 'nope')?.key ?? null]]),
          });
        }
      }
    }
    write('tracks', { cases: trackCases });
    write('layout', { cases: layoutCases });

    // ---- shared drawings
    const sharedCases = docs.map(({ name, doc }) => {
      const m = sharedDrawings(doc);
      const entries = [...m.entries()].sort((a, b) => (a[0] < b[0] ? -1 : 1));
      return { doc: name, shared: entries.map(([id, u]) => [id, u, sharedWords(u)]) };
    });
    const editing = { ...extras, editing: [{ id: "x" }] } as unknown as Doc;
    sharedCases.push({ doc: 'extras-editing', shared: [...sharedDrawings(editing).entries()].map(([id, u]) => [id, u, sharedWords(u)]) as any });
    const words = [{ total: 2, here: 2, boards: [], symbols: 0 }, { total: 3, here: 1, boards: ['A'], symbols: 1 }, { total: 4, here: 0, boards: ['A', 'B'], symbols: 2 }, { total: 5, here: 1, boards: ['A', 'B', 'C'], symbols: 0 }];
    write('shared', { cases: sharedCases, words: words.map((u) => [u, sharedWords(u)]).concat([[null, sharedWords(undefined)]] as any) });

    // ---- effects table (embedded in the app)
    writeFileSync(join(OUT, 'effects.json'), JSON.stringify(Object.fromEntries(EFFECTS.map((e) => [e.kind, { label: e.label, params: Object.fromEntries(e.params.map((p) => [p.key, p.label])) }])), null, 1) + '\n');

    // ---- the pure functions
    const pure: any[] = [];
    const add = (fn: string, args: unknown, out: unknown) => pure.push({ fn, args, out });
    const r2 = seeded(5);
    const cws = [0.2, 0.5, 0.7, 1, 1.2, 2, 3, 5, 6.9, 7, 9.9, 10, 17.9, 18, 22, 30, 64];
    for (const cw of cws) {
      add('labelStep', { cw }, geo.labelStep(cw));
      add('celGap', { cw }, geo.celGap(cw));
      for (const x of [-30, 0, 0.5, 21.9, 22, 100, 1234.5]) for (const max of [Infinity, 0, 10, 99]) add('frameAtX', { x, cw, max }, geo.frameAtX(x, cw, max));
      for (const sl of [0, 5, 100, 1000.5]) for (const w of [0, 300, 1000]) add('visibleFrames', { scrollLeft: sl, viewWidth: w, cw }, geo.visibleFrames(sl, w, cw));
      add('visibleFramesSpare', { scrollLeft: 50, viewWidth: 400, cw, spare: 0 }, geo.visibleFrames(50, 400, cw, 0));
      for (const nw of [cw * 1.1, cw * 0.7, 0.1, 1, 22, 3.3, 64]) for (const a of [0, 40, 333.3]) add('zoomScroll', { scrollLeft: a, anchorX: 120, oldCw: cw, newCw: nw }, geo.zoomScroll(a, 120, cw, nw));
    }
    for (const f of [0, 1, 11, 12, 100, 23.5, 7.007, 1e6]) for (const fps of [1, 12, 24, 30, 60, 8, 0.5]) add('seconds', { frame: f, fps }, geo.seconds(f, fps));
    for (const f of [0, 4, 23]) for (const len of [1, 24, 100]) add('frameText', { frame: f, length: len }, geo.frameText(f, len));
    for (const n of [0, 1, 2, 5, 300]) add('celParts', { length: n }, geo.celParts(n));
    for (const n of [0, 1, 2, 3, 4, 5, 6, 12, 1.5, -1, 100]) add('holdWords', { frames: n }, geo.holdWords(n));
    for (const o of [{ x: 0, y: 0 }, { x: 3, y: 0 }, { x: -2, y: 0 }, { x: 0, y: 5 }, { x: 0, y: -1 }, { x: 3, y: 2 }, { x: -3, y: -2 }, { x: 1.5, y: 0 }]) add('movedWords', { o }, geo.movedWords(o));
    for (const cw of [3, 10, 22, 40]) for (const c of [{ start: 0, length: 1 }, { start: 3, length: 4 }, { start: 10, length: 1 }]) for (const next of [undefined, 3, 5, 6, 12, 40]) add('celLabelBox', { cel: c, next: next ?? null, cw }, geo.celLabelBox(c, next, cw));
    // thinCels over random runs at several zooms
    for (let k = 0; k < 40; k++) {
      const cels: { start: number; length: number }[] = [];
      let at = 0;
      for (let i = 0; i < 1 + Math.floor(r2() * 30); i++) {
        at += pick(r2, [0, 0, 0, 1, 2, 9]);
        const length = pick(r2, [1, 1, 1, 2, 3, 8, 30]);
        cels.push({ start: at, length });
        at += length;
      }
      const cw = pick(r2, [0.2, 0.5, 1, 1.5, 2, 3, 4, 6, 12, 22]);
      add('thinCels', { cels, cw }, geo.thinCels(cels, cw).map((p) => ({ idx: cels.indexOf(p.cel), left: p.left, right: p.right, count: p.count, dense: p.dense })));
    }
    // state
    for (let k = 0; k < 80; k++) {
      const v = k < 8 ? [0, 1, -3, 0.2, 64, 100, 22, 0.001][k] : between(r2, 0, 70);
      add('cwToSlider', { cw: v }, st.cwToSlider(v));
      st.setTl({ cw: v });
      add('setCw', { cw: v }, st.tl().cw);
    }
    for (const v of [0, 0.2, 0.37, 0.5, 0.75, 1, -1, 2, 0.25, 0.999]) add('sliderToCw', { v }, st.sliderToCw(v));
    st.resetTl();
    add('defaults', {}, { cw: st.DEFAULT_CW, min: st.MIN_CW, max: st.MAX_CW });
    // header folding
    add('droppedAt', {}, [-1, 0, 1, 2, 3, 4, 5, 9].map((l) => [l, hf.droppedAt(l)]));
    add('foldedAt', {}, [-1, 0, 1, 2, 7, 8, 9, 12].map((l) => [l, hf.foldedAt(l)]));
    add('foldedAtLevel', {}, [-1, 0, 3, 4, 5, 8, 12, 99].map((l) => [l, hf.foldedAtLevel(l)]));
    add('levels', {}, { levels: hf.LEVELS, slack: hf.foldSlack, steps: hf.FOLD_STEPS, words: hf.WORD_STEPS });
    for (let k = 0; k < 400; k++) {
      const max = hf.LEVELS;
      let w = between(r2, 600, 1400);
      const widths: number[] = [];
      for (let l = 0; l <= max; l++) {
        widths.push(w);
        w -= between(r2, 0, 90);
      }
      const current = Math.floor(r2() * (max + 1));
      const available = between(r2, 300, 1500);
      const probeDown = r2() < 0.5;
      add('chooseFold', { current, max, widths, available, slack: hf.foldSlack, probeDown }, hf.chooseFold(current, max, (l) => widths[Math.min(l, widths.length - 1)], available, hf.foldSlack, probeDown));
    }
    for (const on of [0, 1, 2, 5]) add('switchLabel', { on }, hf.switchLabel(on));
    const el = { nodeType: 1 };
    const tx = { nodeType: 3 };
    for (const [added, removed, type, grew] of [[[], [], 'childList', false], [[tx], [], 'childList', false], [[el], [], 'childList', false], [[], [el], 'childList', true], [[tx], [tx], 'characterData', true], [[], [], 'attributes', true], [[tx], [tx], 'childList', true]] as const)
      add('headerChange', { records: [{ type, added: added.map((n) => n.nodeType), removed: removed.map((n) => n.nodeType) }], grew }, hf.headerChange([{ type, addedNodes: added, removedNodes: removed }], grew));
    // fit height
    for (let k = 0; k < 200; k++) {
      const current = Math.floor(between(r2, 80, 700));
      const overflow = pick(r2, [0, -5, NaN, between(r2, 0, 900), 0.4]);
      const windowH = Math.floor(between(r2, 400, 2000));
      add('fittedSize', { current, overflow, windowH }, fittedSize(current, overflow, windowH));
    }
    // play range ends
    for (const length of [1, 2, 10, 24, 100]) {
      for (const cur of [undefined, { start: 0, end: length - 1 }, { start: 2, end: 5 }, { start: 3, end: 3 }, { start: 0, end: 4 }, { start: 5, end: length - 1 }]) {
        for (const end of ['in', 'out'] as const) for (const frame of [-3, 0, 1, 4.5, 5, 9, length - 1, length, 1000]) add('withEnd', { cur: cur ?? null, length, end, frame }, rg.withEnd(cur, length, end, frame) ?? null);
      }
    }
    // chip boxes
    for (const cw of [0.2, 1, 3, 8, 12, 22, 40]) for (const c of [{ start: 0, end: 0 }, { start: 3, end: 4 }, { start: 5, end: 9 }, { start: 0, end: 30 }, { start: 2, end: 2 }]) add('chipBox', { c, cw }, cl.chipBox(c, cw));
    for (const w of [0, 10, 21.9, 22, 43.9, 44, 100]) add('chipMode', { w }, cl.chipMode(w));
    // solo
    for (const { name, doc } of docs) add('isSolo', { doc: name }, doc.layers.map((l) => le.isSolo(doc, l.id)));
    const soloDoc = { layers: [{ id: 'a', kind: 'vector', visible: true }, { id: 'b', kind: 'vector', visible: false }, { id: 'c', kind: 'camera', visible: true }] } as unknown as Doc;
    add('isSoloMade', { layers: soloDoc.layers }, soloDoc.layers.map((l) => le.isSolo(soloDoc, l.id)));
    // matters
    pure.push({ fn: 'drawingIsBlank', cases: blankCases() });
    add('frameScopeMatters', {}, [[0, mt.frameScopeMatters({ layers: [] } as unknown as Doc)], [1, mt.frameScopeMatters({ layers: [{}] } as unknown as Doc)], [2, mt.frameScopeMatters({ layers: [{}, {}] } as unknown as Doc)]]);
    for (const placed of [[0, 5], [5, 3], [2, 1]]) {
      const cels = [{ id: 'a', start: 0, length: 4, drawingId: 'd' }, { id: 'b', start: 6, length: 2, drawingId: 'd' }, { id: 'c', start: 8, length: 1, drawingId: 'd' }] as any[];
      for (const [start, length] of [[0, 1], [0, 4], [0, 7], [4, 2], [4, 3], [4, 0], [4, 2.6], [5, 1], [6, 1], [9, 5], [7, 1.4]]) add('holdLongerMatters', { cels, placed: 'a', start, length, _: placed }, mt.holdLongerMatters(cels, 'a', start, length));
    }
    // newKeyMatters needs a document, so these are small ones
    const nk = (doc: any, layerId: string, frame: number) => ({ doc, layerId, frame, out: mt.newKeyMatters(doc, layerId, frame) });
    const dv = { id: 'dv', kind: 'vector', shapes: [{ id: 's' }] };
    const de = { id: 'de', kind: 'vector', shapes: [] };
    const dc = { id: 'dc', kind: 'camera', view: {} };
    const mk = (kind: string, drawingId: string) => ({ layers: [{ id: 'l', kind, cels: [{ id: 'c', start: 2, length: 3, drawingId }] }], drawings: { dv, de, dc } });
    pure.push({
      fn: 'newKeyMatters',
      cases: [nk(mk('vector', 'dv'), 'l', 2), nk(mk('vector', 'dv'), 'l', 4), nk(mk('vector', 'dv'), 'l', 5), nk(mk('vector', 'de'), 'l', 3), nk(mk('camera', 'dc'), 'l', 3), nk(mk('vector', 'gone'), 'l', 3), nk(mk('vector', 'dv'), 'nope', 3)],
    });
    // slots: parts in order
    const part = (id: string, slot: any, order?: number, step?: string) => ({ id, slot, order, step, component: (() => null) as any });
    const parts = [part('a', 'header', 60), part('b', 'header'), part('c', 'header', 10, 'sound'), part('d', 'side', 5), part('e', 'main'), part('f', 'header', 50), part('g', 'side')];
    for (const p of parts) sl.registerTimelinePart(p);
    add('slots', { parts: parts.map((p) => ({ id: p.id, slot: p.slot, order: p.order ?? null, step: p.step ?? null })) }, (['header', 'side', 'main'] as const).map((s) => [s, sl.timelineParts(s).map((p) => p.id)]));
    write('pure', { cases: pure });
  });
});
