// @vitest-environment jsdom
/**
 * Reference runs for the native (Rust) tile workspace: today's TypeScript, written to native/goldens/tiles/.
 *
 * - core.json.gz   the pure functions (src/tiles/model.ts, terrain.ts, shapes.ts, data.ts, core/tileFormat.ts) called one by
 *                  one: { fn, args, ret }. Cell arrays and pixel arrays go in as plain number lists and come out as
 *                  { bytes, fnv } for pixels. `ret` is what the function gave, `out` the arguments that it changes in place.
 * - scenes.json.gz every scene: a start document (pixel bytes as { $hex }), the tile state, and actions: tool gestures (a
 *                  press, the moves, a release), ops (the exported functions of src/tiles/ops.ts and tileEdit.ts), commands,
 *                  Undo and Redo. After each action: the document (pixel bytes as { bytes, fnv }), the Undo and Redo lists,
 *                  the hints and toasts, the tile state, which tile is open, and which commands are on.
 *
 * Ids made while running are the prefix and a count, started again for every scene (the Rust side counts the same way).
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/tiles):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/tiles.gen.test.ts
 */
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { afterAll, describe, expect, it, vi } from 'vitest';
import { uid, newDoc, newPixelDrawing, newTilemapDrawing, newTilemapLayer, newVectorLayer, setUidSource } from '../../src/core/doc';
import { TILE_FLIP_D, TILE_FLIP_X, TILE_FLIP_Y, type Doc, type PixelDrawing, type PixelLayer, type TileShape, type Tile, type Tileset } from '../../src/core/format';
import { setChoice, setChoiceAsker } from '../../src/core/choices';
import { getCommand, getTool, type ToolContext, type ToolPointer } from '../../src/core/registry';
import { registerFeatures } from '../../src/features/host';
import { resetStore, store } from '../../src/core/store';
import { setGridPixels } from '../../src/core/pixelBounds';
import { clearToasts, toasts } from '../../src/ui/toast';
import { tilesFeature } from '../../src/tiles';
import * as m from '../../src/tiles/model';
import * as t from '../../src/tiles/terrain';
import * as sh from '../../src/tiles/shapes';
import * as dt from '../../src/tiles/data';
import * as ops from '../../src/tiles/ops';
import * as edit from '../../src/tiles/tileEdit';
import { coerceData } from '../../src/core/tileFormat';
import { getTileUi, setTileUi } from '../../src/tiles/state';
import { slotPoints } from '../../src/tiles/collisionView';
import { newPixelLayer } from '../../src/core/doc';

registerFeatures([tilesFeature]);

const OUT = join(__dirname, '../../native/goldens/tiles');
const run = process.env.NATIVE_GOLDENS === '1';

// ---------------------------------------------------------------- bytes in, bytes out

function fnv(bytes: ArrayLike<number>): string {
  let h = 0x811c9dc5;
  for (let i = 0; i < bytes.length; i++) {
    h ^= bytes[i];
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return h.toString(16).padStart(8, '0');
}

const hex = (a: Uint8ClampedArray | Uint8Array) => Buffer.from(a.buffer, a.byteOffset, a.byteLength).toString('hex');

/** A document as the scripts carry it: pixel bytes as { $hex }, cells as plain lists. */
const isBytes = (v: unknown): v is Uint8ClampedArray => ArrayBuffer.isView(v) && (v as unknown as { BYTES_PER_ELEMENT: number }).BYTES_PER_ELEMENT === 1;
const isWords = (v: unknown): v is Uint32Array => ArrayBuffer.isView(v) && (v as unknown as { BYTES_PER_ELEMENT: number }).BYTES_PER_ELEMENT === 4;

function carry(v: unknown): any {
  if (isBytes(v)) return { $hex: hex(v) };
  if (isWords(v)) return Array.from(v);
  if (Array.isArray(v)) return v.map(carry);
  if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, carry(x)]));
  return v;
}

/** What the store holds, as plain JSON: pixel bytes as { bytes, fnv }. */
function plain(v: unknown): any {
  if (isBytes(v)) return { bytes: v.length, fnv: fnv(v) };
  if (isWords(v)) return Array.from(v);
  if (Array.isArray(v)) return v.map(plain);
  if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).filter(([, x]) => x !== undefined).map(([k, x]) => [k, plain(x)]));
  return v;
}

function rng(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let x = a;
    x = Math.imul(x ^ (x >>> 15), x | 1);
    x ^= x + Math.imul(x ^ (x >>> 7), x | 61);
    return ((x ^ (x >>> 14)) >>> 0) / 4294967296;
  };
}

// ---------------------------------------------------------------- documents

type Rgb = [number, number, number];

/** A tile picture: a colour with a bright corner and a dark edge, so turns and flips show. */
function paint(d: PixelDrawing, c: Rgb, seed = 0): void {
  const { width: w, height: h } = d;
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const i = (y * w + x) * 4;
      const edge = x === w - 1 || y === h - 1;
      const k = edge ? 0.6 : x < 2 && y < 2 ? 1.4 : 1;
      d.pixels.set([Math.min(255, Math.round(c[0] * k)), Math.min(255, Math.round(c[1] * k)), Math.min(255, Math.round(c[2] * k)), (x + y + seed) % 11 === 0 ? 0 : 255], i);
    }
  }
}

interface DocOpts {
  w?: number;
  h?: number;
  tile?: [number, number];
  grid?: [number, number];
  ps?: number;
  /** 'map' = a tilemap layer with a painted map; 'empty' = a tilemap layer with no cel; 'none' = no tilemap layer. */
  layers?: 'map' | 'empty' | 'none' | 'pixel';
  tiles?: number;
  terrain?: boolean;
  props?: boolean;
  animated?: boolean;
  locked?: boolean;
}

