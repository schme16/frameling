/**
 * Reference files for native/crates/fl-geom (outline.rs): perfect-freehand and render.ts's stroke outlines, run over
 * seeded strokes, written to native/goldens/geom/outline/.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/geom-outline.gen.test.ts
 */
import { describe, it } from 'vitest';
import { getStroke, getStrokePoints } from 'perfect-freehand';
import type { BrushSettings, StrokePoint, StrokeShape, Trim } from '../../src/core/format';
import { strokeOutline, strokeOutlineWhole } from '../../src/core/render';
import { runGoldens, seeded, writeGolden } from './geomShared';

type Rnd = () => number;

/** A hand-drawn looking line: a wandering walk, sometimes with sharp turns, sometimes dead straight, sometimes a loop. */
export function wander(rnd: Rnd, n: number, kind: number, pressure: 'mid' | 'varied' | 'ramp'): StrokePoint[] {
  const pts: StrokePoint[] = [];
  let x = 20 + rnd() * 160;
  let y = 20 + rnd() * 160;
  let a = rnd() * Math.PI * 2;
  const step = 1 + rnd() * 9;
  for (let i = 0; i < n; i++) {
    const p = pressure === 'mid' ? 0.5 : pressure === 'ramp' ? Math.min(1, 0.1 + (i / Math.max(1, n - 1)) * 0.9) : Math.round(rnd() * 100) / 100;
    pts.push({ x, y, p });
    if (kind === 0) a += (rnd() - 0.5) * 0.4;
    else if (kind === 1) a += (rnd() - 0.5) * 2.6;
    else if (kind === 2) a += 0.25;
    else if (kind === 3) a += rnd() < 0.15 ? Math.PI * (0.6 + rnd() * 0.8) : (rnd() - 0.5) * 0.2;
    const s = step * (0.3 + rnd() * 1.4);
    x += Math.cos(a) * s;
    y += Math.sin(a) * s;
  }
  return pts;
}

export function randomBrush(rnd: Rnd): BrushSettings {
  const pick = <T,>(xs: T[]) => xs[Math.floor(rnd() * xs.length)];
  return {
    size: pick([1, 2, 4, 6, 8, 12, 20, 36, 0.5 + rnd() * 30]),
    thinning: pick([0, 0, 0.5, 0.6, -0.4, 1, -1, rnd() * 2 - 1]),
    smoothing: pick([0.5, 0.5, 0, 1, rnd()]),
    streamline: pick([0.5, 0.5, 0, 1, rnd()]),
    taperStart: pick([0, 0, 0, 5, 12, rnd() * 40]),
    taperEnd: pick([0, 0, 0, 5, 12, rnd() * 40]),
    capStart: rnd() < 0.7,
    capEnd: rnd() < 0.7,
  };
}

function stroke(points: StrokePoint[], brush: BrushSettings, extra: Partial<StrokeShape> = {}): StrokeShape {
  return { id: 's', type: 'stroke', points, brush, color: '#000000', opacity: 1, ...extra } as StrokeShape;
}

describe.skipIf(!runGoldens)('geom outline goldens', () => {
  it('writes them', () => {
    const rnd = seeded(77);
    const cases: { stroke: StrokeShape; outline: number[][]; whole: number[][] }[] = [];
    const lengths = [1, 2, 3, 4, 5, 8, 15, 30, 60, 100];
    const trims: (Trim | undefined)[] = [undefined, undefined, { start: 0, end: 60, offset: 0 }, { start: 25, end: 75, offset: 0 }, { start: 0, end: 100, offset: 30 }, { start: 10, end: 40, offset: 0, order: 'inOrder' }, { start: 50, end: 50, offset: 0 }];
    const defaultBrush: BrushSettings = { size: 8, thinning: 0.5, smoothing: 0.5, streamline: 0.5, taperStart: 0, taperEnd: 0, capStart: true, capEnd: true };
    for (let k = 0; k < 300; k++) {
      const n = lengths[k % lengths.length];
      const kind = Math.floor(rnd() * 4);
      const pressure = (['mid', 'varied', 'ramp'] as const)[Math.floor(rnd() * 3)];
      const pts = wander(rnd, n, kind, pressure);
      const brush = k < 40 ? { ...defaultBrush, taperStart: k % 3 === 0 ? 10 : 0, taperEnd: k % 5 === 0 ? 14 : 0, capStart: k % 2 === 0, capEnd: k % 4 < 2 } : randomBrush(rnd);
      const extra: Partial<StrokeShape> = {};
      if (rnd() < 0.2) extra.realPressure = true;
      const tr = trims[Math.floor(rnd() * trims.length)];
      if (tr) extra.trim = tr;
      const s = stroke(pts, brush, extra);
      cases.push({ stroke: s, outline: strokeOutline(s), whole: strokeOutlineWhole(s) });
    }
    writeGolden('outline', 'stroke_outline', cases);

    // perfect-freehand on its own, with the options a stroke does not use (defaults, flat caps, true taper not used).
    const raw: unknown[] = [];
    for (let k = 0; k < 80; k++) {
      const n = lengths[k % lengths.length];
      const pts = wander(rnd, n, Math.floor(rnd() * 4), 'varied');
      const input = pts.map((p) => [p.x, p.y, p.p]);
      const options = { size: 1 + rnd() * 25, thinning: rnd() * 2 - 1, smoothing: rnd(), streamline: rnd(), simulatePressure: rnd() < 0.5, start: { taper: rnd() < 0.5 ? 0 : rnd() * 30, cap: rnd() < 0.5 }, end: { taper: rnd() < 0.5 ? 0 : rnd() * 30, cap: rnd() < 0.5 }, last: rnd() < 0.8 };
      raw.push({ input, options, outline: getStroke(input, options), points: getStrokePoints(input, { size: options.size, streamline: options.streamline, last: options.last }) });
    }
    writeGolden('outline', 'get_stroke', raw);
  });
});
