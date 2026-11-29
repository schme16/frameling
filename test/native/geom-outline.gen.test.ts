/**
 * Reference files for native/crates/fl-geom (outline.rs): perfect-freehand and render.ts's stroke outlines, run over
 * seeded strokes, written to native/goldens/geom/outline/.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/geom-outline.gen.test.ts
 */
import { describe, it } from 'vitest';
import { getStroke, getStrokePoints } from 'perfect-freehand';
import type { BrushSettings, StrokeShape, Trim } from '../../src/core/format';
import { strokeOutline, strokeOutlineWhole } from '../../src/core/render';
import { runGoldens, seeded, writeGolden } from './geomShared';
import { randomBrush, strokeOf as stroke, wander } from './outlineInputs';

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
