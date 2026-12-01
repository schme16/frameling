// @vitest-environment jsdom
/**
 * Reference files for the native (Rust) Export tileset: today's TypeScript (`src/tiles/export.ts`, `tilesetFiles`) run over a set of
 * tile documents with different settings, written to native/goldens/tiles/.
 *
 * - export.json.gz  every case: { name, doc, settings, frame, files: [{ name, base64 }] }, the files the export made
 * - export-docs/    the documents (`.frameling`), read back by the native tests
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/tiles):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/tilesetExport.gen.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, expect, it } from 'vitest';
import { newDoc, newTilemapDrawing, newTilemapLayer, setUidSource } from '../../src/core/doc';
import { TILE_FLIP_D, TILE_FLIP_X, TILE_FLIP_Y, type Doc, type PixelDrawing } from '../../src/core/format';
import { loadFile, saveFile } from '../../src/io/file';
import { DEFAULT_TILESET_EXPORT, tilesetFiles, type TilesetExportSettings } from '../../src/tiles/export';
import { addTile, ensureTileset, makeCell } from '../../src/tiles/model';
import { addDataLayer, setTileData } from '../../src/tiles/data';
import { addEdgeSet, addTerrain } from '../../src/tiles/terrain';
import { propsDoc, sampleTileDoc } from '../tiles/helpers';

const OUT = join(__dirname, '../../native/goldens/tiles');
const run = process.env.NATIVE_GOLDENS === '1';

/** A tile with a picture that is different at every pixel, so a wrong slot or a wrong edge shows. */
function patterned(doc: Doc, name: string, seed: number): ReturnType<typeof addTile> {
  const t = addTile(doc, { name });
  const d = doc.drawings[t.frames[0].drawingId] as PixelDrawing;
  const n = d.pixels.length / 4;
  for (let p = 0; p < n; p++) d.pixels.set([(seed * 37 + p * 5) & 255, (seed * 91 + p * 11) & 255, (p * 3 + seed) & 255, p % 7 === 0 ? 0 : 255], p * 4);
  return t;
}

/** Two layers of the same name, one hidden and half see-through, a grid that starts off the corner, an animated tile, polygons. */
function levelDoc(): Doc {
  const doc = newDoc({ width: 96, height: 64, name: 'Café "Level": one/2', fps: 8, pixel: { pixelSize: 1 } });
  ensureTileset(doc, 6, 4);
  doc.tileset!.gridX = 3;
  doc.tileset!.gridY = 1;
  const keys = [patterned(doc, 'Floor', 1), patterned(doc, 'Wall', 2), patterned(doc, 'Wide', 3)].map((t) => t.key);
  // The third tile has five frames on a row wider than the picture wants.
  const wide = doc.tileset!.tiles[2];
  for (let i = 0; i < 4; i++) {
    const extra = patterned(doc, `x${i}`, 10 + i);
    wide.frames.push({ drawingId: extra.frames[0].drawingId, duration: i + 2 });
    doc.tileset!.tiles.pop();
  }
  const [floor, wall] = doc.tileset!.tiles;
  // One polygon each way round, and a box.
  floor.collision = { shapes: [{ kind: 'polygon', points: [{ x: 0, y: 4 }, { x: 6, y: 4 }, { x: 6, y: 2 }, { x: 3, y: 0.5 }] }], oneWay: true };
  wall.collision = {
    shapes: [
      { kind: 'polygon', points: [{ x: 0, y: 0 }, { x: 6, y: 0 }, { x: 6, y: 4 }] },
      { kind: 'box', x: 1, y: 1, w: 2.5, h: 2 },
      { kind: 'box', x: 0, y: 0, w: 0, h: 3 },
    ],
  };
  addDataLayer(doc.tileset!, 'weight', 'float');
  addDataLayer(doc.tileset!, 'note', 'string');
  setTileData(doc.tileset!, floor, 'weight', 1.25);
  setTileData(doc.tileset!, wall, 'note', 'a\nb');
  const grass = addTerrain(doc.tileset!, { name: 'Grass: "x"', color: '#5fbf5f' });
  addTerrain(doc.tileset!, { name: 'Dirt', color: '#e0a84a' });
  floor.terrain = { id: grass.id, bits: { top: grass.id, right: grass.id } };

  const make = (name: string, pixelSize: number, visible: boolean, opacity: number, fill: (cells: Uint32Array, cols: number) => void, at: { start: number; length: number }[]) => {
    const layer = newTilemapLayer(name, pixelSize);
    layer.visible = visible;
    layer.opacity = opacity;
    at.forEach((a, i) => {
      const map = newTilemapDrawing(7, 5 + i);
      fill(map.cells, map.columns);
      doc.drawings[map.id] = map;
      layer.cels.push({ id: `${layer.id}-${i}`, start: a.start, length: a.length, drawingId: map.id });
    });
    doc.layers.push(layer);
  };
  make('Ground', 2, true, 0.5, (c, n) => {
    for (let x = 0; x < n; x++) c[4 * n + x] = makeCell(keys[0]);
    c[2 * n + 3] = makeCell(keys[1], TILE_FLIP_X | TILE_FLIP_D);
    c[1 * n + 5] = makeCell(keys[2], TILE_FLIP_Y);
    c[0] = makeCell(999); // a tile that is not there
  }, [{ start: 0, length: 3 }, { start: 3, length: 3 }]);
  make('Ground', 1, false, 1, (c) => {
    c[7] = makeCell(keys[1]);
  }, [{ start: 0, length: 6 }]);
  make('..', 3, true, 0.25, (c) => {
    c[8] = makeCell(keys[0], TILE_FLIP_X);
  }, [{ start: 0, length: 6 }]);
  doc.length = 6;
  return doc;
}

