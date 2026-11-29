/**
 * Reference files for native/crates/fl-doc (offset.rs): today's `src/core/offset.ts` run over seeded values, written to
 * native/goldens/geom/offset. (A key's offset is document logic, so it lives in fl-doc, not fl-geom. The goldens sit with
 * the other writers' files.)
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/offset.gen.test.ts
 */
import { describe, it } from 'vitest';
import type { Doc, Layer } from '../../src/core/format';
import { addOffsets, canOffset, cleanOffset, isMoved, mixOffsets, offsetMatrix, offsetOf, snapOffset, usesCelOffsets, versionFor } from '../../src/core/offset';
import { runGoldens, seeded, writeGolden } from './geomShared';

const nul = <T>(v: T | undefined): T | null => (v === undefined ? null : v);

describe.skipIf(!runGoldens)('offset goldens', () => {
  it('writes them', () => {
    const rnd = seeded(31);
    const pick = <T>(xs: readonly T[]): T => xs[Math.floor(rnd() * xs.length)];
    const num = (): number => pick([0, 0, 0.0004, 0.0005, -0.0005, -0.0004, 0.0015, 1, -1, 0.5, 2.5, 7.123456, -13.9996, 100, 16384, 16385, -16384, -20000, 1e9, -1e9, 1e300, 1e-300, rnd() * 40 - 20, rnd() * 4000 - 2000]);
    const odd = (): unknown => pick([null, 'a', '5', true, false, [], [1, 2], 0, 3, {}, { x: 1 }, { y: -2 }, { x: 'a', y: 2 }, { x: null, y: 1 }, { x: 1, y: 2, z: 3 }]);
    const off = (): unknown => (rnd() < 0.2 ? odd() : { x: num(), y: num() });
    const good = (): { x: number; y: number } | undefined => (rnd() < 0.2 ? undefined : { x: num(), y: num() });

    writeGolden('offset', 'clean_offset', Array.from({ length: 120 }, () => { const v = off(); return { v, out: nul(cleanOffset(v)) }; }));
    writeGolden('offset', 'add_offsets', Array.from({ length: 80 }, () => { const a = good(); const b = good(); return { a: nul(a), b: nul(b), out: nul(addOffsets(a, b)) }; }));
    writeGolden('offset', 'mix_offsets', Array.from({ length: 100 }, () => { const a = good(); const b = good(); const t = pick([0, 1, 0.5, -0.5, 1.5, rnd(), rnd(), 0.25]); return { a: nul(a), b: nul(b), t, out: nul(mixOffsets(a, b, t)) }; }));
    writeGolden('offset', 'snap_offset', Array.from({ length: 100 }, () => { const o = good(); const pixelSize = pick([0, 1, 2, 3, 4, 8, 16, 0.5, 5]); return { o: nul(o), pixelSize, out: nul(snapOffset(o, pixelSize)) }; }));
    writeGolden('offset', 'matrix', Array.from({ length: 40 }, () => { const o = good(); return { o: nul(o), moved: isMoved(o), out: nul(offsetMatrix(o)) }; }));
    writeGolden('offset', 'offset_of', [undefined, {}, { offset: { x: 0, y: 0 } }, { offset: { x: 1, y: 0 } }, { offset: { x: 0, y: -2.5 } }, { offset: { x: 0.0001, y: 0 } }, { offset: null }, ...Array.from({ length: 20 }, () => ({ id: 'c', start: 0, length: 2, drawingId: 'd', offset: good() }))].map((cel) => ({ cel: nul(cel), out: nul(offsetOf(cel as never)) })));
    writeGolden('offset', 'can_offset', [
      { kind: 'vector' }, { kind: 'vector', rig: null }, { kind: 'vector', rig: { bones: [] } }, { kind: 'vector', rig: 0 }, { kind: 'vector', rig: '' }, { kind: 'vector', rig: false }, { kind: 'vector', rig: 'x' },
      { kind: 'pixel' }, { kind: 'pixel', rig: {} }, { kind: 'camera' }, { kind: 'tilemap' }, { kind: 'skeleton' }, { kind: 'audio' }, {},
    ].map((layer) => ({ layer, out: canOffset(layer as unknown as Layer) })));

    // Documents with keys here and there, offsets that move and offsets that do not.
    const cel = (): unknown => {
      const c: Record<string, unknown> = { id: 'c', start: 0, length: 1, drawingId: 'd' };
      if (rnd() < 0.5) c.offset = rnd() < 0.5 ? { x: num(), y: num() } : pick([{ x: 0, y: 0 }, { x: 0.0004, y: 0 }, { x: 'a', y: 1 }, null]);
      return c;
    };
    const layer = (): unknown => ({ id: 'l', kind: 'vector', cels: Array.from({ length: Math.floor(rnd() * 4) }, cel), drawings: rnd() < 0.5 ? { d: { id: 'd', kind: 'vector', shapes: [], offset: { x: 5, y: 5 } } } : {}, pixels: rnd() < 0.3 ? { offset: { x: 9, y: 9 } } : undefined });
    const docs = Array.from({ length: 80 }, () => {
      const d: Record<string, unknown> = { layers: Array.from({ length: Math.floor(rnd() * 4) }, layer) };
      if (rnd() < 0.7) d.symbols = Object.fromEntries(Array.from({ length: Math.floor(rnd() * 3) }, (_, i) => [`s${i}`, { id: `s${i}`, layers: Array.from({ length: Math.floor(rnd() * 3) }, layer) }]));
      if (rnd() < 0.6) d.artboards = Array.from({ length: Math.floor(rnd() * 3) }, () => ({ id: 'a', layers: Array.from({ length: Math.floor(rnd() * 2) }, layer) }));
      if (rnd() < 0.2) d.other = [{ offset: { x: 4, y: 4 } }];
      return d;
    });
    writeGolden('offset', 'uses_cel_offsets', docs.map((d) => ({ doc: d, uses: usesCelOffsets(d as unknown as Doc), version: versionFor(d as unknown as Doc) })));
  });
});
