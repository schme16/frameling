// @vitest-environment jsdom
/**
 * Reference runs for native/crates/fl-import: today's importers (Aseprite, layered files, pictures, video plans, SVG and the rest)
 * run on small files built right here, with the resulting document beside the bytes that made it, so the native app can be held to
 * the very same documents. Pixel arrays become { bytes, fnv } and the ids come from a counter, so a run is the same every time.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/imports.gen.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { newDoc, setUidSource } from '../../src/core/doc';
import type { Doc } from '../../src/core/format';
import { produce } from 'immer';
import { asepriteDoc, asepritePieces, mergePieces } from '../../src/aseprite/convert';
import { parseAseprite } from '../../src/aseprite/parse';
import { writePsd, type PsdLayer } from '../../src/export/psd';
import { layeredPieces } from '../../src/import/layered/build';
import { readLayered } from '../../src/import/layered/read';
import { centreOn, docFromPieces, addPieces } from '../../src/import/pieces';
import { cutPicture, defaultCut, spriteDoc, spriteInto, type BuildOptions, type Sprite } from '../../src/pixel/import/build';
import type { Picture } from '../../src/pixel/import/picture';
import { defaultAuto, defaultGrid } from '../../src/pixel/import/slicing';
import { readSheetJson } from '../../src/pixel/import/sheetJson';
import { sequenceSprite } from '../../src/import/sequence/read';
import { foundSummary as seqFound, gapsIn, naturalCompare, planSequence, runOf, sequenceReport } from '../../src/import/sequence/plan';
import { estimateBytes, foundSummary as vidFound, frameCount, frameCountUncapped, frameSize, frameTimes, landingFrames, lastHold, mb, secondsText, sizeWarning, tidyRequest, videoReport } from '../../src/import/video/plan';
import { buildPsd, runStyle, solid as psdSolid, typeLayer, type TestLayer, type TypeRun } from '../import/psdBuilder';
import { readPsd } from '../../src/import/layered/psd';
import { importSvg, svgTextOf } from '../../src/import/svg/convert';
import { gzipSync, strToU8, zipSync } from 'fflate';
import { craftCounts, craftDoc, craftPieces } from '../../src/import/craft/build';
import { readVectorcraft } from '../../src/import/craft/vectorcraft';
import { encodePng } from '../../src/io/png';
import { fakeHash, pcraft, rasterLayer, solidTile, zstdRaw } from '../import/craftBuilder';
import { vectorPieces } from '../../src/import/pieces';
import { settleText, type FontEnv } from '../../src/import/layered/psdfonts';
import { readFileSync } from 'node:fs';
import { aseFile, celChunk, celExtraChunk, layerChunk, oldPaletteChunk, paletteChunk, profileChunk, rgbaImage, sliceChunk, tagsChunk, tilesetChunk, userChunk } from '../aseprite/writer';

const OUT = join(__dirname, '../../native/goldens/import');
const run = process.env.NATIVE_GOLDENS === '1';

function fnv(bytes: ArrayLike<number>): string {
  let h = 0x811c9dc5;
  for (let i = 0; i < bytes.length; i++) {
    h ^= bytes[i];
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return h.toString(16).padStart(8, '0');
}

/** The document as plain JSON: byte arrays become { bytes, fnv }, other typed arrays plain lists. */
function plain(v: unknown): unknown {
  return JSON.parse(
    JSON.stringify(v, (_k, x) => {
      if (x instanceof Uint8Array || x instanceof Uint8ClampedArray) return { bytes: x.length, fnv: fnv(x) };
      if (x instanceof Float32Array || x instanceof Int32Array || x instanceof Uint32Array) return Array.from(x);
      return x;
    }),
  );
}

const counter = () => {
  let n = 0;
  setUidSource((p) => `${p}${++n}`);
};

function write(dir: string, name: string, v: unknown) {
  mkdirSync(join(OUT, dir), { recursive: true });
  writeFileSync(join(OUT, dir, name), typeof v === 'string' || v instanceof Uint8Array ? (v as string) : JSON.stringify(v, null, 1) + '\n');
}

type RGBA = [number, number, number, number];
const solid = (w: number, h: number, c: RGBA) => rgbaImage(w, h, () => c);
const pal: [number, number, number, number?][] = [[0, 0, 0, 0], [255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 0]];

/** Every Aseprite case: the file's bytes and what it makes. */
function aseCases(): Record<string, Uint8Array> {
  const cases: Record<string, Uint8Array> = {};
  const a = rgbaImage(3, 2, (x, y) => [x * 80, y * 100, 10, 255]);
  const b = rgbaImage(2, 2, (x, y) => [200, x * 50, y * 50, x === 0 && y === 0 ? 0 : 255]);
  cases.rgba = aseFile({
    width: 6, height: 5, depth: 32, flags: 1,
    frames: [
      { duration: 100, chunks: [profileChunk(), paletteChunk(pal), layerChunk({ name: 'Back', opacity: 128 }), layerChunk({ name: 'Front', blend: 1, opacity: 255 }), layerChunk({ name: 'Hidden', flags: 2 }),
        celChunk({ layer: 0, kind: 'image', x: 1, y: 2, width: 3, height: 2, data: a }), celChunk({ layer: 1, kind: 'raw', x: -1, y: 0, width: 2, height: 2, data: b, opacity: 100 }), celChunk({ layer: 2, kind: 'image', width: 1, height: 1, data: [9, 9, 9, 255] })] },
      { duration: 100, chunks: [celChunk({ layer: 0, kind: 'linked', link: 0 }), celChunk({ layer: 1, kind: 'image', x: 3, y: 3, width: 2, height: 2, data: b })] },
      { duration: 200, chunks: [celChunk({ layer: 0, kind: 'image', width: 1, height: 1, data: [1, 2, 3, 255] })] },
    ],
  });
  cases.gray = aseFile({ width: 2, height: 2, depth: 16, frames: [{ duration: 100, chunks: [layerChunk({ name: 'g' }), celChunk({ layer: 0, kind: 'image', width: 2, height: 2, data: [10, 255, 200, 255, 50, 0, 90, 128] })] }] });
  cases.indexed = aseFile({ width: 3, height: 3, depth: 8, transparentIndex: 0, frames: [{ duration: 100, chunks: [paletteChunk([...pal, [9, 9, 9, 128]]), layerChunk({ name: 'i' }), celChunk({ layer: 0, kind: 'image', width: 3, height: 3, data: [0, 1, 2, 3, 4, 5, 6, 1, 0] })] }] });
  cases['indexed-background'] = aseFile({ width: 2, height: 1, depth: 8, transparentIndex: 2, frames: [{ duration: 100, chunks: [paletteChunk(pal), layerChunk({ name: 'bg', flags: 11 }), layerChunk({ name: 'top' }), celChunk({ layer: 0, kind: 'image', width: 2, height: 1, data: [2, 1] }), celChunk({ layer: 1, kind: 'image', width: 2, height: 1, data: [2, 1] })] }] });
  cases['old-palette'] = aseFile({ width: 1, height: 1, depth: 8, frames: [{ duration: 100, chunks: [oldPaletteChunk([[0, 0, 0], [63, 32, 0]], 0x0011), layerChunk({ name: 'i' }), celChunk({ layer: 0, kind: 'image', width: 1, height: 1, data: [1] })] }] });
  cases['palette-changes'] = aseFile({
    width: 1, height: 1, depth: 8,
    frames: [
      { duration: 100, chunks: [paletteChunk([[0, 0, 0], [1, 1, 1]]), layerChunk({ name: 'i' }), celChunk({ layer: 0, kind: 'image', width: 1, height: 1, data: [1] })] },
      { duration: 100, chunks: [paletteChunk([[0, 0, 0], [2, 2, 2]]), celChunk({ layer: 0, kind: 'image', width: 1, height: 1, data: [1] })] },
    ],
  });
  const img = solid(2, 2, [10, 20, 30, 255]);
  const cel = (layer: number) => celChunk({ layer, kind: 'image', width: 2, height: 2, data: img });
  cases.groups = aseFile({
    width: 2, height: 2, depth: 32, flags: 3,
    frames: [{ duration: 100, chunks: [layerChunk({ name: 'Solo' }), layerChunk({ name: 'Outer', type: 1, opacity: 128, blend: 1 }), layerChunk({ name: 'A', level: 1, opacity: 200 }), layerChunk({ name: 'Inner', type: 1, level: 1, opacity: 128, flags: 2 }),
      layerChunk({ name: 'B', level: 2 }), layerChunk({ name: 'Ref', flags: 3 | 64 }), layerChunk({ name: 'Locked', flags: 1 }), layerChunk({ name: 'Sub', blend: 17 }), layerChunk({ name: 'Div', blend: 18 }), layerChunk({ name: 'Odd', blend: 30 }),
      cel(0), cel(2), cel(4), cel(5), cel(6), cel(7), cel(8), cel(9)] }],
  });
  const deep = [];
  for (let i = 0; i < 10; i++) deep.push(layerChunk({ name: `G${i}`, type: 1, level: i, opacity: i === 9 ? 128 : 255 }));
  deep.push(layerChunk({ name: 'Leaf', level: 10 }));
  cases.deep = aseFile({ width: 1, height: 1, depth: 32, flags: 3, frames: [{ duration: 100, chunks: [...deep, celChunk({ layer: 10, kind: 'image', width: 1, height: 1, data: [1, 1, 1, 255] })] }] });
  cases['no-opacity-flag'] = aseFile({ width: 2, height: 2, depth: 32, flags: 0, frames: [{ duration: 100, chunks: [layerChunk({ name: 'A', opacity: 10 }), cel(0)] }] });
  cases.tags = aseFile({
    width: 1, height: 1, depth: 32,
    frames: [
      { duration: 100, chunks: [layerChunk({ name: 'x' }), userChunk({ text: 'layer note', props: { solid: true, weight: 7, kind: 'wall' } }), celChunk({ layer: 0, kind: 'image', width: 1, height: 1, data: [1, 1, 1, 255] }), userChunk({ text: 'cel note' }),
        tagsChunk([{ from: 0, to: 1, name: 'idle' }, { from: 1, to: 3, direction: 1, name: 'back', color: [1, 2, 3] }, { from: 2, to: 3, direction: 2, repeat: 3, name: 'bounce' }, { from: 0, to: 3, direction: 3, repeat: 1, name: 'both' }]),
        userChunk({ text: 'tag one', color: [10, 20, 30, 255] }), userChunk({}), userChunk({ text: 'tag three' }),
        sliceChunk({ name: 'hitbox', keys: [{ frame: 0, x: 1, y: 2, w: 3, h: 4 }] }),
        sliceChunk({ name: 'panel', nine: true, pivot: true, keys: [{ frame: 0, x: 0, y: 0, w: 8, h: 8, center: [2, 2, 4, 4], pivot: [1, 1] }] }),
        sliceChunk({ name: 'walker', keys: [{ frame: 0, x: 0, y: 0, w: 2, h: 2 }, { frame: 2, x: 4, y: 1, w: 2, h: 3 }] })] },
      { duration: 100, chunks: [] }, { duration: 100, chunks: [] }, { duration: 100, chunks: [] },
    ],
  });
  const tw = 2;
  const tile = (c: RGBA) => solid(tw, tw, c);
  const tiles = [...tile([0, 0, 0, 0]), ...tile([255, 0, 0, 255]), ...rgbaImage(2, 2, (x, y) => [0, x * 255, y * 255, 255])];
  const ts = tilesetChunk({ tileWidth: 2, tileHeight: 2, count: 3, data: tiles, name: 'Ground' });
  const mk = (tilesData: number[], x = 0, y = 0, opacity = 255, w = 2, h = 2, grid?: [number, number, number, number]) =>
    aseFile({ ...(grid ? { grid } : {}), width: 6, height: 4, depth: 32, frames: [{ duration: 100, chunks: [ts, layerChunk({ name: 'Map', type: 2, tileset: 0 }), celChunk({ layer: 0, kind: 'tilemap', width: w, height: h, tiles: tilesData, x, y, opacity })] }] });
  cases['tiles-flips'] = mk([0, 1, 2 | 0x20000000, 2 | 0x40000000 | 0x80000000]);
  cases['tiles-placed'] = mk([1, 1], 2, 2, 255, 2, 1);
  cases['tiles-grid'] = mk([1, 2, 0, 1], 3, 1, 255, 2, 2, [1, 1, 2, 2]);
  cases['tiles-offgrid'] = mk([1, 2, 0, 1], 1, 1);
  cases['tiles-seethrough'] = mk([1, 2, 0, 1], 0, 0, 100);
  cases.reference = aseFile({ width: 4, height: 4, depth: 32, frames: [{ duration: 100, chunks: [layerChunk({ name: 'ref', flags: 3 | 64 }), celChunk({ layer: 0, kind: 'image', width: 1, height: 1, data: [50, 60, 70, 255] }), celExtraChunk(1, 1, 2, 2)] }] });
  cases.cropped = aseFile({ width: 2, height: 2, depth: 32, frames: [{ duration: 100, chunks: [layerChunk({ name: 'x' }), celChunk({ layer: 0, kind: 'image', x: 1, y: 1, width: 3, height: 3, data: solid(3, 3, [1, 1, 1, 255]) })] }] });
  cases.gaps = aseFile({
    width: 1, height: 1, depth: 32,
    frames: [
      { duration: 100, chunks: [layerChunk({ name: 'x' }), celChunk({ layer: 0, kind: 'image', width: 1, height: 1, data: [1, 2, 3, 255] })] },
      { duration: 100, chunks: [] },
      { duration: 100, chunks: [celChunk({ layer: 0, kind: 'linked', link: 0 })] },
    ],
  });
  const one = (durs: number[]) => aseFile({ width: 1, height: 1, depth: 32, speed: 70, frames: durs.map((d, i) => ({ duration: d, chunks: i ? [] : [layerChunk({ name: 'x' }), celChunk({ layer: 0, kind: 'image', width: 1, height: 1, data: [1, 2, 3, 255] })] })) });
  cases['timing-odd'] = one([30, 60, 40, 100, 100]);
  cases['timing-fits'] = one([100, 100, 200]);
  cases['timing-header'] = one([0, 0, 140]);
  cases['timing-50'] = one([50, 50, 50, 100, 50]);
  cases['old-count'] = aseFile({ width: 1, height: 1, depth: 32, frames: [{ duration: 100, oldCountOnly: true, chunks: [layerChunk({ name: 'x' }), celChunk({ layer: 0, kind: 'image', width: 1, height: 1, data: [1, 2, 3, 255] })] }] });
  cases['pixel-ratio'] = aseFile({ width: 1, height: 1, depth: 32, pixelWidth: 2, pixelHeight: 1, frames: [{ duration: 100, chunks: [layerChunk({ name: 'x' }), celChunk({ layer: 0, kind: 'image', width: 1, height: 1, data: [1, 2, 3, 255] })] }] });
  return cases;
}

