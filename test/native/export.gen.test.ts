/**
 * Reference exports for the native (Rust) exporter, native/crates/fl-export (phase 7's first wave): today's TypeScript
 * (src/export) run over the render goldens' pictures and documents, and what it writes put into native/goldens/export.
 *
 *   plan.json.gz   what `planExport` says (frames, order, size, name, loop, problem) for a set of documents and settings
 *   frames.json    the pictures every picture-based case is made from: names of pictures in goldens/render
 *   gif/           today's GIF bytes for the same frames (palette, dither, loop, timing) and what a reader finds in each
 *   apng/          the same for animated PNGs
 *   sheet/         today's `buildSheetFiles` for a set of settings: every file it writes (the picture and the data)
 *   webp/          today's moving WebP packer over still WebPs made by ffmpeg (the fixtures), and the delays
 *   contact.json   the contact sheet's layout for a set of sizes and settings
 *   icons/         today's .ico and .icns containers over small PNGs, the plans for the icon parts, the favicon words
 *   svg.json.gz    today's `frameToSvg` for every document in goldens/render (ids from a counter, so compare them normalised)
 *
 * The pictures are the render goldens' (what the real renderer drew), so the writers are held to exact bytes or exact pixels
 * while the drawing itself is held to the render goldens' own tolerance (`cargo test -p fl-export`).
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/export):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/export.gen.test.ts
 */
import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { execFileSync } from 'node:child_process';
import { gzipSync } from 'node:zlib';
import { describe, expect, it } from 'vitest';
import type { Doc } from '../../src/core/format';
import { decodePng, encodePng, readChunks, type RawImage } from '../../src/io/png';
import { loadFile } from '../../src/io/file';
import { encodeApng } from '../../src/export/apng';
import { buildPalette, encodeGif, gifDelays, sampleFrames } from '../../src/export/gif';
import { buildSheetFiles } from '../../src/export/engines';
import { carryWarnings, docFeatures } from '../../src/export/carries';
import { flowExportNotes } from '../../src/core/flow';
import { slicesForExport, type ExportSlice } from '../../src/pixel/slices/model';
import type { Layer, Slice } from '../../src/core/format';
import { defaultSettings, planExport } from '../../src/export/plan';
import { loadShapeExports } from '../../src/export/shapeExport';
import { frameSvgExport } from '../../src/export/svg';
import { DEFAULT_SHEET, type ExportSettings, type SheetSettings } from '../../src/export/types';
import { newDoc } from '../../src/core/doc';
import { UNITY_ASMDEF, UNITY_SCRIPT } from '../../src/export/engines';
import { buildAnimatedWebp, webpDelays } from '../../src/export/webp';
import { rgbaToI420 } from '../../src/export/yuv';
import { planMix } from '../../src/audio/mix';
import { clipGain } from '../../src/audio/clips';
import { CONTACT_SIDE, contactSheetSize, contactSubtitle, type ContactSize } from '../../src/export/contact';
import { buildIco, buildIcns, faviconHtml, faviconManifest, faviconReadme, fitRect, ICNS_TYPES, planFavicon, planIcons } from '../../src/export/icons';

const ROOT = join(__dirname, '../..');
const RENDER = join(ROOT, 'native/goldens/render');
const OUT = join(ROOT, 'native/goldens/export');
const run = process.env.NATIVE_GOLDENS === '1';

interface Case {
  name: string;
  doc: string;
  frame: number;
  scale: number;
  options: { background?: boolean };
  width: number;
  height: number;
}

const renderCases: Case[] = run ? JSON.parse(readFileSync(join(RENDER, 'cases.json'), 'utf8')).cases : [];

const picture = (name: string): RawImage => decodePng(new Uint8Array(readFileSync(join(RENDER, `${name}.png`))));
const hasSeeThrough = (img: RawImage): boolean => {
  for (let i = 3; i < img.pixels.length; i += 4) if (img.pixels[i] < 255) return true;
  return false;
};
const write = (rel: string, data: string | Uint8Array) => {
  mkdirSync(join(OUT, rel, '..'), { recursive: true });
  writeFileSync(join(OUT, rel), data);
};
const writeGz = (rel: string, v: unknown) => write(rel, gzipSync(JSON.stringify(v)));

