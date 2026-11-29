/**
 * Files with artboard variations for the native goldens: each built through the store the way the app makes them, so
 * the overrides are the real thing. `make` pins Math.random and Date.now around each one.
 */
import { strFromU8, strToU8, unzipSync, zipSync } from 'fflate';
import { newDoc, newPixelDrawing, newTilemapDrawing } from '../../src/core/doc';
import type { AudioClip, Doc, Layer, PathShape, PixelDrawing, TilemapDrawing, VectorDrawing } from '../../src/core/format';
import { resetStore, store } from '../../src/core/store';
import { saveFile } from '../../src/io/file';
import { activeId, artboardsOf, findArtboard, switchArtboard } from '../../src/artboards/model';
import { aliasId, makeVariation } from '../../src/artboards/variations';

const doc = () => store().get().doc;
const update = (label: string, fn: (d: Doc) => void) => store().update(label, (d) => fn(d as Doc));
const root = () => artboardsOf(doc())[0].id;
const open = (id: string) => update('Go', (d) => void switchArtboard(d, id));
function vary(o: Parameters<typeof makeVariation>[2] = {}): string {
  let id: string | null = null;
  update('Make a variation', (d) => void (id = makeVariation(d, activeId(d), o)));
  return id!;
}

const rect = (id: string, fill: string, x = 0): PathShape => ({ id, type: 'path', paths: [{ closed: true, points: [{ x, y: 0 }, { x: x + 10, y: 0 }, { x: x + 10, y: 10 }, { x, y: 10 }] }], fill, stroke: null, opacity: 1 });

function vectorDoc(): Doc {
  const d = newDoc({ name: 'Hero', width: 200, height: 100, length: 8, fps: 12 });
  const body: Layer = { id: 'L1', name: 'Body', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [{ id: 'c1', start: 0, length: 4, drawingId: 'd1' }, { id: 'c2', start: 4, length: 4, drawingId: 'd2' }] };
  const sky: Layer = { id: 'L2', name: 'Sky', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [{ id: 'c3', start: 0, length: 8, drawingId: 'd3' }] };
  d.drawings = {
    d1: { id: 'd1', kind: 'vector', shapes: [rect('s1', '#ff0000'), rect('s2', '#00ff00', 20)] } as VectorDrawing,
    d2: { id: 'd2', kind: 'vector', shapes: [rect('s3', '#0000ff')] } as VectorDrawing,
    d3: { id: 'd3', kind: 'vector', shapes: [rect('s4', '#cccccc')] } as VectorDrawing,
  };
  d.layers = [sky, body];
  const clip = (id: string, start: number): AudioClip => ({ id, name: `Sound ${id}`, start, data: new Uint8Array([1, 2, 3, id.length]), mime: 'audio/wav' });
  d.audio = [clip('a1', 0), clip('a2', 4)];
  return d;
}

/** Two variations of a vector artboard: one changes shapes, a layer, the stage and the sounds; one adds a layer and a key. */
function vectorVariations(openOne: boolean): Uint8Array {
  resetStore(vectorDoc());
  const v = vary();
  open(v);
  update('Edit', (d) => {
    ((d.drawings[aliasId('d1', v)] as VectorDrawing).shapes[0] as PathShape).fill = '#ff00ff';
    (d.drawings[aliasId('d2', v)] as VectorDrawing).shapes.push(rect('s9', '#123456', 40));
    d.layers.find((l) => l.id === 'L1')!.opacity = 0.5;
    d.layers.find((l) => l.id === 'L2')!.cels[0].length = 6;
    d.background = '#203040';
    d.length = 10;
    d.audio![0].volume = 0.3;
    d.audio![1].muted = true;
  });
  open(root());
  const w = vary();
  open(w);
  update('Add', (d) => {
    d.drawings.dw = { id: 'dw', kind: 'vector', shapes: [rect('s5', '#abcdef')] } as VectorDrawing;
    d.layers.push({ id: 'L3', name: 'Hat', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [{ id: 'c9', start: 0, length: 3, drawingId: 'dw' }] });
    d.drawings.dk = { id: 'dk', kind: 'vector', shapes: [rect('s6', '#fedcba')] } as VectorDrawing;
    const sky = d.layers.find((l) => l.id === 'L2')!;
    sky.cels[0].length = 4;
    sky.cels.push({ id: 'c8', start: 4, length: 4, drawingId: 'dk' });
  });
  if (openOne) open(v);
  else open(root());
  return saveFile(doc(), 'goldens', new Date(Date.UTC(2026, 10, 29)));
}

/** A pixel drawing a variation repainted in two far apart spots (two stored rectangles), and one it left alone. */
function pixelVariation(): Uint8Array {
  const d0 = newDoc({ name: 'Px', width: 64, height: 64, length: 2, pixel: { pixelSize: 1 } });
  const p = newPixelDrawing(64, 64);
  for (let i = 0; i < 64 * 64; i += 7) p.pixels.set([200, 30, 40, 255], i * 4);
  d0.drawings[p.id] = p;
  d0.layers[0].cels.push({ id: 'pc', start: 0, length: 2, drawingId: p.id });
  resetStore(d0);
  const v = vary();
  open(v);
  update('Paint', (d) => {
    const a = d.drawings[aliasId(p.id, v)] as PixelDrawing;
    const px = new Uint8ClampedArray(a.pixels);
    for (const at of [0, 1, 65, 64 * 64 - 1, 64 * 64 - 2]) px.set([10, 220, 90, 255], at * 4);
    a.pixels = px;
  });
  open(root());
  return saveFile(doc(), 'goldens', new Date(Date.UTC(2026, 10, 29)));
}