describe.skipIf(!run)('write the import goldens', () => {
  it('aseprite', () => {
    const files = aseCases();
    // The slime the help picture opens: a real file made by Aseprite itself.
    files['slime-bounce'] = new Uint8Array(readFileSync(join(__dirname, '../../scripts/docs/help/assets/slime-bounce.aseprite')));
    const out: Record<string, unknown> = {};
    for (const [name, bytes] of Object.entries(files)) {
      write('aseprite', `${name}.aseprite`, bytes);
      counter();
      const made = asepriteDoc(parseAseprite(bytes), 'sprite');
      out[name] = { doc: plain(made.doc), notes: made.notes };
    }
    // Adding one to an open drawing.
    const tile = solid(2, 2, [7, 7, 7, 255]);
    const addBytes = aseFile({
      width: 2, height: 2, depth: 32,
      frames: [
        { duration: 100, chunks: [paletteChunk([[1, 2, 3], [4, 5, 6]]), tilesetChunk({ tileWidth: 2, tileHeight: 2, count: 2, data: [...solid(2, 2, [0, 0, 0, 0]), ...tile] }), layerChunk({ name: 'Map', type: 2 }), layerChunk({ name: 'Pic' }),
          celChunk({ layer: 0, kind: 'tilemap', width: 1, height: 1, tiles: [1] }), celChunk({ layer: 1, kind: 'image', width: 2, height: 2, data: tile }), userChunk({ text: 'x' })] },
        { duration: 100, chunks: [tagsChunk([{ from: 0, to: 1, name: 'go' }])] },
      ],
    });
    write('aseprite', 'add.aseprite', addBytes);
    counter();
    const file = parseAseprite(addBytes);
    const target = asepriteDoc(parseAseprite(addBytes), 'base').doc;
    const host: Doc = { ...target, layers: [target.layers[1]], fps: 24, length: 2, clips: [], palette: { name: 'mine', colors: ['#010203', '#aaaaaa'] }, ext: {} };
    host.tileset = { tileWidth: 2, tileHeight: 2, tiles: [{ key: 1, name: 'x', frames: [] }, { key: 5, name: 'y', frames: [] }], nextKey: 6 };
    const hostBefore = plain(host);
    counter();
    const p = asepritePieces(file, 'add', { width: 4, height: 4, fps: 24, tileset: host.tileset });
    const after = produce(host, (d) => mergePieces(d as Doc, p, 'add.aseprite'));
    out.add = { host: hostBefore, name: 'add.aseprite', stem: 'add', target: { width: 4, height: 4, fps: 24 }, after: plain(after), notes: p.notes, fps: p.fps, length: p.length };
    write('aseprite', 'cases.json', out);
    expect(Object.keys(out).length).toBeGreaterThan(20);
  });
});

/** Every Photoshop case: the file's bytes. */
function psdCases(): Record<string, Uint8Array> {
  const cases: Record<string, Uint8Array> = {};
  const W = 6;
  const H = 4;
  const pic = (r: number, g: number, b: number, w = W, h = H) => {
    const px = new Uint8ClampedArray(w * h * 4);
    for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) px.set(x === 0 ? [0, 0, 0, 0] : [r, g, b, 255], (y * w + x) * 4);
    return { width: w, height: h, pixels: px };
  };
  const layers: PsdLayer[] = [
    { name: 'Back', image: pic(255, 0, 0), opacity: 1, blend: 'normal' },
    { name: '</Layer group>', opacity: 1, blend: 'normal', group: 'end' },
    { name: 'Inside', image: pic(0, 255, 0), opacity: 0.5, blend: 'multiply', hidden: true, clipping: true },
    { name: 'Folder', opacity: 0.75, blend: 'screen', group: 'open' },
    { name: 'Front', image: pic(0, 0, 255), opacity: 1, blend: 'normal' },
  ];
  cases.writer = writePsd(W, H, layers, pic(0, 0, 255));
  const plane = Uint8Array.from({ length: 12 }, (_, i) => (i * 21) & 255);
  for (const c of [0, 1, 2, 3] as const) {
    for (const depth of [8, 16] as const) {
      const channels = [
        { id: 0, plane, compression: c },
        { id: 1, plane: plane.map((v) => 255 - v), compression: c },
        { id: 2, plane: new Uint8Array(12).fill(7), compression: c },
        { id: -1, plane: new Uint8Array(12).fill(200), compression: c },
      ];
      cases[`pack-${c}-${depth}`] = buildPsd({ width: 4, height: 3, depth, lr16: depth === 16, layers: [{ name: 'L', top: 0, left: 0, bottom: 3, right: 4, channels }] });
    }
  }
  const over: TestLayer = { name: 'Over', top: -1, left: -2, bottom: 3, right: 4, channels: psdSolid(6, 4, 10, 20, 30) };
  const gone: TestLayer = { name: 'Gone', top: 50, left: 50, bottom: 52, right: 52, channels: psdSolid(2, 2, 1, 2, 3) };
  cases.edges = buildPsd({ width: W, height: H, layers: [over, gone] });
  const mask = { top: 1, left: 1, bottom: 3, right: 3, def: 0, plane: Uint8Array.from([255, 0, 128, 255]) };
  cases.masked = buildPsd({ width: 4, height: 4, layers: [{ name: 'Masked', top: 0, left: 0, bottom: 4, right: 4, channels: psdSolid(4, 4, 9, 9, 9), mask }] });
  const mbase = { top: 0, left: 0, bottom: 2, right: 2, def: 255, plane: Uint8Array.from([0, 0, 0, 0]) };
  for (const flags of [0, 2, 4]) cases[`mask-flags-${flags}`] = buildPsd({ width: 2, height: 2, layers: [{ name: 'M', top: 0, left: 0, bottom: 2, right: 2, channels: psdSolid(2, 2, 1, 1, 1), mask: { ...mbase, flags } }] });
  cases.names = buildPsd({ width: 2, height: 2, layers: [{ name: 'Café ☕', channels: psdSolid(0, 0, 0, 0, 0) }, { name: 'Plain', unicode: false, channels: psdSolid(0, 0, 0, 0, 0) }] });
  const planes = [0, 1, 2].map((v) => new Uint8Array(6).fill(v * 40));
  cases.flat = buildPsd({ width: 3, height: 2, layers: [], merged: { planes } });
  cases['flat-rle'] = buildPsd({ width: 3, height: 2, layers: [], merged: { planes, compression: 1 } });
  cases.grey = buildPsd({ width: 2, height: 1, mode: 1, layers: [{ name: 'G', top: 0, left: 0, bottom: 1, right: 2, channels: [{ id: 0, plane: Uint8Array.from([10, 200]) }] }] });
  const quiet = (name: string, extra: Partial<TestLayer> = {}): TestLayer => ({ name, top: 0, left: 0, bottom: 2, right: 2, channels: psdSolid(2, 2, 5, 5, 5), ...extra });
  cases.leftovers = buildPsd({
    width: 4, height: 4,
    layers: [quiet('Photo'), { name: 'Levels 1', tags: [{ key: 'levl' }] }, { name: 'Curves 1', tags: [{ key: 'curv' }] }, { name: 'Colour fill', tags: [{ key: 'SoCo' }] }, quiet('Title', { tags: [{ key: 'TySh' }] }), quiet('Logo', { tags: [{ key: 'SoLd' }] }),
      quiet('Glow', { tags: [{ key: 'lrFX' }] }), quiet('Shape 1', { tags: [{ key: 'vmsk' }] }), quiet('Burned', { blend: 'lbrn' }), quiet('Vivid', { blend: 'vLit' }), quiet('Title 2', { tags: [{ key: 'TySh' }] }), quiet('Title 3', { tags: [{ key: 'TySh' }] }), quiet('Title 4', { tags: [{ key: 'TySh' }] }), quiet('Title 5', { tags: [{ key: 'TySh' }] })],
  });
  cases['fill-opacity'] = buildPsd({ width: 2, height: 2, layers: [quiet('Soft', { opacity: 255, tags: [{ key: 'iOpa', data: Uint8Array.from([128, 0, 0, 0]) }] })] });
  cases['group-styles'] = buildPsd({ width: 2, height: 2, layers: [{ name: '</Layer group>', section: 3 }, quiet('In'), { name: 'Group', section: 1, sectionBlend: 'pass', tags: [{ key: 'lfx2' }] }] });
  cases.orphans = buildPsd({ width: 2, height: 2, layers: [{ name: 'Orphan', section: 1 }, { name: '</Layer group>', section: 3 }, quiet('Lost')] });
  cases['nested-blends'] = buildPsd({ width: 2, height: 2, layers: [{ name: '</Layer group>', section: 3 }, { name: '</Layer group>', section: 3 }, quiet('Deep', { blend: 'mul ', clipping: true }), { name: 'Inner', section: 2, sectionBlend: 'scrn', opacity: 128 }, quiet('Mid', { hidden: true, opacity: 100 }), { name: 'Outer', section: 1, sectionBlend: 'lbrn' }, quiet('Top', { blend: 'hLit' })] });
  cases['group-mask'] = buildPsd({ width: 2, height: 2, layers: [{ name: '</Layer group>', section: 3 }, quiet('In'), { name: 'Masked group', section: 1, sectionBlend: 'norm', channels: [{ id: -2, plane: Uint8Array.from([255]) }], mask: { top: 0, left: 0, bottom: 1, right: 1, def: 0, plane: Uint8Array.from([255]) } }] });
  // Photoshop text: every kind of type layer, with the fonts and the box widths worked out the same way each time.
  const plainRun = (size: number, extra: Partial<Parameters<typeof runStyle>[0]> = {}): TypeRun[] => [{ length: 100, style: runStyle({ ...extra, size }) }];
  const para = { shapeType: 1 as const, box: [0, 0, 300, 100], transform: [1, 0, 0, 1, 50, 40] };
  cases['text-basic'] = buildPsd({
    width: 400,
    height: 300,
    layers: [
      typeLayer('Title', { text: 'Hello\rWorld\r', transform: [2, 0, 0, 2, 100, 60], runs: plainRun(20, { color: [1, 0.5, 0], tracking: 50, fauxBold: true, leading: 30 }), fonts: ['Montserrat-Light'], justification: 2 }),
      typeLayer('Turned', { transform: [0, 1, -1, 0, 50, 40], runs: plainRun(10) }),
      typeLayer('Wide', { transform: [3, 0, 0, 1.5, 0, 0], runs: plainRun(10) }),
      typeLayer('Tilted', { transform: [0.98, -0.19, 0.19, 0.98, 107.31, 68.6], runs: plainRun(18) }),
      typeLayer('Plain', {}, { top: 0, left: 0, bottom: 0, right: 0, channels: [] }),
      typeLayer('Soft', {}, { hidden: true, opacity: 128, blend: 'mul ', clipping: true }),
      (() => {
        const l = typeLayer('Faded', {});
        return { ...l, tags: [...(l.tags ?? []), { key: 'iOpa', data: Uint8Array.from([100, 0, 0, 0]) }] };
      })(),
    ],
  });
  cases['text-paragraph'] = buildPsd({
    width: 400,
    height: 300,
    layers: [
      typeLayer('Left', { ...para, runs: plainRun(20), text: 'one two three four five six seven eight nine ten eleven twelve\r' }),
      typeLayer('Centre', { ...para, justification: 2, runs: plainRun(20), text: 'one two three four five six seven eight nine ten eleven twelve\r' }),
      typeLayer('Right', { ...para, justification: 1, runs: plainRun(20), text: 'one two three four five six\rseven eight nine ten eleven twelve thirteen\r' }),
      typeLayer('Turned', { ...para, transform: [0, 1, -1, 0, 50, 40], runs: plainRun(20) }),
      typeLayer('Short', { ...para, runs: plainRun(20), text: 'Hi\r' }),
      typeLayer('Spaced', { ...para, runs: plainRun(20, { tracking: 100 }), text: 'a  b   c dddd eeeeeee fffffffffff gggggggggggggg\r' }),
    ],
  });
  cases['text-styles'] = buildPsd({
    width: 400,
    height: 300,
    layers: [
      typeLayer('Caps', { text: 'make it loud\r', runs: plainRun(20, { caps: 2 }) }),
      typeLayer('Mixed', { text: 'Big small\r', runs: [{ length: 4, style: runStyle({ size: 40, font: 0 }) }, { length: 6, style: runStyle({ size: 12, font: 1, color: [1, 0, 0] }) }] }),
      typeLayer('Mixed 2', { text: 'Big small\r', runs: [{ length: 4, style: runStyle({ size: 40, font: 0 }) }, { length: 6, style: runStyle({ size: 12, font: 1, color: [1, 0, 0] }) }] }),
      typeLayer('Under', { runs: plainRun(10, { underline: true }) }),
      typeLayer('Under 2', { runs: plainRun(10, { underline: true }) }),
      typeLayer('Struck', { runs: plainRun(10, { strike: true }) }),
      typeLayer('Small', { runs: plainRun(10, { caps: 1 }) }),
      typeLayer('Justified', { justification: 3, runs: plainRun(10) }),
      typeLayer('Accents', { text: 'Héllo wörld こんにちは\r', runs: plainRun(16) }),
      typeLayer('Last run open', { text: 'abcdef\r', runs: [{ length: 3, style: runStyle({ size: 30 }) }, { length: 0, style: runStyle({ size: 10 }) }] }),
      typeLayer('Short runs', { text: 'abcdefgh\r', runs: [{ length: 2, style: runStyle({ size: 10 }) }] }),
    ],
  });
  cases['text-pictures'] = buildPsd({
    width: 100,
    height: 100,
    layers: [
      typeLayer('Bent', { warp: true }),
      typeLayer('Bent 2', { warp: true }),
      typeLayer('Tall', { vertical: true }),
      typeLayer('Masked', {}, { mask: { top: 4, left: 8, bottom: 6, right: 12, def: 255, plane: new Uint8Array(8).fill(255) } }),
      typeLayer('Broken', { noEngine: true }),
      typeLayer('Broken 2', { noEngine: true }),
      { name: 'Not text', top: 0, left: 0, bottom: 2, right: 2, channels: psdSolid(2, 2, 5, 5, 5), tags: [{ key: 'TySh', data: Uint8Array.from([0, 2, 0, 0]) }] },
    ],
  });
  const fontsAll = ['Georgia-Bold', 'CourierNewPSMT', 'Montserrat-BoldItalic', 'ComicSansMS', 'Garamond-Italic', 'Missing-Font', 'DejaVuSans-Bold', 'ArialMT'];
  cases['text-fonts'] = buildPsd({
    width: 400,
    height: 300,
    layers: fontsAll.map((f, i) => typeLayer(`Font ${i}`, { fonts: fontsAll, runs: plainRun(14, { font: i }), text: `Words ${i}\r` })),
  });
  cases['text-group'] = buildPsd({
    width: 100,
    height: 100,
    layers: [{ name: '</Layer group>', section: 3 }, typeLayer('Inside', { runs: plainRun(12) }), { name: 'Words', section: 1, sectionBlend: 'norm' }, typeLayer('Outside', { runs: plainRun(12) })],
  });
  return cases;
}