function tileDoc(o: DocOpts = {}): Doc {
  const ps = o.ps ?? 1;
  const doc = newDoc({ width: o.w ?? 64, height: o.h ?? 48 });
  const [tw, th] = o.tile ?? [8, 8];
  if (o.tiles !== 0) {
    m.ensureTileset(doc, tw, th);
    if (o.grid) {
      doc.tileset!.gridX = o.grid[0] || undefined;
      doc.tileset!.gridY = o.grid[1] || undefined;
      if (!doc.tileset!.gridX) delete doc.tileset!.gridX;
      if (!doc.tileset!.gridY) delete doc.tileset!.gridY;
    }
    const cols: Rgb[] = [[80, 180, 60], [140, 100, 60], [60, 120, 230], [200, 80, 90]];
    const n = o.tiles ?? 3;
    for (let i = 0; i < n; i++) {
      const tile = m.addTile(doc, { name: ['Grass', 'Dirt', 'Water', 'Brick'][i] ?? `T${i}` });
      paint(doc.drawings[tile.frames[0].drawingId] as PixelDrawing, cols[i % 4], i);
    }
    if (o.animated && n >= 3) {
      const water = doc.tileset!.tiles[2];
      const extra = m.addTile(doc, { name: 'tmp' });
      paint(doc.drawings[extra.frames[0].drawingId] as PixelDrawing, [90, 150, 255], 3);
      water.frames.push({ drawingId: extra.frames[0].drawingId, duration: 3 });
      water.frames[0].duration = 3;
      doc.tileset!.tiles.pop();
    }
  }
  if (o.props && doc.tileset) {
    const ts = doc.tileset;
    ts.tiles[0].collision = { shapes: [sh.wholeTileBox(tw, th)] };
    ts.tiles[1].collision = { shapes: [{ kind: 'box', x: 0, y: 0, w: tw, h: 3 }, { kind: 'polygon', points: [{ x: 0, y: th }, { x: tw, y: th }, { x: tw, y: th - 3 }] }], oneWay: true };
    dt.addDataLayer(ts, 'damage', 'int');
    dt.addDataLayer(ts, 'sound', 'string');
    dt.addDataLayer(ts, 'slippery', 'bool');
    dt.setTileData(ts, ts.tiles[0], 'damage', 4);
    dt.setTileData(ts, ts.tiles[0], 'sound', 'thud');
  }
  if (o.terrain && doc.tileset) {
    const g = t.addTerrain(doc.tileset, { name: 'Grass', color: '#5fbf5f' });
    t.addTerrain(doc.tileset, { name: 'Dirt', color: '#e0a84a' });
    t.addEdgeSet(doc, g.id);
  }
  const mode = o.layers ?? 'map';
  if (mode === 'pixel') {
    doc.layers = [newPixelLayer('Pixels', ps) as PixelLayer];
  } else if (mode !== 'none') {
    doc.layers.pop();
    const layer = newTilemapLayer('Ground', ps);
    if (o.locked) layer.locked = true;
    doc.layers.push(layer);
    if (mode === 'map') {
      const g = (doc.tileset ? Math.ceil(doc.width / ((tw) * ps)) : 4);
      const rows = doc.tileset ? Math.ceil(doc.height / (th * ps)) : 3;
      const map = newTilemapDrawing(g, rows);
      const keys = (doc.tileset?.tiles ?? []).map((x) => x.key);
      if (keys.length) {
        for (let x = 0; x < g; x++) map.cells[(rows - 1) * g + x] = m.makeCell(keys[0]);
        map.cells[(rows - 2) * g + 2] = m.makeCell(keys[1 % keys.length], TILE_FLIP_X);
        map.cells[(rows - 2) * g + 3] = m.makeCell(keys[1 % keys.length], TILE_FLIP_Y);
        map.cells[(rows - 3) * g + 5] = m.makeCell(keys[2 % keys.length], TILE_FLIP_D);
      }
      doc.drawings[map.id] = map;
      layer.cels.push({ id: 'c-map', start: 0, length: doc.length, drawingId: map.id });
    }
  }
  if (!doc.layers.length) doc.layers.push(newVectorLayer('Layer 1'));
  return doc;
}

// ---------------------------------------------------------------- the scenes

type Ptr = ToolPointer;
const mouse = (x: number, y: number, extra: Partial<Ptr> = {}): Ptr => ({ x, y, pressure: 0.5, hasPressure: false, shift: false, alt: false, mod: false, button: 0, pointerType: 'mouse', time: 0, ...extra });

type Action =
  | { do: 'stroke'; tool: string; ptrs: Ptr[]; zoom?: number }
  | { do: 'cancel'; tool: string; ptrs: Ptr[] }
  | { do: 'key'; tool: string; key: string }
  | { do: 'op'; op: string; args?: unknown[] }
  | { do: 'cmd'; id: string }
  | { do: 'tileUi'; patch: Record<string, unknown> }
  | { do: 'ui'; patch: Record<string, unknown> }
  | { do: 'choice'; id: string; value: string | null }
  | { do: 'setBlock'; seed: number; x0: number; y0: number; x1: number; y1: number }
  | { do: 'addCel'; length: number; seed: number }
  | { do: 'undo' }
  | { do: 'redo' };

interface Scene {
  name: string;
  doc: Doc;
  ui?: Record<string, unknown>;
  tileUi?: Record<string, unknown>;
  actions: Action[];
}

const drag = (x0: number, y0: number, x1: number, y1: number, extra: Partial<Ptr> = {}, n = 4): Ptr[] => {
  const out: Ptr[] = [];
  for (let i = 0; i <= n; i++) out.push(mouse(x0 + ((x1 - x0) * i) / n, y0 + ((y1 - y0) * i) / n, extra));
  return out;
};
const click = (x: number, y: number, extra: Partial<Ptr> = {}): Ptr[] => [mouse(x, y, extra), mouse(x, y, extra)];

const tool = (id: string, ptrs: Ptr[], zoom = 4): Action => ({ do: 'stroke', tool: id, ptrs, zoom });
const op = (name: string, ...args: unknown[]): Action => ({ do: 'op', op: name, args });

const KEYS = { x: TILE_FLIP_X >>> 0, y: TILE_FLIP_Y >>> 0, d: TILE_FLIP_D >>> 0 };