// ---------------------------------------------------------------------------------------------------------------------
// The pictures the writers are given: kitchen sink frames (flat colour and soft edges, 320 x 192), and the small see-through
// ones of one size, from the render goldens.

const KITCHEN = ['kitchen-sink-f0', 'kitchen-sink-f6', 'kitchen-sink-f12', 'kitchen-sink-f18'];

function seeThroughSet(): string[] {
  const bySize = new Map<string, string[]>();
  for (const c of renderCases) {
    if (c.name.startsWith('kitchen')) continue;
    const img = picture(c.name);
    if (!hasSeeThrough(img)) continue;
    const k = `${img.width}x${img.height}`;
    bySize.set(k, [...(bySize.get(k) ?? []), c.name]);
  }
  return [...bySize.values()].sort((a, b) => b.length - a.length)[0].slice(0, 6);
}

// ---------------------------------------------------------------------------------------------------------------------
// GIF and APNG

interface GifCase {
  name: string;
  frames: string[];
  fps: number;
  loop: boolean;
  transparent: boolean;
  dither: boolean;
}

function gifCases(see: string[]): GifCase[] {
  return [
    { name: 'kitchen-flat', frames: KITCHEN, fps: 12, loop: true, transparent: false, dither: false },
    { name: 'kitchen-dither', frames: KITCHEN, fps: 12, loop: true, transparent: false, dither: true },
    { name: 'kitchen-once-24fps', frames: [...KITCHEN, ...KITCHEN.slice().reverse()], fps: 24, loop: false, transparent: false, dither: false },
    { name: 'see-through', frames: see, fps: 10, loop: true, transparent: true, dither: false },
    { name: 'see-through-dither', frames: see, fps: 8, loop: false, transparent: true, dither: true },
    { name: 'awkward-rate', frames: KITCHEN, fps: 7, loop: true, transparent: false, dither: false },
  ];
}

const toClamped = (img: RawImage) => new Uint8ClampedArray(img.pixels);

/** What a reader finds in a GIF: size, the global palette and each frame's delay in milliseconds. */
function readGif(b: Uint8Array) {
  const w = b[6] | (b[7] << 8);
  const h = b[8] | (b[9] << 8);
  const flags = b[10];
  const size = 3 * (1 << ((flags & 7) + 1));
  const palette: number[][] = [];
  for (let i = 0; i < size; i += 3) palette.push([b[13 + i], b[14 + i], b[15 + i]]);
  let p = 13 + size;
  let loop: number | null = null;
  const delays: number[] = [];
  const transparent: boolean[] = [];
  while (p < b.length && b[p] !== 0x3b) {
    if (b[p] === 0x21) {
      const label = b[p + 1];
      if (label === 0xff) loop = b[p + 16] | (b[p + 17] << 8);
      if (label === 0xf9) {
        delays.push((b[p + 4] | (b[p + 5] << 8)) * 10);
        transparent.push((b[p + 3] & 1) === 1);
      }
      p += 2;
      while (b[p] !== 0) p += b[p] + 1;
      p += 1;
    } else if (b[p] === 0x2c) {
      const lf = b[p + 9];
      p += 10;
      if (lf & 0x80) p += 3 * (1 << ((lf & 7) + 1));
      p += 1;
      while (b[p] !== 0) p += b[p] + 1;
      p += 1;
    } else break;
  }
  return { width: w, height: h, palette, loop, delays, transparent };
}

// ---------------------------------------------------------------------------------------------------------------------
// Sprite sheets

interface SheetCase {
  name: string;
  frames: string[];
  clips: { id: string; name: string; start: number; end: number; loop: boolean; direction?: string; repeat?: number }[];
  markers: { frame: number; name: string }[];
  fps: number;
  scale: number;
  whole: boolean;
  clipId: string | null;
  sheet: SheetSettings;
  maxSide: number;
  pixelArt?: boolean;
  slices?: ExportSlice[];
}

