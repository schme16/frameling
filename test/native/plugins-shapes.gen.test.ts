/**
 * Reference runs for a plugin's own kinds of shape, ported to native/crates/fl-plugins/src/shapes.rs and held to what is written here, in
 * native/goldens/plugins/shapes.json: draw lists turned into ordinary shapes, the anchors a shape remembers (`pickRef`) and the move found from
 * them (`refit`), adding a shape, drawing it again after the person moved, scaled, turned or flipped it, finding one, which plugins a document
 * uses and which shape the selection is. Only runs with NATIVE_GOLDENS=1:
 *   NATIVE_GOLDENS=1 npx vitest run test/native/plugins-shapes.gen.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { produce } from 'immer';
import { describe, expect, it } from 'vitest';
import { celAt, newDoc, newVectorDrawing, newVectorLayer, setUidSource } from '../../src/core/doc';
import type { Doc, Shape } from '../../src/core/format';
import { multiply, transformShapes, type Matrix } from '../../src/canvas/geometry';
import { drawListToShapes, sanitizeDrawList } from '../../src/plugins/drawlist';
import { addPluginShape, findInst, pickRef, pluginsUsedBy, redrawPluginShape, refit } from '../../src/plugins/shapes';
import { pickedPluginShape } from '../../src/plugins/shapeProps';
import type { State } from '../../src/core/store';

const OUT = join(__dirname, '../../native/goldens/plugins');
const run = process.env.NATIVE_GOLDENS === '1';

const clean = (v: unknown): unknown => JSON.parse(JSON.stringify(v));
const counter = (from = 0) => {
  let n = from;
  setUidSource((p) => `${p}${++n}`);
};

const LISTS: unknown[][] = [
  [{ type: 'rect', x: 10, y: 20, w: 100, h: 60, r: 12, fill: '#ff0000', stroke: '#000000', width: 3 }],
  [{ type: 'rect', x: 100, y: 80, w: -40, h: -20, fill: '#00ff00' }],
  [{ type: 'ellipse', cx: 50, cy: 50, rx: 30, ry: 20, fill: '#0000ff', opacity: 0.5 }, { type: 'ellipse', cx: 5, cy: 5, rx: 0, ry: 4, fill: '#000000' }],
  [{ type: 'line', x1: 0, y1: 0, x2: 40, y2: 30, stroke: '#123456', width: 2, cap: 'butt', join: 'miter' }],
  [{ type: 'polygon', points: [[0, 0], [30, 0], [15, 26]], fill: '#abcdef' }, { type: 'polyline', points: [[0, 0], [10, 10], [20, 0]], stroke: '#222222' }],
  [{ type: 'path', d: [['M', 0, 0], ['L', 20, 0], ['Q', 30, 10, 20, 20], ['C', 10, 30, 0, 30, 0, 20], ['Z'], ['M', 50, 50], ['L', 60, 60]], fill: '#ffcc00', stroke: '#000000' }],
  [{ type: 'path', d: [['L', 1, 1], ['M', 5, 5]] }],
  [{ type: 'text', x: 10, y: 40, text: 'Hello', size: 24, fill: '#222222', align: 'center', font: 'Inter', weight: 700, italic: true }, { type: 'text', x: 0, y: 0, text: '   ' }, { type: 'text', x: 1, y: 2, text: 'Plain', font: 'Not A Real Font', stroke: '#101010' }],
  [{ type: 'handle', id: 'h', x: 1, y: 1 }, { type: 'rect', x: 0, y: 0, w: 5, h: 5 }],
  [],
];

function baseDoc(): Doc {
  const doc = newDoc({ name: 'Shapes', width: 640, height: 480, fps: 12, length: 4 });
  const layer = newVectorLayer('Plugin layer');
  const drawing = newVectorDrawing();
  doc.drawings[drawing.id] = drawing;
  layer.cels = [{ id: 'c1', start: 0, length: 4, drawingId: drawing.id } as never];
  doc.layers = [layer];
  doc.drawings = { [drawing.id]: drawing };
  return doc;
}

const STAR: unknown[] = [{ type: 'polygon', points: [[0, 0], [40, 0], [40, 40], [0, 40]], fill: '#ffc94a', stroke: '#000000', width: 2 }, { type: 'ellipse', cx: 20, cy: 20, rx: 8, ry: 8, fill: '#ffffff' }];
const BIGGER: unknown[] = [{ type: 'polygon', points: [[0, 0], [60, 0], [60, 60], [0, 60]], fill: '#ffc94a', stroke: '#000000', width: 2 }, { type: 'ellipse', cx: 30, cy: 30, rx: 12, ry: 12, fill: '#ffffff' }];

const MOVES: [string, Matrix][] = [
  ['none', [1, 0, 0, 1, 0, 0]],
  ['moved', [1, 0, 0, 1, 33, -12]],
  ['turned', [0.8660254037844387, 0.5, -0.5, 0.8660254037844387, 100, 20]],
  ['scaled', [2, 0, 0, 2, 5, 5]],
  ['stretched', [2, 0, 0, 0.5, 5, 5]],
  ['slanted', [1, 0, 0.5, 1, 0, 0]],
  ['flipped', [-1, 0, 0, 1, 200, 0]],
  ['squashed flat', [1, 0, 0, 0, 0, 0]],
];

const pointOf = (a: unknown) => a as { x: number; y: number };

describe.skipIf(!run)('plugin shapes', () => {
  it('writes the shapes a plugin draws, adds, draws again and finds', () => {
    mkdirSync(OUT, { recursive: true });
    const lists = LISTS.map((raw) => {
      let n = 0;
      const list = sanitizeDrawList(raw);
      const shapes = drawListToShapes(list, () => `sh${++n}`);
      return { list: clean(list), shapes: clean(shapes) };
    });
    const refs = [
      [],
      [[1, 1]],
      [[0, 0], [0, 0]],
      [[0, 0], [10, 0]],
      [[0, 0], [10, 0], [20, 0.0001]],
      [[0, 0], [10, 0], [5, 10]],
      [[3, 4], [100, 4], [50, 60], [10, 90], [70, -20]],
    ].map((pts) => {
      const anchors = pts.map(([x, y]) => ({ x, y }));
      const ref = pickRef(anchors);
      // Nothing was remembered about a shape with no anchors, and nothing is looked up for it (a redraw needs one point at least).
      const tries = !pts.length ? [] : MOVES.map(([name, m]) => {
        const now = anchors.map((p) => ({ x: m[0] * p.x + m[2] * p.y + m[4], y: m[1] * p.x + m[3] * p.y + m[5] }));
        return { name, m, now, fit: clean(refit(ref, now)) };
      });
      return { anchors, ref: clean(ref), tries, wrongCount: pts.length ? clean(refit(ref, anchors.slice(1))) : null };
    });

    // Adding, then drawing again after the person did something to it.
    const adds: unknown[] = [];
    for (const [name, m] of MOVES) {
      counter();
      let doc = baseDoc();
      const base = clean(doc);
      const did = Object.keys(doc.drawings)[0];
      counter(10);
      let made: ReturnType<typeof addPluginShape> | undefined;
      doc = produce(doc, (d) => {
        made = addPluginShape(d, { drawingId: did, pluginId: 'stars', kind: 'star', props: { points: 5, tint: '#ffc94a' }, list: sanitizeDrawList(STAR), at: { x: 100, y: 50 } });
      });
      const added = clean(doc);
      const addedMade = clean(made);
      // The person moves the parts with the ordinary tools.
      doc = produce(doc, (d) => {
        const dr = d.drawings[did];
        if (dr.kind !== 'vector') return;
        dr.shapes = transformShapes(dr.shapes as Shape[], m) as never;
      });
      const moved = clean(doc);
      counter(100);
      let again: ReturnType<typeof redrawPluginShape> | undefined;
      doc = produce(doc, (d) => {
        again = redrawPluginShape(d, { drawingId: did, pluginId: 'stars', kind: 'star', props: { points: 7 }, list: sanitizeDrawList(BIGGER), inst: made!.inst });
      });
      adds.push({ name, move: m, did, base, added, addedMade, moved, redrawn: clean(doc), redrawMade: clean(again), found: clean(findInst(doc, 'stars', made!.inst, did)), foundWithoutHint: clean(findInst(doc, 'stars', made!.inst)) });
    }

    // Things that go wrong, and the document with two plugins in it.
    counter();
    const problems: unknown[] = [];
    const blank = baseDoc();
    const did = Object.keys(blank.drawings)[0];
    counter(10);
    for (const drawingId of [null, undefined, 'nope', did]) {
      try {
        produce(blank, (d) => void addPluginShape(d, { drawingId: drawingId as never, pluginId: 'p', kind: 'k', props: {}, list: [], at: { x: 1, y: 2 } }));
        problems.push({ drawingId: drawingId ?? null, ok: true });
      } catch (e) {
        problems.push({ drawingId: drawingId ?? null, error: (e as Error).message });
      }
    }
    counter(10);
    let empty: ReturnType<typeof addPluginShape> | undefined;
    const withEmpty = produce(blank, (d) => {
      empty = addPluginShape(d, { drawingId: did, pluginId: 'p', kind: 'k', props: {}, list: [], at: { x: 10, y: 20 } });
    });
    let second: ReturnType<typeof addPluginShape> | undefined;
    const two = produce(withEmpty, (d) => {
      second = addPluginShape(d, { drawingId: did, pluginId: 'q', kind: 'blob', props: { a: 1 }, list: sanitizeDrawList(STAR), at: { x: 0, y: 0 } });
    });
    let gone = '';
    try {
      produce(two, (d) => void redrawPluginShape(d, { drawingId: did, pluginId: 'p', kind: 'k', props: {}, list: [], inst: 'nothing' }));
    } catch (e) {
      gone = (e as Error).message;
    }
    // A shape that was edited point by point, or has no record, is centred where it was.
    const edited = produce(two, (d) => {
      const dr = d.drawings[did];
      if (dr.kind !== 'vector') return;
      const first = dr.shapes.find((s) => s.type === 'path' && s.ext?.['plugin.q']);
      if (first && first.type === 'path') first.paths[0].points.pop();
    });
    counter(200);
    let centred: ReturnType<typeof redrawPluginShape> | undefined;
    const centredDoc = produce(edited, (d) => {
      centred = redrawPluginShape(d, { drawingId: did, pluginId: 'q', kind: 'blob', props: { a: 2 }, list: sanitizeDrawList(BIGGER), inst: second!.inst });
    });
    const noRecord = produce(two, (d) => {
      const dr = d.drawings[did];
      if (dr.kind !== 'vector') return;
      for (const s of dr.shapes) {
        const info = s.ext?.['plugin.q'] as Record<string, unknown> | undefined;
        if (info) {
          delete info.m;
          delete info.ref;
        }
      }
    });
    counter(300);
    let plain: ReturnType<typeof redrawPluginShape> | undefined;
    const noRecordDoc = produce(noRecord, (d) => {
      plain = redrawPluginShape(d, { drawingId: did, pluginId: 'q', kind: 'blob', props: { a: 3 }, list: sanitizeDrawList(BIGGER), inst: second!.inst });
    });
    setUidSource(null);

    const layerId = two.layers[0].id;
    const pick = (selection: string[], doc: Doc = two) => clean(pickedPluginShape({ doc, ui: { selection, activeLayerId: layerId, frame: 0 } } as unknown as State));
    const dr = two.drawings[did];
    const ids = dr.kind === 'vector' ? dr.shapes.map((s) => s.id) : [];
    const picks = [pick([]), pick([ids[0]]), pick([ids[1]]), pick([ids[2]]), pick([ids[0], ids[2]]), pick(['unknown-id']), pick(ids), pick([ids[0]], withEmpty)];

    expect(celAt(two.layers[0], 0)).toBeTruthy();
    writeFileSync(
      join(OUT, 'shapes.json'),
      JSON.stringify({
        lists,
        star: clean(sanitizeDrawList(STAR)),
        bigger: clean(sanitizeDrawList(BIGGER)),
        refs,
        adds,
        problems,
        two: { edited: clean(edited), noRecord: clean(noRecord), base: clean(blank), doc: clean(two), empty: clean(empty), second: clean(second), used: clean([...pluginsUsedBy(two)].map(([k, v]) => [k, [...v]])), gone, centred: clean(centred), centredDoc: clean(centredDoc), plain: clean(plain), plainDoc: clean(noRecordDoc), picks, ids },
      }) + '\n',
    );
    void pointOf;
    void multiply;
    expect(adds.length).toBe(MOVES.length);
  });
});
