/**
 * Reference runs for the second pass over the native pixel leftovers (`wip/native-pixel-rest-2`), from today's TypeScript. The Rust side
 * is held to what is written here:
 *
 *   clone.json.gz   the clone stamp (`src/retouch`): where it copies from (choose, offset, preview, copied-from) over a spread of spots,
 *                   and whole strokes through the dab engine with the clone pick, from the layer and from a picture of everything visible.
 *   ways.json.gz    the four ways to build a sprite (`src/pixel/way.ts`): the way a document is, what each move does to it, and what each would say.
 *   brush-text.json.gz  shared brush text read safely (`parseBrushesText`), and added to your list under fresh ids and names (`addShared`).
 *   parity.json.gz  the table of what the vector Brush and the pixel brush do not share yet (`test/brushes/parityGaps.ts`), beside the starters on each side.
 *   slices.json.gz  the slice model (`src/pixel/slices/model.ts`): tidying, colours and names, keys between frames, 9-patch borders, hit tests and drags.
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/pixelrest2):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/pixelrest2.gen.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, it } from 'vitest';
import { cleanDab } from '../../src/dab/maths';
import { bufferSurface, DabStroke } from '../../src/dab/stroke';
import { chooseSource, copiedFrom, noAim, previewSpot, strokeOffset } from '../../src/retouch/maths';
import { blurPick, clonePick, sharpenPick } from '../../src/retouch/picks';
import { blurAt, blurRadius, sharpenGain, sharpenOf, sharpenRadius } from '../../src/retouch/maths';
import { cleanRetouch } from '../../src/retouch/settings';
import { readerOf } from '../../src/retouch/source';
import type { Doc, Slice, SpriteWay } from '../../src/core/format';
import { setUidSource } from '../../src/core/doc';
import { BRUSH_PAIRS, ONE_SIDED_BRUSHES, ONE_SIDED_CONTROLS, TRANSLATES_FINE } from '../brushes/parityGaps';
import { LISTED_STARTERS, PIXEL_STARTERS, STARTERS, madeOn } from '../../src/brushes/model';
import { addShared, allPresets, brushesToText, parseBrushesText, type BrushPreset } from '../../src/brushes/model';
import { DEFAULT_BRUSH } from '../../src/core/doc';
import { DEFAULT_DAB } from '../../src/dab/maths';
import { chipLabel, convertWay, inferWay, newSpriteDoc, totalFrames, wayChoices, wayOf } from '../../src/pixel/way';
import { addKeyAt, borders, defaultBorders, dragSlice, freshSliceName, hitSlice, keyAt, moveSlice, rectBetween, removeKeyAt, setBorders, sliceAt, sliceColor, stopMoving, tidy, writeSliceAt, type Grab } from '../../src/pixel/slices/model';

const run = process.env.NATIVE_GOLDENS === '1';
const OUT = join(__dirname, '..', '..', 'native', 'goldens', 'pixelrest2');

function writeGz(name: string, data: unknown): void {
  mkdirSync(OUT, { recursive: true });
  writeFileSync(join(OUT, name), gzipSync(Buffer.from(JSON.stringify(data)), { level: 9 }));
}

const b64 = (a: ArrayLike<number>): string => Buffer.from(Uint8Array.from(a as ArrayLike<number>)).toString('base64');

/** Some picture to copy: bands of colour, a see-through stripe, a clear margin. */
function picture(w: number, h: number, shift: number): Uint8ClampedArray {
  const px = new Uint8ClampedArray(w * h * 4);
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w; x++) {
      const i = (y * w + x) * 4;
      if (x < w * 0.2 || y > h * 0.9) continue;
      const band = Math.floor((y + shift) / 9) % 3;
      px[i] = band === 0 ? 240 : band === 1 ? 70 + (x % 60) * 2 : 30;
      px[i + 1] = band === 0 ? 220 - (y % 30) : band === 1 ? 160 : 90 + ((x + y) % 80);
      px[i + 2] = band === 0 ? 90 : band === 1 ? 200 - (x % 50) : 220;
      px[i + 3] = (y + shift) % 13 < 3 ? 140 : 255;
    }
  return px;
}