/** Slices in pixels of the exported picture: a plain one, a 9-patch with a pivot, a hand that moves (a 9-patch on one key), a clashing and an odd name. */
function sliceFixtures(): ExportSlice[] {
  const at = (x: number, y: number, w: number, h: number) => ({ x, y, w, h });
  return [
    { id: 's1', name: 'Coin', ...at(10, 12, 24, 24), pivot: { x: 22, y: 24 }, layerName: 'Art' },
    { id: 's2', name: 'Button', ...at(40, 8, 60, 30), center: at(48, 14, 44, 18), color: '#ff8800', layerName: 'Art' },
    { id: 's3', name: 'Button', ...at(120, 50, 30, 20), layerName: 'UI' },
    {
      id: 's4',
      name: 'Hand: left!',
      ...at(200, 20, 20, 20),
      pivot: { x: 205, y: 38 },
      layerName: 'Art',
      keys: [
        { frame: 0, ...at(200, 20, 20, 20), pivot: { x: 205, y: 38 } },
        { frame: 2, ...at(210, 30, 24, 22), center: at(214, 34, 16, 14), pivot: { x: 214, y: 50 } },
        { frame: 3, ...at(220, 40, 20, 20) },
      ],
    },
    { id: 's5', name: 'Hand: left!', ...at(2, 100, 16, 16), layerName: 'Art' },
  ] as ExportSlice[];
}

function sheetCases(see: string[]): SheetCase[] {
  const clips = [
    { id: 'idle', name: 'Idle', start: 0, end: 1, loop: true },
    { id: 'run', name: 'Run', start: 2, end: 3, loop: false, direction: 'pingpong', repeat: 2 },
  ];
  const base = { frames: KITCHEN, clips, markers: [], fps: 12, scale: 1, whole: true, clipId: null as string | null, maxSide: 16384 };
  const s = (o: Partial<SheetSettings>): SheetSettings => ({ ...DEFAULT_SHEET, ...o });
  return [
    { name: 'json-grid', ...base, sheet: s({ engine: 'json' }) },
    { name: 'json-hash-padding-pot', ...base, sheet: s({ engine: 'json', jsonStyle: 'hash', padding: 3, pot: true, columns: 3 }) },
    { name: 'json-packed-trim-extrude', ...base, frames: see, sheet: s({ engine: 'json', layout: 'packed', trim: true, extrude: 2, padding: 1 }) },
    { name: 'json-trim-grid-dedupe', ...base, frames: [see[0], see[0], see[1], see[1], see[2]], clips: [], sheet: s({ engine: 'json', trim: true }) },
    { name: 'json-one-clip', ...base, whole: false, clipId: 'run', sheet: s({ engine: 'json' }) },
    { name: 'phaser', ...base, sheet: s({ engine: 'phaser', padding: 2 }) },
    { name: 'pixi', ...base, sheet: s({ engine: 'pixi', trim: false }) },
    { name: 'picture-only', ...base, sheet: s({ engine: 'none', json: false, columns: 2 }) },
    { name: 'separate-one-sheet', ...base, markers: [{ frame: 1, name: 'Hero face' }], sheet: s({ engine: 'json', content: 'separate' }) },
    { name: 'separate-files', ...base, sheet: s({ engine: 'json', content: 'separate', separateFiles: true, trim: true }) },
    { name: 'css', ...base, sheet: s({ engine: 'css', json: false }) },
    { name: 'css-json-trim-pixel', ...base, frames: see, pixelArt: true, sheet: s({ engine: 'css', json: true, trim: true, padding: 2 }) },
    { name: 'css-separate', ...base, markers: [{ frame: 1, name: 'Hero face' }], sheet: s({ engine: 'css', json: false, content: 'separate' }) },
    { name: 'css-numbered-name-clips', ...base, clips: [{ id: 'a', name: 'Idle', start: 0, end: 1, loop: true }, { id: 'b', name: 'idle', start: 2, end: 3, loop: false, direction: 'reverse', repeat: 3 }, { id: 'c', name: '2 Jump!', start: 0, end: 3, loop: true, direction: 'pingpong' }], sheet: s({ engine: 'css', json: false }) },
    { name: 'unity', ...base, sheet: s({ engine: 'unity', json: false }) },
    { name: 'unity-trim-pixel-noscript', ...base, frames: see, pixelArt: true, sheet: s({ engine: 'unity', json: false, trim: true, unityScript: false, layout: 'packed' }) },
    { name: 'godot', ...base, sheet: s({ engine: 'godot', json: false }) },
    { name: 'godot-scene-json-pixel', ...base, frames: see, pixelArt: true, sheet: s({ engine: 'godot', json: true, godotScene: true, godotPath: 'art\\hero\\Run Cycle.png', trim: true }) },
    { name: 'godot-res-path-separate', ...base, sheet: s({ engine: 'godot', json: false, content: 'separate', godotPath: 'res://sprites/heroes/face.png' }) },
    { name: 'godot-one-clip', ...base, whole: false, clipId: 'run', sheet: s({ engine: 'godot', json: false, godotScene: true }) },
    { name: 'slices-json', ...base, slices: sliceFixtures(), sheet: s({ engine: 'json', trim: true }) },
    { name: 'slices-phaser', ...base, slices: sliceFixtures(), sheet: s({ engine: 'phaser', padding: 2, trim: true }) },
    { name: 'slices-pixi', ...base, slices: sliceFixtures(), sheet: s({ engine: 'pixi', layout: 'packed', trim: true }) },
    { name: 'slices-unity', ...base, slices: sliceFixtures(), pixelArt: true, sheet: s({ engine: 'unity', json: false, trim: true }) },
    { name: 'slices-css', ...base, slices: sliceFixtures(), pixelArt: true, sheet: s({ engine: 'css', json: true }) },
    { name: 'slices-godot', ...base, slices: sliceFixtures(), pixelArt: true, sheet: s({ engine: 'godot', json: true, godotScene: true, trim: true }) },
    { name: 'slices-godot-one-clip', ...base, whole: false, clipId: 'run', slices: sliceFixtures(), sheet: s({ engine: 'godot', json: false }) },
    { name: 'slices-godot-separate', ...base, slices: sliceFixtures().slice(0, 2), sheet: s({ engine: 'godot', json: false, content: 'separate' }) },
  ];
}

