/**
 * Reference files for native/crates/fl-geom (barrier.rs, fill.rs): today's TypeScript run over seeded drawings, written
 * to native/goldens/geom/barrier and /fill.
 *
 * The brush outline (perfect-freehand, in src/core/render.ts) is not part of this port, so every case also records the
 * outline today's TypeScript gives for each of its strokes (`outlines`, by shape id), and the Rust tests hand those back.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/geom-fill.gen.test.ts
 */
import { describe, it } from 'vitest';
import type { Shape, StrokeShape, SubPath } from '../../src/core/format';
import { strokeOutlineWhole } from '../../src/core/render';
import { flattenOutline, shapesToBarrier, thickPolyline, type BarrierOptions } from '../../src/geometry/barrier';
import { fillRegion, maskScale, pathsOverlap, rasteriseBarrier, type Rect } from '../../src/geometry/fill';
import { randomSubPath, runGoldens, seeded, writeGolden } from './geomShared';

type Rnd = () => number;
const pick = <T>(rnd: Rnd, xs: readonly T[]): T => xs[Math.floor(rnd() * xs.length)];
const between = (rnd: Rnd, a: number, b: number) => a + rnd() * (b - a);

let nextId = 0;
const id = (p: string) => `${p}${nextId++}`;

function stroke(rnd: Rnd, pts: [number, number][], size = pick(rnd, [1, 2, 3, 5, 8, 12]), opacity = 1): StrokeShape {
  return {
    id: id('s'),
    type: 'stroke',
    points: pts.map(([x, y]) => ({ x, y, p: 0.3 + rnd() * 0.7 })),
    brush: { size, thinning: pick(rnd, [0, 0.3, 0.6]), smoothing: 0.5, streamline: 0.4, taperStart: pick(rnd, [0, 0, 6]), taperEnd: pick(rnd, [0, 0, 6]), capStart: true, capEnd: true },
    color: '#000000',
    opacity,
  };
}

const sub = (pts: [number, number][], closed: boolean): SubPath => ({ points: pts.map(([x, y]) => ({ x, y })), closed });

function pathShape(rnd: Rnd, paths: SubPath[], fill: string | null, width: number | null, opacity = 1): Shape {
  return { id: id('p'), type: 'path', paths, fill, stroke: width === null ? null : { color: '#000000', width, join: 'round', cap: 'round' }, opacity };
}

function fillShape(paths: SubPath[], opacity = 1): Shape {
  return { id: id('f'), type: 'fill', paths, color: '#ff0000', opacity };
}

function polygon(cx: number, cy: number, r: number, n: number, wob: number, rnd: Rnd): [number, number][] {
  return Array.from({ length: n }, (_, i) => {
    const a = (i / n) * Math.PI * 2;
    const rr = r * (1 + (rnd() - 0.5) * wob);
    return [cx + Math.cos(a) * rr, cy + Math.sin(a) * rr] as [number, number];
  });
}

function outlinesOf(shapes: Shape[]): Record<string, number[][]> {
  const out: Record<string, number[][]> = {};
  for (const s of shapes) if (s.type === 'stroke') out[s.id] = strokeOutlineWhole(s);
  return out;
}

// ---------------------------------------------------------------- scenes

interface Scene {
  shapes: Shape[];
  clicks: { x: number; y: number }[];
}