function scenes(): Scene[] {
  const out: Scene[] = [];
  const add = (name: string, doc: Doc, actions: Action[], extra: Partial<Scene> = {}) => out.push({ name, doc, actions, ...extra });

  // ---- the tileset
  add('tileset-new-and-copy', tileDoc({ layers: 'map' }), [
    op('newTile'),
    op('newTile', { open: false }),
    { do: 'cmd', id: 'tiles.duplicate' },
    op('renameTile', 1, 'Meadow'),
    op('renameTile', 1, '   '),
    op('moveTile', 1, 3),
    op('moveTile', 2, 0),
    op('deleteTile', 2),
    { do: 'undo' },
    { do: 'undo' },
    { do: 'redo' },
    op('deleteTile', 99),
  ], { tileUi: { brush: 2 } });
  add('tileset-first-tile', tileDoc({ tiles: 0, layers: 'none' }), [op('newTile'), op('newTile'), { do: 'cmd', id: 'tiles.new' }, { do: 'undo' }]);
  add('tileset-delete-clears-map', tileDoc({ layers: 'map', terrain: false }), [op('deleteTile', 1), { do: 'undo' }, op('deleteTile', 2), op('deleteTile', 3)], { tileUi: { brush: 1 } });
  add('tileset-size', tileDoc({ layers: 'map', props: true, animated: true }), [
    op('setTileSize', 12, 6),
    op('setTileSize', 12, 6),
    op('setTileSize', 4, 4),
    op('setTileSize', 300, 0),
    { do: 'undo' },
    op('setTileGrid', 3, 2),
    op('setTileGrid', 3, 2),
    op('setTileGrid', 99, -4),
    op('setTileSettings', 8, 8, 0, 0),
    op('setTileSettings', 6, 6, 2, 5),
    { do: 'undo' },
    { do: 'redo' },
  ]);
  add('tileset-grid-map-grows', tileDoc({ layers: 'map', w: 70, h: 50 }), [op('setTileGrid', 4, 4), op('setTileGrid', 0, 0), op('setTileSize', 16, 16)]);
  add('tileset-pick', tileDoc({ layers: 'map' }), [op('pickTile', 2), { do: 'ui', patch: { tool: 'brush' } }, op('pickTile', 3), { do: 'ui', patch: { tool: 'tile-rect' } }, op('pickTile', 1)]);

  // ---- the layer
  add('layer-add-vector', tileDoc({ layers: 'none', tiles: 0 }), [op('addTilemapLayer'), op('addTilemapLayer', null), { do: 'cmd', id: 'tiles.addLayer' }, { do: 'undo' }, { do: 'undo' }]);
  add('layer-add-pixel-sized', tileDoc({ layers: 'pixel', ps: 4, w: 128, h: 96 }), [op('addTilemapLayer'), op('addTilemapLayer')]);
  add('layer-add-with-tiles', tileDoc({ layers: 'map', tiles: 2, w: 160 }), [{ do: 'cmd', id: 'tiles.addLayer' }, op('addTilemapLayer', 'nothing-here')]);

  // ---- collision, values, terrain
  const solid: TileShape = { kind: 'box', x: 1, y: 2, w: 5, h: 4 };
  add('props-shapes', tileDoc({ layers: 'map' }), [
    op('solidTile', 1),
    op('addShape', 1, solid),
    op('addShape', 1, { kind: 'polygon', points: [{ x: 0, y: 0 }, { x: 8, y: 0 }, { x: 8, y: 8 }] }),
    op('addShape', 1, { kind: 'polygon', points: [{ x: 0, y: 0 }, { x: 4, y: 4 }] }),
    op('setOneWay', 1, true),
    op('setOneWay', 1, false),
    op('setOneWay', 2, true),
    op('setShapes', 1, [solid], 'Move a collision shape'),
    op('clearShapes', 1),
    op('clearShapes', 1),
    { do: 'undo' },
    { do: 'undo' },
    op('solidTile', 99),
  ]);
  add('props-commands', tileDoc({ layers: 'map', props: true }), [
    { do: 'tileUi', patch: { brush: 1 } },
    { do: 'cmd', id: 'tiles.solid' },
    { do: 'cmd', id: 'tiles.oneWay' },
    { do: 'cmd', id: 'tiles.oneWay' },
    { do: 'cmd', id: 'tiles.clearShapes' },
    { do: 'tileUi', patch: { brush: 2 } },
    { do: 'cmd', id: 'tiles.oneWay' },
    { do: 'cmd', id: 'tiles.showShapes' },
    { do: 'cmd', id: 'tiles.showShapes' },
    { do: 'cmd', id: 'tiles.clearShapes' },
  ]);
  add('props-values', tileDoc({ layers: 'map', props: true }), [
    op('addValue', 'speed', 'float'),
    op('addValue', 'speed', 'int'),
    op('addValue', '  ', 'bool'),
    op('setTileValue', 1, 'speed', '2.5'),
    op('setTileValue', 1, 'damage', 'lots'),
    op('setTileValue', 2, 'damage', '7.6'),
    op('setTileValue', 2, 'slippery', true),
    op('setTileValue', 2, 'sound', ''),
    op('setTileValue', 2, 'damage', ''),
    op('setTileValue', 1, 'nothing', 1),
    op('renameValue', 'damage', 'harm'),
    op('renameValue', 'harm', 'sound'),
    op('retypeValue', 'harm', 'bool'),
    op('retypeValue', 'sound', 'int'),
    op('removeValue', 'speed'),
    op('removeValue', 'harm'),
    { do: 'undo' },
    { do: 'undo' },
  ]);
  add('props-terrain', tileDoc({ layers: 'map' }), [
    op('addTerrain'),
    op('addTerrain', 'Water'),
    op('addTerrain', 'Water'),
    op('renameTerrain', 1, 'Meadow'),
    op('renameTerrain', 1, ''),
    op('recolourTerrain', 2, '#112233'),
    op('recolourTerrain', 2, 'blue'),
    op('setTerrainOf', 1, 1),
    op('setTerrainOf', 2, 2),
    op('setEdge', 1, 'top', 1),
    op('setEdge', 1, 'top-left', 2),
    op('setEdge', 1, 'top', undefined),
    op('setEdge', 3, 'top', 1),
    op('setTerrainMode', 'sides'),
    op('setTerrainMode', 'corners'),
    op('setTerrainMode', 'corners-and-sides'),
    op('deleteTerrain', 2),
    op('setTerrainOf', 1, undefined),
    { do: 'undo' },
    { do: 'undo' },
  ]);
  add('props-terrain-make', tileDoc({ layers: 'map', tiles: 1 }), [
    op('addTerrain', 'Grass'),
    { do: 'cmd', id: 'tiles.makeEdgeTiles' },
    op('setTerrainMode', 'sides'),
    op('makeEdgeTiles', 1),
    op('setTerrainMode', 'corners'),
    op('makeEdgeTiles', 1),
    op('makeEdgeTiles', 7),
    { do: 'undo' },
    { do: 'cmd', id: 'tiles.autoEdges' },
    { do: 'cmd', id: 'tiles.autoEdges' },
  ]);
  add('props-guess', tileDoc({ layers: 'map', terrain: true }), [
    { do: 'tileUi', patch: { brush: 4 } },
    { do: 'cmd', id: 'tiles.guessEdges' },
    op('guessEdges', 5),
    op('guessEdges', 50),
    { do: 'tileUi', patch: { brush: 1 } },
    { do: 'cmd', id: 'tiles.guessEdges' },
    op('setTerrainOf', 1, 1),
    op('guessEdges', 1),
    op('setTerrainMode', 'corners'),
    op('guessEdges', 1),
  ]);

  // ---- every command, and when it is on
  add('commands-on-off', tileDoc({ layers: 'map', props: true, terrain: true }), [
    { do: 'cmd', id: 'tiles.nextTile' },
    { do: 'cmd', id: 'tiles.nextTile' },
    { do: 'cmd', id: 'tiles.prevTile' },
    { do: 'cmd', id: 'tiles.prevTile' },
    { do: 'cmd', id: 'tiles.prevTile' },
    { do: 'cmd', id: 'tiles.flipX' },
    { do: 'cmd', id: 'tiles.rotate' },
    { do: 'cmd', id: 'tiles.rotate' },
    { do: 'cmd', id: 'tiles.flipY' },
    { do: 'cmd', id: 'tiles.flipY' },
    { do: 'cmd', id: 'tiles.flipX' },
    { do: 'cmd', id: 'tiles.gridStart' },
    { do: 'cmd', id: 'tiles.addValue' },
    { do: 'cmd', id: 'tiles.addTerrain' },
    { do: 'cmd', id: 'tiles.edit' },
    { do: 'cmd', id: 'tiles.done' },
    { do: 'ui', patch: { activeLayerId: null } },
    { do: 'cmd', id: 'tiles.flipX' },
  ]);
  add('commands-no-tileset', tileDoc({ layers: 'none', tiles: 0 }), [
    { do: 'cmd', id: 'tiles.nextTile' },
    { do: 'cmd', id: 'tiles.duplicate' },
    { do: 'cmd', id: 'tiles.delete' },
    { do: 'cmd', id: 'tiles.edit' },
    { do: 'cmd', id: 'tiles.solid' },
    { do: 'cmd', id: 'tiles.addTerrain' },
    { do: 'cmd', id: 'tiles.newAndDraw' },
    { do: 'cmd', id: 'tiles.done' },
  ]);
  add('commands-non-square', tileDoc({ layers: 'map', tile: [8, 4], w: 64, h: 32 }), [{ do: 'cmd', id: 'tiles.rotate' }, { do: 'cmd', id: 'tiles.flipX' }, { do: 'tileUi', patch: { flags: KEYS.d | KEYS.x } }, tool('tile-brush', click(10, 10))]);

  // ---- editing a tile on the canvas
  add('edit-open-and-done', tileDoc({ layers: 'map', props: true }), [
    op('editTile', 1),
    { do: 'setBlock', seed: 5, x0: 1, y0: 1, x1: 6, y1: 4 },
    op('finishTileEdit'),
    { do: 'undo' },
    { do: 'redo' },
    op('editTile', 3),
    op('finishTileEdit'),
    op('editTile', 99),
  ]);
  add('edit-frames', tileDoc({ layers: 'map', animated: true }), [
    op('editTile', 3),
    { do: 'addCel', length: 2, seed: 7 },
    op('finishTileEdit'),
    op('editTile', 3),
    { do: 'setBlock', seed: 9, x0: 0, y0: 0, x1: 8, y1: 8 },
    op('finishTileEdit'),
    op('editTile', 1),
    { do: 'addCel', length: 1, seed: 3 },
    { do: 'undo' },
    op('finishTileEdit'),
  ]);
  add('edit-switch-and-props', tileDoc({ layers: 'map', props: true }), [
    op('editTile', 1),
    op('editTile', 1),
    op('solidTile', 1),
    op('addShape', 1, { kind: 'box', x: 0, y: 0, w: 2, h: 2 }),
    op('setOneWay', 1, true),
    op('editTile', 2),
    op('setShapes', 2, [{ kind: 'box', x: 2, y: 2, w: 3, h: 3 }]),
    op('finishTileEdit'),
    op('drawShape', 1, 'polygon'),
    op('finishTileEdit'),
  ]);
  add('edit-others-leave', tileDoc({ layers: 'map' }), [op('editTile', 2), op('newTile'), op('editTile', 2), op('renameTile', 2, 'Soil'), op('setTileSize', 6, 6), op('editTile', 1), op('duplicateTile', 1), op('editTile', 2), op('deleteTile', 2)]);
  add('edit-tool-option', tileDoc({ layers: 'map', props: true }), [
    op('drawShape', 1, 'box'),
    { do: 'ui', patch: { tool: 'tile-shape' } },
    op('finishTileEdit'),
    { do: 'cmd', id: 'tiles.drawBox' },
    { do: 'cmd', id: 'tiles.drawShape' },
    { do: 'cmd', id: 'tiles.done' },
  ], { tileUi: { brush: 1 } });

  // ---- the tile tools
  add('brush-basic', tileDoc({ layers: 'map' }), [
    tool('tile-brush', click(4, 4)),
    tool('tile-brush', drag(2, 20, 50, 20)),
    tool('tile-brush', drag(60, 4, 60, 40), 1),
    tool('tile-brush', click(500, 500)),
    { do: 'undo' },
    { do: 'undo' },
    { do: 'redo' },
  ], { tileUi: { brush: 2 } });
  add('brush-lines-and-flags', tileDoc({ layers: 'map' }), [
    tool('tile-brush', click(4, 4)),
    tool('tile-brush', click(44, 28, { shift: true })),
    { do: 'tileUi', patch: { brush: 3, flags: KEYS.x } },
    tool('tile-brush', click(20, 12)),
    { do: 'cmd', id: 'tiles.rotate' },
    tool('tile-brush', click(28, 12)),
    { do: 'cmd', id: 'tiles.flipY' },
    tool('tile-brush', drag(4, 36, 40, 36)),
    { do: 'cancel', tool: 'tile-brush', ptrs: drag(0, 0, 30, 30) },
  ], { tileUi: { brush: 1 } });
  add('brush-pick-alt', tileDoc({ layers: 'map' }), [
    tool('tile-brush', click(4, 4)),
    tool('tile-brush', click(20, 44, { alt: true })),
    tool('tile-brush', click(10, 10)),
    tool('tile-brush', click(28, 36, { alt: true })),
    tool('tile-brush', click(10, 4, { alt: true })),
    tool('tile-picker', click(28, 20)),
    tool('tile-picker', click(60, 4)),
    tool('tile-picker', drag(28, 36, 20, 44)),
  ], { tileUi: { brush: 1 } });
  add('eraser-and-rect', tileDoc({ layers: 'map' }), [
    tool('tile-eraser', drag(0, 44, 60, 44)),
    tool('tile-rect', drag(4, 4, 36, 20)),
    tool('tile-rect', drag(36, 20, 4, 4)),
    tool('tile-rect', drag(8, 8, 28, 12, { alt: true })),
    tool('tile-rect', drag(-10, -10, 20, 12)),
    tool('tile-rect', drag(50, 30, 300, 300)),
    tool('tile-eraser', click(4, 4)),
    { do: 'undo' },
    { do: 'undo' },
  ], { tileUi: { brush: 3 } });
  add('fill', tileDoc({ layers: 'map' }), [
    tool('tile-fill', click(4, 4)),
    tool('tile-fill', click(4, 4)),
    tool('tile-fill', click(4, 4)),
    { do: 'tileUi', patch: { brush: 2, flags: KEYS.y } },
    tool('tile-fill', click(4, 30)),
    tool('tile-fill', click(100, 4)),
    tool('tile-fill', click(-5, -5)),
    { do: 'undo' },
  ], { tileUi: { brush: 1 } });
  add('tools-refusals', tileDoc({ layers: 'pixel' }), [
    tool('tile-brush', click(4, 4)),
    tool('tile-rect', drag(4, 4, 20, 20)),
    tool('tile-fill', click(4, 4)),
    tool('tile-eraser', click(4, 4)),
    tool('tile-picker', click(4, 4)),
  ], { tileUi: { brush: 1 } });
  add('tools-no-tiles', tileDoc({ layers: 'empty', tiles: 0 }), [tool('tile-brush', click(4, 4)), tool('tile-rect', drag(4, 4, 20, 20)), tool('tile-fill', click(4, 4)), tool('tile-eraser', click(4, 4))]);
  add('tools-locked-hidden', tileDoc({ layers: 'map', locked: true }), [
    tool('tile-brush', click(4, 4)),
    { do: 'op', op: 'setLayer', args: [{ locked: false, visible: false }] },
    tool('tile-brush', click(4, 4)),
    tool('tile-fill', click(4, 4)),
    { do: 'op', op: 'setLayer', args: [{ visible: true }] },
    tool('tile-brush', click(4, 4)),
  ], { tileUi: { brush: 1 } });
  add('tools-empty-frame', tileDoc({ layers: 'empty', w: 40, h: 24 }), [
    tool('tile-brush', click(4, 4)),
    { do: 'ui', patch: { frame: 5 } },
    tool('tile-brush', click(12, 12)),
    tool('tile-rect', drag(0, 0, 30, 20)),
    { do: 'undo' },
    { do: 'undo' },
  ], { tileUi: { brush: 2 } });
  add('tools-held-frame', tileDoc({ layers: 'map' }), [{ do: 'ui', patch: { frame: 6 } }, tool('tile-brush', click(4, 4)), { do: 'ui', patch: { frame: 0 } }, tool('tile-fill', click(20, 4))], { tileUi: { brush: 1 } });
  add('tools-bigger-pixels', tileDoc({ layers: 'map', ps: 4, w: 128, h: 96, tile: [8, 8] }), [tool('tile-brush', drag(2, 2, 100, 60), 2), tool('tile-rect', drag(10, 10, 70, 50), 2), tool('tile-fill', click(100, 90), 2)], { tileUi: { brush: 2 } });
  add('tools-grid-start', tileDoc({ layers: 'map', grid: [3, 5] }), [
    tool('tile-brush', click(1, 1)),
    tool('tile-brush', drag(0, 40, 60, 40)),
    tool('tile-fill', click(30, 10)),
    tool('tile-brush', drag(0, 0, 4, 3, { alt: true })),
    { do: 'undo' },
    { do: 'tileUi', patch: { sizeForm: true } },
    tool('tile-rect', drag(0, 0, 5, 2)),
    { do: 'undo' },
    tool('tile-brush', drag(15, 15, 40, 40, { alt: true })),
  ], { tileUi: { brush: 2 } });
  add('tools-grid-handle', tileDoc({ layers: 'map', grid: [3, 5] }), [
    tool('tile-brush', drag(3, 5, 6, 2, { alt: true })),
    { do: 'undo' },
    tool('tile-fill', drag(3, 5, 0, 0, { alt: true })),
    tool('tile-eraser', drag(3, 5, 3, 5, { alt: true })),
    tool('tile-picker', drag(3, 5, 9, 9, { alt: true })),
    { do: 'tileUi', patch: { sizeForm: true } },
    tool('tile-rect', drag(3, 5, 12, 12)),
    tool('tile-rect', drag(60, 40, 12, 12)),
    tool('tile-brush', drag(3, 5, 3, 5)),
  ], { tileUi: { brush: 2 } });

  // ---- terrain painting
  add('auto-edges-paint', tileDoc({ layers: 'empty', terrain: true, w: 64, h: 48 }), [
    tool('tile-brush', click(20, 20)),
    tool('tile-brush', click(28, 20)),
    tool('tile-brush', drag(20, 28, 44, 28)),
    tool('tile-eraser', click(28, 20)),
    tool('tile-rect', drag(4, 4, 18, 12)),
    tool('tile-fill', click(60, 44)),
    tool('tile-eraser', drag(4, 4, 18, 4)),
    { do: 'undo' },
    { do: 'undo' },
  ], { tileUi: { brush: 4 } });
  add('auto-edges-off', tileDoc({ layers: 'empty', terrain: true, w: 64, h: 48 }), [
    { do: 'choice', id: 'tiles.autoEdges', value: 'off' },
    tool('tile-brush', drag(20, 20, 44, 20)),
    tool('tile-rect', drag(4, 28, 30, 44)),
    { do: 'choice', id: 'tiles.autoEdges', value: 'on' },
    tool('tile-brush', click(30, 12)),
    { do: 'cmd', id: 'tiles.autoEdges' },
    tool('tile-brush', click(38, 12)),
  ], { tileUi: { brush: 4 } });
  add('auto-edges-mixed', tileDoc({ layers: 'map', terrain: true, w: 64, h: 48 }), [
    tool('tile-brush', drag(4, 4, 56, 4)),
    { do: 'tileUi', patch: { brush: 1 } },
    tool('tile-brush', drag(4, 12, 56, 12)),
    { do: 'tileUi', patch: { brush: 4, flags: KEYS.x } },
    tool('tile-brush', drag(4, 20, 56, 20)),
  ], { tileUi: { brush: 5 } });

  // ---- the collision tool
  add('shape-box', tileDoc({ layers: 'map' }), [
    op('editTile', 1),
    tool('tile-shape', drag(10, 10, 50, 40, {}, 3), 8),
    tool('tile-shape', drag(2, 2, 2, 2)),
    tool('tile-shape', click(30, 30)),
    tool('tile-shape', drag(0, 0, 20, 20), 8),
    { do: 'key', tool: 'tile-shape', key: 'Delete' },
    { do: 'undo' },
    tool('tile-shape', click(40, 20)),
    { do: 'key', tool: 'tile-shape', key: 'Backspace' },
  ], { tileUi: { shapeMode: 'box', brush: 1 }, ui: { tool: 'tile-shape' } });
  add('shape-corners-and-move', tileDoc({ layers: 'map', props: true }), [
    op('editTile', 2),
    tool('tile-shape', click(3, 3), 8),
    tool('tile-shape', drag(3, 3, 10, 10), 8),
    tool('tile-shape', click(24, 12), 8),
    tool('tile-shape', drag(14, 12, 40, 30), 8),
    tool('tile-shape', click(30, 10), 8),
    tool('tile-shape', drag(30, 10, 36, 14), 8),
  ], { tileUi: { shapeMode: 'box', brush: 2 }, ui: { tool: 'tile-shape' } });
  add('shape-polygon', tileDoc({ layers: 'map' }), [
    op('editTile', 1),
    tool('tile-shape', click(0, 0), 8),
    tool('tile-shape', click(40, 0), 8),
    tool('tile-shape', click(40, 40), 8),
    tool('tile-shape', click(40, 40), 8),
    tool('tile-shape', click(0, 0), 8),
    { do: 'tileUi', patch: { shapeMode: 'polygon' } },
    tool('tile-shape', click(0, 63), 8),
    tool('tile-shape', click(63, 63), 8),
    tool('tile-shape', click(63, 20), 8),
    { do: 'key', tool: 'tile-shape', key: 'Backspace' },
    tool('tile-shape', click(63, 20), 8),
    { do: 'key', tool: 'tile-shape', key: 'Enter' },
    tool('tile-shape', click(10, 10), 8),
    tool('tile-shape', click(20, 20), 8),
    tool('tile-shape', click(30, 30), 8),
    { do: 'key', tool: 'tile-shape', key: 'Enter' },
    tool('tile-shape', click(10, 10), 8),
    tool('tile-shape', click(30, 10), 8),
    tool('tile-shape', click(10, 10), 8),
    { do: 'cancel', tool: 'tile-shape', ptrs: click(5, 5) },
  ], { tileUi: { shapeMode: 'box', brush: 1 }, ui: { tool: 'tile-shape' } });
  add('shape-not-open', tileDoc({ layers: 'map' }), [tool('tile-shape', drag(10, 10, 50, 40)), { do: 'key', tool: 'tile-shape', key: 'Delete' }], { tileUi: { brush: 1 } });

  // ---- a scene that uses a few ordinary things in a row, as the quest does
  add('quest-run', tileDoc({ layers: 'none', tiles: 0, w: 64, h: 64 }), [
    op('newTile'),
    op('editTile', 1),
    { do: 'setBlock', seed: 2, x0: 0, y0: 3, x1: 16, y1: 6 },
    op('finishTileEdit'),
    { do: 'cmd', id: 'tiles.addLayer' },
    tool('tile-brush', drag(2, 62, 40, 62)),
  ]);
  return out;
}