// ---------------------------------------------------------------------------------------------------------------------
// The plan

function planDocs(): Record<string, Doc> {
  const mk = (o: Parameters<typeof newDoc>[0], extra: Partial<Doc> = {}): Doc => ({ ...newDoc(o), ...extra }) as Doc;
  const clips = [
    { id: 'a', name: 'Walk', start: 2, end: 7, loop: true },
    { id: 'b', name: 'Wave: big?', start: 8, end: 11, loop: false, direction: 'pingpong', repeat: 2 },
    { id: 'c', name: 'Back', start: 14, end: 12, loop: false, direction: 'reverse' },
    { id: 'd', name: 'Twice', start: 0, end: 2, loop: false, repeat: 3 },
  ];
  return {
    still: mk({ name: 'A still', width: 200, height: 100, length: 1, animated: false }),
    clips: mk({ name: 'Hero: run/jump', width: 320, height: 192, length: 24 }, { clips: clips as Doc['clips'] }),
    range: mk({ name: 'Ranged', width: 64, height: 64, length: 30 }, { inOut: { start: 20, end: 4 } } as Partial<Doc>),
    big: mk({ name: 'Big', width: 5000, height: 3000, length: 6 }),
    long: mk({ name: 'Long', width: 16, height: 16, length: 5200 }),
    odd: mk({ name: '  .Odd *name*  ', width: 33, height: 17, length: 5 }),
  };
}

function planCases(docs: Record<string, Doc>) {
  const out: { doc: string; frame: number; settings: Partial<ExportSettings>; plan: unknown }[] = [];
  const formats = ['png', 'gif', 'apng', 'pngseq', 'svg', 'sheet'];
  for (const [key, doc] of Object.entries(docs)) {
    const base = defaultSettings(doc);
    for (const format of formats) {
      const variants: Partial<ExportSettings>[] = [{}, { range: 'frame' }, { range: 'all', scale: 2 }, { range: 'inOut' }, ...doc.clips.map((c) => ({ range: 'clip' as const, clipId: c.id })), { range: 'clip', clipId: 'nope' }, { loop: false, loopTouched: true }, { scale: 0 }];
      for (const v of variants) {
        const settings: ExportSettings = { ...base, format, ...v };
        const p = planExport(doc, settings, 3);
        out.push({ doc: key, frame: 3, settings: { format, ...v }, plan: { range: p.range, count: p.count, order: p.order ?? null, loop: p.loop, loopFromClip: p.loopFromClip, width: p.width, height: p.height, name: p.name, problem: p.problem } });
      }
    }
  }
  return out;
}

// ---------------------------------------------------------------------------------------------------------------------

