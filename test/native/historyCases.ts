/**
 * Files that carry undo and redo steps, for the native goldens: each made through the store the way the app makes its
 * history, then saved with it. `make` pins Math.random and Date.now around each one.
 */
import { strFromU8, strToU8, unzipSync, zipSync } from 'fflate';
import { newDoc, newPixelDrawing, newPixelLayer, newTilemapDrawing, newTilemapLayer } from '../../src/core/doc';
import type { Doc, Layer, PathShape, PixelDrawing, TilemapDrawing, VectorDrawing } from '../../src/core/format';
import { gridPixels, setGridPixels } from '../../src/core/pixelBounds';
import { resetStore, type Store } from '../../src/core/store';
import { saveFile } from '../../src/io/file';

const WHEN = new Date(Date.UTC(2026, 10, 29));
const save = (s: Store) => saveFile(s.get().doc, 'goldens', WHEN, { history: s.historyForSave()! });
const update = (s: Store, label: string, fn: (d: Doc) => void) => s.update(label, (d) => fn(d as Doc));

const rect = (id: string, fill: string, x = 0): PathShape => ({ id, type: 'path', paths: [{ closed: true, points: [{ x, y: 0 }, { x: x + 10, y: 0 }, { x: x + 10, y: 10 }, { x, y: 10 }] }], fill, stroke: null, opacity: 1 });

/** Vector edits of every shape a patch takes: set, add, remove, a list cut short, a layer added and moved; two undone. */
function vectorHistory(): Uint8Array {
  const d = newDoc({ name: 'Steps', width: 200, height: 100, length: 8 });
  const body: Layer = { id: 'L1', name: 'Body', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [{ id: 'c1', start: 0, length: 8, drawingId: 'd1' }] };
  d.drawings = { d1: { id: 'd1', kind: 'vector', shapes: [rect('s1', '#ff0000'), rect('s2', '#00ff00', 20), rect('s3', '#0000ff', 40)] } as VectorDrawing };
  d.layers = [body];
  d.notes = [];
  const s = resetStore(d);
  update(s, 'Rename', (x) => void (x.name = 'Steps, renamed é😀'));
  update(s, 'Recolour', (x) => {
    ((x.drawings.d1 as VectorDrawing).shapes[0] as PathShape).fill = '#ff00ff';
  });
  update(s, 'Delete', (x) => void (x.drawings.d1 as VectorDrawing).shapes.splice(1, 1));
  update(s, 'Add shape', (x) => void (x.drawings.d1 as VectorDrawing).shapes.push(rect('s4', '#123456', 60)));
  update(s, 'Add note', (x) => void x.notes!.push({ id: 'n1', x: 5, y: 6, text: 'look here' }));
  update(s, 'Add layer', (x) => {
    x.drawings.d2 = { id: 'd2', kind: 'vector', shapes: [rect('s5', '#abcdef')] } as VectorDrawing;
    x.layers.push({ id: 'L2', name: 'Hat', kind: 'vector', visible: true, locked: false, opacity: 0.5, cels: [{ id: 'c2', start: 0, length: 3, drawingId: 'd2' }] });
  });
  update(s, 'Move layer', (x) => void x.layers.reverse());
  update(s, 'Longer', (x) => void (x.length = 12.5));
  s.undo();
  s.undo();
  return save(s);
}

const GW = 32;
const GH = 24;

function paint(s: Store, id: string, x: number, y: number, w: number, h: number, rgba: number[]): void {
  update(s, 'Draw', (doc) => {
    const d = doc.drawings[id] as PixelDrawing;
    const grid = gridPixels(d, GW, GH).slice();
    for (let yy = y; yy < y + h; yy++) for (let xx = x; xx < x + w; xx++) grid.set(rgba, (yy * GW + xx) * 4);
    setGridPixels(d, grid, GW, GH);
  });
}