// ---------------------------------------------------------------- running a scene

const ptrOf = (p: Ptr): Ptr => ({ ...p });

function ctxFor(zoom: number, hints: string[]): ToolContext {
  return { zoom, requestOverlay: () => {}, hint: (msg) => void hints.push(msg) };
}

const commandIds = [
  'tiles.tileMode', 'tiles.addLayer', 'tiles.gridStart', 'tiles.new', 'tiles.newAndDraw', 'tiles.edit', 'tiles.done', 'tiles.duplicate', 'tiles.delete', 'tiles.flipX', 'tiles.flipY', 'tiles.rotate', 'tiles.nextTile', 'tiles.prevTile',
  'tiles.solid', 'tiles.drawBox', 'tiles.drawShape', 'tiles.clearShapes', 'tiles.oneWay', 'tiles.showShapes', 'tiles.addValue', 'tiles.addTerrain', 'tiles.makeEdgeTiles', 'tiles.guessEdges', 'tiles.autoEdges', 'tiles.export',
];

function snapshot(hints: string[]) {
  const s = store();
  const { done, undone } = s.historyList();
  const st = s.get();
  const on: Record<string, [boolean, boolean | null]> = {};
  for (const id of commandIds) {
    const c = getCommand(id)!;
    on[id] = [c.enabled ? !!c.enabled(st) : true, c.checked ? !!c.checked(st) : null];
  }
  const ui = { ...getTileUi() } as Record<string, unknown>;
  return {
    doc: plain(st.doc),
    root: plain(s.rootDoc()),
    nested: s.nestedTag() ?? null,
    editing: edit.editingTileKey(),
    done: done.map((e) => e.label),
    undone: undone.map((e) => e.label),
    canUndo: s.canUndo(),
    canRedo: s.canRedo(),
    frame: st.ui.frame,
    activeLayerId: st.ui.activeLayerId,
    tool: st.ui.tool,
    dirty: st.ui.dirty,
    tileUi: ui,
    hints: [...hints],
    says: toasts.get().map((x) => x.message),
    on,
  };
}