/** No font but the two Frameling ships, and every letter 10 wide: the same answer on any computer. */
const NONE_HERE: FontEnv = { has: () => false, measure: (t) => t.length * 10 };
const SOME_HERE: FontEnv = { has: (f) => ['montserrat', 'georgia', 'courier new', 'arial'].includes(f.toLowerCase()), measure: (t) => t.length * 7 };
const readSettled = (bytes: Uint8Array, env: FontEnv) => {
  const f = readPsd(bytes);
  settleText(f, env);
  return f;
};


const SVG = (inner: string, attrs = 'width="100" height="60" viewBox="0 0 100 60"') => `<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" ${attrs}>${inner}</svg>`;

/** Every SVG case: the text of the file. */
function svgCases(): Record<string, string> {
  const c: Record<string, string> = {};
  c.shapes = SVG(`<rect x="5" y="5" width="30" height="20" fill="#ff0000"/><rect x="40" y="5" width="30" height="20" rx="5" fill="blue" stroke="#000" stroke-width="2"/><circle cx="20" cy="40" r="10" fill="rgb(0,255,0)"/><ellipse cx="60" cy="40" rx="15" ry="8" fill="hsl(200, 50%, 50%)" opacity="0.5"/><line x1="0" y1="0" x2="100" y2="60" stroke="red"/><polygon points="80,10 95,10 90,25" fill="#0f0"/><polyline points="5,50 15,55 25,50" fill="none" stroke="#333" stroke-linecap="round" stroke-linejoin="bevel"/>`);
  c.paths = SVG(`<path d="M10 10 L50 10 L50 30 Z" fill="#123"/><path d="M10,40 h20 v10 h-20 z m30,0 q10,-10 20,0 t20,0 c5,5 10,5 15,0 s10,-5 15,0" fill="none" stroke="black"/><path d="M5 5 a10 10 0 0 1 20 0 a10 10 0 1 0 -20 0 z" fill="orange"/><path d="M 70 30 A 20 10 30 0 1 90 50" stroke="green" fill="none"/><path d="M1 1 L 5 5 X"/>`);
  c.transforms = SVG(`<g transform="translate(10 10) rotate(30)"><rect width="20" height="10" fill="#f0f"/></g><g transform="scale(2)"><circle cx="10" cy="10" r="5" fill="teal" stroke="navy" stroke-width="1"/></g><g transform="matrix(1 0.2 0 1 5 5) skewX(10)"><rect x="30" y="30" width="10" height="10" fill="gold"/></g><rect width="5" height="5" transform="rotate(45 50 50)" fill="red"/><rect width="5" height="5" transform="bogus(3)" fill="red"/>`);
  c.gradients = SVG(`<defs><linearGradient id="a" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#f00"/><stop offset="1" stop-color="#00f" stop-opacity="0.5"/></linearGradient><linearGradient id="b" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="100" y2="0" xlink:href="#a"/><radialGradient id="r" cx="0.5" cy="0.5" r="0.5" fx="0.2"><stop offset="0" stop-color="#fff"/><stop offset="50%" stop-color="#0f0"/><stop offset="1" stop-color="#000"/></radialGradient><linearGradient id="one"><stop offset="0" stop-color="#abc"/></linearGradient><linearGradient id="rep" spreadMethod="repeat"><stop offset="0" stop-color="#fff"/><stop offset="1" stop-color="#000"/></linearGradient></defs><rect width="40" height="20" fill="url(#a)"/><rect y="25" width="40" height="20" fill="url(#b)" stroke="url(#r)" stroke-width="3"/><circle cx="70" cy="30" r="20" fill="url(#r)"/><rect x="45" width="10" height="10" fill="url(#one)"/><rect x="45" y="12" width="10" height="10" fill="url(#rep)"/><rect x="60" width="10" height="10" fill="url(#nope) #ff0"/>`);
  c.styles = SVG(`<style>.a{fill:#f00;stroke:#000} #b{fill:green} rect.c{fill:blue} g > rect{fill:pink} @media print{.a{fill:black}} .a:hover{fill:white}</style><rect class="a" width="10" height="10"/><rect id="b" x="12" width="10" height="10"/><rect class="c" x="24" width="10" height="10"/><rect style="fill: yellow !important; opacity:.5" x="36" width="10" height="10" fill="red"/><rect x="48" width="10" height="10" fill="currentColor" style="color:#808"/>`);
  c.groups = SVG(`<g id="one" opacity="0.5"><rect width="10" height="10" fill="red"/><rect x="12" width="10" height="10" fill="red"/><g><rect x="24" width="10" height="10"/><rect x="36" width="10" height="10"/></g></g><g><rect y="20" width="10" height="10"/></g><g id="two"><rect y="40" width="10" height="10"/><rect x="12" y="40" width="10" height="10"/></g>`);
  c.layers = SVG(`<g id="Layer_1" data-name="Back"><rect width="100" height="60" fill="#eee"/></g><g id="Layer_2" data-name="Front_x20_one"><circle cx="30" cy="30" r="10" fill="#f80"/></g><g id="hidden" data-name="Hidden" style="display:none"><rect width="5" height="5"/></g>`);
  c.inkscape = SVG(`<g inkscape:groupmode="layer" inkscape:label="Sky" id="g1"><rect width="100" height="30" fill="#8cf"/></g><g inkscape:groupmode="layer" inkscape:label="Ground" id="g2"><rect y="30" width="100" height="30" fill="#4a4"/></g><rect x="1" y="1" width="3" height="3"/>`, 'width="100" height="60" viewBox="0 0 100 60" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape"');
  c.use = SVG(`<defs><rect id="r" width="10" height="10" fill="#f00"/><symbol id="s"><circle cx="5" cy="5" r="5" fill="#00f"/><rect width="3" height="3"/></symbol><g id="loop"><use xlink:href="#loop"/></g></defs><use xlink:href="#r" x="20" y="10"/><use href="#s" x="50" y="10" transform="scale(2)"/><use xlink:href="#missing"/><use href="#loop"/>`);
  c.text = SVG(`<text x="10" y="20" font-family="'Open Sans', sans-serif" font-size="12" font-weight="bold" fill="#123456">Hello   world</text><text x="50" y="40" text-anchor="middle" font-style="italic" letter-spacing="2" fill="red"><tspan x="50" y="40">First</tspan><tspan x="50" y="52">Second</tspan></text><text x="5" y="55" font-size="8"><tspan>one</tspan><tspan dy="10">two</tspan></text><text><textPath href="#x">curvy</textPath></text><text fill="none">hidden</text><text x="1" y="1" transform="rotate(20)" font-size="9">turned</text>`);
  c.leftovers = SVG(`<defs><filter id="f"><feGaussianBlur stdDeviation="2"/></filter><mask id="m"><rect width="10" height="10" fill="#fff"/></mask><clipPath id="c"><circle cx="5" cy="5" r="4"/></clipPath><pattern id="p" width="4" height="4"><rect width="2" height="2"/></pattern><marker id="mk"><path d="M0 0"/></marker></defs><rect width="10" height="10" filter="url(#f)"/><rect x="12" width="10" height="10" mask="url(#m)"/><rect x="24" width="10" height="10" clip-path="url(#c)"/><rect x="36" width="10" height="10" fill="url(#p)"/><image href="x.png" width="5" height="5"/><path d="M0 50 L50 50" stroke="red" marker-end="url(#mk)"/><path d="M0 55 L50 55" stroke="red" stroke-dasharray="4 2"/><rect x="60" width="10" height="10" style="mix-blend-mode:multiply"/><foreignObject width="5" height="5"/><animate attributeName="x"/><rect x="75" width="5" height="5" visibility="hidden"/><rect x="80" width="5" height="5" display="none"/><rect width="0" height="5"/>`);
  c.evenodd = SVG(`<path d="M0 0 H50 V50 H0 Z M10 10 H40 V40 H10 Z" fill="red"/><path d="M0 0 H50 V50 H0 Z M10 10 V40 H40 V10 Z" fill="red"/><path d="M0 0 H50 V50 H0 Z M10 10 H40 V40 H10 Z" fill="red" fill-rule="evenodd"/>`);
  c.viewboxes = SVG(`<rect width="10" height="10"/>`, 'width="200" height="100" viewBox="0 0 50 50"');
  c.slice = SVG(`<rect width="10" height="10"/>`, 'width="200" height="100" viewBox="10 10 50 50" preserveAspectRatio="xMinYMax slice"');
  c.none = SVG(`<rect width="10" height="10"/>`, 'width="200" height="100" viewBox="0 0 50 50" preserveAspectRatio="none"');
  c.units = SVG(`<rect x="1in" y="1cm" width="10mm" height="5pt" fill="red"/><rect width="50%" height="10%" fill="blue"/><circle cx="2em" cy="2ex" r="1rem"/>`, 'width="4in" height="2in"');
  c.nosize = SVG(`<rect x="10" y="10" width="30.4" height="20.2"/><circle cx="50" cy="50" r="20"/>`, '');
  c.percent = SVG(`<rect width="10" height="10"/>`, 'width="100%" height="50%" viewBox="0 0 80 40"');
  c.empty = SVG('');
  c.notext = SVG('<desc>nothing</desc>');
  c.big = SVG(`<rect width="10" height="10"/>`, 'width="5000" height="3000"');
  c.nested = SVG(`<svg x="10" y="5" width="30" height="30"><rect width="10" height="10" fill="red"/><rect x="12" width="10" height="10"/></svg><switch><rect width="3" height="3"/><circle r="2"/></switch><a href="x"><rect y="20" width="3" height="3"/></a>`);
  c.entities = '<?xml version="1.0"?><!DOCTYPE svg [<!ENTITY x "y">]><!-- hi --><svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"><title>A &amp; B &#65; &#x42; &bogus; &#9999999;</title><text x="1" y="10"><![CDATA[a < b]]></text></svg>';
  c.prefixed = '<svg:svg xmlns:svg="http://www.w3.org/2000/svg" width="10" height="10"><svg:rect width="5" height="5" fill="red"/></svg:svg>';
  c.bom = '﻿' + SVG(`<rect width="5" height="5"/>`);
  c.broken = SVG(`<path d="M0 0 L10 10 L"/><path d="M0 0 L10 10 9 z 3"/><path d="L 5 5"/><polyline points="1 2 3"/><rect width="5" height="5" transform="translate(1e999 0)"/>`);
  return c;
}

