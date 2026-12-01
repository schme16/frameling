/**
 * Reference runs for the native pixel and brush leftovers (`wip/native-pixel-rest`): one brush on both kinds of layer, from today's TypeScript.
 * The Rust side (`fl-app/src/app/brushes/translate.rs` and `parts.rs`) is held to what is written here:
 *
 *   translate.json.gz   a vector brush as a pixel brush and back (`toPixel`, `toVector`), what each side keeps but cannot draw (`keptOnPixels`,
 *                       `keptOnVectors`, `keptLine`), the picture outlines, and which half of each listed starter is made and which is worked out.
 *   parts.json.gz       the pixel brush's parts: what changed from how it came, and the tip, stick and paper put back.
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/pixelrest):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/pixelrest.gen.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, it } from 'vitest';
import { DEFAULT_BRUSH } from '../../src/core/doc';
import type { BrushSettings } from '../../src/core/format';
import { DEFAULT_DAB } from '../../src/dab/maths';
import { keptLine, keptOnPixels, keptOnVectors, pictureOutlines, toPixel, toVector } from '../../src/brushes/translate';
import { LISTED_STARTERS, madeOn, pixelHalf, vectorHalf } from '../../src/brushes/model';
import { STARTERS } from '../../src/brushes/starters';
import { PIXEL_STARTERS, pictureFromRows } from '../../src/brushes/pixelStarters';
import { pixelPartsOf, withPixelPaperOf, withPixelStickOf, withPixelTipOf } from '../../src/brushes/pixelParts';
import { bigLoss } from '../../src/brushes/translate';
import type { PixelSpec } from '../../src/dab/spec';
import { addPoint, applyLuts, autoPoints, cleanCurve, cleanLevels, curveLut, CURVE_PRESETS, gammaFromHandle, gammaHandleAt, histograms, levelsLut, movePoint, neutralTone, pointNear, removePoint, straightCurve, toneLuts, type Curve, type Tone } from '../../src/tone/maths';

const run = process.env.NATIVE_GOLDENS === '1';
const OUT = join(__dirname, '..', '..', 'native', 'goldens', 'pixelrest');

function writeGz(name: string, data: unknown): void {
  mkdirSync(OUT, { recursive: true });
  writeFileSync(join(OUT, name), gzipSync(Buffer.from(JSON.stringify(data)), { level: 9 }));
}

const tips: BrushSettings['tip'][] = [
  undefined,
  { kind: 'chalk', amount: 0.6, grain: 2, dry: 'chalk', paper: 'rough' },
  { kind: 'charcoal', amount: 0.4, grain: 1, dry: 'vine-charcoal' },
  { kind: 'chalk', amount: 0.5, grain: 3 },
  { kind: 'watercolour', amount: 0.7 },
  { kind: 'stamp', shape: 'star', spacing: 1.4, jitter: 0.5, scatter: 0.3, angle: 'random', gapVary: 0.4 },
  { kind: 'stamp', shape: 'dot', spacing: 0.8, jitter: 0, scatter: 0, angle: 'follow', turn: 0.2 },
  { kind: 'stamp', shape: 'custom', custom: [[-0.5, -0.5, 0.5, -0.5, 0.5, 0.5, -0.5, 0.5]], spacing: 1 },
  { kind: 'nib', roundness: 0.2, nibAngle: 45, angle: 'follow' },
  { kind: 'bristle', count: 14, stiffness: 0.5, amount: 0.2, body: 0.3, tone: 0.1 },
  { kind: 'along', fit: 'repeat' },
  { kind: 'edged' },
] as BrushSettings['tip'][];

describe('native pixel rest goldens', () => {
  it.skipIf(!run)('one brush on both kinds of layer', () => {
    const vectors: { name: string; brush: BrushSettings }[] = STARTERS.map((s) => ({ name: s.id, brush: s.brush }));
    let n = 0;
    for (const tip of tips) {
      for (const [size, thinning, ts, te, matte] of [[8, 0, 0, 0, 0], [20, 0.6, 12, 30, 0.3], [5, -0.4, 0, 0, 0]] as const) {
        vectors.push({ name: `synth-${n++}`, brush: { ...DEFAULT_BRUSH, size, thinning, taperStart: ts, taperEnd: te, ...(tip ? { tip: { ...tip, ...(matte ? { matte } : {}) } } : {}) } as BrushSettings });
      }
    }
    const toPix = vectors.map(({ name, brush }) => ({ name, brush, pixel: toPixel(brush), kept: keptOnPixels(brush), big: bigLoss(keptOnPixels(brush)), line: keptLine(keptOnPixels(brush), false) }));
    const specs: { name: string; spec: PixelSpec }[] = PIXEL_STARTERS.filter((p) => p.pixel).map((p) => ({ name: p.id, spec: p.pixel as PixelSpec }));
    const dab = (d: object): PixelSpec => ({ kind: 'dab', dab: { ...DEFAULT_DAB, ...d } as never });
    specs.push(
      { name: 'wet', spec: dab({ wet: 0.4, blend: 'multiply', flow: 0.5, opacity: 0.8 }) },
      { name: 'dual', spec: dab({ dual: { size: 1, spacing: 1, scatter: 0, cut: true } as never }) },
      { name: 'routes', spec: dab({ dynamics: [{ from: 'speed', to: 'size', amount: 0.5, invert: false }, { from: 'tilt', to: 'angle', amount: 0.3, invert: false }, { from: 'random', to: 'hue', amount: 0.2, invert: false }] }) },
      { name: 'invert', spec: dab({ dynamics: [{ from: 'pressure', to: 'size', amount: 0.5, invert: true }] }) },
      { name: 'tiny-picture', spec: dab({ tip: 'picture', picture: pictureFromRows(['#.#', '.#.', '#.#']), spacing: 1.5, sizeJitter: 0.35, angleJitter: 0.9 }) },
      { name: 'square-flung', spec: dab({ tip: 'square', scatter: 0.4, spacing: 1.2 }) },
      { name: 'soft', spec: { kind: 'soft', tool: 'smudge', size: 12, hardness: 0.4, flow: 0.6 } as PixelSpec },
      { name: 'soft-air', spec: { kind: 'soft', tool: 'airbrush', size: 20, hardness: 0.2, flow: 1 } as PixelSpec },
      { name: 'dry', spec: { kind: 'dry', medium: 'vine-charcoal', paper: 'rough', size: 14, hardness: 0.3, press: 0.5 } as PixelSpec },
    );
    const toVec = specs.map(({ name, spec }) => {
      const kept = keptOnVectors(spec);
      return { name, spec, brush: toVector(spec), kept, big: bigLoss(kept), line: keptLine(kept, true) };
    });
    const rows = [pictureFromRows(['##', '##']), pictureFromRows(['#.#', '.#.', '#.#']), pictureFromRows(['#'.repeat(40), ...Array.from({ length: 39 }, (_, i) => (i % 2 ? '#.'.repeat(20) : '.#'.repeat(20)))])];
    const outlines = rows.map((p) => ({ picture: p, rings: pictureOutlines(p) }));
    const halves = LISTED_STARTERS.map((p) => ({ id: p.id, name: p.name, group: p.group ?? null, madeVector: madeOn(p, 'vector'), madePixel: madeOn(p, 'pixel'), vector: vectorHalf(p), pixel: pixelHalf(p) }));
    writeGz('translate.json.gz', { toPix, toVec, outlines, halves });
  });

  it.skipIf(!run)('the pixel brush parts', () => {
    const was: PixelSpec[] = PIXEL_STARTERS.filter((p) => p.pixel && p.pixel.kind === 'dab').slice(0, 6).map((p) => p.pixel as PixelSpec);
    const cases: unknown[] = [];
    const dry = (m: string, size = 12): PixelSpec => ({ kind: 'dry', medium: m, size, hardness: 0.3, press: 0.5 }) as PixelSpec;
    const live: PixelSpec[][] = [];
    for (const w of was) {
      if (w.kind !== 'dab') continue;
      live.push([w, w]);
      live.push([w, { kind: 'dab', dab: { ...w.dab, size: w.dab.size + 4 } }]);
      live.push([w, { kind: 'dab', dab: { ...w.dab, tip: w.dab.tip === 'round' ? 'square' : 'round' } }]);
      live.push([w, { kind: 'dab', dab: { ...w.dab, grain: { paper: 'rough', depth: 0.5, scale: 2, moving: false } } }]);
      live.push([{ kind: 'dab', dab: { ...w.dab, grain: { paper: 'laid', depth: 0.5, scale: 2, moving: false } } }, { kind: 'dab', dab: { ...w.dab, grain: { paper: 'rough', depth: 0.5, scale: 2, moving: false } } }]);
    }
    live.push([dry('chalk'), dry('vine-charcoal')], [dry('chalk'), dry('chalk', 20)], [dry('chalk'), dry('chalk')]);
    for (const [a, b] of live) {
      cases.push({ was: a, live: b, parts: pixelPartsOf(a, b), tip: withPixelTipOf(b, a), stick: withPixelStickOf(b, a), paper: withPixelPaperOf(b, a) });
    }
    cases.push({ was: dry('chalk'), live: null, parts: pixelPartsOf(dry('chalk'), null) });
    writeGz('parts.json.gz', { cases });
  });

  it.skipIf(!run)('curves and levels', () => {
    const curves: Curve[] = [straightCurve(), ...CURVE_PRESETS.map((p) => p.curve), [{ x: 0, y: 30 }, { x: 40, y: 200 }, { x: 90, y: 20 }, { x: 255, y: 255 }], [{ x: 0, y: 0 }, { x: 100, y: 100 }, { x: 101, y: 140 }, { x: 255, y: 200 }]];
    const raws: unknown[] = [null, 5, [], [{ x: 10, y: 10 }], [{ x: 255, y: 3 }, { x: 0, y: 9 }, { x: 5, y: 40 }, { x: 6, y: 60 }, { x: 300, y: -4 }], [{ x: 'a', y: 1 }, { x: 128.4, y: 99.6 }]];
    const cleaned = raws.map((raw) => ({ raw, curve: cleanCurve(raw) }));
    const luts = curves.map((c) => ({ curve: c, lut: Array.from(curveLut(c)) }));
    const levels = [{ black: 0, white: 255, gamma: 1 }, { black: 20, white: 230, gamma: 1.6 }, { black: 250, white: 251, gamma: 0.3 }, { black: 100, white: 100, gamma: 12 }].map((raw) => {
      const l = cleanLevels(raw);
      return { raw, levels: l, lut: Array.from(levelsLut(l)), handle: gammaHandleAt(l), back: gammaFromHandle(l, 90) };
    });
    const tone: Tone = neutralTone();
    tone.levels.all = cleanLevels({ black: 12, white: 240, gamma: 1.3 });
    tone.levels.r = cleanLevels({ black: 0, white: 220, gamma: 0.8 });
    tone.curves.all = CURVE_PRESETS[2].curve;
    tone.curves.b = CURVE_PRESETS[0].curve;
    const px = new Uint8ClampedArray(4 * 24);
    let seed = 5;
    const rnd = () => ((seed = (seed * 1664525 + 1013904223) >>> 0) / 4294967296);
    for (let i = 0; i < 24; i++) px.set([Math.floor(rnd() * 256), Math.floor(rnd() * 256), Math.floor(rnd() * 256), i % 5 === 0 ? 0 : i % 7 === 0 ? 120 : 255], i * 4);
    const keep = Array.from({ length: 24 }, (_, i) => (i % 3 === 0 ? 0 : 1));
    const h = histograms(px, null);
    const hk = histograms(px, keep);
    const flat = new Uint8ClampedArray(4 * 40);
    for (let i = 0; i < 40; i++) flat.set([100 + (i % 20), 110 + (i % 20), 105, 255], i * 4);
    const edits = {
      add: addPoint(straightCurve(), 100, 140),
      addNear: addPoint(addPoint(straightCurve(), 100, 140).curve, 101, 10),
      move: movePoint(addPoint(straightCurve(), 100, 140).curve, 1, 3, 300),
      moveEnd: movePoint(straightCurve(), 0, 50, 40),
      remove: removePoint(addPoint(straightCurve(), 100, 140).curve, 1),
      removeEnd: removePoint(straightCurve(), 0),
      near: pointNear(addPoint(straightCurve(), 100, 140).curve, 104, 138, 8),
    };
    writeGz('tone.json.gz', {
      cleaned, luts, levels, edits,
      tone: { tone, luts: toneLuts(tone).map((l) => Array.from(l)), px: Array.from(px), applied: Array.from(applyLuts(px, toneLuts(tone))) },
      hist: { all: Array.from(h.all), r: Array.from(h.r), g: Array.from(h.g), b: Array.from(h.b), keep, kept: Array.from(hk.all) },
      auto: { flat: autoPoints(histograms(flat).all), none: autoPoints(new Uint32Array(256)), onetone: autoPoints(histograms(new Uint8ClampedArray([9, 9, 9, 255, 9, 9, 9, 255])).all), real: autoPoints(h.all) },
    });
  });
});