describe('native pixel rest 2 goldens', () => {
  it.skipIf(!run)('the clone stamp', () => {
    const spots = [{ x: 10.7, y: 4.2 }, { x: 0, y: 0 }, { x: 33.5, y: 21.9 }, { x: -3.2, y: 8 }];
    const aims = spots.flatMap((s) => {
      const a = chooseSource(s);
      const withOffset = { ...a, offset: { x: -7, y: 12 } };
      return [a, withOffset].flatMap((aim) =>
        spots.flatMap((hover) => [true, false].map((aligned) => ({ aim, hover, aligned, offset: strokeOffset(aim, hover, aligned), preview: previewSpot(aim, hover, aligned), copied: copiedFrom(hover, { x: 3, y: -2 }) }))),
      );
    });
    const none = spots.flatMap((hover) => [true, false].map((aligned) => ({ aim: noAim(), hover, aligned, offset: strokeOffset(noAim(), hover, aligned), preview: previewSpot(noAim(), hover, aligned) })));
    const w = 96;
    const h = 64;
    const cases = [] as unknown[];
    const mk = (id: string, patch: Record<string, unknown>, offset: { x: number; y: number }, visible: boolean, pts: { x: number; y: number }[]) => {
      const r = cleanRetouch('clone', { brush: patch });
      const brush = cleanDab(JSON.parse(JSON.stringify(r.brush)));
      const base = picture(w, h, 0);
      const seen = picture(w, h, 4);
      const px = new Uint8ClampedArray(base);
      const surface = bufferSurface(px, w, h);
      const source = visible ? readerOf({ width: w, height: h, pixels: seen }) : readerOf({ width: w, height: h, pixels: base });
      const stroke = new DabStroke(surface, { brush, color: [0, 0, 0, 255], edge: 'smooth', pick: clonePick(source, offset) });
      for (const p of pts) stroke.moveTo(p, brush.size, brush.flow, {});
      stroke.finish();
      cases.push({ id, brush: r.brush, w, h, offset, visible, points: pts, base: b64(base), seen: visible ? b64(seen) : null, pixels: b64(px) });
    };
    const line = (x0: number, y0: number, x1: number, y1: number, n: number) => Array.from({ length: n }, (_, i) => ({ x: x0 + ((x1 - x0) * i) / (n - 1), y: y0 + ((y1 - y0) * i) / (n - 1) + Math.sin(i * 0.7) * 3 }));
    mk('soft-layer', {}, { x: 30, y: -12 }, false, line(20, 30, 70, 40, 14));
    mk('hard-layer', { size: 9, hardness: 1, spacing: 0.25 }, { x: -20, y: 5 }, false, line(40, 20, 80, 50, 12));
    mk('soft-visible', { size: 24 }, { x: 15, y: 15 }, true, line(10, 10, 60, 50, 16));
    mk('edge-off-the-picture', { size: 12, flow: 0.5 }, { x: 70, y: -40 }, false, line(5, 50, 60, 55, 10));
    mk('click', {}, { x: 10, y: 10 }, false, [{ x: 50, y: 30 }]);
    writeGz('clone.json.gz', { aims: [...aims, ...none], cases });
  });

  it.skipIf(!run)('the blur and sharpen brushes', () => {
    const w = 96;
    const h = 64;
    // The maths on a patch of picture: radius, gain, the average round a pixel and what a sharpen makes of it.
    const amounts = [0.05, 0.1, 0.3, 0.5, 0.7, 0.71, 0.9, 1, 0, 2, -1];
    const base = picture(w, h, 0);
    const read = (x: number, y: number, out: Uint8ClampedArray | number[]) => {
      if (x < 0 || y < 0 || x >= w || y >= h) return void (out[0] = out[1] = out[2] = out[3] = 0);
      const i = (y * w + x) * 4;
      out[0] = base[i]; out[1] = base[i + 1]; out[2] = base[i + 2]; out[3] = base[i + 3];
    };
    const spots = [[10, 10], [0, 0], [95, 63], [20, 40], [50, 30], [19, 5], [47, 59], [-2, 4], [200, 3]];
    const maths = amounts.map((a) => ({ amount: a, radius: blurRadius(a), gain: sharpenGain(a), reach: sharpenRadius(a) }));
    const blurs = spots.flatMap(([x, y]) => [1, 2, 3, 6].map((r) => { const out = new Uint8ClampedArray(4); blurAt(read, w, h, x, y, r, out); return { x, y, r, out: Array.from(out) }; }));
    const sharpens = [[200, 100, 50, 255], [0, 0, 0, 0], [10, 20, 30, 128], [250, 250, 250, 255], [5, 5, 5, 1]].flatMap((was) => [[100, 100, 100, 255], [0, 0, 0, 0], [250, 10, 40, 77]].flatMap((mean) => [0, 0.5, 1.5, 3].map((gain) => { const out = new Uint8ClampedArray(4); sharpenOf(was, mean, gain, out); return { was, mean, gain, out: Array.from(out) }; })));
    const cases = [] as unknown[];
    const mk = (id: string, kind: 'blur' | 'sharpen', patch: Record<string, unknown>, amount: number, pts: { x: number; y: number }[]) => {
      const r = cleanRetouch(kind, { brush: patch, amount });
      const brush = cleanDab(JSON.parse(JSON.stringify(r.brush)));
      const px = new Uint8ClampedArray(base);
      const stroke = new DabStroke(bufferSurface(px, w, h), { brush, color: [0, 0, 0, 255], edge: 'smooth', pick: (kind === 'blur' ? blurPick : sharpenPick)(bufferSurface(new Uint8ClampedArray(base), w, h), r.amount) });
      for (const p of pts) stroke.moveTo(p, brush.size, brush.flow, {});
      stroke.finish();
      cases.push({ id, kind, amount: r.amount, brush: r.brush, w, h, points: pts, base: b64(base), pixels: b64(px) });
    };
    const line = (x0: number, y0: number, x1: number, y1: number, n: number) => Array.from({ length: n }, (_, i) => ({ x: x0 + ((x1 - x0) * i) / (n - 1), y: y0 + ((y1 - y0) * i) / (n - 1) + Math.sin(i * 0.7) * 3 }));
    mk('blur-soft', 'blur', {}, 0.5, line(15, 12, 75, 40, 14));
    mk('blur-gentle', 'blur', { size: 8, hardness: 1 }, 0.05, line(30, 20, 60, 20, 8));
    mk('blur-strong', 'blur', { size: 30 }, 1, line(10, 30, 80, 30, 18));
    mk('blur-edge', 'blur', { size: 16, flow: 0.5 }, 0.8, line(2, 55, 90, 60, 12));
    mk('sharpen-soft', 'sharpen', {}, 0.5, line(15, 12, 75, 40, 14));
    mk('sharpen-strong', 'sharpen', { size: 22 }, 1, line(10, 30, 80, 30, 18));
    mk('sharpen-light', 'sharpen', { size: 10, hardness: 0.9 }, 0.2, line(20, 50, 70, 10, 12));
    mk('click', 'blur', {}, 0.5, [{ x: 50, y: 30 }]);
    writeGz('blur.json.gz', { maths, blurs, sharpens, cases });
  });

  it.skipIf(!run)('slices', () => {
    const J = <T,>(v: T): T => JSON.parse(JSON.stringify(v));
    const sl = (id: string, name: string, x: number, y: number, w: number, h: number, more: Partial<Slice> = {}): Slice => ({ id, name, x, y, w, h, ...more }) as Slice;
    const messy: Slice[] = [
      sl('a', 'Hero', 2.4, 3.5, 10.6, 8.2),
      sl('b', 'Panel', 0, 0, 30, 20, { center: { x: 5, y: 5, w: 20, h: 10 } }),
      sl('c', 'Tiny', -3.5, -2.5, 0, -4),
      sl('d', 'Odd', 4, 4, 9, 9, { center: { x: 40, y: -9, w: 0, h: 99 }, pivot: { x: 6.5, y: 7.4 } }),
      sl('e', 'Moves', 1, 1, 8, 8, { color: '#112233', keys: [{ frame: 0, x: 1, y: 1, w: 8, h: 8 }, { frame: 6, x: 9.5, y: 2, w: 8, h: 8, pivot: { x: 12, y: 9 } }] }),
      sl('f', 'Bad colour', 0, 0, 4, 4, { color: 'red' }),
    ];
    const tidied = messy.map((s) => { const c = J(s); tidy(c); return c; });
    const names = ['Hero', 'Panel', 'x', '', 'Ünï', 'a long name for a slice', 'Slice 1'].map((n) => ({ name: n, colour: sliceColor({ name: n }), fresh: freshSliceName([sl('1', 'Slice 1', 0, 0, 1, 1), sl('2', 'slice 3', 0, 0, 1, 1)]) }));
    const colours = [undefined, '#abcdef', '#abcdef12', 'abcdef', '#abc', '#zzzzzz'].map((c) => ({ colour: c ?? null, out: sliceColor({ name: 'Hero', color: c }) }));
    const rects = [[[1.2, 2.7], [8.5, 0.2]], [[3, 3], [3, 3]], [[-2.5, 4], [2.5, 4.5]], [[0, 0], [10, 10]]].map(([a, b]) => ({ a, b, r: rectBetween({ x: a[0], y: a[1] }, { x: b[0], y: b[1] }) }));
    // Keys: one slice through a run of edits at frames.
    const runs: unknown[] = [];
    for (const base of [J(tidied[0]), J(tidied[1]), J(tidied[4])]) {
      const s = J(base);
      const steps: unknown[] = [];
      const log = (what: string, arg: unknown) => steps.push({ what, arg, slice: J(s), at: [0, 3, 6, 9].map((f) => sliceAt(s, f)), key: [0, 3, 6, 9].map((f) => keyAt(s, f) ?? null) });
      addKeyAt(s, 4); log('addKeyAt', 4);
      writeSliceAt(s, 4, { x: 7, y: 6, w: 8, h: 9, pivot: { x: 8, y: 14 } }); log('writeSliceAt', 4);
      addKeyAt(s, 10); log('addKeyAt', 10);
      writeSliceAt(s, 10, { x: 20, y: 6, w: 8, h: 9 }); log('writeSliceAt', 10);
      writeSliceAt(s, 10, { x: 20, y: 6, w: 8, h: 9 }); log('writeSliceAt same', 10);
      removeKeyAt(s, 4); log('removeKeyAt', 4);
      removeKeyAt(s, 99); log('removeKeyAt nothing', 99);
      removeKeyAt(s, 10); log('removeKeyAt', 10);
      addKeyAt(s, 2); addKeyAt(s, 5); log('addKeyAt twice', 5);
      stopMoving(s, 5); log('stopMoving', 5);
      runs.push({ base, steps });
    }
    const nine = [[30, 20], [3, 3], [2, 9], [1, 1], [40, 7]].map(([w, h]) => {
      const s = sl('n', 'Nine', 3, 4, w, h);
      const b = defaultBorders(s);
      setBorders(s, b);
      const got = borders(s);
      const wild = J(s);
      setBorders(wild, { left: -4, top: 99, right: 3.5, bottom: 2.5 });
      return { w, h, defaults: b, slice: J(s), got, wild: J(wild), wildBorders: borders(wild) };
    });
    const moved = J(tidied[3]);
    moveSlice(moved, 5, -3);
    const grabs: Grab[] = ['body', 'n', 's', 'e', 'w', 'ne', 'nw', 'se', 'sw', 'pivot', 'cl', 'cr', 'ct', 'cb'];
    const list = tidied.filter((s) => !s.keys);
    const drags = list.flatMap((start) => grabs.flatMap((grab) => [[3, -2], [-40, 25.5], [0.5, 0.5]].map(([dx, dy]) => ({ start, grab, dx, dy, out: dragSlice(J(start), grab, dx, dy) }))));
    const hits: unknown[] = [];
    for (let y = -4; y <= 34; y += 1.5) for (let x = -4; x <= 34; x += 1.5) for (const reach of [1, 2.5]) { const h = hitSlice(J(list), x, y, reach); hits.push({ x, y, reach, hit: h ? { i: list.findIndex((s) => s.id === h.slice.id), grab: h.grab } : null }); }
    writeGz('slices.json.gz', { messy, tidied, names, colours, rects, runs, nine, moved, list, drags, hits });
  });

  it.skipIf(!run)('the ways a sprite is built', () => {
    const J = <T,>(v: T): T => JSON.parse(JSON.stringify(v));
    const counter = (start = 0) => { let n = start; setUidSource((p) => `${p}${++n}`); };
    const inputs: { name: string; doc: Doc }[] = [];
    for (const [w, h] of [[16, 16], [32, 24]]) for (const way of ['picture', 'animation', 'boards', 'sheet'] as SpriteWay[]) { counter(); inputs.push({ name: `${way}-${w}x${h}`, doc: J(newSpriteDoc({ way, width: w, height: h, name: `Sprite ${way}` })) }); }
    // A picture that grew a second frame, a sheet whose boards are not the same size, a doc with a drawing layer, boards with plain names on a sheet,
    // an animation with two layers, a sheet with clips of its own.
    const grown = J(inputs[0].doc); grown.length = 3; inputs.push({ name: 'picture-grew-frames', doc: grown });
    const odd = J(inputs.find((i) => i.name === 'sheet-16x16')!.doc); odd.artboards![1].content!.width = 96; inputs.push({ name: 'sheet-odd-size', doc: odd });
    const vec = J(inputs[1].doc); vec.layers.push({ id: 'vl', name: 'Ink', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [] } as never); inputs.push({ name: 'animation-with-vector-layer', doc: vec });
    const plain = J(inputs.find((i) => i.name === 'sheet-16x16')!.doc); plain.artboards!.forEach((a, i) => { a.name = `Board ${i + 1}`; }); delete plain.sprite; inputs.push({ name: 'sheet-with-plain-names', doc: plain });
    const two = J(inputs.find((i) => i.name === 'animation-16x16')!.doc); counter(500); two.layers.push({ ...J(two.layers[0]), id: 'l2', name: 'Colour', cels: J(two.layers[0].cels) } as never); inputs.push({ name: 'animation-two-layers', doc: two });
    const variation = J(inputs.find((i) => i.name === 'sheet-16x16')!.doc); variation.artboards![1].variationOf = 'artboard-1'; inputs.push({ name: 'sheet-with-variation', doc: variation });
    const cases = inputs.map(({ name, doc }) => {
      const results = {} as Record<string, unknown>;
      for (const to of ['picture', 'animation', 'boards', 'sheet'] as SpriteWay[]) {
        const d = J(doc);
        counter();
        const r = convertWay(d, to);
        results[to] = { change: r, doc: d };
      }
      return { name, doc, way: wayOf(doc), inferred: inferWay(doc), chip: chipLabel(doc), frames: totalFrames(doc), choices: wayChoices(J(doc)), results };
    });
    setUidSource(null as never);
    writeGz('ways.json.gz', { cases });
  });

  it.skipIf(!run)('shared brush text', () => {
    const J = <T,>(v: T): T => JSON.parse(JSON.stringify(v));
    const ink = { id: 'p1', name: 'Ink', tool: 'brush', brush: { ...DEFAULT_BRUSH, size: 12, thinning: 0.3 } } as unknown as BrushPreset;
    const dab = { id: 'p2', name: 'Soft  dab', tool: 'pixel', brush: { ...DEFAULT_BRUSH }, pixel: { kind: 'dab', dab: { ...DEFAULT_DAB, size: 9, hardness: 0.4 } }, group: 'Mine & more' } as unknown as BrushPreset;
    const good = brushesToText([ink, dab]);
    const parsed = J(JSON.parse(good));
    const texts: { name: string; text: string }[] = [
      { name: 'two brushes', text: good },
      { name: 'with a byte order mark', text: '﻿' + good },
      { name: 'not json', text: 'brushes please' },
      { name: 'wrong format', text: JSON.stringify({ ...parsed, format: 'something-else' }) },
      { name: 'newer version', text: JSON.stringify({ ...parsed, version: 99 }) },
      { name: 'no presets', text: JSON.stringify({ ...parsed, presets: 'none' }) },
      { name: 'empty list', text: JSON.stringify({ ...parsed, presets: [] }) },
      { name: 'a null', text: 'null' },
      { name: 'some unreadable', text: JSON.stringify({ ...parsed, presets: [parsed.presets[0], { name: '' }, { name: 'X', tool: 'laser' }, { name: 'Y', tool: 'pixel', pixel: { kind: 'nope' } }, 5, parsed.presets[1], { name: 'No brush', tool: 'brush' }] }) },
      { name: 'only unreadable', text: JSON.stringify({ ...parsed, presets: [{ name: '' }, 7] }) },
      { name: 'too big', text: 'x'.repeat(1024 * 1024 + 1) },
      { name: 'a clashing name', text: JSON.stringify({ ...parsed, presets: [{ ...parsed.presets[0], name: 'Ink' }, { ...parsed.presets[0], name: 'ink' }, { ...parsed.presets[0], name: allPresets([])[0].name }] }) },
    ];
    const cases = texts.map(({ name, text }) => {
      const r = parseBrushesText(text);
      const mine: BrushPreset[] = [J(ink)];
      let n = 0;
      const added = r.ok ? addShared(mine, r.presets, () => `b${++n}`) : null;
      return { name, text: text.length > 100000 ? null : text, big: text.length > 100000, result: r, mine, added };
    });
    writeGz('brush-text.json.gz', { cases, starters: allPresets([]).map((p) => p.name) });
  });

  it.skipIf(!run)('the parity table', () => {
    writeGz('parity.json.gz', {
      pairs: BRUSH_PAIRS,
      oneSided: ONE_SIDED_BRUSHES,
      translatesFine: TRANSLATES_FINE,
      controls: ONE_SIDED_CONTROLS,
      vectorIds: STARTERS.map((b) => b.id),
      pixelIds: PIXEL_STARTERS.map((b) => b.id),
      listed: LISTED_STARTERS.map((b) => ({ id: b.id, name: b.name, vector: madeOn(b, 'vector'), pixel: madeOn(b, 'pixel') })),
    });
  });
});
