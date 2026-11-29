/**
 * Reference files for native/crates/fl-geom (bezier.rs, matrix.rs): today's TypeScript run over hand-picked and seeded
 * inputs, inputs and outputs written to native/goldens/geom/bezier/ and /matrix/.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/geom-bezier.gen.test.ts
 */
import { describe, it } from 'vitest';
import { evalCubic, findCorners, fitClosedLoop, fitCurve, rdp, sampleSubPath, type Cubic, type V } from '../../src/geometry/bezier';
import { about, apply, flips, matrixScale, multiply, rotateAbout, rotateBy, scaleAbout, scaleBy, translate, type Matrix } from '../../src/geometry/matrix';
import { runGoldens, seeded, writeGolden } from './geomShared';

const circle = (n: number, r: number, cx = 0, cy = 0, wob = 0, rnd?: () => number): V[] =>
  Array.from({ length: n }, (_, i) => {
    const a = (i / n) * Math.PI * 2;
    const rr = r + (rnd ? (rnd() - 0.5) * wob : 0);
    return { x: cx + Math.cos(a) * rr, y: cy + Math.sin(a) * rr };
  });
const rect = (x0: number, y0: number, x1: number, y1: number, step: number): V[] => {
  const o: V[] = [];
  for (let x = x0; x < x1; x += step) o.push({ x, y: y0 });
  for (let y = y0; y < y1; y += step) o.push({ x: x1, y });
  for (let x = x1; x > x0; x -= step) o.push({ x, y: y1 });
  for (let y = y1; y > y0; y -= step) o.push({ x: x0, y });
  return o;
};
const lshape = (): V[] => {
  const c = [[0, 0], [10, 0], [10, 4], [4, 4], [4, 10], [0, 10]];
  const o: V[] = [];
  for (let i = 0; i < c.length; i++) {
    const a = c[i];
    const b = c[(i + 1) % c.length];
    const n = Math.max(Math.abs(b[0] - a[0]), Math.abs(b[1] - a[1]));
    for (let k = 0; k < n; k++) o.push({ x: a[0] + ((b[0] - a[0]) * k) / n, y: a[1] + ((b[1] - a[1]) * k) / n });
  }
  return o;
};
/** Pixel-staircase outline of a blob, like a traced mask. */
const blob = (rnd: () => number, n: number): V[] => {
  const c = circle(n, 20, 30, 30, 8, rnd);
  return c.map((p) => ({ x: Math.round(p.x), y: Math.round(p.y) }));
};