function scene(rnd: Rnd, b: Rect, kind: number): Scene {
  const cx = b.x + b.width * between(rnd, 0.3, 0.7);
  const cy = b.y + b.height * between(rnd, 0.3, 0.7);
  const rmax = Math.min(b.width, b.height) * 0.4;
  const shapes: Shape[] = [];
  const clicks = [{ x: cx + (rnd() - 0.5) * 4, y: cy + (rnd() - 0.5) * 4 }];
  switch (kind) {
    case 0: {
      // A ring of brush stroke with a gap in it.
      const r = between(rnd, 12, rmax);
      const n = 30 + Math.floor(rnd() * 20);
      const gapArc = pick(rnd, [0, 0, 2, 5, 10, 18]);
      const gapAngle = gapArc / r;
      const a0 = rnd() * Math.PI * 2;
      const pts: [number, number][] = [];
      for (let i = 0; i <= n; i++) {
        const a = (i / n) * (Math.PI * 2 - gapAngle);
        pts.push([cx + Math.cos(a0 + a) * r, cy + Math.sin(a0 + a) * r]);
      }
      shapes.push(stroke(rnd, pts));
      break;
    }
    case 1: {
      // A closed path, stroked, filled or both.
      const r = between(rnd, 10, rmax);
      const poly = polygon(cx, cy, r, pick(rnd, [3, 4, 5, 8, 16]), 0.3, rnd);
      const mode = Math.floor(rnd() * 3);
      shapes.push(pathShape(rnd, [sub(poly, true)], mode === 1 ? null : '#00ff00', mode === 0 ? null : pick(rnd, [1, 2, 3, 6])));
      if (rnd() < 0.5) shapes.push(pathShape(rnd, [randomSubPath(rnd, 4, true, 0.4)].map((p) => ({ ...p, points: p.points.map((q) => ({ ...q, x: b.x + (q.x / 100) * b.width, y: b.y + (q.y / 100) * b.height, c1: undefined, c2: undefined })) })), null, 2));
      break;
    }
    case 2: {
      // A scribble of lines.
      const k = 3 + Math.floor(rnd() * 6);
      for (let i = 0; i < k; i++) {
        const n = 2 + Math.floor(rnd() * 6);
        shapes.push(stroke(rnd, Array.from({ length: n }, () => [b.x + rnd() * b.width, b.y + rnd() * b.height] as [number, number])));
      }
      clicks.push({ x: b.x + rnd() * b.width, y: b.y + rnd() * b.height });
      break;
    }
    case 3: {
      // A ring, an existing fill under the click, and another one beside it.
      const r = between(rnd, 15, rmax);
      shapes.push(pathShape(rnd, [sub(polygon(cx, cy, r, 20, 0.1, rnd), true)], null, pick(rnd, [2, 3])));
      shapes.push(fillShape([sub(polygon(cx, cy, r * 0.6, 12, 0.2, rnd), true)]));
      shapes.push(fillShape([sub(polygon(cx + r * 1.6, cy, r * 0.4, 12, 0.2, rnd), true)]));
      clicks.push({ x: cx + r * 0.8, y: cy }, { x: cx + r * 1.6, y: cy });
      break;
    }
    case 4: {
      // A room with a narrow channel running out of it.
      const w = between(rnd, 30, 70);
      const h = between(rnd, 20, 40);
      const x0 = cx - w / 2;
      const y0 = cy - h / 2;
      const slit = pick(rnd, [3, 4, 6]);
      const len = between(rnd, 20, 50);
      const lw = pick(rnd, [1, 2]);
      // Room, open on the right between y0+h/2 +- slit/2, where two walls run out as a channel.
      const my = cy;
      shapes.push(pathShape(rnd, [sub([[x0 + w, my - slit / 2], [x0 + w, y0], [x0, y0], [x0, y0 + h], [x0 + w, y0 + h], [x0 + w, my + slit / 2]], false)], null, lw));
      shapes.push(pathShape(rnd, [sub([[x0 + w, my - slit / 2], [x0 + w + len, my - slit / 2]], false), sub([[x0 + w, my + slit / 2], [x0 + w + len, my + slit / 2]], false)], null, lw));
      if (rnd() < 0.5) shapes.push(pathShape(rnd, [sub([[x0 + w + len, my - slit / 2], [x0 + w + len, my + slit / 2]], false)], null, lw));
      clicks.push({ x: x0 + w + len / 2, y: my }, { x: x0 + 5, y: y0 + 5 });
      break;
    }
    case 5: {
      // Rooms: a grid of lines with the odd gap.
      const nx = 1 + Math.floor(rnd() * 3);
      const ny = 1 + Math.floor(rnd() * 3);
      const gx = b.width / (nx + 1);
      const gy = b.height / (ny + 1);
      for (let i = 1; i <= nx; i++) {
        const x = b.x + gx * i;
        const brk = rnd() < 0.5 ? between(rnd, b.y, b.y + b.height) : -1e9;
        shapes.push(pathShape(rnd, [sub([[x, b.y + 4], [x, brk - 3]], false), sub([[x, brk + 3], [x, b.y + b.height - 4]], false)], null, 2));
      }
      for (let j = 1; j <= ny; j++) {
        const y = b.y + gy * j;
        shapes.push(stroke(rnd, [[b.x + 2, y], [b.x + b.width / 2, y + (rnd() - 0.5) * 6], [b.x + b.width - 2, y]], pick(rnd, [2, 4])));
      }
      clicks.push({ x: b.x + rnd() * b.width, y: b.y + rnd() * b.height });
      break;
    }
    default: {
      // Hidden things and other kinds mixed in.
      const r = between(rnd, 12, rmax);
      shapes.push(pathShape(rnd, [sub(polygon(cx, cy, r, 12, 0.2, rnd), true)], '#0000ff', 2, rnd() < 0.5 ? 0 : 1));
      shapes.push(stroke(rnd, [[cx - r, cy], [cx + r, cy + 3]], 3, 0));
      shapes.push({ id: id('i'), type: 'instance', symbolId: 'x', transform: { x: 0, y: 0, scaleX: 1, scaleY: 1, rotation: 0, skew: 0 }, opacity: 1, play: 'single', firstFrame: 0 } as Shape);
      break;
    }
  }
  return { shapes, clicks };
}

