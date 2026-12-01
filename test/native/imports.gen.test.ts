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
import { sequenceSprite } from '../../src/import/sequence/read';
import { foundSummary as seqFound, gapsIn, naturalCompare, planSequence, runOf, sequenceReport } from '../../src/import/sequence/plan';
import { estimateBytes, foundSummary as vidFound, frameCount, frameCountUncapped, frameSize, frameTimes, landingFrames, lastHold, mb, secondsText, sizeWarning, tidyRequest, videoReport } from '../../src/import/video/plan';
import { buildPsd, runStyle, solid as psdSolid, typeLayer, type TestLayer, type TypeRun } from '../import/psdBuilder';
import { readPsd } from '../../src/import/layered/psd';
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

describe.skipIf(!run)('write the layered goldens', () => {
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
    const pictures: Record<string, Picture> = { sheet, gutters, animated, odd };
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
