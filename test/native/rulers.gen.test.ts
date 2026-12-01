/**
 * Reference run for the native canvas's rulers: the units (`src/core/units.ts`) and the ticks a ruler draws (`rulerTicks.ts`).
 * Written to native/goldens/canvas/ruler.json.gz.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/rulers.gen.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { gzipSync } from 'node:zlib';
import { join } from 'node:path';
import { describe, it } from 'vitest';
import { cleanDpi, pxTo, roundIn, showNumber, toPx, UNITS, type Unit } from '../../src/core/units';
import { niceStep, rulerTicks, subdivisions } from '../../src/canvas/rulerTicks';
import { seeded } from './geomShared';

const run = process.env.NATIVE_GOLDENS === '1';
const OUT = join(__dirname, '../../native/goldens/canvas');

describe.skipIf(!run)('ruler goldens', () => {
  it('writes them', () => {
    const r = seeded(77);
    const units = UNITS.map((u) => u.id as Unit);
    const conv = [];
    for (let i = 0; i < 400; i++) {
      const unit = units[i % units.length];
      const dpi = [96, 72, 300, 150, 1, 10000, 0, -5, 20000][i % 9];
      const v = (r() - 0.4) * [10, 1000, 100000][i % 3];
      conv.push({ unit, dpi, v, clean: cleanDpi(dpi), pxTo: pxTo(v, unit, dpi), toPx: toPx(v, unit, dpi), round: roundIn(v, unit), show: showNumber(v, unit) });
    }
    const nice = [];
    for (let i = 0; i < 200; i++) {
      const min = i < 5 ? [0, -1, NaN, Infinity, 1][i] : Math.pow(10, (r() - 0.5) * 8) * (1 + r() * 9);
      nice.push({ min, out: niceStep(min) });
    }
    const subs = [];
    for (let i = 0; i < 200; i++) {
      const major = [1, 2, 5, 10, 20, 50, 0.1, 0.2, 0.5, 100, 0.01, 25][i % 12] * (i < 120 ? 1 : 10);
      const spu = Math.pow(10, (r() - 0.3) * 3);
      subs.push({ major, spu, out: subdivisions(major, spu) });
    }
    const ticks = [];
    for (let i = 0; i < 300; i++) {
      const unit = units[i % units.length];
      const dpi = [96, 72, 300][i % 3];
      const zoom = Math.pow(2, (r() - 0.5) * 12);
      const from = (r() - 0.3) * 4000 - 20;
      const to = from + 200 + r() * 3000 / zoom * (i % 4 === 0 ? 100 : 1);
      ticks.push({ from, to, zoom, unit, dpi, out: rulerTicks(from, to, zoom, unit, dpi) });
    }
    mkdirSync(OUT, { recursive: true });
    const text = JSON.stringify({ conv, nice, subs, ticks }, (_k, x) => (typeof x === 'number' && !Number.isFinite(x) ? String(x) : x));
    writeFileSync(join(OUT, 'ruler.json.gz'), gzipSync(text + '\n', { level: 9 }));
  });
});
