/**
 * Reference files for native/crates/fl-geom (raster.rs, flood.rs, trace.rs, pixel_fill.rs): today's TypeScript run over
 * seeded rings and masks, written to native/goldens/geom/raster, /flood, /trace and /pixel-fill.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/geom-raster.gen.test.ts
 */
import { describe, it } from 'vitest';
import { floodSpans } from '../../src/geometry/flood';
import { floodFillPixels, floodFillPoints, parseColor, wallsFromLayers, type PixelFillOptions, type Rgba } from '../../src/geometry/pixel-fill';
import { fillRings, ringArea2 } from '../../src/geometry/raster';
import { traceMask } from '../../src/geometry/trace';
import { blobMask, randomMask, runGoldens, seeded, writeGolden } from './geomShared';

const ring = (rnd: () => number, n: number, cx: number, cy: number, r: number, wob: number): number[] =>
  Array.from({ length: n }, (_, i) => {
    const a = (i / n) * Math.PI * 2;
    const rr = r + (rnd() - 0.5) * wob;
    return [cx + Math.cos(a) * rr, cy + Math.sin(a) * rr];
  }).flat();

describe.skipIf(!runGoldens)('geom raster goldens', () => {
  it('writes them', () => {
    const rnd = seeded(67);
    // ---- raster
    const sets: { w: number; h: number; rings: number[][] }[] = [
      { w: 10, h: 10, rings: [] },
      { w: 10, h: 10, rings: [[1, 1, 8, 1]] },
      { w: 10, h: 10, rings: [[1, 1, 8, 1, 8, 8, 1, 8]] },
      { w: 10, h: 10, rings: [[1, 1, 8, 1, 8, 8, 1, 8], [3, 3, 3, 6, 6, 6, 6, 3]] },
      { w: 10, h: 10, rings: [[1, 1, 8, 1, 8, 8, 1, 8], [3, 3, 6, 3, 6, 6, 3, 6]] },
      { w: 10, h: 10, rings: [[-5, -5, 20, -5, 20, 20, -5, 20]] },
      { w: 10, h: 10, rings: [[0.5, 0.5, 9.5, 0.5, 9.5, 9.5, 0.5, 9.5]] },
      { w: 10, h: 10, rings: [[2, 0, 8, 5, 2, 10], [5, 5, 12, 2, 12, 8]] },
      { w: 12, h: 12, rings: [[6, 1, 10, 11, 1, 4, 11, 4, 2, 11]] },
    ];
    for (let k = 0; k < 18; k++) {
      const w = 20 + Math.floor(rnd() * 40);
      const h = 20 + Math.floor(rnd() * 40);
      const rings = Array.from({ length: 1 + Math.floor(rnd() * 3) }, () => ring(rnd, 6 + Math.floor(rnd() * 40), rnd() * w, rnd() * h, 3 + rnd() * 20, rnd() * 8));
      if (k % 4 === 0) rings.push(rings[0].slice().reverse().map((v, i, a) => (i % 2 === 0 ? a[i + 1] : a[i - 1])));
      sets.push({ w, h, rings });
    }
    const fills: unknown[] = [];
    for (const s of sets) for (const rule of ['evenodd', 'nonzero'] as const) for (const value of [1, 7]) {
      if (value === 7 && rule === 'nonzero') continue;
      const mask = new Uint8Array(s.w * s.h);
      fillRings(mask, s.w, s.h, s.rings, rule, value);
      fills.push({ ...s, rule, value, out: Array.from(mask) });
    }
    writeGolden('raster', 'fill_rings', fills);
    writeGolden('raster', 'ring_area2', [...sets.flatMap((s) => s.rings).map((r) => ({ ring: r, out: ringArea2(r) })), { ring: [], out: ringArea2([]) }]);

    // ---- masks for flood and trace
    const masks: { w: number; h: number; mask: number[] }[] = [
      { w: 4, h: 4, mask: new Array(16).fill(0) },
      { w: 4, h: 4, mask: new Array(16).fill(1) },
      { w: 6, h: 6, mask: Array.from({ length: 36 }, (_, i) => (i === 14 || i === 21 ? 1 : 0)) },
      { w: 5, h: 5, mask: Array.from({ length: 25 }, (_, i) => (i % 5 === 2 ? 1 : 0)) },
      { w: 5, h: 5, mask: [0, 0, 0, 0, 0, 0, 1, 1, 1, 0, 0, 1, 0, 1, 0, 0, 1, 1, 1, 0, 0, 0, 0, 0, 0] },
      { w: 6, h: 6, mask: [0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0] },
    ];
    for (let k = 0; k < 16; k++) {
      const w = 5 + Math.floor(rnd() * 30);
      const h = 5 + Math.floor(rnd() * 30);
      masks.push({ w, h, mask: k % 3 === 0 ? randomMask(rnd, w, h, 0.1 + rnd() * 0.5) : blobMask(rnd, w, h, 1 + Math.floor(rnd() * 5)) });
    }

    const floods: unknown[] = [];
    for (const m of masks) {
      const starts = [[0, 0], [m.w - 1, m.h - 1], [Math.floor(m.w / 2), Math.floor(m.h / 2)], [-1, 0], [m.w, 0], [2, 3]];
      for (let k = 0; k < 3; k++) starts.push([Math.floor(rnd() * m.w), Math.floor(rnd() * m.h)]);
      for (const [sx, sy] of starts) {
        const r = floodSpans(Uint8Array.from(m.mask), m.w, m.h, sx, sy);
        floods.push({ ...m, sx, sy, out: { mark: Array.from(r.mark), spans: Array.from(r.spans.subarray(0, r.spanCount * 3)), spanCount: r.spanCount, count: r.count, touchesEdge: r.touchesEdge } });
      }
    }
    writeGolden('flood', 'flood_spans', floods);

    const traces: unknown[] = [];
    for (const m of masks) {
      const mask = Uint8Array.from(m.mask);
      let x0 = m.w, y0 = m.h, x1 = -1, y1 = -1;
      for (let y = 0; y < m.h; y++) for (let x = 0; x < m.w; x++) if (mask[y * m.w + x]) { x0 = Math.min(x0, x); x1 = Math.max(x1, x); y0 = Math.min(y0, y); y1 = Math.max(y1, y); }
      const boxes = [{ x0, y0, x1, y1 }, { x0: 0, y0: 0, x1: m.w - 1, y1: m.h - 1 }, { x0: 2, y0: 2, x1: 1, y1: 5 }];
      for (const box of boxes) {
        if (box.x1 < box.x0 && box !== boxes[2]) continue;
        traces.push({ ...m, box, soft: null, out: traceMask(mask, m.w, m.h, box) });
        // A soft field: a blurred version of the mask, 0 to 255.
        const field = Array.from({ length: m.w * m.h }, (_, i) => {
          const x = i % m.w, y = (i / m.w) | 0;
          let s = 0, n = 0;
          for (let dy = -1; dy <= 1; dy++) for (let dx = -1; dx <= 1; dx++) { const xx = x + dx, yy = y + dy; if (xx >= 0 && yy >= 0 && xx < m.w && yy < m.h) { s += mask[yy * m.w + xx]; n++; } }
          return Math.fround((mask[i] ? 128 : 0) + (s / n) * 127);
        });
        traces.push({ ...m, box, soft: { field, level: 128 }, out: traceMask(mask, m.w, m.h, box, { field, level: 128 }) });
      }
    }
    writeGolden('trace', 'trace_mask', traces);

    // ---- pixel fill
    writeGolden('pixel-fill', 'parse_color', ['#fff', '#FFF', '#abcd', '#aabbcc', '#aabbccdd', 'aabbcc', '  #123456  ', '#12345', '#gggggg', '', '#', 'red', '#12', '#1234567', '#0a0b0c0d0'].map((c) => ({ c, out: parseColor(c) })));

    const pics: { w: number; h: number; px: number[] }[] = [];
    const palette: Rgba[] = [[0, 0, 0, 0], [255, 0, 0, 255], [0, 255, 0, 255], [250, 3, 2, 255], [10, 20, 30, 0], [200, 200, 200, 128], [201, 199, 200, 127]];
    pics.push({ w: 3, h: 3, px: new Array(36).fill(0) });
    for (let k = 0; k < 10; k++) {
      const w = 4 + Math.floor(rnd() * 12);
      const h = 4 + Math.floor(rnd() * 12);
      const m = blobMask(rnd, w, h, 2 + Math.floor(rnd() * 3));
      const px: number[] = [];
      for (let i = 0; i < w * h; i++) px.push(...palette[m[i] ? 1 + Math.floor(rnd() * (k % 2 ? 6 : 2)) : k % 3 === 0 ? 4 : 0]);
      pics.push({ w, h, px });
    }
    const optsList: { mode?: 'contiguous' | 'all'; wrap?: boolean; tolerance?: number; walls?: boolean }[] = [{}, { mode: 'all' }, { wrap: true }, { tolerance: 8 }, { tolerance: 300 }, { mode: 'all', tolerance: 5 }, { walls: true }, { wrap: true, tolerance: 4, walls: true }, { tolerance: 2.5 }];
    const pf: unknown[] = [];
    const pts: unknown[] = [];
    for (const p of pics) {
      const walls = Uint8Array.from(randomMask(rnd, p.w, p.h, 0.08));
      const colors: Rgba[] = [[0, 255, 0, 255], [255, 0, 0, 255], [0, 0, 0, 0], [9, 9, 9, 9]];
      for (const o of optsList) {
        const opts: PixelFillOptions = { mode: o.mode, wrap: o.wrap, tolerance: o.tolerance, walls: o.walls ? walls : undefined };
        for (let k = 0; k < 3; k++) {
          const x = Math.floor(rnd() * (p.w + 2)) - 1;
          const y = Math.floor(rnd() * (p.h + 2)) - 1;
          const color = colors[Math.floor(rnd() * colors.length)];
          const r = floodFillPixels(Uint8ClampedArray.from(p.px), p.w, p.h, x, y, color, opts);
          pf.push({ ...p, x, y, color, opts: { ...o }, walls: o.walls ? Array.from(walls) : null, out: { pixels: Array.from(r.pixels), changed: r.changed } });
        }
      }
      const points: [number, number][] = Array.from({ length: 3 }, () => [Math.floor(rnd() * p.w), Math.floor(rnd() * p.h)]);
      points.push([-1, 0]);
      const r = floodFillPoints(Uint8ClampedArray.from(p.px), p.w, p.h, points, [0, 0, 255, 255], { tolerance: 3 });
      pts.push({ ...p, points, color: [0, 0, 255, 255], out: { pixels: Array.from(r.pixels), changed: r.changed } });
    }
    writeGolden('pixel-fill', 'flood_fill_pixels', pf);
    writeGolden('pixel-fill', 'flood_fill_points', pts);
    const wallCases: unknown[] = [];
    for (let k = 0; k < 8; k++) {
      const w = 5 + Math.floor(rnd() * 8);
      const h = 5 + Math.floor(rnd() * 8);
      const layers = Array.from({ length: 1 + Math.floor(rnd() * 3) }, () => {
        const m = k % 3 === 0 ? new Array(w * h).fill(1) : k % 3 === 1 ? randomMask(rnd, w, h, 0.2) : new Array(w * h).fill(0);
        return m.flatMap((v: number) => [10, 20, 30, v ? 32 + Math.floor(rnd() * 200) : Math.floor(rnd() * 32)]);
      });
      if (k === 7) layers.push([1, 2, 3]);
      wallCases.push({ layers, w, h, out: wallsFromLayers(layers.map((l) => Uint8ClampedArray.from(l)), w, h) ? Array.from(wallsFromLayers(layers.map((l) => Uint8ClampedArray.from(l)), w, h)!) : null });
    }
    writeGolden('pixel-fill', 'walls_from_layers', wallCases);
  });
});