/** What each way of failing to read says. */
function svgBad(): Record<string, string> {
  return {
    html: '<html><body>hi</body></html>',
    long: '<aVeryLongElementNameIndeedItIsLongerThanThirty/>',
    empty: '',
    spaces: '   ',
    unclosed: '<svg><g><rect></svg>',
    mismatch: '<svg><g></rect></svg>',
    openend: '<svg width="3"',
    noquote: '<svg width=3></svg>',
    comment: '<svg><!-- never',
    cdata: '<svg><![CDATA[ never',
    pi: '<svg><? never',
    doctype: '<!DOCTYPE svg',
    lone: '<svg><',
    close: '<svg></svg',
    text: 'hello',
  };
}


// ---------------------------------------------------------------- OpenRaster and Photocraft

const oraPng = (w: number, h: number, r: number, g: number, b: number, a = 255) => {
  const px = new Uint8ClampedArray(w * h * 4);
  for (let i = 0; i < w * h; i++) px.set([r, g, b, a], i * 4);
  return encodePng({ width: w, height: h, pixels: px });
};
const oraStack = (inner: string, w = 8, h = 6) => `<?xml version="1.0" encoding="UTF-8"?><image w="${w}" h="${h}" version="0.0.3"><stack>${inner}</stack></image>`;
const oraZip = (xml: string, extra: Record<string, Uint8Array> = {}) =>
  zipSync({ mimetype: [strToU8('image/openraster'), { level: 0 }], 'stack.xml': strToU8(xml), 'data/a.png': oraPng(4, 3, 255, 0, 0), 'data/b.png': oraPng(2, 2, 0, 255, 0, 128), 'data/c.png': oraPng(8, 6, 0, 0, 255), ...extra });

function oraCases(): Record<string, Uint8Array> {
  const c: Record<string, Uint8Array> = {};
  c.layers = oraZip(oraStack(`<layer name="Top" src="data/b.png" x="3" y="-1" opacity="0.5" visibility="hidden" composite-op="svg:multiply"/><layer name="Middle" src="data/a.png" x="1" y="2" opacity="1.0" visibility="visible" composite-op="svg:src-over" edit-locked="true"/><layer name="Bottom" src="data/c.png"/>`));
  c.groups = oraZip(oraStack(`<stack name="Outer" opacity="0.8" visibility="hidden"><layer name="In" src="data/a.png"/><stack name="Inner"><layer name="Deep" src="data/b.png" x="1" y="1"/></stack></stack><layer name="Base" src="./data/c.png"/><stack><layer src="/data/a.png"/></stack>`));
  c.blends = oraZip(oraStack(`<layer name="A" src="data/a.png" composite-op="svg:plus"/><layer name="B" src="data/a.png" composite-op="svg:xor"/><layer name="C" src="data/a.png" composite-op="krita:fancy"/><layer name="D" src="data/a.png" composite-op="svg:xor"/>`));
  c.missing = oraZip(oraStack(`<layer name="Gone" src="data/none.png"/><layer name="Bad" src="data/bad.png"/><layer name="NoSrc"/><layer name="Fine" src="data/a.png"/>`), { 'data/bad.png': Uint8Array.from([1, 2, 3, 4]) });
  c.empty = oraZip(oraStack(``));
  c.nolayers = oraZip(oraStack(`<layer name="Gone" src="data/none.png"/>`));
  c.nostack = zipSync({ 'stack.xml': strToU8('<image w="4" h="4"><layer name="x" src="a.png"/></image>'), 'a.png': oraPng(1, 1, 1, 1, 1) });
  c.wrongroot = zipSync({ 'stack.xml': strToU8('<svg/>'), mimetype: strToU8('x') });
  c.badxml = zipSync({ 'stack.xml': strToU8('<image w="4"') });
  c.nosize = zipSync({ 'stack.xml': strToU8('<image><stack><layer name="x" src="a.png"/></stack></image>'), 'a.png': oraPng(1, 1, 1, 1, 1) });
  c.huge = zipSync({ 'stack.xml': strToU8(oraStack('<layer name="x" src="a.png"/>', 20000, 20000)), 'a.png': oraPng(1, 1, 1, 1, 1) });
  c.krita = zipSync({ 'maindoc.xml': strToU8('<DOC/>'), mimetype: strToU8('application/x-krita') });
  c.nomanifest = zipSync({ 'readme.txt': strToU8('hello'), 'more.txt': strToU8('hello again, padded out to be long enough to pass') });
  return c;
}

function pcraftCases(): Record<string, Uint8Array> {
  const c: Record<string, Uint8Array> = {};
  c.real = new Uint8Array(readFileSync(join(__dirname, '../fixtures/import/test.pcraft')));
  c.basic = pcraft([rasterLayer('Hero', [{ tx: 0, ty: 0, side: 16, px: [255, 0, 0, 255] }, { tx: 1, ty: 0, side: 16, px: [0, 255, 0, 128] }]), rasterLayer('Top', [{ tx: 0, ty: 1, side: 16, px: [0, 0, 255, 255] }], { opacity: 0.5, fill_opacity: 0.5, blend: 'ColorDodge', clipped: true, visible: false, locks: { all: true } })], { width: 32, height: 32 });
  const group = { layer: { ...rasterLayer('G', []).layer, content: { kind: 'group', layers: [rasterLayer('Inside', [{ tx: 0, ty: 0, side: 16 }]).layer] } }, files: {} };
  const inner = rasterLayer('Inside 2', [{ tx: 0, ty: 0, side: 16 }]);
  const group2 = { layer: { ...rasterLayer('G2', []).layer, content: { kind: 'layer_group', children: [inner.layer] } }, files: inner.files };
  const g1inner = rasterLayer('Inside', [{ tx: 0, ty: 0, side: 16, px: [9, 9, 9, 255] }]);
  group.layer.content = { kind: 'group', layers: [g1inner.layer] } as never;
  c.groups = pcraft([{ ...group, files: g1inner.files }, group2]);
  const a = rasterLayer('Hero', [{ tx: 0, ty: 0 }], { mask: { rect: [0, 0, 1, 1] }, vector_mask: { x: 1 }, effects: { enabled: true, items: [{ kind: 'DropShadow' }] }, blend: 'VividLight' });
  const t = { layer: { ...rasterLayer('Title', []).layer, content: { kind: 'text', runs: [] } } };
  const t2 = { layer: { ...rasterLayer('Title 2', []).layer, content: { kind: 'type', runs: [] } } };
  const adj = { layer: { ...rasterLayer('Curves 1', []).layer, content: { kind: 'adjustment' } } };
  const odd = { layer: { ...rasterLayer('Odd', []).layer, content: { kind: 'hologram' } } };
  const none = { layer: { ...rasterLayer('None', []).layer, content: {} } };
  c.leftovers = pcraft([a, t, t2, adj, odd, none, rasterLayer('Fine', [{ tx: 0, ty: 0 }])]);
  const sky = rasterLayer('Sky', [{ tx: 0, ty: 0, side: 16, px: [0, 0, 255, 255] }], {}, { default: '112233ff' });
  c.fill = pcraft([sky], { width: 32, height: 20 });
  c.fill6 = pcraft([rasterLayer('Six', [], {}, { default: '#aabbcc' })], { width: 4, height: 4 });
  c.edges = pcraft([rasterLayer('Edges', [{ tx: -1, ty: -1, side: 16 }, { tx: 1, ty: 1, side: 16 }, { tx: 5, ty: 5, side: 16 }, { tx: 0, ty: 0, side: 16, px: [1, 2, 3, 4] }])], { width: 24, height: 24 });
  const grey1 = rasterLayer('Grey', [{ tx: 0, ty: 0, side: 16, px: [100, 200] }], {}, { format: { mode: 'Gray', sample: 'U8', alpha: true } });
  const grey2 = rasterLayer('Grey no alpha', [{ tx: 0, ty: 0, side: 16, px: [77] }], {}, { format: { mode: 'Gray', sample: 'U8', alpha: false } });
  const rgb3 = rasterLayer('Rgb no alpha', [{ tx: 0, ty: 0, side: 16, px: [5, 6, 7] }], {}, { format: { mode: 'Rgb', sample: 'U8', alpha: false } });
  c.kinds = pcraft([grey1, grey2, rgb3, rasterLayer('Deep', [{ tx: 0, ty: 0 }], {}, { format: { mode: 'Rgb', sample: 'U16', alpha: true } }), rasterLayer('Float', [{ tx: 0, ty: 0 }], {}, { format: { mode: 'Rgb', sample: 'F32', alpha: true } }), rasterLayer('Cmyk', [{ tx: 0, ty: 0 }], {}, { format: { mode: 'Cmyk', sample: 'U8', alpha: true } }), rasterLayer('Fine', [{ tx: 0, ty: 0, side: 16 }])]);
  const lost = { layer: rasterLayer('Lost', [{ tx: 0, ty: 0 }]).layer };
  c.lost = pcraft([lost, rasterLayer('Ok', [{ tx: 0, ty: 0, side: 16 }])]);
  c.sizes = pcraft([rasterLayer('Odd size', [{ tx: 0, ty: 0, side: 16, raw: zstdRaw(new Uint8Array(100)) }])]);
  c.mixed = pcraft([rasterLayer('Mixed', [{ tx: 0, ty: 0, side: 16 }, { tx: 1, ty: 0, side: 8 }], {}, { tile_size: 16 })]);
  c.bomb = pcraft([rasterLayer('Bomb', [{ tx: 0, ty: 0, raw: zstdRaw(new Uint8Array(10), { declare: 2 ** 30 }) }]), rasterLayer('Fine', [{ tx: 0, ty: 0, side: 16 }])]);
  c.trailing = pcraft([rasterLayer('Trail', [{ tx: 0, ty: 0, raw: zstdRaw(solidTile(16, [1, 2, 3, 4]), { trailing: Uint8Array.from([1, 2, 3]) }) }]), rasterLayer('Sum', [{ tx: 0, ty: 0, raw: zstdRaw(solidTile(16, [1, 2, 3, 4]), { checksum: true }) }])]);
  c.garbage = pcraft([rasterLayer('Garbage', [{ tx: 0, ty: 0, raw: Uint8Array.from([1, 2, 3, 4, 5, 6, 7, 8, 9, 10]) }]), rasterLayer('Fine', [{ tx: 0, ty: 0, side: 16 }])]);
  c.newer = pcraft([rasterLayer('A', [{ tx: 0, ty: 0, side: 16 }])], { version: 3, doc: { mode: 'Cmyk', icc_profile: { name: 'x' }, timeline: { frames: [] } } });
  const preview = oraPng(32, 32, 10, 20, 30);
  c.preview = pcraft([{ layer: { ...rasterLayer('Text', []).layer, content: { kind: 'text' } } }], { width: 32, height: 32, files: { 'composite/preview.png': preview }, doc: { name: 'Flat' } });
  c.previewsize = pcraft([{ layer: { ...rasterLayer('Text', []).layer, content: { kind: 'text' } } }], { width: 16, height: 16, files: { 'composite/preview.png': preview } });
  c.none = pcraft([{ layer: { ...rasterLayer('Text', []).layer, content: { kind: 'text' } } }]);
  c.empty = pcraft([]);
  c.blends = pcraft(['Multiply', 'Color Dodge', 'color-burn', 'Add', 'Subtract', 'PassThrough', 'Dissolve', 'Linear Burn'].map((b, i) => rasterLayer(`B${i}`, [{ tx: 0, ty: 0, side: 16 }], { blend: b })));
  const manifest = (m: unknown) => zipSync({ 'manifest.json': strToU8(typeof m === 'string' ? m : JSON.stringify(m)) });
  c.nodoc = manifest({ format_version: 1 });
  c.oldver = manifest({ format_version: 0, document: { size: { width: 4, height: 4 }, layers: [] } });
  c.nosize = manifest({ format_version: 1, document: { layers: [] } });
  c.toobig = manifest({ format_version: 1, document: { size: { width: 30000, height: 4 }, layers: [] } });
  c.nolist = manifest({ format_version: 1, document: { size: { width: 4, height: 4 } } });
  c.notjson = manifest('{nope');
  c.badtext = zipSync({ 'manifest.json': Uint8Array.from([0xff, 0xfe, 0xfd]) });
  c.nomanifest = zipSync({ 'tiles/readme.txt': strToU8('hi'), 'other.txt': strToU8('this is a zip that has no manifest at all in it, padded out') });
  c.outside = zipSync({ 'manifest.json': strToU8('{}'), '../evil.txt': strToU8('x') });
  c.backslash = zipSync({ 'manifest.json': strToU8('{}'), 'a\\b.txt': strToU8('x') });
  c.absolute = zipSync({ 'manifest.json': strToU8('{}'), '/etc/x': strToU8('x') });
  c.drive = zipSync({ 'manifest.json': strToU8('{}'), 'c:x': strToU8('x') });
  c.scripts = pcraft([rasterLayer('Fine', [{ tx: 0, ty: 0, side: 16 }])], { files: { 'scripts/run.js': strToU8('alert(1)'), 'weird.bin': new Uint8Array(1000) } });
  const badTile = rasterLayer('Bad tile', [{ tx: 0, ty: 0 }, { tx: -2, ty: 0 }, { tx: 0, ty: 100001 }]);
  c.tilelist = pcraft([badTile]);
  c.badhash = pcraft([{ layer: { ...rasterLayer('Hash', []).layer, content: { kind: 'raster', surface: { format: { mode: 'Rgb', sample: 'U8', alpha: true }, tiles: [{ tx: 0, ty: 0, hash: 'xyz' }] } } } }, rasterLayer('Fine', [{ tx: 0, ty: 0, side: 16 }])]);
  c.notiles = pcraft([{ layer: { ...rasterLayer('NoTiles', []).layer, content: { kind: 'raster', surface: {} } } }, { layer: { ...rasterLayer('NoSurface', []).layer, content: { kind: 'raster' } } }, rasterLayer('Fine', [{ tx: 0, ty: 0, side: 16 }])]);
  void fakeHash;
  return c;
}