const opTable: Record<string, (...a: any[]) => unknown> = {
  addTilemapLayer: ops.addTilemapLayer,
  newTile: ops.newTile,
  duplicateTile: ops.duplicateTile,
  deleteTile: ops.deleteTile,
  moveTile: ops.moveTile,
  renameTile: ops.renameTile,
  setTileSize: ops.setTileSize,
  setTileGrid: ops.setTileGrid,
  setTileSettings: ops.setTileSettings,
  pickTile: ops.pickTile,
  drawShape: ops.drawShape,
  setShapes: ops.setShapes,
  addShape: ops.addShape,
  solidTile: ops.solidTile,
  clearShapes: ops.clearShapes,
  setOneWay: ops.setOneWay,
  addValue: ops.addValue,
  removeValue: ops.removeValue,
  renameValue: ops.renameValue,
  retypeValue: ops.retypeValue,
  setTileValue: ops.setTileValue,
  addTerrain: ops.addTerrain,
  deleteTerrain: ops.deleteTerrain,
  renameTerrain: ops.renameTerrain,
  recolourTerrain: ops.recolourTerrain,
  setTerrainMode: ops.setTerrainMode,
  setTerrainOf: ops.setTerrainOf,
  setEdge: ops.setEdge,
  guessEdges: ops.guessEdges,
  makeEdgeTiles: ops.makeEdgeTiles,
  editTile: edit.editTile,
  finishTileEdit: edit.finishTileEdit,
  setLayer: (patch: Record<string, unknown>) => {
    const id = store().get().ui.activeLayerId;
    store().update('Change layer', (d) => void Object.assign(d.layers.find((l) => l.id === id)!, patch));
  },
};