describe.skipIf(!run)('native export goldens', () => {
  it('writes the plans', () => {
    rmSync(OUT, { recursive: true, force: true });
    const docs = planDocs();
    // The documents as plain JSON (no pictures in them), for the Rust side to plan against.
    writeGz('plan.json.gz', { docs, cases: planCases(docs) });
  });

  it('writes GIFs and animated PNGs from the render goldens', () => {
    const see = seeThroughSet();
    write('frames.json', JSON.stringify({ kitchen: KITCHEN, seeThrough: see }, null, 1));
    const gifs = gifCases(see);
    const index: unknown[] = [];
    for (const c of gifs) {
      const imgs = c.frames.map(picture);
      const { width, height } = imgs[0];
      const bytes = encodeGif(imgs.map(toClamped), { width, height, fps: c.fps, loop: c.loop, transparent: c.transparent, dither: c.dither });
      write(`gif/${c.name}.gif`, bytes);
      const samples = sampleFrames(imgs.length).map((i) => toClamped(imgs[i]));
      index.push({ ...c, file: `gif/${c.name}.gif`, delays: gifDelays(imgs.length, c.fps), palette: buildPalette(samples, c.transparent), read: readGif(bytes) });
      // Animated PNG from the same frames: today's file, with its timing read back from the chunks.
      const apng = encodeApng(imgs, { width, height, fps: c.fps, loop: c.loop });
      write(`apng/${c.name}.png`, apng);
      const chunks = readChunks(apng);
      const fctl = chunks.filter((k) => k.type === 'fcTL').map((k) => ({ num: (k.data[20] << 8) | k.data[21], den: (k.data[22] << 8) | k.data[23] }));
      const actl = chunks.find((k) => k.type === 'acTL')!;
      const plays = (actl.data[4] << 24) | (actl.data[5] << 16) | (actl.data[6] << 8) | actl.data[7];
      index.push({ apng: c.name, file: `apng/${c.name}.png`, plays, delays: fctl });
    }
    write('gif.json', JSON.stringify({ cases: index }, null, 1));
    expect(index.length).toBe(gifs.length * 2);
  });

  it('writes the sprite sheets', () => {
    const see = seeThroughSet();
    const cases = sheetCases(see);
    const index: unknown[] = [];
    for (const c of cases) {
      const frames = c.frames.map(picture);
      const out = buildSheetFiles({
        doc: { name: 'Kitchen sink', clips: c.clips as Doc['clips'], markers: c.markers as Doc['markers'], fps: c.fps },
        sheet: c.sheet,
        frames,
        range: { start: 0, end: frames.length - 1 },
        whole: c.whole,
        clipId: c.clipId,
        scale: c.scale,
        name: 'Kitchen sink',
        pixelArt: c.pixelArt ?? false,
        maxSide: c.maxSide,
        slices: c.slices ?? [],
      });
      for (const f of out.files) write(`sheet/${c.name}/${f.name}`, f.bytes);
      index.push({ ...c, files: out.files.map((f) => f.name), main: out.main, width: out.width, height: out.height });
    }
    write('sheet.json', JSON.stringify({ cases: index }, null, 1));
    write('unity-importer/FramelingSheetImporter.cs', UNITY_SCRIPT);
    write('unity-importer/FramelingSheetImporter.asmdef', UNITY_ASMDEF);
  });

  it('writes the slices an export finds on pixel layers', () => {
    const sl = (id: string, name: string, x: number, y: number, w: number, h: number, extra: Partial<Slice> = {}): Slice => ({ id, name, x, y, w, h, ...extra }) as Slice;
    const px = (id: string, name: string, pixelSize: number, slices: Slice[], extra: Record<string, unknown> = {}) => ({ id, kind: 'pixel', name, visible: true, pixelSize, slices, ...extra }) as unknown as Layer;
    const layers: Layer[] = [
      px('a', 'Art', 2, [
        sl('1', 'Coin', 5, 6, 12, 12, { pivot: { x: 11, y: 12 } }),
        sl('2', 'Panel', 20, 4, 30, 15, { center: { x: 24, y: 7, w: 22, h: 8 }, color: '#00aa55' }),
        sl('3', 'Hand', 100, 10, 10, 10, { keys: [{ frame: 0, x: 100, y: 10, w: 10, h: 10 }, { frame: 4, x: 104, y: 14, w: 12, h: 10, pivot: { x: 106, y: 20 } }, { frame: 9, x: 90, y: 2, w: 8, h: 8, center: { x: 92, y: 4, w: 4, h: 4 } }] }),
      ]),
      px('b', 'UI', 1, [sl('4', 'Coin', 3, 3, 7, 5), sl('5', 'coin', 1, 1, 1, 1)]),
      px('c', 'Hidden', 1, [sl('6', 'Nope', 1, 1, 4, 4)], { visible: false }),
      px('d', 'Ref', 1, [sl('7', 'Nope too', 1, 1, 4, 4)], { reference: true }),
      { id: 'e', kind: 'vector', name: 'Shapes', visible: true } as unknown as Layer,
    ];
    const cases = [
      { scale: 1, range: undefined },
      { scale: 3, range: { start: 0, end: 12 } },
      { scale: 1.5, range: { start: 2, end: 6 } },
      { scale: 1, range: { start: 5, end: 5 } },
    ].map((c) => ({ ...c, out: slicesForExport(layers, c.scale, c.range) }));
    write('slices-for-export.json', JSON.stringify({ layers, cases }, null, 1));
  });

  it('writes the carry lines the clip flow adds', () => {
    const clips = [
      { id: 'a', name: 'Idle', start: 0, end: 3, loop: true },
      { id: 'b', name: 'Run', start: 4, end: 7, loop: true },
      { id: 'c', name: 'Hurt', start: 8, end: 9, loop: false },
    ];
    const base = { ...newDoc({ name: 'Flowing', width: 64, height: 64, length: 10 }), clips } as unknown as Doc;
    const withFlow = (flow: unknown): Doc => ({ ...base, flow }) as unknown as Doc;
    const docs: Record<string, Doc> = {
      none: base,
      plain: withFlow({ transitions: [{ id: 't1', from: 'a', to: 'b', when: 'end' }] }),
      inputs: withFlow({ inputs: [{ name: 'speed', kind: 'number' }], transitions: [{ id: 't1', from: 'a', to: 'b', when: 'end' }] }),
      checks: withFlow({ inputs: [{ name: 'speed', kind: 'number' }, { name: 'grounded', kind: 'toggle' }], transitions: [{ id: 't1', from: 'a', to: 'b', when: 'now', conditions: [{ input: 'speed', op: '>', value: 0.5 }] }] }),
      any: withFlow({ transitions: [{ id: 't1', from: '*', to: 'c', when: 'trigger', trigger: 'hit' }] }),
      fades: withFlow({ transitions: [{ id: 't1', from: 'a', to: 'b', when: 'end', blend: 0.2 }] }),
      everything: withFlow({ inputs: [{ name: 'speed', kind: 'number' }], transitions: [{ id: 't1', from: 'a', to: 'b', when: 'now', conditions: [{ input: 'speed', op: '>=', value: 1 }], blend: 0.1 }, { id: 't2', from: '*', to: 'c', when: 'trigger', trigger: 'hit' }] }),
      problems: withFlow({ inputs: [{ name: 'speed', kind: 'number' }], transitions: [{ id: 't1', from: 'a', to: 'b', when: 'now' }, { id: 't2', from: 'b', to: 'c', when: 'now', conditions: [{ input: 'nope', op: '==', value: 1 }, { input: 'speed', op: '==', value: true }] }] }),
    };
    const formats = ['gif', 'png', 'svg', 'pdf', 'lottie', 'svganim', 'sheet', 'stickers', 'apng'];
    const cases = Object.entries(docs).flatMap(([key, doc]) => formats.map((format) => ({ doc: key, format, lines: carryWarnings(doc, format as never, docFeatures(doc)) })));
    const targets = Object.entries(docs).flatMap(([key, doc]) => (['godot', 'other'] as const).map((target) => ({ doc: key, target, lines: flowExportNotes(doc, target) })));
    write('carry-lines.json', JSON.stringify({ docs, cases, targets }, null, 1));
  });

  it('writes the moving WebP packing', () => {
    const see = seeThroughSet();
    const out: unknown[] = [];
    mkdirSync(join(OUT, 'webp'), { recursive: true });
    const stillsOf = (names: string[], lossless: boolean) =>
      names.map((n, i) => {
        const file = join(OUT, 'webp', `in-${lossless ? 'l' : 'y'}-${n}.webp`);
        execFileSync('ffmpeg', ['-y', '-loglevel', 'error', '-i', join(RENDER, `${n}.png`), '-c:v', 'libwebp', ...(lossless ? ['-lossless', '1'] : ['-quality', '80']), file]);
        return { name: `in-${lossless ? 'l' : 'y'}-${n}.webp`, bytes: new Uint8Array(readFileSync(file)), i };
      });
    const cases = [
      { name: 'kitchen-lossless', pics: KITCHEN, lossless: true, fps: 12, loop: true },
      { name: 'kitchen-lossy-once', pics: KITCHEN, lossless: false, fps: 24, loop: false },
      { name: 'see-through-lossless', pics: see, lossless: true, fps: 10, loop: true },
      { name: 'see-through-lossy', pics: see, lossless: false, fps: 7, loop: true },
    ];
    for (const c of cases) {
      const stills = stillsOf(c.pics, c.lossless);
      const delays = webpDelays(stills.length, c.fps);
      const first = picture(c.pics[0]);
      const bytes = buildAnimatedWebp(stills.map((s, i) => ({ file: s.bytes, ms: delays[i] })), { width: first.width, height: first.height, loop: c.loop });
      write(`webp/${c.name}.webp`, bytes);
      out.push({ ...c, inputs: stills.map((s) => s.name), delays, width: first.width, height: first.height, file: `webp/${c.name}.webp` });
    }
    const delays: unknown[] = [];
    for (const fps of [1, 7, 8, 12, 15, 23.976, 24, 25, 30, 48, 60, 100, 1000, 0]) for (const count of [1, 2, 3, 10, 24, 101]) delays.push({ fps, count, delays: webpDelays(count, fps) });
    write('webp.json', JSON.stringify({ cases: out, delays }, null, 1));
  });

  it('writes the contact sheet layouts', () => {
    const out: unknown[] = [];
    const docs = [{ width: 320, height: 192 }, { width: 64, height: 64 }, { width: 1920, height: 1080 }, { width: 100, height: 400 }, { width: 3, height: 3 }, { width: 1000, height: 1000 }];
    for (const d of docs) {
      for (const count of [1, 2, 5, 12, 24, 60, 300]) {
        for (const o of [{}, { contactSize: 'small' as ContactSize }, { contactSize: 'large' as ContactSize, contactColumns: 5 }, { contactLabels: false }, { contactColumns: 99 }, { contactColumns: 0.4 }]) {
          const { thumb, layout } = contactSheetSize(d, count, o);
          out.push({ doc: d, count, opts: o, thumb, columns: layout.columns, rows: layout.rows, width: layout.width, height: layout.height, labelH: layout.labelH, cells: layout.cells });
        }
      }
    }
    const subtitles = [[1, 12, 512, 512], [24, 12, 64, 32], [3, 23.976, 100, 100], [100, 30, 1920, 1080]].map(([n, f, w, h]) => ({ n, f, w, h, text: contactSubtitle(n, f, w, h) }));
    write('contact.json', JSON.stringify({ cases: out, subtitles, sides: CONTACT_SIDE }));
  });

  it('writes the icon containers and plans', () => {
    mkdirSync(join(OUT, 'icons'), { recursive: true });
    const sizes = [16, 24, 32, 48, 64, 128, 256, 512, 1024];
    const pngs = new Map<number, Uint8Array>();
    sizes.forEach((size, k) => {
      const px = new Uint8ClampedArray(2 * 2 * 4).map((_, i) => (i * 17 + k * 31) % 256);
      pngs.set(size, encodePng({ width: 2, height: 2, pixels: px } as RawImage));
    });
    const ico = buildIco([16, 24, 32, 48, 64, 128, 256].map((size) => ({ size, png: pngs.get(size)! })));
    const icns = buildIcns(ICNS_TYPES.map((t) => ({ type: t.type, png: pngs.get(t.size)! })));
    write('icons/test.ico', ico);
    write('icons/test.icns', icns);
    const fav = buildIco([16, 32, 48].map((size) => ({ size, png: pngs.get(size)! })));
    write('icons/fav.ico', fav);
    for (const [k, p] of pngs) write(`icons/in-${k}.png`, p);
    const parts = [{}, { png: false }, { ico: false, icns: false }, { mobile: true }, { png: false, ico: false, icns: false, mobile: false }, { png: false, mobile: true }];
    const plans = parts.map((p) => ({ parts: p, plan: planIcons(p, 'hero-run') }));
    const fits = [];
    for (const [w, h] of [[200, 100], [100, 200], [64, 64], [3, 1000], [370, 320]]) for (const [bw, bh] of [[16, 16], [64, 64], [370, 320], [1024, 1024]]) for (const mode of ['fit', 'fill'] as const) fits.push({ w, h, bw, bh, mode, box: fitRect(w, h, bw, bh, mode) });
    write('icons.json', JSON.stringify({ plans, fits, favicon: planFavicon(), html: faviconHtml(), readme: faviconReadme(), manifests: ['Hero run', 'A very long name indeed', 'Caf\u00e9 \ud83d\ude00 party time'].map((n) => ({ name: n, text: faviconManifest(n) })) }, null, 1));
  });

  it('writes the video colour maths and the sound plan', () => {
    mkdirSync(join(OUT, 'video'), { recursive: true });
    const cases: { name: string; width: number; height: number; file: string }[] = [];
    const synth = (w: number, h: number, seed: number) => {
      const px = new Uint8ClampedArray(w * h * 4);
      let x = seed;
      for (let i = 0; i < px.length; i++) {
        x = (x * 1103515245 + 12345) & 0x7fffffff;
        px[i] = i % 4 === 3 ? 255 : (x >> 16) & 255;
      }
      return px;
    };
    for (const [name, w, h] of [['even', 16, 12], ['odd', 7, 5], ['one', 1, 1], ['wide', 33, 2]] as const) {
      const px = synth(w, h, w * 31 + h);
      write(`video/${name}.rgba`, new Uint8Array(px.buffer));
      write(`video/${name}.i420`, rgbaToI420(px, w, h));
      cases.push({ name, width: w, height: h, file: name });
    }
    const kitchen = picture('kitchen-sink-f0');
    write('video/kitchen.i420', rgbaToI420(new Uint8ClampedArray(kitchen.pixels), kitchen.width, kitchen.height));
    cases.push({ name: 'kitchen', width: kitchen.width, height: kitchen.height, file: 'kitchen' });
    const clips = [{ start: 0, volume: 0.5 }, { start: 12 }, { start: 0, muted: true }, { start: 100 }, { start: 3, volume: 7 }, { start: 8, volume: -1 }, { start: 5, volume: Number.NaN }] as never[];
    const mixes = [];
    for (const [fps, start, count] of [[12, 6, 24], [24, 0, 48], [12, 0, 1], [30, 10, 5]]) {
      mixes.push({ fps, start, count, parts: planMix(clips, fps, start, count, () => 3).map((p) => ({ index: (clips as unknown[]).indexOf(p.clip), when: p.when, offset: p.offset, length: p.length, gain: p.gain })) });
    }
    write('video.json', JSON.stringify({ cases, clips: clips.map((c) => ({ ...(c as object), volume: Number.isNaN((c as { volume?: number }).volume) ? 'NaN' : (c as { volume?: number }).volume })), gains: (clips as unknown[]).map((c) => clipGain(c as never)), mixes }, null, 1));
  });

  it('writes the SVGs of every document in the render goldens', async () => {
    await loadShapeExports();
    const seen = new Set<string>();
    const out: { name: string; doc: string; frame: number; transparent: boolean; svg: string; notes: string[] }[] = [];
    for (const c of renderCases) {
      const key = `${c.doc}@${c.frame}@${c.options.background === false}`;
      if (seen.has(key)) continue;
      seen.add(key);
      const bytes = new Uint8Array(readFileSync(join(RENDER, 'docs', `${c.doc}.frameling`)));
      let doc: Doc;
      try {
        doc = loadFile(bytes).doc;
      } catch {
        continue;
      }
      try {
        const transparent = c.options.background === false;
        const r = frameSvgExport(doc, c.frame, { scale: 1, transparent });
        out.push({ name: c.name, doc: c.doc, frame: c.frame, transparent, svg: r.svg, notes: r.notes });
      } catch (e) {
        // Something today's SVG export cannot do in this environment (a canvas it wants): left out, said in the list.
        out.push({ name: c.name, doc: c.doc, frame: c.frame, transparent: false, svg: '', notes: [`threw: ${(e as Error).message}`] });
      }
    }
    writeGz('svg.json.gz', { cases: out });
    expect(out.length).toBeGreaterThan(50);
  });
});