// ---------------------------------------------------------------- bitmaps

/** A bitmap file writer for the tests: every layout a person is likely to meet, so the reader is held to the pixels that went in. */
function bmpCases(): Record<string, { bytes: Uint8Array; w: number; h: number; rgba: number[] }> {
  const w = 5;
  const h = 3;
  const pal: [number, number, number][] = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 0], [0, 0, 0], [255, 255, 255], [128, 128, 128], [0, 255, 255]];
  const idx = (x: number, y: number) => (x + y * 2) % pal.length;
  const le32 = (n: number) => [n & 255, (n >> 8) & 255, (n >> 16) & 255, (n >>> 24) & 255];
  const le16 = (n: number) => [n & 255, (n >> 8) & 255];
  const file = (dib: number[], rest: number[]) => new Uint8Array([0x42, 0x4d, ...le32(14 + dib.length + rest.length), 0, 0, 0, 0, ...le32(14 + dib.length + (rest.length - 0 > 0 ? 0 : 0)), ...dib, ...rest]);
  const withOffset = (dib: number[], mid: number[], data: number[]) => new Uint8Array([0x42, 0x4d, ...le32(14 + dib.length + mid.length + data.length), 0, 0, 0, 0, ...le32(14 + dib.length + mid.length), ...dib, ...mid, ...data]);
  void file;
  const info = (bpp: number, comp: number, height = h, extra: { used?: number; size?: number } = {}) => [...le32(40), ...le32(w), ...le32(height), ...le16(1), ...le16(bpp), ...le32(comp), ...le32(extra.size ?? 0), ...le32(2835), ...le32(2835), ...le32(extra.used ?? 0), ...le32(0)];
  const palBytes = (n: number) => pal.slice(0, n).flatMap(([r, g, b]) => [b, g, r, 0]);
  const rowsOf = (bytesFor: (y: number) => number[], pad: number, topDown: boolean) => {
    const order = [...Array(h).keys()];
    if (!topDown) order.reverse();
    return order.flatMap((y) => {
      const r = bytesFor(y);
      while (r.length % pad) r.push(0);
      return r;
    });
  };
  const out: Record<string, { bytes: Uint8Array; w: number; h: number; rgba: number[] }> = {};
  const expect = (px: (x: number, y: number) => [number, number, number, number]) => Array.from({ length: h }, (_, y) => Array.from({ length: w }, (_, x) => px(x, y))).flat(2);
  const colour = (x: number, y: number): [number, number, number, number] => [...pal[idx(x, y)], 255] as [number, number, number, number];
  const rgbBytes = (y: number) => Array.from({ length: w }, (_, x) => [pal[idx(x, y)][2], pal[idx(x, y)][1], pal[idx(x, y)][0]]).flat();
  out.bmp24 = { bytes: withOffset(info(24, 0), [], rowsOf(rgbBytes, 4, false)), w, h, rgba: expect(colour) };
  out['bmp24-topdown'] = { bytes: withOffset(info(24, 0, -h), [], rowsOf(rgbBytes, 4, true)), w, h, rgba: expect(colour) };
  out.bmp32 = { bytes: withOffset(info(32, 0), [], rowsOf((y) => Array.from({ length: w }, (_, x) => [pal[idx(x, y)][2], pal[idx(x, y)][1], pal[idx(x, y)][0], 0]).flat(), 4, false)), w, h, rgba: expect(colour) };
  const alphaOf = (x: number, y: number) => [255, 128, 0, 255, 64][(x + y) % 5];
  const v4 = [...le32(108), ...le32(w), ...le32(h), ...le16(1), ...le16(32), ...le32(3), ...le32(0), ...le32(2835), ...le32(2835), ...le32(0), ...le32(0), ...le32(0x00ff0000), ...le32(0x0000ff00), ...le32(0x000000ff), ...le32(0xff000000), ...new Array(52).fill(0)];
  out['bmp32-alpha'] = { bytes: withOffset(v4, [], rowsOf((y) => Array.from({ length: w }, (_, x) => [pal[idx(x, y)][2], pal[idx(x, y)][1], pal[idx(x, y)][0], alphaOf(x, y)]).flat(), 4, false)), w, h, rgba: expect((x, y) => [...pal[idx(x, y)], alphaOf(x, y)] as [number, number, number, number]) };
  out.bmp8 = { bytes: withOffset(info(8, 0, h, { used: 8 }), palBytes(8), rowsOf((y) => Array.from({ length: w }, (_, x) => idx(x, y)), 4, false)), w, h, rgba: expect(colour) };
  out.bmp4 = { bytes: withOffset(info(4, 0, h, { used: 8 }), palBytes(8), rowsOf((y) => { const r: number[] = []; for (let x = 0; x < w; x += 2) r.push((idx(x, y) << 4) | (x + 1 < w ? idx(x + 1, y) : 0)); return r; }, 4, false)), w, h, rgba: expect(colour) };
  const bit = (x: number, y: number) => (x * 3 + y) % 2;
  out.bmp1 = { bytes: withOffset(info(1, 0, h, { used: 2 }), palBytes(2), rowsOf((y) => { let v = 0; for (let x = 0; x < w; x++) v |= bit(x, y) << (7 - x); return [v]; }, 4, false)), w, h, rgba: expect((x, y) => [...pal[bit(x, y)], 255] as [number, number, number, number]) };
  // Runs: each row a run of one colour, then the end of the line; the last ends the picture.
  const rle8 = [...Array(h).keys()].reverse().flatMap((y) => [w, y, 0, 0]).slice(0);
  const rle8rows = [...Array(h).keys()].reverse().flatMap((y, n) => [w, y + 1, 0, n === h - 1 ? 1 : 0]);
  void rle8;
  out.rle8 = { bytes: withOffset(info(8, 1, h, { used: 8 }), palBytes(8), rle8rows), w, h, rgba: expect((_x, y) => [...pal[y + 1], 255] as [number, number, number, number]) };
  // Literal runs (absolute mode) padded to a whole number of 16 bit words, and a jump.
  const lit = [0, 5, 0, 1, 2, 3, 4, 0, 0, 0, 0, 2, 1, 0, 1, 0, 0, 0, 0, 1];
  out['rle8-literal'] = { bytes: withOffset(info(8, 1, h, { used: 8 }), palBytes(8), lit), w, h, rgba: (() => { const px = new Array(w * h * 4).fill(0); const set = (x: number, y: number, i: number) => { const row = h - 1 - y; px.splice((row * w + x) * 4, 4, ...pal[i], 255); }; [0, 1, 2, 3, 4].forEach((i, x) => set(x, 0, i)); set(1, 1, 0); return px; })() };
  const rle4 = [...Array(h).keys()].reverse().flatMap((y, n) => [w, ((y + 1) << 4) | (y + 2), 0, n === h - 1 ? 1 : 0]);
  out.rle4 = { bytes: withOffset(info(4, 2, h, { used: 8 }), palBytes(8), rle4), w, h, rgba: expect((x, y) => [...pal[x % 2 === 0 ? y + 1 : y + 2], 255] as [number, number, number, number]) };
  // 16 bit: the 555 default, and 565 with masks after a 40 byte header.
  const px16 = (x: number, y: number): [number, number, number] => [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 255], [0, 0, 0]][(x + y) % 5] as [number, number, number];
  const v555 = (c: [number, number, number]) => ((c[0] >> 3) << 10) | ((c[1] >> 3) << 5) | (c[2] >> 3);
  const v565 = (c: [number, number, number]) => ((c[0] >> 3) << 11) | ((c[1] >> 2) << 5) | (c[2] >> 3);
  out.bmp16 = { bytes: withOffset(info(16, 0), [], rowsOf((y) => Array.from({ length: w }, (_, x) => le16(v555(px16(x, y)))).flat(), 4, false)), w, h, rgba: expect((x, y) => [...px16(x, y), 255] as [number, number, number, number]) };
  out.bmp565 = { bytes: withOffset(info(16, 3), [...le32(0xf800), ...le32(0x07e0), ...le32(0x001f)], rowsOf((y) => Array.from({ length: w }, (_, x) => le16(v565(px16(x, y)))).flat(), 4, false)), w, h, rgba: expect((x, y) => [...px16(x, y), 255] as [number, number, number, number]) };
  // The oldest header, 12 bytes, 24 bit.
  const core = [...le32(12), ...le16(w), ...le16(h), ...le16(1), ...le16(24)];
  out.core = { bytes: withOffset(core, [], rowsOf(rgbBytes, 4, false)), w, h, rgba: expect(colour) };
  return out;
}

/** What is not a picture, or is cut short. */
function bmpBad(): Record<string, Uint8Array> {
  const good = bmpCases().bmp24.bytes;
  return { short: good.slice(0, 30), cut: good.slice(0, good.length - 10), tiny: Uint8Array.from([0x42, 0x4d]), words: new TextEncoder().encode('BM this is not a bitmap at all, only words') };
}


// ---------------------------------------------------------------- VectorCraft