/** The same seeded fill the Rust side writes: byte i is (i * 31 + seed) & 255, with every fourth byte made clear in places. */
function seeded(len: number, seed: number): Uint8ClampedArray {
  const a = new Uint8ClampedArray(len);
  for (let i = 0; i < len; i++) a[i] = ((i * 31 + seed) & 255) | (i % 4 === 3 ? 1 : 0);
  return a;
}

async function runScene(sc: Scene) {
  let n = 0;
  setUidSource((p) => `${p}${++n}`);
  vi.spyOn(Date, 'now').mockImplementation(() => 1_000_000);
  setChoice('tiles.autoEdges', undefined);
  setChoiceAsker(null);
  setTileUi({ brush: 0, flags: 0, tileMode: false, sizeForm: false, valueForm: false, terrain: 0, shapeMode: 'box', showShapes: false });
  const s = resetStore(structuredClone(sc.doc));
  if (sc.ui) s.setUi(sc.ui as never);
  if (sc.tileUi) setTileUi(sc.tileUi as never);
  const after: unknown[] = [];
  const hints: string[] = [];
  try {
    for (const a of sc.actions) {
      hints.length = 0;
      clearToasts();
      switch (a.do) {
        case 'stroke':
        case 'cancel': {
          const tl = getTool(a.tool)!;
          const c = ctxFor(a.do === 'stroke' ? a.zoom ?? 1 : 1, hints);
          s.setUi({ tool: a.tool, zoom: a.do === 'stroke' ? a.zoom ?? 1 : 1 });
          tl.down?.(ptrOf(a.ptrs[0]), c);
          for (const p of a.ptrs.slice(1, -1)) tl.move?.(ptrOf(p), c);
          const last = a.ptrs[a.ptrs.length - 1];
          if (a.do === 'stroke') tl.up?.(ptrOf(last), c);
          else tl.cancel?.(c);
          break;
        }
        case 'key':
          s.setUi({ tool: a.tool });
          getTool(a.tool)!.onKey?.({ key: a.key } as KeyboardEvent, ctxFor(1, hints));
          break;
        case 'op': {
          const f = opTable[a.op];
          if (!f) throw new Error(`no op ${a.op}`);
          const args = (a.args ?? []).map((x) => (x === 'nothing-here' ? 'nothing-here' : x));
          f(...args);
          break;
        }
        case 'cmd': {
          const c = getCommand(a.id)!;
          if (!c.enabled || c.enabled(s.get())) c.run();
          break;
        }
        case 'tileUi':
          setTileUi(a.patch as never);
          break;
        case 'ui':
          s.setUi(a.patch as never);
          break;
        case 'choice':
          setChoice(a.id, a.value ?? undefined);
          break;
        case 'setBlock': {
          const key = s.get().ui.activeLayerId;
          s.update('Draw pixels', (d) => {
            const layer = d.layers.find((l) => l.id === key)!;
            const cel = layer.cels[0];
            const dr = d.drawings[cel.drawingId] as PixelDrawing;
            const gw = d.width;
            const gh = d.height;
            const grid = seeded(gw * gh * 4, a.seed);
            for (let y = 0; y < gh; y++) for (let x = 0; x < gw; x++) if (x < a.x0 || x >= a.x1 || y < a.y0 || y >= a.y1) grid.set([0, 0, 0, 0], (y * gw + x) * 4);
            setGridPixels(dr, grid, gw, gh);
          });
          break;
        }
        case 'addCel': {
          s.update('Add a frame', (d) => {
            const layer = d.layers.find((l) => l.kind === 'pixel')!;
            const last = layer.cels[layer.cels.length - 1];
            const dr = newPixelDrawing(d.width, d.height);
            dr.pixels = seeded(d.width * d.height * 4, a.seed);
            d.drawings[dr.id] = dr;
            layer.cels.push({ id: uid('c'), start: last.start + last.length, length: a.length, drawingId: dr.id });
            d.length = last.start + last.length + a.length;
          });
          break;
        }
        case 'undo':
          s.undo();
          break;
        case 'redo':
          s.redo();
          break;
      }
      await new Promise<void>((r) => setTimeout(r, 0));
      after.push(snapshot(hints));
    }
  } finally {
    vi.restoreAllMocks();
    setUidSource(null);
    // Leave a tile that was left open.
    while (store().nestedTag()) store().exitNested();
  }
  return { name: sc.name, doc: carry(sc.doc), ui: sc.ui ?? {}, tileUi: sc.tileUi ?? {}, actions: sc.actions, after };
}

// ---------------------------------------------------------------- the pure functions

interface Case {
  fn: string;
  args: unknown[];
  ret?: unknown;
  out?: unknown[];
}

const tilesetFor = (seed: number, terrains = true): Tileset => {
  const r = rng(seed);
  const ts: Tileset = { tileWidth: 8, tileHeight: 8, tiles: [], nextKey: 1 };
  if (terrains) {
    t.addTerrain(ts, { name: 'Grass' });
    t.addTerrain(ts, { name: 'Dirt' });
  }
  for (let i = 0; i < 14; i++) {
    const tile: Tile = { key: i + 1, name: `T${i}`, frames: [{ drawingId: `d${i}`, duration: 1 + Math.floor(r() * 3) }] };
    if (terrains && i < 12) {
      const bits: Record<string, number> = {};
      for (const p of t.PEERING) if (r() < 0.5) bits[p.bit] = r() < 0.8 ? 1 : 2;
      tile.terrain = { id: i % 4 === 3 ? 2 : 1, ...(Object.keys(bits).length ? { bits } : {}) } as never;
    }
    ts.tiles.push(tile);
  }
  ts.nextKey = 15;
  return ts;
};