describe.skipIf(!runGoldens)('geom bezier goldens', () => {
  it('writes them', () => {
    const rnd = seeded(7);
    const polylines: V[][] = [
      [],
      [{ x: 1, y: 2 }],
      [{ x: 0, y: 0 }, { x: 5, y: 5 }],
      [{ x: 0, y: 0 }, { x: 5, y: 0 }, { x: 10, y: 0 }],
      [{ x: 0, y: 0 }, { x: 0, y: 0 }, { x: 0, y: 0 }, { x: 0, y: 0 }],
      [{ x: 0, y: 0 }, { x: 4, y: 3 }, { x: 8, y: 0 }, { x: 12, y: 3 }],
      Array.from({ length: 101 }, (_, i) => ({ x: i, y: Math.sin(i / 10) * 5 + (i % 2 ? 0.2 : -0.2) })),
      circle(60, 10).slice(0, 16),
    ];
    for (let k = 0; k < 20; k++) {
      const n = 3 + Math.floor(rnd() * 50);
      const pts: V[] = [];
      let x = rnd() * 50;
      let y = rnd() * 50;
      for (let i = 0; i < n; i++) {
        x += (rnd() - 0.45) * 6;
        y += (rnd() - 0.5) * 6;
        pts.push({ x, y });
      }
      polylines.push(pts);
    }
    const epsList = [0, 0.7, 2];
    writeGolden('bezier', 'rdp', polylines.flatMap((pts) => epsList.map((eps) => ({ pts, eps, out: rdp(pts, eps) }))));

    const tans: [V, V][] = [[{ x: 1, y: 0 }, { x: -1, y: 0 }], [{ x: 0, y: 1 }, { x: 0, y: -1 }], [{ x: 0.6, y: 0.8 }, { x: -0.8, y: 0.6 }]];
    const fits: unknown[] = [];
    for (const pts of polylines.slice(0, 20)) for (const tol of [0.3, 1, 3]) for (const [t1, t2] of tans.slice(0, 2)) fits.push({ pts, tol, t1, t2, out: fitCurve(pts, tol, t1, t2) });
    writeGolden('bezier', 'fit_curve', fits);

    const cubics: Cubic[] = [
      [{ x: 0, y: 0 }, { x: 1, y: 2 }, { x: 3, y: 2 }, { x: 4, y: 0 }],
      [{ x: -5, y: 3 }, { x: 10, y: -7 }, { x: 2, y: 9 }, { x: 8, y: 8 }],
    ];
    for (let k = 0; k < 20; k++) cubics.push(Array.from({ length: 4 }, () => ({ x: (rnd() - 0.5) * 100, y: (rnd() - 0.5) * 100 })) as Cubic);
    writeGolden('bezier', 'eval_cubic', cubics.flatMap((b) => [0, 0.1, 0.25, 0.5, 0.77, 1].map((t) => ({ b, t, out: evalCubic(b, t) }))));

    const loops: V[][] = [
      circle(40, 10),
      circle(8, 5),
      circle(11, 5),
      rect(0, 0, 20, 12, 1),
      rect(0, 0, 24, 24, 2),
      lshape(),
      [{ x: 0, y: 0 }, { x: 1, y: 0 }],
      [{ x: 0, y: 0 }, { x: 4, y: 0 }, { x: 4, y: 4 }],
      [{ x: 0, y: 0 }, { x: 4, y: 0 }, { x: 4, y: 4 }, { x: 0, y: 0 }],
      [{ x: 0, y: 0 }, { x: 0, y: 0 }, { x: 4, y: 0 }, { x: 4, y: 4 }, { x: 0, y: 4 }, { x: 0, y: 0 }],
      circle(120, 30, 10, 10, 0.6, rnd),
    ];
    for (let k = 0; k < 12; k++) loops.push(blob(rnd, 12 + Math.floor(rnd() * 80)));
    for (let k = 0; k < 4; k++) loops.push(circle(20 + Math.floor(rnd() * 100), 5 + rnd() * 30, rnd() * 20, rnd() * 20, 2, rnd));
    const angles = [58];
    writeGolden('bezier', 'find_corners', loops.flatMap((p) => angles.map((angle) => ({ p, angle, out: findCorners(p, angle) }))));

    const optsList = [
      undefined,
      { simplify: 0.7, tolerance: 1, cornerAngle: 58, dense: true },
      { simplify: 0.7, tolerance: 1, cornerAngle: 58, span: 4 },
      { simplify: 1.5, tolerance: 0.5, cornerAngle: 40 },
      { simplify: 0.4, tolerance: 2, cornerAngle: 80, span: 2.5 },
    ];
    const closed: unknown[] = [];
    for (const lp of loops) for (const opts of optsList) closed.push({ loop: lp, opts: opts ?? null, out: opts ? fitClosedLoop(lp, opts) : fitClosedLoop(lp) });
    writeGolden('bezier', 'fit_closed_loop', closed);

    const sampled: unknown[] = [];
    for (const c of (closed as { out: ReturnType<typeof fitClosedLoop> }[]).filter((x) => x.out).filter((_, i) => i % 25 === 0)) {
      sampled.push({ sp: c.out, per: 16, out: sampleSubPath(c.out!, 16) });
      sampled.push({ sp: { ...c.out!, closed: false }, per: 5, out: sampleSubPath({ ...c.out!, closed: false }, 5) });
    }
    sampled.push({ sp: { points: [], closed: true }, per: 16, out: [] }, { sp: { points: [{ x: 1, y: 1 }], closed: false }, per: 16, out: sampleSubPath({ points: [{ x: 1, y: 1 }], closed: false }, 16) });
    writeGolden('bezier', 'sample_sub_path', sampled);

    // matrix
    const mats: Matrix[] = [[1, 0, 0, 1, 0, 0], [2, 0, 0, 3, 5, -4], [0, 1, -1, 0, 3, 3], [-1, 0, 0, 1, 10, 0], [1, 0.5, 0.25, 1, 0, 0], [0.5, 0, 0, 0.5, 0, 0]];
    for (let k = 0; k < 14; k++) mats.push(Array.from({ length: 6 }, () => (rnd() - 0.5) * 10) as unknown as Matrix);
    const mcases: unknown[] = [];
    for (const a of mats) {
      for (const b of mats) mcases.push({ fn: 'multiply', a, b, out: multiply(a, b) });
      mcases.push({ fn: 'about', m: a, cx: 3.5, cy: -2, out: about(a, 3.5, -2) });
      mcases.push({ fn: 'apply', m: a, x: 1.5, y: -7.25, out: apply(a, 1.5, -7.25) });
      mcases.push({ fn: 'matrixScale', m: a, out: matrixScale(a) });
      mcases.push({ fn: 'flips', m: a, out: flips(a) });
    }
    for (const [x, y] of [[1, 2], [-3, 0.5], [0, 0]]) {
      mcases.push({ fn: 'translate', x, y, out: translate(x, y) }, { fn: 'scaleBy', x, y, out: scaleBy(x, y) });
      mcases.push({ fn: 'scaleAbout', x, y, cx: 4, cy: 9, out: scaleAbout(x, y, 4, 9) });
      mcases.push({ fn: 'rotateBy', x, out: rotateBy(x) }, { fn: 'rotateAbout', x, cx: y, cy: 2, out: rotateAbout(x, y, 2) });
    }
    writeGolden('matrix', 'matrix', mcases);
  });
});