const vcDoc = (document: Record<string, unknown>, extra: Record<string, unknown> = {}) => JSON.stringify({ format: 'vectorcraft', version: 2, document, ...extra });
const vcAnchors = (pts: [number, number][], o: { out?: Record<number, [number, number]>; in?: Record<number, [number, number]> } = {}) => pts.map((p, i) => ({ p, ...(o.in?.[i] ? { in: o.in[i] } : {}), ...(o.out?.[i] ? { out: o.out[i] } : {}) }));
const vcPath = (pts: [number, number][], appearance: Record<string, unknown>, extra: Record<string, unknown> = {}, sub: Record<string, unknown> = {}) => ({ kind: { type: 'path', path: { subpaths: [{ anchors: vcAnchors(pts), closed: true, ...sub }] } }, appearance, ...extra });
const vcSolid = (r: number, g: number, b: number) => ({ type: 'solid', color: { model: 'rgb', r, g, b } });
const vcFill = (paint: unknown) => ({ kind: 'fill', paint });
const vcStroke = (paint: unknown, width = 2, more: Record<string, unknown> = {}) => ({ kind: 'stroke', paint, width, ...more });
const vcLayer = (name: string, children: unknown[], extra: Record<string, unknown> = {}) => ({ name, kind: { type: 'layer', children }, ...extra });
const vcBoard = (name: string, x0: number, y0: number, x1: number, y1: number) => ({ name, rect: { x0, y0, x1, y1 } });
const vcText = (runs: unknown[], extra: Record<string, unknown> = {}, kind: Record<string, unknown> = {}) => ({ kind: { type: 'text', runs, xf: [1, 0, 0, 1, 20, 40], para: { justify: 'Left' }, kind: { kind: 'point' }, ...kind }, ...extra });
const sq = (x: number, y: number, s = 10): [number, number][] => [[x, y], [x + s, y], [x + s, y + s], [x, y + s]];

function craftCases(): Record<string, Uint8Array | string> {
  const c: Record<string, Uint8Array | string> = {};
  c.real = new Uint8Array(readFileSync(join(__dirname, '../fixtures/import/dusk-poster.vectorcraft')));
  const grad = (kind: string, extra: Record<string, unknown> = {}) => ({ type: 'gradient', angle: 30, gradient: { kind, stops: [{ offset: 1, color: { model: 'rgb', r: 0, g: 0, b: 1 } }, { offset: 0, color: { model: 'rgb', r: 1, g: 0, b: 0 }, opacity: 0.5 }, { offset: 0.5, midpoint: 0.3, color: { model: 'cmyk', c: 0, m: 1, y: 1, k: 0 } }], ...extra } });
  c.paints = vcDoc({ title: 'Paints', artboards: [vcBoard('Main', 0, 0, 200, 100)], layers: [vcLayer('Art', [
    vcPath(sq(0, 0), { items: [vcFill(vcSolid(1, 0.5, 0)), vcStroke(vcSolid(0, 0, 0), 3, { join: 'round', cap: 'square' })] }, { name: 'First', opacity: 0.5 }),
    vcPath(sq(20, 0), { items: [vcFill(grad('linear')), vcStroke(grad('radial'), 1, { join: 'bevel', cap: 'round' })] }),
    vcPath(sq(40, 0), { items: [vcFill({ type: 'solid', color: { model: 'gray', k: 0.25 } }), vcFill(vcSolid(0, 1, 0)), vcStroke(vcSolid(1, 1, 1), 1), vcStroke(vcSolid(0, 0, 1), 4, { dash: [2, 2] })] }),
    vcPath(sq(60, 0), { items: [vcFill({ type: 'solid', color: { model: 'hsb', h: 200, s: 0.5, b: 0.8 } }), vcFill({ type: 'solid', color: { model: 'lab', l: 1 } })] }),
    vcPath(sq(80, 0), { items: [vcFill(grad('conic')), vcStroke({ type: 'pattern' })] }),
    vcPath(sq(100, 0), { items: [vcFill({ type: 'none' }), vcStroke({ type: 'none' })] }),
    vcPath(sq(120, 0), { items: [vcFill(vcSolid(1, 0, 1), ), { kind: 'fill', visible: false, paint: vcSolid(0, 0, 0) }], effects: [{ id: 'stylize.outerGlow', params: { color: '#FFAA00', blur: 200, opacity: 400, mode: 'screen' } }, { id: 'stylize.outerGlow', params: {} }, { id: 'blur.gaussian' }, { id: 'blur.motion', visible: false }, {}] }),
    vcPath(sq(140, 0), { items: [vcFill({ type: 'gradient', gradient: { kind: 'linear', stops: [{ offset: 0, color: { model: 'rgb', r: 1, g: 1, b: 1 } }] } })] }),
    vcPath(sq(160, 0), {}),
  ])] });
  c.structure = vcDoc({ artboards: [vcBoard('Main', 0, 0, 100, 100)], symbols: [{}, {}], graphic_styles: [{}, {}], units: 'Millimeters', layers: [
    vcLayer('Back', [{ name: 'Group A', kind: { type: 'group', children: [vcPath(sq(0, 0), { items: [vcFill(vcSolid(1, 0, 0))] }, { name: 'Inside A' }), vcPath(sq(12, 0), { items: [vcFill(vcSolid(0, 1, 0))] }, { name: 'Inside B' }), { kind: { type: 'group', children: [vcPath(sq(24, 0), { items: [vcFill(vcSolid(0, 0, 1))] })] } }] } }, { kind: { type: 'image' }, name: 'Photo' }, { kind: { type: 'raster' } }, { kind: { type: 'warp' }, name: 'Odd' }, vcPath(sq(0, 20), { items: [vcFill(vcSolid(0, 0, 0))] }, { hidden: true }), vcPath(sq(0, 30), { items: [vcFill(vcSolid(0, 0, 0))] }, { visible: false })], { opacity: 0.4, locked: true }),
    vcLayer('Front', [vcLayer('Nested', [vcPath(sq(50, 50), { items: [vcFill(vcSolid(1, 1, 0))] })], { hidden: true }), vcPath(sq(70, 50), { items: [vcFill(vcSolid(0, 1, 1))] })], { kind: undefined, visible: true }),
    { name: 'Loose path', kind: { type: 'path', path: { subpaths: [{ anchors: vcAnchors(sq(80, 80)), closed: true }] } }, appearance: { items: [vcFill(vcSolid(1, 0, 1))] } },
    { name: 'Weird', kind: { type: 'sparkle' } },
    { name: 'Weird 2', kind: {} },
    'junk',
  ] }, { });
  c.curves = vcDoc({ artboards: [vcBoard('Main', 0, 0, 100, 100)], layers: [vcLayer('L', [
    { kind: { type: 'path', path: { subpaths: [{ anchors: vcAnchors(sq(0, 0), { out: { 0: [5, -5] }, in: { 1: [6, -5] } }), closed: false }, { anchors: vcAnchors([[40, 0], [60, 0], [60, 20]], { out: { 2: [60, 30] }, in: { 0: [38, 5] } }), closed: true }, { anchors: [{ p: [1, 2] }], closed: true }, { anchors: [{ p: [1e9, 2] }, { p: [3, 4] }, { p: 'x' }, 'junk', { p: [5, 6] }, { p: [7, 8], in: [1, 2, 3], out: ['a', 'b'] }], closed: false }, 'junk'] } }, appearance: { items: [vcFill(vcSolid(0.2, 0.4, 0.6)), vcStroke(vcSolid(0, 0, 0), 0)] } },
  ])] });
  c.text = vcDoc({ artboards: [vcBoard('Main', 0, 0, 300, 100)], layers: [vcLayer('Words', [
    vcText([{ text: 'Hello ', style: { size: 20, font_family: 'Open Sans Variable', font_style: 'Bold Italic', fill: vcSolid(1, 0, 0), tracking: 100 } }, { text: 'world', style: { size: 30, fill: vcSolid(0, 0, 1) } }], { opacity: 0.8 }),
    vcText([{ text: 'Two\nlines', style: { size: 12, fill: vcSolid(0, 0, 0), v_scale: 50, h_scale: 200, rotation: 15, all_caps: true, underline: true, stroke: { type: 'solid' } } }], {}, { xf: [0, 1, -1, 0, 100, 60], para: { justify: 'CenterJustify' }, kind: { kind: 'area' } }),
    vcText([{ text: 'Right', style: { size: 10, font_style: 'Light' } }], {}, { para: { justify: 'RightJustify' } }),
    vcText([{ text: 'Spread', style: { size: 10, font_style: 'Extra Bold' } }], {}, { para: { justify: 'JustifyAll' }, xf: [1, 2, 3] }),
    vcText([{ text: '   ' }]),
    vcText([{ text: 'None', style: { fill: { type: 'none' } } }, { text: 'x' }]),
  ])] });
  const two = (extra: Record<string, unknown> = {}) => vcDoc({ title: 'Two boards', artboards: [vcBoard('One', 0, 0, 100, 60), vcBoard('Two', 150, 20, 250, 80), vcBoard('Bad', 0, 0, 0, 0), vcBoard('Huge', 0, 0, 20000, 10)], layers: [vcLayer('A', [vcPath(sq(10, 10), { items: [vcFill(vcSolid(1, 0, 0))] }), vcPath(sq(160, 30), { items: [vcFill(vcSolid(0, 1, 0))] }), vcPath(sq(400, 400), { items: [vcFill(vcSolid(0, 0, 1))] })]), vcLayer('B', [vcPath(sq(170, 50), { items: [vcFill(vcSolid(1, 1, 0))] })])], ...extra });
  c.boards = two();
  c.noboard = vcDoc({ layers: [vcLayer('L', [vcPath([[10.5, 20.5], [60, 20.5], [60, 55.2]], { items: [vcFill(vcSolid(1, 0, 0))] })])] });
  c.nothing = vcDoc({ layers: [vcLayer('L', [])] });
  c.big = vcDoc({ artboards: [vcBoard('Poster', 0, 0, 8000, 6000), vcBoard('Side', 9000, 0, 10000, 500)], layers: [vcLayer('L', [vcPath(sq(10, 10, 100), { items: [vcFill(vcSolid(1, 0, 0))] }), vcPath(sq(9100, 10, 100), { items: [vcFill(vcSolid(0, 1, 0))] })])] });
  c.swatches = vcDoc({ artboards: [vcBoard('Main', 0, 0, 20, 20)], layers: [vcLayer('L', [vcPath(sq(0, 0), { items: [vcFill(vcSolid(1, 0, 0))] })])], swatches: [{ name: 'Red', paint: vcSolid(1, 0, 0), spot: true }, { name: 'Red', paint: vcSolid(1, 0, 0) }, { name: '', paint: { type: 'solid', color: { model: 'cmyk', c: 1, m: 0, y: 0, k: 0 } } }, { name: 'Fade', paint: { type: 'gradient' } }, { name: 'None', paint: { type: 'none' } }, { name: 'Odd', paint: { type: 'solid', color: { model: 'lab' } } }, 'junk'], swatch_groups: [{ swatches: [{ name: 'Blue', paint: vcSolid(0, 0, 1) }, { name: 'Blue', paint: vcSolid(0, 0, 1) }] }, 'junk'] });
  c.newer = vcDoc({ artboards: [vcBoard('Main', 0, 0, 20, 20)], layers: [vcLayer('L', [vcPath(sq(0, 0), { items: [vcFill(vcSolid(1, 0, 0))] })])] }, { version: 9 });
  // What cannot be read.
  c.nolayers = vcDoc({ layers: [] });
  c.nodoc = JSON.stringify({ format: 'vectorcraft', version: 1 });
  c.noversion = JSON.stringify({ format: 'vectorcraft', document: {} });
  c.otherformat = JSON.stringify({ format: 'mystery', version: 1, document: {} });
  c.noformat = JSON.stringify({ version: 1 });
  c.photocraft = JSON.stringify({ format_version: 1, document: {} });
  c.array = '[1,2]';
  c.words = 'just some words';
  c.empty = '';
  c.zip = new Uint8Array([0x50, 0x4b, 3, 4, 0, 0, 0, 0]);
  c.png = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 1, 2, 3]);
  c.jpeg = new Uint8Array([0xff, 0xd8, 0xff, 0xe0, 1, 2]);
  c.pdf = '%PDF-1.4 hello';
  c.psd = '8BPS and so on';
  c.svg = '<svg xmlns="http://www.w3.org/2000/svg"></svg>';
  c.svgxml = '<?xml version="1.0"?><!-- x --><svg></svg>';
  c.html = '<html></html>';
  c.badutf = new Uint8Array([0xff, 0xfe, 0xfd]);
  return c;
}