function cases(): Case[] {
  const out: Case[] = [];
  const r = rng(7);
  const flagsAll = [0, 1, 2, 3, 4, 5, 6, 7].map((i) => ((i & 1 ? TILE_FLIP_X : 0) | (i & 2 ? TILE_FLIP_Y : 0) | (i & 4 ? TILE_FLIP_D : 0)) >>> 0);
  for (const f of flagsAll) {
    out.push({ fn: 'flagMatrix', args: [f], ret: m.flagMatrix(f) });
    out.push({ fn: 'rotateFlags', args: [f, 1], ret: m.rotateFlags(f, 1) });
    out.push({ fn: 'rotateFlags', args: [f, -1], ret: m.rotateFlags(f, -1) });
    out.push({ fn: 'mirrorFlags', args: [f, 'x'], ret: m.mirrorFlags(f, 'x') });
    out.push({ fn: 'mirrorFlags', args: [f, 'y'], ret: m.mirrorFlags(f, 'y') });
    out.push({ fn: 'makeCell', args: [5, f], ret: m.makeCell(5, f) });
    out.push({ fn: 'cellFlags', args: [m.makeCell(5, f)], ret: m.cellFlags(m.makeCell(5, f)) });
    out.push({ fn: 'cellKey', args: [m.makeCell(77, f)], ret: m.cellKey(m.makeCell(77, f)) });
  }
  out.push({ fn: 'makeCell', args: [0, 3], ret: m.makeCell(0, TILE_FLIP_X) });
  for (const [w, h] of [[16, 16], [1, 1], [300, 0], [-3, 7.6], [0, 0], [255.5, 12]]) out.push({ fn: 'clampTile', args: [w], ret: m.clampTile(w) }, { fn: 'clampTile', args: [h], ret: m.clampTile(h) });
  for (const [v, tile] of [[3, 8], [-1, 8], [8, 8], [99, 8], [2.6, 16], [NaN, 4]]) out.push({ fn: 'clampGrid', args: [v, tile], ret: m.clampGrid(v, tile) });
  for (const [a, b, c, d] of [[0, 0, 5, 3], [5, 3, 0, 0], [2, 2, 2, 2], [0, 0, 0, 7], [4, 0, -3, 6], [0, 0, 9, 1]]) out.push({ fn: 'cellLine', args: [a, b, c, d], ret: m.cellLine(a, b, c, d) });
  // cell arrays
  const mk = (cols: number, rows: number, fill: (i: number) => number) => Array.from({ length: cols * rows }, (_, i) => fill(i));
  for (const [cols, rows] of [[6, 5], [1, 1], [3, 7]]) {
    const base = mk(cols, rows, (i) => (r() < 0.35 ? m.makeCell(1 + Math.floor(r() * 3), flagsAll[Math.floor(r() * 8)]) : 0));
    for (const [x0, y0, x1, y1, v] of [[0, 0, 2, 2, 4], [3, 2, 0, 0, 0], [-2, -2, 1, 1, 9], [cols - 1, rows - 1, cols + 4, rows + 4, 7]] as number[][]) {
      const a = Uint32Array.from(base);
      const n = m.fillCellRect(a, cols, rows, x0, y0, x1, y1, v);
      out.push({ fn: 'fillCellRect', args: [base, cols, rows, x0, y0, x1, y1, v], ret: n, out: [Array.from(a)] });
    }
    for (const [x, y, v] of [[0, 0, 3], [1, 1, 0], [cols - 1, 0, 8], [-1, 0, 3], [0, rows, 3]] as number[][]) {
      const a = Uint32Array.from(base);
      const n = m.floodCells(a, cols, rows, x, y, v);
      out.push({ fn: 'floodCells', args: [base, cols, rows, x, y, v], ret: n, out: [Array.from(a)] });
      const b = Uint32Array.from(base);
      const ch = m.setCell(b, cols, rows, x, y, v);
      out.push({ fn: 'setCell', args: [base, cols, rows, x, y, v], ret: ch, out: [Array.from(b)] });
    }
    for (const [c2, r2] of [[cols + 2, rows + 1], [Math.max(1, cols - 2), Math.max(1, rows - 1)], [cols, rows]]) {
      const d = { id: 'x', kind: 'tilemap' as const, columns: cols, rows, cells: Uint32Array.from(base) };
      out.push({ fn: 'resizeTilemap', args: [base, cols, rows, c2, r2], ret: Array.from(m.resizeTilemap(d, c2, r2)) });
    }
    const d = { id: 'x', kind: 'tilemap' as const, columns: cols, rows, cells: Uint32Array.from(base) };
    out.push({ fn: 'usedKeys', args: [base, cols, rows], ret: m.usedKeys(d) });
    for (const [x, y] of [[0, 0], [cols - 1, rows - 1], [cols, 0], [-1, 2]]) out.push({ fn: 'getCell', args: [base, cols, rows, x, y], ret: m.getCell(d, x, y) });
  }
  // animation
  for (const durs of [[1], [1, 1], [3, 3], [1, 2, 4], [0, 2]]) {
    const tile: Tile = { key: 1, name: 'a', frames: durs.map((x, i) => ({ drawingId: `d${i}`, duration: x })) };
    out.push({ fn: 'tileLoopLength', args: [durs], ret: m.tileLoopLength(tile) });
    for (const f of [0, 1, 2, 3, 5, 7, 8, 100, -1, -5]) out.push({ fn: 'tileFrameIndex', args: [durs, f], ret: m.tileFrameIndex(tile, f) });
  }
  // docToCell
  for (const [gx, gy, ps] of [[0, 0, 1], [3, 5, 1], [3, 5, 4], [0, 2, 2]]) {
    const doc = tileDoc({ grid: [gx, gy], ps, w: 80, h: 80 });
    const layer = doc.layers.find((l) => l.kind === 'tilemap') as never;
    for (const [x, y] of [[0, 0], [7.5, 9], [-3, -3], [40, 33], [79, 79]]) out.push({ fn: 'docToCell', args: [gx, gy, ps, x, y], ret: m.docToCell(doc, layer, x, y) });
  }
  // shapes
  const boxes: [number, number, number, number][] = [[1, 2, 5, 4], [5, 4, 1, 2], [0, 0, 0, 0], [-3, -3, 20, 20], [3.4, 3.6, 3.5, 7], [7, 7, 8, 8]];
  for (const [a, b, c, d] of boxes) out.push({ fn: 'boxFromCorners', args: [a, b, c, d, 8, 8], ret: sh.boxFromCorners(a, b, c, d, 8, 8) });
  const shapesList: TileShape[] = [
    { kind: 'box', x: 0, y: 0, w: 8, h: 8 },
    { kind: 'box', x: 2, y: 2, w: 4, h: 0 },
    { kind: 'box', x: 1, y: 2, w: 5, h: 4 },
    { kind: 'polygon', points: [{ x: 0, y: 0 }, { x: 8, y: 0 }, { x: 8, y: 8 }] },
    { kind: 'polygon', points: [{ x: 0, y: 0 }, { x: 4, y: 4 }, { x: 8, y: 8 }] },
    { kind: 'polygon', points: [{ x: 0, y: 0 }, { x: 4, y: 4 }] },
    { kind: 'polygon', points: [{ x: 1, y: 1 }, { x: 7, y: 1 }, { x: 7, y: 6 }, { x: 1, y: 6 }] },
  ];
  for (const s of shapesList) {
    out.push({ fn: 'validShape', args: [s], ret: sh.validShape(s) });
    out.push({ fn: 'shapePoints', args: [s], ret: sh.shapePoints(s) });
    out.push({ fn: 'isWholeTile', args: [s, 8, 8], ret: sh.isWholeTile(s, 8, 8) });
    for (const [x, y] of [[0, 0], [3, 3], [7.5, 0.5], [8, 8], [4, 4], [1, 6]]) out.push({ fn: 'shapeHas', args: [s, x, y], ret: sh.shapeHas(s, x, y) });
    for (const [dx, dy] of [[1, 1], [-5, -5], [10, 0], [0, 3]]) out.push({ fn: 'moveShape', args: [s, dx, dy, 8, 8], ret: sh.moveShape(s, dx, dy, 8, 8) });
  }
  for (const c of [{ shapes: shapesList }, { shapes: [shapesList[1]] }, { shapes: shapesList.slice(2, 4), oneWay: true }, undefined]) out.push({ fn: 'cleanCollision', args: [c], ret: sh.cleanCollision(c as never) ?? null });
  for (const [from, to] of [[{ w: 8, h: 8 }, { w: 12, h: 6 }], [{ w: 8, h: 8 }, { w: 4, h: 4 }], [{ w: 8, h: 8 }, { w: 8, h: 8 }], [{ w: 8, h: 8 }, { w: 1, h: 1 }]]) out.push({ fn: 'fitShapes', args: [shapesList, from, to], ret: sh.fitShapes(shapesList, from, to) });
  out.push({ fn: 'slotPoints', args: [{ shapes: shapesList.slice(2, 4) }, KEYS.x | KEYS.d, 8, 8, 16, 24, 2], ret: slotPoints({ shapes: shapesList.slice(2, 4) }, KEYS.x | KEYS.d, 8, 8, 16, 24, 2) });
  out.push({ fn: 'slotPoints', args: [{ shapes: shapesList.slice(2, 4) }, 0, 8, 8, 0, 0, 1], ret: slotPoints({ shapes: shapesList.slice(2, 4) }, 0, 8, 8, 0, 0, 1) });
  // values
  for (const [type, v] of [['bool', true], ['bool', 'true'], ['bool', 1], ['bool', 'x'], ['bool', 0], ['int', '3.6'], ['int', 2.4], ['int', ''], ['int', 'abc'], ['float', '2.25'], ['float', ' '], ['string', 5], ['string', null], ['string', 'hi']] as [any, unknown][]) {
    out.push({ fn: 'coerceData', args: [type, v], ret: coerceData(type, v) ?? null });
  }
  // terrain
  for (const mode of ['corners-and-sides', 'corners', 'sides'] as const) {
    for (const p of t.PEERING) out.push({ fn: 'modeUses', args: [mode, p.bit], ret: t.modeUses(mode, p.bit) });
    out.push({ fn: 'edgeCombos', args: [mode], ret: t.edgeCombos(mode) });
    for (const [w, h] of [[8, 8], [16, 10]]) {
      const combos = t.edgeCombos(mode);
      for (const i of [0, 1, 5, combos.length - 1]) out.push({ fn: 'drawEdgeTile', args: [combos[i], w, h, [95, 191, 95]], ret: { bytes: w * h * 4, fnv: fnv(t.drawEdgeTile(combos[i], w, h, [95, 191, 95])) } });
    }
  }
  const dirs = t.PEERING;
  for (let k = 0; k < 40; k++) {
    const grid: (number | undefined)[] = dirs.map(() => (r() < 0.6 ? (r() < 0.7 ? 1 : 2) : undefined));
    const around = (dx: number, dy: number) => grid[dirs.findIndex((p) => p.dx === dx && p.dy === dy)];
    out.push({ fn: 'wantedBits', args: [grid.map((x) => x ?? null)], ret: t.wantedBits(around) });
  }
  const ts = tilesetFor(3);
  for (const mode of ['corners-and-sides', 'corners', 'sides'] as const) {
    for (let k = 0; k < 30; k++) {
      const want: Record<string, number> = {};
      for (const p of dirs) if (r() < 0.55) want[p.bit] = r() < 0.7 ? 1 : 2;
      const tile = ts.tiles[Math.floor(r() * ts.tiles.length)];
      out.push({ fn: 'mismatch', args: [tile, want, mode], ret: t.mismatch(tile, want, mode) });
      const group = ts.tiles.filter((x) => x.terrain?.id === 1);
      const cur = r() < 0.5 ? group[Math.floor(r() * group.length)].key : undefined;
      const best = t.bestTile(group, want, mode, cur);
      out.push({ fn: 'bestTile', args: [group, want, mode, cur ?? null], ret: best?.key ?? null });
    }
  }
  for (let k = 0; k < 24; k++) {
    const cols = 5 + Math.floor(r() * 4);
    const rows = 4 + Math.floor(r() * 4);
    const cells = mk(cols, rows, () => (r() < 0.55 ? m.makeCell(1 + Math.floor(r() * 14), r() < 0.2 ? TILE_FLIP_X : 0) : 0));
    const mode = (['corners-and-sides', 'corners', 'sides'] as const)[k % 3];
    const set = { ...ts, ...(mode === 'corners-and-sides' ? {} : { terrainMode: mode }) };
    const a = Uint32Array.from(cells);
    const n = t.healCells(a, cols, rows, set, 0, 0, cols - 1, rows - 1);
    out.push({ fn: 'healCells', args: [cells, cols, rows, set, 0, 0, cols - 1, rows - 1], ret: n, out: [Array.from(a)] });
    const [x0, y0] = [Math.floor(r() * cols) - 1, Math.floor(r() * rows) - 1];
    const b = Uint32Array.from(cells);
    const n2 = t.healCells(b, cols, rows, set, x0, y0, x0 + 2, y0 + 2);
    out.push({ fn: 'healCells', args: [cells, cols, rows, set, x0, y0, x0 + 2, y0 + 2], ret: n2, out: [Array.from(b)] });
    const px = Math.floor(r() * cols);
    const py = Math.floor(r() * rows);
    const v = m.makeCell(1 + Math.floor(r() * 14));
    const c = Uint32Array.from(cells);
    const ch = t.placeWithEdges(c, cols, rows, set, px, py, v);
    out.push({ fn: 'placeWithEdges', args: [cells, cols, rows, set, px, py, v], ret: ch, out: [Array.from(c)] });
    const e = Uint32Array.from(cells);
    e[Math.floor(r() * e.length)] ^= 3;
    out.push({ fn: 'changedBox', args: [cells, Array.from(e), cols], ret: t.changedBox(Uint32Array.from(cells), e, cols) });
  }
  out.push({ fn: 'changedBox', args: [[1, 2], [1, 2], 2], ret: null });
  for (const mode of ['corners-and-sides', 'corners', 'sides'] as const) {
    for (const [w, h] of [[8, 8], [16, 12], [4, 4]]) {
      for (let k = 0; k < 6; k++) {
        const px = new Uint8ClampedArray(w * h * 4);
        for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) if (k === 0 || (k === 1 && y > h / 2) || (k === 2 && x < w / 2 && y < h / 2) || (k === 3 && y >= 1 && y < h - 1 && x >= 1 && x < w - 1) || (k === 4 && x > h / 3) || (k === 5 && (x + y) % 2 === 0)) px.set([9, 9, 9, 255], (y * w + x) * 4);
        out.push({ fn: 'guessBits', args: [{ $hex: hex(px) }, w, h, 3, mode], ret: t.guessBits(px, w, h, 3, mode) });
      }
    }
  }
  return out;
}

