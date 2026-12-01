/**
 * Reference files for native/crates/fl-doc (record_motion.rs): today's `src/core/recordMotion.ts` run over seeded drags, written to
 * native/goldens/geom/record. A drag is a list of { t, x, y }; the plan is what `planMove` makes of it with each Detail and Keep.
 * (What the plan does to a document is held by the `record-*` scripts of test/native/timeline-edit.gen.test.ts.)
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/record.gen.test.ts
 */
import { describe, it } from 'vitest';
import { fitEase, fitPath, planMove, progressOf, resample, stageScale, thinKeys, toleranceFor, type Sample } from '../../src/core/recordMotion';
import { runGoldens, seeded, writeGolden } from './geomShared';

describe.skipIf(!runGoldens)('record goldens', () => {
  it('writes them', () => {
    const rnd = seeded(5);
    const pick = <T>(xs: readonly T[]): T => xs[Math.floor(rnd() * xs.length)];
    const r2 = (n: number) => Math.round(n * 100) / 100;

    /** A drag of a few shapes of hand: a swoop, a back and forth, a stop in the middle, a straight pull, a wiggle. */
    const drag = (): Sample[] => {
      const kind = pick(['swoop', 'wobble', 'pause', 'line', 'jitter', 'tiny', 'unsorted', 'repeat']);
      const n = 6 + Math.floor(rnd() * 70);
      const dt = pick([0.008, 0.016, 0.03]);
      const out: Sample[] = [];
      for (let i = 0; i < n; i++) {
        const u = i / (n - 1);
        const t = r2(i * dt * 1000) / 1000;
        let x = 0;
        let y = 0;
        if (kind === 'swoop') [x, y] = [u * 300, Math.sin(u * Math.PI) * 120];
        else if (kind === 'wobble') [x, y] = [u * 200 + Math.sin(u * 20) * 18, Math.cos(u * 14) * 25];
        else if (kind === 'pause') [x, y] = [u < 0.4 ? u * 400 : u > 0.6 ? 160 + (u - 0.6) * 300 : 160, u * 40];
        else if (kind === 'line') [x, y] = [u * u * 250, u * u * 90];
        else if (kind === 'jitter') [x, y] = [u * 120 + (rnd() - 0.5) * 6, (rnd() - 0.5) * 6];
        else if (kind === 'tiny') [x, y] = [u * 0.3, 0];
        else [x, y] = [u * 100, u * 50];
        out.push({ t, x: r2(x + 100), y: r2(y + 100) });
      }
      if (kind === 'unsorted') out.reverse();
      if (kind === 'repeat') out.splice(2, 0, { ...out[2] }, { ...out[3], t: out[3].t });
      return out;
    };

    const drags = Array.from({ length: 60 }, drag);
    writeGolden('record', 'resample', drags.slice(0, 40).map((samples) => { const fps = pick([12, 24, 30]); return { samples, fps, out: resample(samples, fps) }; }));
    writeGolden('record', 'tolerance', [0, 0.1, 0.25, 0.5, 0.75, 0.9, 0.994, 0.995, 1, -1, 2].flatMap((detail) => [0.5, 1, 2].map((scale) => ({ detail, scale, out: toleranceFor(detail, scale) }))));
    writeGolden('record', 'stage_scale', [[1920, 1080], [64, 48], [0, 0], [1000, 1000], [500, 2000]].map(([w, h]) => ({ w, h, out: stageScale(w, h) })));
    writeGolden('record', 'plan', drags.flatMap((samples) => {
      const fps = pick([12, 24]);
      const scale = pick([0.5, 1, 2]);
      return (['keys', 'path'] as const).flatMap((keep) => [0, 0.25, 0.5, 0.8, 1].slice(0, 3 + Math.floor(rnd() * 3)).map((detail) => ({ samples, fps, detail, keep, scale, out: planMove(samples, fps, detail, keep, scale) })));
    }));
    writeGolden('record', 'thin', drags.slice(0, 30).map((samples) => { const pts = resample(samples, 12); const tol = pick([0, 0.5, 3, 12, 40]); return { pts, tol, keys: thinKeys(pts, tol), path: fitPath(pts, tol), progress: progressOf(pts), ease: fitEase(progressOf(pts)) }; }));
  });
});
