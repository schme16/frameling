/**
 * Reference exports for the native (Rust) exporter, native/crates/fl-export (phase 7's first wave): today's TypeScript
 * (src/export) run over the render goldens' pictures and documents, and what it writes put into native/goldens/export.
 *
 *   plan.json.gz   what `planExport` says (frames, order, size, name, loop, problem) for a set of documents and settings
 *   frames.json    the pictures every picture-based case is made from: names of pictures in goldens/render
 *   gif/           today's GIF bytes for the same frames (palette, dither, loop, timing) and what a reader finds in each
 *   apng/          the same for animated PNGs
 *   sheet/         today's `buildSheetFiles` for a set of settings: every file it writes (the picture and the data)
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
import { gzipSync } from 'node:zlib';
import { describe, expect, it } from 'vitest';
import type { Doc } from '../../src/core/format';
import { decodePng, encodePng, readChunks, type RawImage } from '../../src/io/png';
import { loadFile } from '../../src/io/file';
import { encodeApng } from '../../src/export/apng';
import { buildPalette, encodeGif, gifDelays, sampleFrames } from '../../src/export/gif';
import { buildSheetFiles } from '../../src/export/engines';
import { defaultSettings, planExport } from '../../src/export/plan';
import { loadShapeExports } from '../../src/export/shapeExport';
import { frameSvgExport } from '../../src/export/svg';
import { DEFAULT_SHEET, type ExportSettings, type SheetSettings } from '../../src/export/types';
import { newDoc } from '../../src/core/doc';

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
        pixelArt: false,
        maxSide: c.maxSide,
        slices: [],
      });
      for (const f of out.files) write(`sheet/${c.name}/${f.name}`, f.bytes);
      index.push({ ...c, files: out.files.map((f) => f.name), main: out.main, width: out.width, height: out.height });
    }
    write('sheet.json', JSON.stringify({ cases: index }, null, 1));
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
