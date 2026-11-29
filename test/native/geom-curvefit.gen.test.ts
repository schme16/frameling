/**
 * Reference files for native/crates/fl-geom (curve_fit.rs): today's curve fitting run over seeded outlines, written to
 * native/goldens/geom/curvefit/.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/geom-curvefit.gen.test.ts
 */
import { describe, it } from 'vitest';

import { fitClosed, sampleMidpointSpline, type Pt } from '../../src/export/curve-fit';
import { strokeOutline } from '../../src/core/render';
import { runGoldens, seeded, writeGolden } from './geomShared';
import { randomBrush, strokeOf, wander } from './outlineInputs';

describe.skipIf(!runGoldens)('geom curve-fit goldens', () => {
  it('writes them', () => {
    const rnd = seeded(91);
    const lengths = [2, 3, 5, 8, 15, 30];
    const fits: unknown[] = [];
    const samples: unknown[] = [];
    for (let k = 0; k < 40; k++) {
      const pts = wander(rnd, lengths[k % lengths.length], Math.floor(rnd() * 4), 'varied');
      const s = strokeOf(pts, randomBrush(rnd));
      const outline = strokeOutline(s);
      const step = [0.5, 1, 2, 5][k % 4];
      const cap = k % 5 === 0 ? 6 : 60; // 60 is the default
      const dense = sampleMidpointSpline(outline, step, cap);
      samples.push({ outline, step, cap, out: dense, fits: [0.05, 0.25, 1].map((tol) => ({ tol, out: fitClosed(dense, tol) })) });
    }
    // Hand-made closed polylines: a circle, a square with repeats and a closing duplicate, a spiky star, too few points.
    const circle: Pt[] = Array.from({ length: 40 }, (_, i) => [50 + 30 * Math.cos((i / 40) * Math.PI * 2), 50 + 30 * Math.sin((i / 40) * Math.PI * 2)]);
    const square: Pt[] = [[0, 0], [0, 0], [10, 0], [20, 0], [20, 10], [20, 20], [10, 20], [0, 20], [0, 10], [0, 0]];
    const star: Pt[] = Array.from({ length: 24 }, (_, i) => [50 + (i % 2 ? 12 : 40) * Math.cos((i / 24) * Math.PI * 2), 50 + (i % 2 ? 12 : 40) * Math.sin((i / 24) * Math.PI * 2)]);
    const noisy: Pt[] = Array.from({ length: 80 }, (_, i) => [50 + (30 + rnd() * 3) * Math.cos((i / 80) * Math.PI * 2), 50 + (30 + rnd() * 3) * Math.sin((i / 80) * Math.PI * 2)]);
    for (const pts of [circle, square, star, noisy, circle.slice(0, 3), [], [[1, 1]] as Pt[], [[1, 1], [1, 1], [1, 1], [1, 1], [1, 1]] as Pt[]]) {
      for (const tol of [0.01, 0.1, 1, 5]) fits.push({ pts, tol, out: fitClosed(pts, tol) });
    }
    writeGolden('curvefit', 'fit_closed', fits);
    writeGolden('curvefit', 'sample_midpoint_spline', samples);
  });
});