function tileVariation(): Uint8Array {
  const d0 = newDoc({ name: 'Map', width: 64, height: 64, length: 2 });
  const t: TilemapDrawing = newTilemapDrawing(20, 20);
  t.cells.fill(5);
  d0.drawings[t.id] = t;
  d0.layers = [{ id: 'T', name: 'Tiles', kind: 'tilemap', pixelSize: 1, visible: true, locked: false, opacity: 1, cels: [{ id: 'tc', start: 0, length: 2, drawingId: t.id }] } as Layer];
  resetStore(d0);
  const v = vary();
  open(v);
  update('Paint tiles', (d) => {
    const a = d.drawings[aliasId(t.id, v)] as TilemapDrawing;
    const cells = new Uint32Array(a.cells);
    cells[3] = 9;
    cells[41] = 7;
    a.cells = cells;
  });
  open(root());
  return saveFile(doc(), 'goldens', new Date(Date.UTC(2026, 10, 29)));
}

/** A colourway: the variation's red is blue, over pixels and shapes. */
function colourway(): { now: Uint8Array; legacy: Uint8Array } {
  const d0 = newDoc({ name: 'Px', width: 4, height: 1, length: 2, pixel: { pixelSize: 1 } });
  const p = newPixelDrawing(4, 1);
  p.pixels.set([255, 0, 0, 255, 0, 255, 0, 255, 255, 0, 0, 255], 0);
  d0.drawings[p.id] = p;
  d0.layers[0].cels.push({ id: 'pc', start: 0, length: 2, drawingId: p.id });
  d0.drawings.vv = { id: 'vv', kind: 'vector', shapes: [rect('s1', '#ff0000'), rect('s2', '#00ff00', 20)] } as VectorDrawing;
  d0.layers.push({ id: 'LV', name: 'Shapes', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [{ id: 'cv', start: 0, length: 2, drawingId: 'vv' }] });
  d0.palette = { name: 'P', colors: ['#ff0000', '#00ff00', '#ffffff'], names: ['a', 'b', 'c'] };
  resetStore(d0);
  const v = vary();
  update('Colourway', (d) => void (findArtboard(d, v)!.overrides!.palette = { changes: [{ from: '#ff0000', to: '#0000ff' }] }));
  const now = saveFile(doc(), 'goldens', new Date(Date.UTC(2026, 10, 29)));
  // A file from before colourways were per colour: the whole palette.
  const files = unzipSync(now);
  const raw = JSON.parse(strFromU8(files['doc.json']));
  raw.artboards.find((a: any) => a.id === v).overrides.palette = { name: 'Night', colors: ['#0000ff', '#00ff00', '#ffffff'], names: ['a', 'b', 'c'] };
  return { now, legacy: zipSync({ ...files, 'doc.json': strToU8(JSON.stringify(raw)) }, { mtime: Date.UTC(2026, 10, 29) }) };
}

function rewrite(bytes: Uint8Array, fix: (raw: any) => void): Uint8Array {
  const files = unzipSync(bytes);
  const raw = JSON.parse(strFromU8(files['doc.json']));
  fix(raw);
  return zipSync({ ...files, 'doc.json': strToU8(JSON.stringify(raw)) }, { mtime: Date.UTC(2026, 10, 29) });
}

export function variationCases(make: <T>(fn: () => T) => T): { name: string; bytes: Uint8Array }[] {
  const out: { name: string; bytes: Uint8Array }[] = [];
  const closed = make(() => vectorVariations(false));
  out.push({ name: 'variation-vector', bytes: closed });
  out.push({ name: 'variation-open', bytes: make(() => vectorVariations(true)) });
  out.push({ name: 'variation-pixels', bytes: make(pixelVariation) });
  out.push({ name: 'variation-tiles', bytes: make(tileVariation) });
  const cw = make(colourway);
  out.push({ name: 'variation-colourway', bytes: cw.now });
  out.push({ name: 'variation-legacy-palette', bytes: cw.legacy });
  const vid = (raw: any) => raw.artboards.find((a: any) => a.variationOf).id;
  out.push({
    name: 'damaged-variation',
    bytes: rewrite(closed, (raw) => {
      const a = raw.artboards.find((x: any) => x.id === vid(raw));
      a.overrides = {
        stage: { set: { width: 'wide', length: -4, fps: 24, guides: 'no', clips: [{ id: 'k1', name: 'x', start: 0, end: 2 }] }, del: ['__proto__', 'markers', 7] },
        layers: { items: { L1: { patch: { set: { opacity: 'lots', visible: false, kind: 'pixel', label: 'red' } } }, L2: { sub: { items: { c3: { patch: { set: { length: 0, start: 2 } } } }, removed: ['c9', 3] } } }, removed: [4, 'L2'], added: [{ kind: 'nope' }, { id: 'LX', name: 'Extra', kind: 'vector', cels: [{ start: 0, length: 1, drawingId: 'missing' }] }], order: ['LX', 5, 'L1'] },
        drawings: { d1: { patch: { set: { shapes: [], id: 'x', note: 1 } }, shapes: { items: { s1: { patch: { set: { type: 'fill', fill: '#00ffff' } } } }, added: [{ id: 's7', type: 'path', paths: [] }, { id: 's8', type: 'hologram' }], removed: ['s2'] } }, d2: 'nope' },
        audio: { items: { a1: { patch: { set: { volume: 3, start: 2 } } } }, removed: ['a2'] },
      };
    }),
  });
  out.push({ name: 'variation-orphan', bytes: rewrite(closed, (raw) => void (raw.artboards.find((x: any) => x.id === vid(raw)).variationOf = 'gone')) });
  out.push({ name: 'variation-open-missing', bytes: rewrite(closed, (raw) => void (raw.variationOpen = 'nobody')) });
  return out;
}