describe.skipIf(!run)('write the layered goldens', () => {
  it('vectorcraft', () => {
    const out: Record<string, unknown> = {};
    for (const [name, v] of Object.entries(craftCases())) {
      const bytes = typeof v === 'string' ? Uint8Array.from(Buffer.from(v, 'utf8')) : v;
      write('vectorcraft', `${name}.vectorcraft`, bytes);
      counter();
      let got: unknown;
      try {
        const file = readVectorcraft(bytes);
        counter();
        const made = craftDoc(file, 'Craft');
        counter();
        const pieces = craftPieces(file, { stage: null, length: 24 });
        counter();
        const into = craftPieces(file, { stage: { width: 80, height: 50 }, length: 12 });
        got = { file: plain(file), doc: plain(made.doc), scale: made.scale, pieces: plain(pieces), into: plain(into), counts: [craftCounts(file), craftCounts(file, true)] };
      } catch (e) {
        got = { error: (e as Error).message };
      }
      out[name] = got;
    }
    write('vectorcraft', 'cases.json', { cases: out });
    expect(Object.keys(out).length).toBeGreaterThan(20);
  });

  it('bmp', () => {
    const out: Record<string, unknown> = {};
    for (const [name, c] of Object.entries(bmpCases())) {
      write('bmp', `${name}.bmp`, c.bytes);
      out[name] = { w: c.w, h: c.h, fnv: fnv(c.rgba), bytes: c.rgba.length, first: c.rgba.slice(0, 8) };
    }
    const bad: string[] = [];
    for (const [name, b] of Object.entries(bmpBad())) {
      write('bmp', `bad-${name}.bmp`, b);
      bad.push(name);
    }
    write('bmp', 'cases.json', { cases: out, bad });
    expect(Object.keys(out).length).toBeGreaterThan(10);
  });

  it('ora and photocraft', async () => {
    for (const [dir, files, ext] of [['ora', oraCases(), 'ora'], ['photocraft', pcraftCases(), 'pcraft']] as const) {
      const out: Record<string, unknown> = {};
      for (const [name, bytes] of Object.entries(files)) {
        write(dir, `${name}.${ext}`, bytes);
        counter();
        let got: unknown;
        try {
          const file = await readLayered(bytes, `${name}.${ext}`);
          counter();
          const doc = docFromPieces(layeredPieces(file, 24), 'layers');
          got = { file: plain(file), doc: plain(doc) };
        } catch (e) {
          got = { error: (e as Error).message };
        }
        out[name] = got;
      }
      write(dir, 'cases.json', { cases: out });
      expect(Object.keys(out).length).toBeGreaterThan(10);
    }
  });

  it('svg', () => {
    const out: Record<string, unknown> = {};
    const files = svgCases();
    files['import-logo'] = readFileSync(join(__dirname, '../../scripts/docs/help/assets/import-logo.svg'), 'utf8');
    for (const [name, text] of Object.entries(files)) {
      write('svg', `${name}.svg`, text);
      counter();
      let got: unknown;
      try {
        const svg = importSvg(text, 'Drawing');
        counter();
        const pieces = vectorPieces(svg.layers, { width: svg.width, height: svg.height }, { stage: null, length: 24 });
        const doc = docFromPieces(pieces, 'svg');
        counter();
        const into = vectorPieces(svg.layers, { width: svg.width, height: svg.height }, { stage: { width: 120, height: 80 }, length: 12 });
        counter();
        const small = vectorPieces(svg.layers, { width: svg.width, height: svg.height }, { stage: { width: 20, height: 10 }, length: 12 });
        got = { svg: plain(svg), doc: plain(doc), into: plain(into), small: plain(small) };
      } catch (e) {
        got = { error: (e as Error).message };
      }
      out[name] = got;
    }
    const bad: Record<string, unknown> = {};
    for (const [name, text] of Object.entries(svgBad())) bad[name] = (() => { try { importSvg(text); return null; } catch (e) { return (e as Error).message; } })();
    // Packed and wide-character files.
    const packed = gzipSync(new TextEncoder().encode(svgCases().shapes));
    write('svg', 'packed.svgz', packed);
    const wide = new Uint8Array([0xff, 0xfe, ...[...svgCases().notext].flatMap((ch) => [ch.charCodeAt(0) & 255, ch.charCodeAt(0) >> 8])]);
    write('svg', 'wide.svg', wide);
    const texts = { packed: svgTextOf(packed, (b) => (b ? new Uint8Array(require('node:zlib').gunzipSync(b)) : b)), wide: svgTextOf(wide, (b) => b), damaged: (() => { try { return svgTextOf(new Uint8Array([0x1f, 0x8b, 1, 2, 3]), (b) => new Uint8Array(require('node:zlib').gunzipSync(b))); } catch (e) { return (e as Error).message; } })() };
    write('svg', 'cases.json', { cases: out, bad, texts });
    expect(Object.keys(out).length).toBeGreaterThan(20);
  });

  it('psd', async () => {
    const files = psdCases();
    // The scene the help pictures open, written by a real editor.
    files['import-scene'] = new Uint8Array(readFileSync(join(__dirname, '../../scripts/docs/help/assets/import-scene.psd')));
    files['import-text'] = new Uint8Array(readFileSync(join(__dirname, '../../scripts/docs/help/assets/import-text.psd')));
    const out: Record<string, unknown> = {};
    for (const [name, bytes] of Object.entries(files)) {
      write('psd', `${name}.psd`, bytes);
      counter();
      let got: unknown;
      try {
        const file = readSettled(bytes, NONE_HERE);
        counter();
        const doc = docFromPieces(layeredPieces(file, 24), 'layers');
        // And adding it to a smaller open drawing.
        counter();
        const pieces = layeredPieces(file, 12);
        const host = newDoc({ name: 'Host', width: 5, height: 3, length: 12 });
        const c = centreOn(pieces, { width: host.width, height: host.height });
        const added = produce(host, (d) => addPieces(d as never, c.pieces));
        got = { file: plain(file), doc: plain(doc), add: { pieces: plain({ ...c.pieces }), after: plain(added), cutOff: c.cutOff } };
        // The same file where some of its fonts are on the computer.
        if (name.startsWith('text-') || name === 'import-text') (got as Record<string, unknown>).fileHere = plain(readSettled(bytes, SOME_HERE));
      } catch (e) {
        got = { error: (e as Error).message };
      }
      out[name] = got;
    }
    // What a cut-short or damaged file says.
    const good = buildPsd({ width: 4, height: 4, layers: [{ name: 'A', top: 0, left: 0, bottom: 4, right: 4, channels: psdSolid(4, 4, 1, 2, 3) }] });
    write('psd', 'good.psd', good);
    const tries: Record<string, Uint8Array> = {};
    const bits32 = good.slice();
    bits32[23] = 32;
    tries['bits32'] = bits32;
    const zero = good.slice();
    new DataView(zero.buffer).setUint32(14, 0);
    tries['zero'] = zero;
    const huge = good.slice();
    new DataView(huge.buffer).setUint32(18, 60000);
    tries['huge'] = huge;
    tries['cmyk'] = buildPsd({ width: 2, height: 2, mode: 4, layers: [] });
    tries['lab'] = buildPsd({ width: 2, height: 2, mode: 9, layers: [] });
    tries['indexed'] = buildPsd({ width: 2, height: 2, mode: 2, layers: [] });
    tries['psb'] = buildPsd({ width: 2, height: 2, version: 2, layers: [] });
    tries['empty'] = new Uint8Array(0);
    tries['words'] = new TextEncoder().encode('just some words in a text file');
    tries['sevens'] = new Uint8Array(40).fill(7);
    tries['svg'] = new TextEncoder().encode('<svg/>');
    tries['short20'] = good.subarray(0, 20);
    const many = buildPsd({ width: 2, height: 2, layers: [] });
    const bad = many.slice();
    new DataView(bad.buffer).setUint32(30, 0x7fffff00);
    tries['badlen'] = bad;
    const says: Record<string, string | null> = {};
    for (const [name, bytes] of Object.entries(tries)) {
      write('psd', `bad-${name}.psd`, bytes);
      says[name] = await readLayered(bytes, 'x.psd').then(() => null, (e: Error) => e.message);
    }
    const prefixes: (string | null)[] = [];
    for (let n = 0; n < good.length; n++) prefixes.push(await readLayered(good.subarray(0, n), 'a.psd').then(() => null, (e: Error) => e.message));
    const flips: (string | null)[] = [];
    for (let i = 0; i < good.length; i += 3) {
      const b = good.slice();
      b[i] ^= 0xff;
      flips.push(await readLayered(b, 'a.psd').then(() => null, (e: Error) => e.message));
    }
    // A type layer with a byte spoilt: still words, or the picture of them, but never a crash.
    const wordy = buildPsd({ width: 20, height: 20, layers: [typeLayer('Hi', { shapeType: 1, box: [0, 0, 300, 100], text: 'Hi there\r', runs: [{ length: 3, style: runStyle({ size: 12 }) }, { length: 6, style: runStyle({ size: 20, font: 1, color: [1, 0, 0] }) }] })] });
    write('psd', 'spoilt.psd', wordy);
    const spoilt: unknown[] = [];
    for (let i = 0; i < wordy.length; i += 3) {
      const b = wordy.slice();
      b[i] ^= 0xff;
      try {
        const f = readSettled(b, NONE_HERE);
        const kinds = (nodes: typeof f.nodes): unknown[] => nodes.map((n) => (n.type === 'group' ? [n.name, kinds(n.children)] : n.type === 'text' ? ['text', n.name, n.text, n.font, n.size, n.x, n.y] : ['layer', n.name]));
        spoilt.push({ nodes: kinds(f.nodes), left: f.left, info: f.info });
      } catch (e) {
        spoilt.push({ error: (e as Error).message });
      }
    }
    write('psd', 'cases.json', { cases: out, says, prefixes, flips, spoilt });
    expect(Object.keys(out).length).toBeGreaterThan(20);
  });
});

/** A picture of coloured blocks, so every cell is different. */
function blocks(w: number, h: number, bw: number, bh: number, gap = 0, transparent = true): Uint8ClampedArray {
  const px = new Uint8ClampedArray(w * h * 4);
  if (!transparent) for (let i = 0; i < w * h; i++) px.set([20, 30, 40, 255], i * 4);
  const cols = Math.floor((w + gap) / (bw + gap));
  const rows = Math.floor((h + gap) / (bh + gap));
  for (let r = 0; r < rows; r++)
    for (let c = 0; c < cols; c++)
      for (let y = 0; y < bh; y++)
        for (let x = 0; x < bw; x++) {
          const o = ((r * (bh + gap) + y) * w + c * (bw + gap) + x) * 4;
          if (y === bh - 1 && x === 0) continue;
          px.set([(c * 60 + 30) & 255, (r * 90 + 40) & 255, (x * 20 + y * 10) & 255, 255], o);
        }
  return px;
}