describe.skipIf(!runGoldens)('geom fill and barrier goldens', () => {
  it('writes them', () => {
    const rnd = seeded(2027);

    // ---- flatten_outline
    {
      const cases: unknown[] = [];
      for (let k = 0; k < 60; k++) {
        const n = k < 8 ? k : 4 + Math.floor(rnd() * 40);
        const points = Array.from({ length: n }, () => [rnd() * 100, rnd() * 100]);
        cases.push({ points, out: flattenOutline(points) });
      }
      writeGolden('barrier', 'flatten_outline', cases);
    }

    // ---- thick_polyline
    {
      const cases: unknown[] = [];
      for (let k = 0; k < 80; k++) {
        const n = k < 4 ? k : 2 + Math.floor(rnd() * 8);
        const ring = Array.from({ length: n * 2 }, () => rnd() * 100);
        if (k % 9 === 0 && n > 2) ring.splice(2, 2, ring[0], ring[1]);
        const closed = rnd() < 0.4;
        const width = pick(rnd, [0.5, 1.5, 2.5, 2.6, 4, 9, 30]);
        cases.push({ ring, closed, width, out: thickPolyline(ring, closed, width) });
      }
      writeGolden('barrier', 'thick_polyline', cases);
    }

    // ---- shapes_to_barrier
    {
      const cases: unknown[] = [];
      for (let k = 0; k < 60; k++) {
        const b: Rect = { x: 0, y: 0, width: 100, height: 100 };
        const shapes: Shape[] = [];
        const n = 1 + Math.floor(rnd() * 3);
        for (let i = 0; i < n; i++) shapes.push(...scene(rnd, b, Math.floor(rnd() * 7)).shapes);
        const opts: BarrierOptions = { thinWidth: pick(rnd, [1, 1.5, 3, 5]) };
        if (rnd() < 0.4) opts.includeFills = true;
        if (rnd() < 0.5) opts.fillsAround = { x: rnd() * 100, y: rnd() * 100 };
        if (rnd() < 0.5) opts.floorStrokes = true;
        cases.push({ shapes, opts, outlines: outlinesOf(shapes), out: shapesToBarrier(shapes, opts) });
      }
      writeGolden('barrier', 'shapes_to_barrier', cases);
    }

    // ---- mask_scale
    {
      const cases: unknown[] = [];
      for (const [w, h, m] of [[100, 100, undefined], [2000, 2000, undefined], [1920, 1080, undefined], [4000, 3000, undefined], [0, 0, undefined], [800, 600, 100000], [1, 1e7, undefined], [1e-3, 1e-3, undefined], [300, 200, 5000]] as [number, number, number | undefined][])
        cases.push({ w, h, max: m ?? null, out: maskScale(w, h, m) });
      writeGolden('fill', 'mask_scale', cases);
    }

    // ---- rasterise_barrier and fill_region
    {
      const raster: unknown[] = [];
      const regions: unknown[] = [];
      for (let k = 0; k < 300; k++) {
        const big = k % 5 === 4;
        const b: Rect = big
          ? { x: Math.round(rnd() * 40 - 20), y: Math.round(rnd() * 40 - 20), width: 300 + Math.floor(rnd() * 200), height: 200 + Math.floor(rnd() * 150) }
          : { x: Math.round(rnd() * 40 - 20), y: Math.round(rnd() * 40 - 20), width: 90 + Math.floor(rnd() * 90), height: 70 + Math.floor(rnd() * 70) };
        const sc = scene(rnd, b, k % 7);
        // A second scene of another kind now and then.
        if (rnd() < 0.25) sc.shapes.push(...scene(rnd, b, Math.floor(rnd() * 7)).shapes);
        const outlines = outlinesOf(sc.shapes);
        const includeFills = rnd() < 0.3;
        // A few runs go through a coarser mask, so the scale below 1 and thin lines floored are covered.
        const maxPixels = k % 6 === 5 ? Math.floor(b.width * b.height * between(rnd, 0.15, 0.6)) : undefined;
        const gap = pick(rnd, [0, 0, 3, 6, 10, 14, 24, 40]);
        const fit = rnd() < 0.2 ? pick(rnd, [{ tolerance: 0.5, simplify: 0.4 }, { dense: true }, { span: 4 }, { cornerAngle: 40 }]) : undefined;
        const clicks = [...sc.clicks];
        if (rnd() < 0.08) clicks.push({ x: b.x - 5, y: b.y + 3 });
        if (rnd() < 0.05) clicks.push({ x: b.x + b.width + 1, y: b.y });
        if (rnd() < 0.15 && sc.shapes[0]) clicks.push({ x: b.x + 1, y: b.y + 1 });
        for (const click of clicks) {
          const r = fillRegion(sc.shapes, click, { gap, bounds: b, maxPixels, includeFills, fit });
          const stats = { scale: r.stats.scale, width: r.stats.width, height: r.stats.height, radius: r.stats.radius, wanted: r.stats.wanted };
          const out = r.kind === 'ok' ? { kind: r.kind, paths: r.paths, area: r.area, box: r.box, stats } : { kind: r.kind, stats };
          regions.push({ shapes: sc.shapes, outlines, click, opts: { gap, bounds: b, maxPixels: maxPixels ?? null, includeFills, fit: fit ?? null }, out });
        }
        if (k < 70) {
          const small: Rect = { x: b.x, y: b.y, width: 40 + Math.floor(rnd() * 30), height: 30 + Math.floor(rnd() * 30) };
          const ss = scene(rnd, small, k % 7);
          const scale = pick(rnd, [1, 1, 0.5, 0.7]);
          const click = ss.clicks[0];
          const useFills = rnd() < 0.4;
          const passClick = rnd() < 0.7 ? click : undefined;
          const { mask, w, h } = rasteriseBarrier(ss.shapes, small, scale, useFills, passClick);
          raster.push({ shapes: ss.shapes, outlines: outlinesOf(ss.shapes), bounds: small, scale, includeFills: useFills, click: passClick ?? null, w, h, out: Array.from(mask) });
        }
      }
      writeGolden('fill', 'rasterise_barrier', raster);
      writeGolden('fill', 'fill_region', regions);
    }

    // ---- paths_overlap
    {
      const cases: unknown[] = [];
      const bounds: Rect = { x: 0, y: 0, width: 100, height: 100 };
      for (let k = 0; k < 60; k++) {
        const a = [randomSubPath(rnd, 3 + Math.floor(rnd() * 4), true, 0.4)];
        const b = k % 3 === 0 ? a : [randomSubPath(rnd, 3 + Math.floor(rnd() * 4), true, 0.4)];
        if (k % 7 === 0) b.push(randomSubPath(rnd, 4, true, 0.2));
        const bb = k % 11 === 0 ? { x: 20, y: 20, width: 30, height: 30 } : bounds;
        const maxPixels = k % 5 === 0 ? 2000 : undefined;
        cases.push({ a: k === 13 ? [] : a, b, bounds: bb, maxPixels: maxPixels ?? null, out: pathsOverlap(k === 13 ? [] : a, b, bb, maxPixels) });
      }
      writeGolden('fill', 'paths_overlap', cases);
    }
  });
});
