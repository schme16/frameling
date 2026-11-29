/**
 * Reference files for native/crates/fl-geom (morph.rs): today's TypeScript run over seeded masks, written to
 * native/goldens/geom/morph/.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/geom-morph.gen.test.ts
 */
import { describe, it } from 'vitest';
import { dilate, discTable, distanceTransform, stampSpans } from '../../src/geometry/morph';
import { blobMask, randomMask, runGoldens, seeded, writeGolden } from './geomShared';

describe.skipIf(!runGoldens)('geom morph goldens', () => {
  it('writes them', () => {
    const rnd = seeded(23);
    const masks: { w: number; h: number; mask: number[] }[] = [
      { w: 1, h: 1, mask: [1] },
      { w: 1, h: 1, mask: [0] },
      { w: 5, h: 3, mask: new Array(15).fill(0) },
      { w: 5, h: 3, mask: new Array(15).fill(1) },
      { w: 7, h: 7, mask: Array.from({ length: 49 }, (_, i) => (i === 24 ? 1 : 0)) },
      { w: 9, h: 1, mask: [1, 0, 0, 0, 1, 0, 0, 0, 0] },
      { w: 1, h: 9, mask: [1, 0, 0, 0, 1, 0, 0, 0, 0] },
    ];
    for (let k = 0; k < 12; k++) {
      const w = 3 + Math.floor(rnd() * 40);
      const h = 3 + Math.floor(rnd() * 40);
      masks.push({ w, h, mask: k % 2 ? randomMask(rnd, w, h, 0.02 + rnd() * 0.3) : blobMask(rnd, w, h, 1 + Math.floor(rnd() * 4)) });
    }
    writeGolden('morph', 'distance_transform', masks.map((m) => ({ ...m, out: Array.from(distanceTransform(Uint8Array.from(m.mask), m.w, m.h)) })));
    const radii = [0, 0.5, 1, 1.4, 2, 2.5, 3.7, 6, 11.2];
    writeGolden('morph', 'dilate', masks.flatMap((m) => radii.map((r) => ({ ...m, r, out: Array.from(dilate(Uint8Array.from(m.mask), m.w, m.h, r)) }))));
    writeGolden('morph', 'disc_table', radii.concat([0.99, 1.0000000001, 20, 33.3]).map((r) => ({ r, out: Array.from(discTable(r)) })));
    const stamps = masks.map((m) => {
      const n = 1 + Math.floor(rnd() * 5);
      const spans: number[] = [];
      for (let i = 0; i < n; i++) {
        const x0 = Math.floor(rnd() * m.w);
        spans.push(Math.floor(rnd() * m.h), x0, Math.min(m.w - 1, x0 + Math.floor(rnd() * 5)));
      }
      const r = [0, 1, 2.5, 4][Math.floor(rnd() * 4)];
      const dst = new Uint8Array(m.w * m.h);
      stampSpans(dst, m.w, m.h, Int32Array.from(spans), n, r);
      return { w: m.w, h: m.h, spans, count: n, r, out: Array.from(dst) };
    });
    writeGolden('morph', 'stamp_spans', stamps);
  });
});