/** Pixel strokes: a corner painted, most of it rubbed out (the block shrinks), painted outside it (it grows), a new drawing. */
function pixelHistory(): Uint8Array {
  const doc = newDoc({ width: GW, height: GH, length: 4 });
  const layer = newPixelLayer('Pixels', 1);
  const d = newPixelDrawing(GW, GH);
  for (let i = 0; i < d.pixels.length; i += 4) d.pixels.set([90, 90, 90, 255], i);
  doc.drawings[d.id] = d;
  layer.cels.push({ id: 'c1', start: 0, length: 2, drawingId: d.id });
  doc.layers.push(layer);
  const s = resetStore(doc);
  paint(s, d.id, 2, 3, 4, 5, [255, 0, 0, 255]);
  paint(s, d.id, 0, 0, GW, GH, [0, 0, 0, 0]);
  paint(s, d.id, 10, 10, 3, 2, [0, 200, 0, 255]);
  paint(s, d.id, 25, 1, 5, 20, [0, 0, 255, 128]);
  update(s, 'New frame', (x) => {
    const e = newPixelDrawing(4, 3);
    e.pixels.fill(77);
    e.x = 6;
    e.y = 7;
    x.drawings[e.id] = e;
    (x.layers[x.layers.length - 1] as Layer).cels.push({ id: 'c2', start: 2, length: 2, drawingId: e.id });
  });
  paint(s, d.id, 1, 1, 2, 2, [9, 9, 9, 255]);
  s.undo();
  return save(s);
}

/** Tiles: a map's cells replaced, which the file holds as 32 bit numbers. */
function tileHistory(): Uint8Array {
  const doc = newDoc({ width: 64, height: 64, length: 2 });
  const layer = newTilemapLayer('Tiles', 1);
  const m = newTilemapDrawing(4, 4);
  doc.drawings[m.id] = m;
  layer.cels.push({ id: 'c1', start: 0, length: 2, drawingId: m.id });
  doc.layers.push(layer);
  const s = resetStore(doc);
  update(s, 'Place tiles', (x) => {
    const cells = new Uint32Array(16);
    cells[0] = 1;
    cells[5] = 0x80000002;
    (x.drawings[m.id] as TilemapDrawing).cells = cells;
  });
  update(s, 'More tiles', (x) => {
    const cells = new Uint32Array((x.drawings[m.id] as TilemapDrawing).cells);
    cells[15] = 3;
    (x.drawings[m.id] as TilemapDrawing).cells = cells;
  });
  return save(s);
}

/** More steps than the store keeps: the oldest are left behind on opening. */
function manyHistory(): Uint8Array {
  const s = resetStore(newDoc({ width: 10, height: 10, length: 1 }));
  for (let i = 0; i < 305; i++) update(s, `Rename ${i}`, (x) => void (x.name = `name ${i}`));
  return save(s);
}

/** Rewrites history/steps.json (and doc.json) inside a saved file. */
function rewrite(bytes: Uint8Array, fix: (steps: any, doc: any) => void): Uint8Array {
  const files = unzipSync(bytes);
  const steps = JSON.parse(strFromU8(files['history/steps.json']));
  const doc = JSON.parse(strFromU8(files['doc.json']));
  fix(steps, doc);
  files['history/steps.json'] = strToU8(JSON.stringify(steps));
  files['doc.json'] = strToU8(JSON.stringify(doc));
  return zipSync(files, { level: 6, mtime: WHEN.getTime() });
}

export function historyCases(make: <T>(fn: () => T) => T): { name: string; bytes: Uint8Array }[] {
  const vector = make(vectorHistory);
  const pixel = make(pixelHistory);
  return [
    { name: 'history-vector', bytes: vector },
    { name: 'history-pixel', bytes: pixel },
    { name: 'history-tiles', bytes: make(tileHistory) },
    { name: 'history-many', bytes: make(manyHistory) },
    // A step that looks at another artboard, and a live reviewer's note that arrived after the steps.
    { name: 'history-view-quiet', bytes: rewrite(vector, (st, doc) => { st.undo[0].view = true; doc.notes.push({ id: 'rq-seat-1', x: 1, y: 2, text: 'quiet' }); }) },
    // Older steps that no longer fit the drawing: what is newer than them is kept.
    { name: 'history-damaged-drawing', bytes: rewrite(pixel, (st) => void (st.undo[1].px[0].id = 'no-such-drawing')) },
    { name: 'history-damaged-bytes', bytes: rewrite(pixel, (st) => { st.undo[3].px[0].pb = [999999, st.undo[3].px[0].pb[1]]; st.redo[0].n = 1e9; }) },
    { name: 'history-damaged-patch', bytes: rewrite(vector, (st) => { st.undo[4].p.push({ op: 'move', path: ['name'] }); st.redo[1].i[0].path = ['__proto__', 'x']; }) },
    { name: 'history-damaged-file', bytes: rewrite(vector, (st) => { st.v = 2; }) },
  ];
}
