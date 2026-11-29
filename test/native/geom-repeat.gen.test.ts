/**
 * Reference files for native/crates/fl-geom (repeat.rs): today's TypeScript run over seeded repeats and matrices,
 * written to native/goldens/geom/repeat/.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/geom-repeat.gen.test.ts
 */
import { describe, it } from 'vitest';
import type { Repeat, Shape } from '../../src/core/format';
import { kitchenSinkDoc } from '../../src/export/kitchenSink';
import type { Matrix } from '../../src/geometry/matrix';
import {
  axisReflections, cleanRepeat, copyAs, dragRepeat, gridSize, lineAngle, mirrorLine, reflectAcross, reflectThrough, reflectX, reflectY, repeatCount, repeatHandles, repeatMatrices, ringCount, ringStep, sameRepeat, transformRepeat,
  type HandleId,
} from '../../src/geometry/repeat';
import { runGoldens, seeded, writeGolden } from './geomShared';

describe.skipIf(!runGoldens)('geom repeat goldens', () => {
  it('writes them', () => {
    const rnd = seeded(53);
    const repeats: Repeat[] = [
      { kind: 'grid', cols: 3, rows: 2, dx: 10, dy: 20 },
      { kind: 'grid', cols: 1, rows: 1, dx: 0, dy: 0 },
      { kind: 'grid', cols: 500, rows: 9, dx: -3, dy: 4 },
      { kind: 'grid', cols: 2.6, rows: 0, dx: 1.5, dy: -1.5 },
      { kind: 'ring', count: 6, cx: 50, cy: 40 },
      { kind: 'ring', count: 5, cx: 0, cy: 0, sweep: 180 },
      { kind: 'ring', count: 5, cx: 10, cy: 10, sweep: -90, turn: false },
      { kind: 'ring', count: 8, cx: 10, cy: 10, turn: false },
      { kind: 'ring', count: 1, cx: 3, cy: 3 },
      { kind: 'ring', count: 0, cx: 3, cy: 3 },
      { kind: 'mirror', x: 10, y: 20 },
      { kind: 'mirror', x: 10, y: 20, angle: 0 },
      { kind: 'mirror', x: 10, y: 20, angle: 45 },
      { kind: 'mirror', x: -5, y: 7, angle: 135.5 },
      { kind: 'mirror', x: 10, y: 20, point: true },
    ];
    for (let k = 0; k < 20; k++) {
      const n = rnd();
      if (n < 0.33) repeats.push({ kind: 'grid', cols: 1 + Math.floor(rnd() * 30), rows: 1 + Math.floor(rnd() * 30), dx: (rnd() - 0.5) * 100, dy: (rnd() - 0.5) * 100 });
      else if (n < 0.66) repeats.push({ kind: 'ring', count: 1 + Math.floor(rnd() * 40), cx: rnd() * 200, cy: rnd() * 200, ...(rnd() < 0.5 ? { sweep: (rnd() - 0.5) * 700 } : {}), ...(rnd() < 0.4 ? { turn: false } : {}) });
      else repeats.push({ kind: 'mirror', x: rnd() * 200, y: rnd() * 200, ...(rnd() < 0.2 ? { point: true } : rnd() < 0.7 ? { angle: rnd() * 180 } : {}) });
    }
    const mats: Matrix[] = [[1, 0, 0, 1, 0, 0], [2, 0, 0, 3, 5, -4], [0, 1, -1, 0, 3, 3], [-1, 0, 0, 1, 10, 0], [1, 0, 0, -1, 0, 8], [1, 0.5, 0.25, 1, 0, 0], [0, -1, 1, 0, 0, 0]];
    for (let k = 0; k < 10; k++) mats.push(Array.from({ length: 6 }, () => (rnd() - 0.5) * 6) as unknown as Matrix);

    writeGolden('repeat', 'reflect', [
      ...[0, 10.5, -33].map((v) => ({ fn: 'reflectX', v, out: reflectX(v) })),
      ...[0, 10.5, -33].map((v) => ({ fn: 'reflectY', v, out: reflectY(v) })),
      { fn: 'reflectThrough', x: 4, y: -9, out: reflectThrough(4, -9) },
      ...[0, 90, 180, 270, -90, 45, 30, 135, 22.5, 359, -1, 720.5].map((angle) => ({ fn: 'reflectAcross', x: 3, y: 4, angle, out: reflectAcross(3, 4, angle) })),
      ...[[false, false], [true, false], [false, true], [true, true]].map(([h, v]) => ({ fn: 'axisReflections', h, v, ax: 5, ay: 6, out: axisReflections(h, v, 5, 6) })),
    ]);
    writeGolden('repeat', 'sizes', [
      ...[[3, 2], [500, 9], [2.6, 0], [0.4, 0.4], [-5, 3], [20, 1000], [7, 7], [400, 400], [1.5, 2.5]].map(([cols, rows]) => ({ fn: 'gridSize', cols, rows, out: gridSize({ cols, rows }) })),
      ...[[1, 360], [5, 360], [5, 180], [5, -180], [5, 720], [2, 359], [0, 360], [1, 90], [8, -360]].map(([count, sweep]) => ({ fn: 'ringStep', count, sweep, out: ringStep(count, sweep) })),
      ...[0, 1, 1.4, 1.5, 2.5, 399.6, 401, 1000, -3].map((count) => ({ fn: 'ringCount', count, out: ringCount({ count }) })),
      ...repeats.map((r) => ({ fn: 'repeatCount', r, out: repeatCount(r) })),
    ]);
    writeGolden('repeat', 'mirror_line', repeats.filter((r) => r.kind === 'mirror').flatMap((r) => [1, 50].map((len) => ({ r, len, out: mirrorLine(r as never, len) }))));
    writeGolden('repeat', 'line_angle', [
      ...[[0, 0, 1, 0], [0, 0, 0, 1], [0, 0, -1, 0], [0, 0, 0, -1], [0, 0, 1, 1], [0, 0, 1, -1], [0, 0, -3, 1], [5, 5, 5.0000000001, 9]].map(([ax, ay, bx, by]) => ({ a: { x: ax, y: ay }, b: { x: bx, y: by }, out: lineAngle({ x: ax, y: ay }, { x: bx, y: by }) })),
      ...Array.from({ length: 30 }, () => {
        const a = { x: rnd() * 100, y: rnd() * 100 };
        const b = { x: rnd() * 100, y: rnd() * 100 };
        return { a, b, out: lineAngle(a, b) };
      }),
    ]);
    const pivots = [{ x: 0, y: 0 }, { x: 12, y: -7.5 }];
    writeGolden('repeat', 'repeat_matrices', repeats.flatMap((r) => pivots.map((pivot) => ({ r, pivot, out: repeatMatrices(r, pivot) }))));
    const raws: unknown[] = [
      null, 3, 'grid', [], {}, { kind: 'x' },
      { kind: 'grid' }, { kind: 'grid', cols: 3.7, rows: 2.2, dx: 5, dy: 'a' }, { kind: 'grid', cols: 999, rows: 999, dx: 1e9, dy: -1e9 },
      { kind: 'ring' }, { kind: 'ring', count: 6, cx: 3, cy: 4, sweep: 360 }, { kind: 'ring', count: 6, cx: 3, cy: 4, sweep: 1000, turn: false }, { kind: 'ring', count: 6, sweep: 'x', turn: true }, { kind: 'ring', count: 6, sweep: -90 },
      { kind: 'mirror' }, { kind: 'mirror', x: 4, y: 5, angle: 90 }, { kind: 'mirror', x: 4, y: 5, angle: -45 }, { kind: 'mirror', x: 4, y: 5, angle: 450.5 }, { kind: 'mirror', x: 4, y: 5, point: true, angle: 30 }, { kind: 'mirror', x: 4, y: 5, point: false, angle: 30 },
      ...repeats,
    ];
    writeGolden('repeat', 'clean_repeat', raws.map((raw) => ({ raw, out: cleanRepeat(raw) ?? null })));
    const pairs: unknown[] = [];
    for (let i = 0; i < repeats.length; i++) pairs.push({ a: repeats[i], b: repeats[(i * 5 + 1) % repeats.length], out: sameRepeat(repeats[i], repeats[(i * 5 + 1) % repeats.length]) }, { a: repeats[i], b: repeats[i], out: true }, { a: repeats[i], b: null, out: sameRepeat(repeats[i], undefined) });
    writeGolden('repeat', 'same_repeat', pairs);
    writeGolden('repeat', 'repeat_handles', repeats.map((r) => ({ r, from: { x: 9, y: -4 }, reach: 30, out: repeatHandles(r, { x: 9, y: -4 }, 30) })));
    const drags: unknown[] = [];
    const ids: HandleId[] = ['step', 'centre', 'point', 'end'];
    for (const r of repeats) for (const id of ids) for (let k = 0; k < 2; k++) {
      const to = { x: rnd() * 100, y: rnd() * 100 };
      const from = { x: rnd() * 100, y: rnd() * 100 };
      for (const steps of [false, true]) drags.push({ r, id, to, from, steps, out: dragRepeat(r, id, to, from, { steps }) });
    }
    for (const r of repeats.filter((r) => r.kind === 'mirror')) drags.push({ r, id: 'end', to: (r as { x: number }).x === 10 ? { x: 10, y: 20 } : { x: -5, y: 7 }, from: { x: 0, y: 0 }, steps: false, out: dragRepeat(r, 'end', (r as { x: number }).x === 10 ? { x: 10, y: 20 } : { x: -5, y: 7 }, { x: 0, y: 0 }) });
    writeGolden('repeat', 'drag_repeat', drags);
    writeGolden('repeat', 'transform_repeat', repeats.flatMap((r) => mats.map((m) => ({ r, m, out: transformRepeat(r, m) }))));

    // copyAs: one shape of each kind from the kitchen sink, dressed with an origin, a group and a repeat.
    const doc = kitchenSinkDoc();
    const byType = new Map<string, Shape>();
    for (const d of Object.values(doc.drawings)) if (d.kind === 'vector') for (const s of d.shapes) if (!byType.has(s.type)) byType.set(s.type, s);
    const copies: unknown[] = [];
    for (const s of byType.values()) {
      const dressed = { ...s, origin: 'orig1', group: 'grp1', ...(s.type !== 'particles' ? { repeat: repeats[4] } : {}) } as Shape;
      copies.push({ shape: dressed, id: 'newid', out: copyAs(dressed, 'newid') }, { shape: s, id: 'x2', out: copyAs(s, 'x2') });
    }
    writeGolden('repeat', 'copy_as', copies);
  });
});