function soloDoc(): Doc {
  const doc = newDoc({ width: 32, height: 32, name: 'solo', pixel: { pixelSize: 1 } });
  ensureTileset(doc, 5, 7);
  patterned(doc, 'Only', 4);
  return doc;
}

function emptyDoc(): Doc {
  const doc = newDoc({ width: 32, height: 32, name: 'Nothing here', pixel: { pixelSize: 1 } });
  ensureTileset(doc, 8, 8);
  return doc;
}

function sidesDoc(mode: 'sides' | 'corners'): Doc {
  const doc = propsDoc();
  doc.tileset!.terrainMode = mode;
  return doc;
}

/** A small tileset for the Electron | native pictures of the Tileset panel: a wall, a ledge, an animated tile, grass with its edges, values and terrains. */
function panelDoc(): Doc {
  const { doc } = sampleTileDoc();
  const ts = doc.tileset!;
  ts.tiles[0].collision = { shapes: [{ kind: 'box', x: 0, y: 0, w: 8, h: 8 }] };
  ts.tiles[1].collision = { shapes: [{ kind: 'box', x: 0, y: 0, w: 8, h: 3 }], oneWay: true };
  addDataLayer(ts, 'damage', 'int');
  addDataLayer(ts, 'slippery', 'bool');
  setTileData(ts, ts.tiles[0], 'damage', 4);
  const g = addTerrain(ts, { name: 'Grass', color: '#5fbf5f' });
  addTerrain(ts, { name: 'Dirt', color: '#e0a84a' });
  ts.tiles[0].terrain = { id: g.id, bits: { top: g.id, right: g.id, 'top-right': g.id } };
  return doc;
}

const all: Partial<TilesetExportSettings> = { godot: true, godotScene: true, json: true, tiled: true };

describe('native tileset export goldens', () => {
  it.runIf(run)('writes export.json.gz and the documents', () => {
    let n = 0;
    setUidSource((p) => `${p}${++n}`);
    const cases: { name: string; doc: string; settings: TilesetExportSettings; frame: number; files: { name: string; base64: string }[] }[] = [];
    const docs: Record<string, Doc> = { sample: sampleTileDoc().doc, props: propsDoc(), 'props-sides': sidesDoc('sides'), 'props-corners': sidesDoc('corners'), level: levelDoc(), solo: soloDoc(), empty: emptyDoc() };
    mkdirSync(join(OUT, 'export-docs'), { recursive: true });
    // Exported as they come back from the file, which is how the native side reads them (the loader puts a terrain's edges in its own order).
    for (const [name, doc] of Object.entries(docs)) {
      const bytes = saveFile(doc);
      writeFileSync(join(OUT, 'export-docs', `${name}.frameling`), bytes);
      docs[name] = loadFile(bytes).doc;
    }
    const take = (name: string, doc: string, patch: Partial<TilesetExportSettings>, frame = 0) => {
      const settings = { ...DEFAULT_TILESET_EXPORT, ...patch };
      const files = tilesetFiles(docs[doc], settings, frame).map((f) => ({ name: f.name, base64: Buffer.from(f.bytes).toString('base64') }));
      cases.push({ name, doc, settings, frame, files });
    };
    take('sample plain', 'sample', {});
    take('sample everything', 'sample', all);
    take('sample wide pad extrude scale', 'sample', { ...all, columns: 2, padding: 1, extrude: 1, scale: 2, godotPath: 'game/art/tiles.png' });
    take('sample columns 5 scale 3', 'sample', { ...all, columns: 5, scale: 3, extrude: 2, godotPath: 'res://levels\\tiles\\ground.png' });
    take('props plain', 'props', {});
    take('props everything', 'props', all);
    take('props scale 3', 'props', { ...all, scale: 3, padding: 2 });
    take('props sides', 'props-sides', all);
    take('props corners', 'props-corners', { ...all, scale: 2 });
    for (const frame of [0, 2, 3, 5, 9]) take(`level frame ${frame}`, 'level', { ...all, columns: 4, padding: 1 }, frame);
    take('level scale 2', 'level', { ...all, scale: 2, extrude: 1, godotPath: '/art/lvl.png' });
    take('level godot only', 'level', { godot: true, godotScene: false });
    take('level scene only', 'level', { godot: false, godotScene: true });
    take('level nothing extra', 'level', { godot: false, godotScene: false });
    take('solo everything', 'solo', all);
    take('empty everything', 'empty', all);
    expect(cases.length).toBeGreaterThanOrEqual(20);
    writeFileSync(join(OUT, 'export.json.gz'), gzipSync(Buffer.from(JSON.stringify(cases))));
    writeFileSync(join(OUT, 'panel-doc.frameling'), saveFile(panelDoc()));
    setUidSource(null);
  });
});