describe.skipIf(!run)('write the sprite goldens', () => {
  it('sprites', () => {
    const still = (w: number, h: number, px: Uint8ClampedArray, notes: string[] = []): Picture => ({ width: w, height: h, frames: [{ pixels: px }], kind: 'png', notes });
    const sheet = still(24, 16, blocks(24, 16, 8, 8));
    const gutters = still(26, 10, blocks(26, 10, 6, 6, 2));
    const animated: Picture = { width: 8, height: 8, kind: 'gif', notes: ['a note'], frames: [0, 1, 2].map((k) => ({ pixels: blocks(8, 8, 4, 4).map((v, i) => (i % 5 === k ? 255 - v : v)) as unknown as Uint8ClampedArray, delay: [100, 100, 200][k] })) };
    const odd = still(10, 6, blocks(10, 6, 3, 3, 1), []);
    // More colours than a palette holds: the picker stands 256 colours for them, close ones merged.
    const manyPx = new Uint8ClampedArray(40 * 40 * 4);
    for (let y = 0; y < 40; y++) for (let x = 0; x < 40; x++) manyPx.set([x * 6 + (y % 3), y * 6 + (x % 5), (x * y) & 255, 255], (y * 40 + x) * 4);
    const many = still(40, 40, manyPx);
    const pictures: Record<string, Picture> = { sheet, gutters, animated, odd, many };
    const cuts: Record<string, ReturnType<typeof defaultCut>> = {
      whole: defaultCut(),
      grid: { ...defaultCut(), cutting: { how: 'grid', grid: { ...defaultGrid(24, 16), cellW: 8, cellH: 8 } } },
      gridcount: { ...defaultCut(), cutting: { how: 'grid', grid: { ...defaultGrid(24, 16), by: 'count', cols: 2, rows: 2, margin: 1, spacing: 1 } }, order: 'columns', align: 'centre' },
      auto: { ...defaultCut(), cutting: { how: 'auto', auto: { ...defaultAuto(), gutter: 2, tight: true } } },
    };
    const out: Record<string, unknown> = {};
    const strip = (sp: Sprite) => ({ width: sp.width, height: sp.height, frames: sp.frames.map((f) => ({ w: f.image.width, h: f.image.height, fnv: fnv(f.image.pixels), delay: f.delay ?? null, name: f.name ?? null, row: f.row })), tags: sp.tags, groups: sp.groups, notes: sp.notes });
    for (const [pn, pic] of Object.entries(pictures)) {
      for (const [cn, cut] of Object.entries(cuts)) {
        if (pn === 'many' && cn !== 'whole') continue;
        const sp = cutPicture(pic, cut);
        const entry: Record<string, unknown> = { sprite: strip(sp), docs: {} };
        if (sp.frames.length) {
          for (const way of ['picture', 'animation', 'boards', 'sheet'] as const) {
            for (const rows of [false, true]) {
              for (const palette of [false, true]) {
                const o: BuildOptions = { way, name: `${pn} ${cn}`, rowsAsSprites: rows, palette, ...(way === 'animation' && pn === 'sheet' ? { fps: 24 } : {}) };
                counter();
                const made = spriteDoc(sp, o);
                const k = `${way}|${rows}|${palette}`;
                (entry.docs as Record<string, unknown>)[k] = { doc: plain(made.doc), notes: made.notes };
                // And added to a smaller open drawing, from frame 2.
                counter();
                const host = newDoc({ name: 'Host', width: 20, height: 12, length: 4, fps: 12, pixel: { pixelSize: 1 } });
                const after = produce(host, (d) => {
                  (entry.docs as Record<string, unknown>)[k + '|into'] = { notes: spriteInto(d as never, sp, o, 2) };
                });
                (entry.docs as Record<string, { after?: unknown }>)[k + '|into'].after = plain(after);
              }
            }
          }
        }
        out[`${pn}/${cn}`] = entry;
      }
    }
    // Pictures as a sequence.
    const decoded = [0, 1, 2].map((i) => ({ path: `dir/walk-${i + 1}.png`, width: 6 + (i % 2) * 2, height: 5, pixels: blocks(6 + (i % 2) * 2, 5, 3, 2) }));
    const seq = sequenceSprite(decoded, { fps: 12, hold: 2, reverse: true });
    counter();
    const seqDoc = spriteDoc(seq, { way: 'animation', name: 'walk', rowsAsSprites: false, palette: false, fps: 12 });
    out['sequence'] = { sprite: strip(seq), doc: plain(seqDoc.doc), notes: seqDoc.notes };
    // Plans.
    const names = ['b/frame10.png', 'b/frame2.PNG', 'b/frame1.png', 'b/notes.txt', 'b/._frame1.png', 'b/Thumbs.db', 'b/frame4.png', 'c/run-0001.jpg', 'c/run-0002.jpg', 'c/run-0004.jpg', 'a.gif', 'x_7.webp', 'readme', '__MACOSX/z.png'];
    const plan = planSequence(names);
    const facts = { picked: plan.pictures, unreadable: [{ path: 'b/frame4.png', why: 'damaged or not a picture' }], sizes: [{ width: 10, height: 10 }, { width: 10, height: 10 }, { width: 12, height: 8 }] };
    const cmp = ['a2', 'a10', 'A2', 'a02', 'a2b', 'a-2', '10', '9', 'b', 'a'].flatMap((x) => ['a2', 'a10', 'a02', 'b', 'a2b', '9'].map((y) => [x, y, Math.sign(naturalCompare(x, y))]));
    out['plan'] = { plan, found: seqFound(plan, facts), foundOne: seqFound(planSequence(['x.png']), { picked: ['x.png'], unreadable: [], sizes: [{ width: 4, height: 4 }] }), report: sequenceReport('walk', 'add', 5, { width: 10, height: 12 }, plan, facts.unreadable, ['n1']), cmp, runs: names.map(runOf), gaps: gapsIn(['a1.png', 'a2.png', 'a5.png', 'a9.png']) };
    // Sprite sheet JSON: the frames, animations and slices a sheet's data file describes.
    const frameJson = (x: number, y: number, extra: Record<string, unknown> = {}) => ({ frame: { x, y, w: 8, h: 8 }, ...extra });
    const sheetTexts: Record<string, string> = {
      aseprite: JSON.stringify({ frames: { 'sheet 0.ase': frameJson(0, 0, { duration: 100 }), 'sheet 1.ase': frameJson(8, 0, { duration: 200 }), 'sheet 2.ase': frameJson(16, 0, { duration: 100 }), 'sheet 3.ase': frameJson(0, 8, { duration: 0 }), 'sheet 4.ase': frameJson(8, 8), 'sheet 5.ase': frameJson(16, 8) }, meta: { app: 'https://www.aseprite.org/', image: 'sheet.png', size: { w: 24, h: 16 }, frameTags: [{ name: 'idle', from: 0, to: 2, direction: 'forward' }, { name: 'run', from: 3, to: 9, direction: 'pingpong_reverse' }, { name: 'back', from: 1, to: 1, direction: 'reverse' }, { name: 'bad', from: 4, to: 2 }, { from: 0, to: 1 }], slices: [{ name: 'hit', color: '#0000ffff', keys: [{ frame: 0, bounds: { x: 1, y: 2, w: 4, h: 4 }, center: { x: 1, y: 1, w: 2, h: 2 }, pivot: { x: 2, y: 3 } }] }, { name: 'moves', keys: [{ frame: 0, bounds: { x: 0, y: 0, w: 3, h: 3 } }, { frame: 2, bounds: { x: 5, y: 1, w: 3, h: 3 } }, { frame: 2, bounds: { x: 6, y: 1, w: 3, h: 3 } }, { frame: 9, bounds: { x: 7, y: 2, w: 3, h: 3 } }] }, { name: 'late', keys: [{ frame: 3, bounds: { x: 2, y: 2, w: 2, h: 2 } }] }, { name: 'empty', keys: [] }, { keys: [] }] } }),
      packer: JSON.stringify({ frames: [{ filename: 'a', frame: { x: 0, y: 0, w: 8, h: 8 }, rotated: false, trimmed: true, spriteSourceSize: { x: 2, y: 1, w: 8, h: 8 }, sourceSize: { w: 12, h: 10 }, pivot: { x: 0.5, y: 1 } }, { filename: 'b', frame: { x: 8, y: 0, w: 8, h: 6 }, rotated: true, spriteSourceSize: { x: 0, y: 0, w: 6, h: 8 }, sourceSize: { w: 12, h: 10 } }, { frame: { x: 16, y: 0, w: 8, h: 8 } }, { frame: { x: 0, y: 0, w: 0, h: 8 } }, 'junk'], meta: { app: 'TexturePacker', image: 'sheet.png', size: { w: 24, h: 16 } } }),
      phaser: JSON.stringify({ textures: [{ image: 'x.png', size: { w: 24, h: 16 }, frames: [{ filename: 'f1', frame: { x: 0, y: 0, w: 8, h: 8 } }, { filename: 'f2', frame: { x: 8, y: 0, w: 8, h: 8 } }, { filename: 'f3', frame: { x: 16, y: 0, w: 8, h: 8 } }] }], meta: { app: 'phaser' } }),
      animations: JSON.stringify({ frames: { one: frameJson(0, 0), two: frameJson(8, 0), three: frameJson(16, 0), four: frameJson(0, 8) }, animations: { walk: { frames: ['one', 'two', 'three'], loop: false, direction: 'pingpong', repeat: 3 }, jump: { frames: [3, 3, 2] }, gap: { frames: ['one', 'three'] }, ghost: { frames: ['nobody'] }, empty: { frames: [] }, none: {} }, meta: {} }),
      outside: JSON.stringify({ frames: { a: frameJson(0, 0), b: frameJson(20, 0), c: frameJson(0, 14), d: frameJson(-1, 0) }, meta: {} }),
      outsideTags: JSON.stringify({ frames: { a: frameJson(0, 0, { duration: 100 }), b: frameJson(20, 0, { duration: 150 }), c: frameJson(8, 0, { duration: 200 }), d: frameJson(0, 14, { duration: 150 }), e: frameJson(16, 0, { duration: 300 }), f: frameJson(-1, 0) }, meta: { frameTags: [{ name: 'lost', from: 5, to: 5 }, { name: 'past', from: 4, to: 5 }, { name: 'mid', from: 1, to: 2 }, { name: 'all', from: 0, to: 5, direction: 'reverse' }, { name: 'gone', from: 3, to: 3 }], slices: [{ name: 'box', color: '#0000ffff', keys: [{ frame: 0, bounds: { x: 1, y: 1, w: 4, h: 4 } }, { frame: 1, bounds: { x: 2, y: 2, w: 4, h: 4 } }, { frame: 3, bounds: { x: 3, y: 3, w: 4, h: 4 } }, { frame: 4, bounds: { x: 4, y: 4, w: 4, h: 4 } }] }] } }),
      nested: JSON.stringify({ frames: { only: { x: 0, y: 0, width: 8, height: 8 } } }),
      notjson: '{nope',
      array: '[1,2]',
      noframes: JSON.stringify({ frames: {}, meta: {} }),
      unusable: JSON.stringify({ frames: { a: { frame: { x: 0, y: 0, w: 0, h: 0 } } } }),
    };
    const sheetOut: Record<string, unknown> = {};
    for (const [name, text] of Object.entries(sheetTexts)) {
      const data = readSheetJson(text);
      const entry: Record<string, unknown> = { data: data ? plain({ ...data, cells: data.cells.map(({ pivot: _p, ...c }) => c) }) : null };
      if (data) {
        const sp = cutPicture(sheet, { ...defaultCut(), cutting: { how: 'json', data } });
        entry.sprite = strip(sp);
        entry.slices = plain(sp.slices);
        const docs: Record<string, unknown> = {};
        for (const way of ['picture', 'animation', 'boards', 'sheet'] as const) {
          for (const rows of [false, true]) {
            const o: BuildOptions = { way, name: `json ${name}`, rowsAsSprites: rows, palette: true };
            counter();
            const made = spriteDoc(sp, o);
            const k = `${way}|${rows}`;
            docs[k] = { doc: plain(made.doc), notes: made.notes };
            counter();
            const host = newDoc({ name: 'Host', width: 20, height: 12, length: 4, fps: 12, pixel: { pixelSize: 1 } });
            const after = produce(host, (d) => {
              docs[k + '|into'] = { notes: spriteInto(d as never, sp, o, 2) };
            });
            (docs[k + '|into'] as { after?: unknown }).after = plain(after);
          }
        }
        entry.docs = docs;
      }
      sheetOut[name] = entry;
    }
    write('sprite', 'sheets.json', { texts: sheetTexts, out: sheetOut });
    write('sprite', 'cases.json', out);
    expect(Object.keys(out).length).toBeGreaterThan(10);
  });

  it('video plan', () => {
    const facts = [
      { name: 'a.mp4', duration: 2.4, width: 1920, height: 1080, fps: 29.97, hasSound: true },
      { name: 'b.webm', duration: 95.5, width: 320, height: 240, fps: 0, hasSound: false },
      { name: 'c.mov', duration: 1, width: 4000, height: 3000, fps: 24, hasSound: true, codec: 'avc' },
    ];
    const reqs = [
      { start: 0, end: 2.4, rate: 12, side: 1280, as: 'reference' as const },
      { start: 1, end: 95.5, rate: 30, side: 480, as: 'pixel' as const },
      { start: 0, end: 1, rate: 60, side: 2560, as: 'pixel' as const },
      { start: -1, end: Infinity, rate: 0, side: NaN, as: 'reference' as const },
      { start: 5, end: 3, rate: 200, side: 10, as: 'reference' as const },
    ];
    const out = {
      seconds: [0, 1, 2.4, 2.45, 59.95, 60, 65, 125.5, 3599].map((s) => [s, secondsText(s)]),
      counts: reqs.map((r) => [frameCount(r.start, r.end, r.rate), frameCountUncapped(r.start, r.end, r.rate), frameTimes(r.start, Number.isFinite(r.end) ? r.end : 1, r.rate > 0 ? r.rate : 1).slice(0, 40)]),
      sizes: [[1920, 1080, 1280], [320, 240, 1280], [4000, 3000, 160], [1, 1, 16], [0, 0, 100]].map(([w, h, s]) => frameSize(w, h, s)),
      landing: [landingFrames([0, 0.1, 0.5], 0, 12, 0), landingFrames([2, 2.5, 3.05], 2, 24, 5)],
      holds: [[12, 12], [24, 12], [1, 24], [30, 12]].map(([r, f]) => lastHold(r, f)),
      bytes: [[100, 1280, 720, 'pixel'], [300, 1280, 720, 'reference'], [1000, 320, 240, 'pixel']].map(([n, w, h, a]) => [estimateBytes(n as number, w as number, h as number, a as 'pixel'), mb(estimateBytes(n as number, w as number, h as number, a as 'pixel')), sizeWarning(n as number, w as number, h as number, a as 'pixel')]),
      mbs: [0, 1, 1048576, 3 * 1048576, 1024 ** 3, 2.5 * 1024 ** 3].map((b) => mb(b)),
      found: facts.flatMap((f) => reqs.slice(0, 3).map((r) => vidFound(f, r))),
      tidy: [...reqs, { start: 1.5, end: 1.5, rate: 12, side: 1000, as: 'pixel' as const }].map((r) => [tidyRequest(r, 2.4), tidyRequest(r, 0)]),
      report: reqs.slice(0, 3).map((r) => videoReport('clip', 7, r, { width: 320, height: 180 }, ['l1'], ['n1'], 'Added')),
    };
    write('video', 'plan.json', JSON.parse(JSON.stringify(out, (_k, v) => (v === Infinity ? 'Infinity' : Number.isNaN(v) ? 'NaN' : v))));
    expect(out.seconds.length).toBe(9);
  });
});
