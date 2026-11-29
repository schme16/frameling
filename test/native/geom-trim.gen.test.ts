/**
 * Reference files for native/crates/fl-geom (trim.rs): today's TypeScript run over seeded outlines and trims, written
 * to native/goldens/geom/trim/.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/geom-trim.gen.test.ts
 */
import { describe, it } from 'vitest';
import type { StrokePoint, SubPath, Trim } from '../../src/core/format';
import { cleanTrim, lerpTrim, makeTrim, outlineLength, pointsLength, sameTrim, trimActive, trimSubPaths, trimStrokePoints, trimWindows, trimWords } from '../../src/geometry/trim';
import { randomSubPath, runGoldens, seeded, writeGolden } from './geomShared';

describe.skipIf(!runGoldens)('geom trim goldens', () => {
  it('writes them', () => {
    const rnd = seeded(41);
    const trims: Trim[] = [
      { start: 0, end: 100, offset: 0 },
      { start: 0, end: 60, offset: 0 },
      { start: 25, end: 75, offset: 0 },
      { start: 75, end: 25, offset: 0 },
      { start: 0, end: 100, offset: 30 },
      { start: 0, end: 100, offset: -45 },
      { start: 10, end: 40, offset: 80 },
      { start: 10, end: 40, offset: -250 },
      { start: 50, end: 50, offset: 0 },
      { start: 0, end: 0.0000001, offset: 0 },
      { start: 0, end: 100, offset: 0.0000000001 },
      { start: -20, end: 130, offset: 0 },
      { start: 12.5, end: 66.6, offset: 1.25, order: 'inOrder' },
      { start: 0, end: 50, offset: 0, order: 'inOrder' },
      { start: 33.333, end: 99.9, offset: 12, order: 'together' },
    ];
    for (let k = 0; k < 25; k++) trims.push({ start: rnd() * 100, end: rnd() * 100, offset: (rnd() - 0.5) * 300, ...(k % 3 === 0 ? { order: 'inOrder' as const } : {}) });

    writeGolden('trim', 'trim_active', [...trims.map((t) => ({ t, out: trimActive(t) })), { t: null, out: false }]);
    writeGolden('trim', 'trim_words', [...trims.map((t) => ({ t, out: trimWords(t) })), { t: null, out: trimWords(undefined) }]);
    const raws: unknown[] = [null, 5, 'x', [], {}, { start: 'a' }, { start: 10, end: 'x', offset: 5 }, { start: 150, end: -3, offset: 5000 }, { order: 'inOrder', start: 10 }, { order: 'inOrder' }, { start: 0, end: 100, offset: 0 }, { start: 5, end: 100, offset: 0, order: 'together' }, { start: 20.5, end: 80.25, offset: -3.5 }];
    writeGolden('trim', 'clean_trim', raws.map((raw) => ({ raw, out: cleanTrim(raw) ?? null })));
    const makes: unknown[] = [];
    for (const t of trims) makes.push({ start: t.start, end: t.end, offset: t.offset, order: t.order ?? null, out: makeTrim(t.start, t.end, t.offset, t.order) ?? null });
    writeGolden('trim', 'make_trim', makes);
    const pairs: unknown[] = [];
    for (let i = 0; i < trims.length; i += 2) {
      const a = trims[i];
      const b = trims[(i * 7 + 3) % trims.length];
      pairs.push({ a, b, same: sameTrim(a, b), lerp: [0, 0.25, 0.5, 1].map((t) => lerpTrim(a, b, t) ?? null) });
      pairs.push({ a, b: null, same: sameTrim(a, undefined), lerp: [0.5].map((t) => lerpTrim(a, undefined, t) ?? null) });
      pairs.push({ a: null, b, same: sameTrim(undefined, b), lerp: [0.5].map((t) => lerpTrim(undefined, b, t) ?? null) });
    }
    pairs.push({ a: null, b: null, same: true, lerp: [0.5] .map(() => null) });
    pairs.push({ a: { start: 0, end: 50, offset: 0 }, b: { start: 0, end: 50, offset: 0, order: 'together' }, same: sameTrim({ start: 0, end: 50, offset: 0 }, { start: 0, end: 50, offset: 0, order: 'together' }), lerp: [] });
    writeGolden('trim', 'same_and_lerp', pairs);
    writeGolden('trim', 'trim_windows', trims.flatMap((t) => [true, false].map((closed) => ({ t, closed, out: trimWindows(t, closed) }))));

    const shapes: SubPath[][] = [
      [],
      [{ points: [{ x: 0, y: 0 }, { x: 10, y: 0 }], closed: false }],
      [{ points: [{ x: 0, y: 0 }, { x: 10, y: 0 }, { x: 10, y: 10 }, { x: 0, y: 10 }], closed: true }],
      [{ points: [{ x: 0, y: 0 }, { x: 10, y: 0 }, { x: 10, y: 10 }, { x: 0, y: 10 }], closed: false }],
      [{ points: [{ x: 5, y: 5 }], closed: false }],
      [{ points: [{ x: 5, y: 5 }, { x: 5, y: 5 }], closed: false }],
      [{ points: [{ x: 0, y: 0 }, { x: 10, y: 0 }], closed: true }],
    ];
    for (let k = 0; k < 8; k++) shapes.push([randomSubPath(rnd, 2 + Math.floor(rnd() * 6), rnd() < 0.5)]);
    for (let k = 0; k < 5; k++) shapes.push(Array.from({ length: 2 + Math.floor(rnd() * 3) }, () => randomSubPath(rnd, 2 + Math.floor(rnd() * 5), rnd() < 0.5, 0.4)));
    const cut: unknown[] = [];
    for (const paths of shapes) for (const t of trims.filter((_, i) => i % 3 === 0 || (paths.length > 1 && i % 2 === 0))) cut.push({ paths, trim: t, out: trimSubPaths(paths, t) });
    for (const paths of shapes.slice(0, 5)) cut.push({ paths, trim: null, out: trimSubPaths(paths, undefined) });
    writeGolden('trim', 'trim_sub_paths', cut);
    writeGolden('trim', 'outline_length', shapes.map((paths) => ({ paths, out: outlineLength(paths) })));

    const lines: StrokePoint[][] = [
      [],
      [{ x: 1, y: 1, p: 0.5 }],
      [{ x: 1, y: 1, p: 0.5 }, { x: 1, y: 1, p: 0.9 }],
      [{ x: 0, y: 0, p: 0 }, { x: 10, y: 0, p: 1 }],
      [{ x: 0, y: 0, p: 0.2 }, { x: 10, y: 0, p: 0.4 }, { x: 10, y: 10, p: 1 }, { x: 0, y: 10, p: 0.6 }],
    ];
    for (let k = 0; k < 12; k++) {
      let x = rnd() * 50;
      let y = rnd() * 50;
      lines.push(Array.from({ length: 3 + Math.floor(rnd() * 30) }, () => ({ x: (x += (rnd() - 0.4) * 8), y: (y += (rnd() - 0.5) * 8), p: rnd() })));
    }
    const sp: unknown[] = [];
    for (const pts of lines) for (const t of trims.filter((_, i) => i % 3 === 1)) sp.push({ points: pts, trim: t, out: trimStrokePoints(pts, t) });
    for (const pts of lines.slice(0, 5)) sp.push({ points: pts, trim: null, out: trimStrokePoints(pts, undefined) });
    writeGolden('trim', 'trim_stroke_points', sp);
    writeGolden('trim', 'points_length', lines.map((pts) => ({ points: pts, out: pointsLength(pts) })));
  });
});