describe('native tiles goldens', () => {
  afterAll(() => setUidSource(null));
  it.skipIf(!run)('writes the tile reference runs', async () => {
    rmSync(OUT, { recursive: true, force: true });
    mkdirSync(OUT, { recursive: true });
    // The documents the scenes start from get ids of their own (`p~3`), the same every run and never the ones a scene hands out.
    let made = 0;
    setUidSource((p) => `${p}~${++made}`);
    const core = cases();
    const list = scenes();
    setUidSource(null);
    writeFileSync(join(OUT, 'core.json.gz'), gzipSync(Buffer.from(JSON.stringify({ cases: core })), { level: 9 }));
    const all: Awaited<ReturnType<typeof runScene>>[] = [];
    for (const sc of list) all.push(await runScene(sc));
    writeFileSync(join(OUT, 'scenes.json.gz'), gzipSync(Buffer.from(JSON.stringify({ scenes: all })), { level: 9 }));
    // Guards: the scenes did something.
    const by = (nm: string) => all.find((x) => x.name === nm)!;
    const last = (nm: string) => by(nm).after[by(nm).after.length - 1] as { doc: Doc; done: string[]; hints: string[] };
    expect(core.length).toBeGreaterThan(300);
    expect(last('brush-basic').done).toContain('Paint tiles');
    expect(last('fill').done).toContain('Fill with tiles');
    expect(last('edit-open-and-done').done.some((l) => l.startsWith('Edit tile'))).toBe(true);
    expect(last('props-terrain').done.length).toBeGreaterThan(8);
    expect(by('tools-refusals').after.every((x) => (x as { hints: string[] }).hints.length === 1)).toBe(true);
  });
});
