/**
 * Reference files for native/crates/fl-geom (tip.rs, tip_shapes.rs, tip_ribbon.rs, tips.rs, color.rs): today's brush tip
 * code run over seeded tips and strokes, written to native/goldens/geom/tip/.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/geom-tip.gen.test.ts
 */
import { describe, it } from 'vitest';
import type { BrushSettings, BrushTip } from '../../src/core/format';
import { brushForLine, defaultTip, isDry, isGrainy, plainBrush, readTip, resolveTip, sameTip, startBattlements, startLink, startRibbon, startVine, tipName, tipReach, withSeed } from '../../src/geometry/tip';
import { mix, parseHex } from '../../src/ui/themes/color';
import { runGoldens, seeded, writeGolden } from './geomShared';
import { randomBrush, randomTip, TIP_KINDS } from './outlineInputs';

describe.skipIf(!runGoldens)('geom tip goldens', () => {
  it('writes the tip basics', () => {
    const rnd = seeded(123);
    writeGolden('tip', 'starts', [{ ribbon: startRibbon(), link: startLink(), vine: startVine(), battlements: startBattlements() }]);

    const tips: BrushTip[] = TIP_KINDS.map((k) => defaultTip(k));
    for (let i = 0; i < 160; i++) tips.push(randomTip(rnd, TIP_KINDS[i % TIP_KINDS.length]));
    writeGolden('tip', 'resolve', tips.map((t) => ({ tip: t, out: resolveTip(t) })));
    writeGolden('tip', 'defaults', TIP_KINDS.map((k) => ({ kind: k, out: defaultTip(k) })));

    // Brushes with tips, for reach, name, grainy, dry, plain and seed.
    const brushes: BrushSettings[] = [];
    for (let i = 0; i < tips.length; i++) brushes.push({ ...randomBrush(rnd), ...(i % 9 === 8 ? {} : { tip: tips[i] }) });
    writeGolden('tip', 'brush_queries', brushes.map((b, i) => ({ brush: b, reach: tipReach(b), name: tipName(b.tip), grainy: isGrainy(b), dry: isDry(b), plain: plainBrush(b), forLine: brushForLine(b, 77 + i), withSeed: b.tip ? withSeed(b.tip, 5 + i) : null })));

    // readTip on tidy and untidy data.
    const raws: unknown[] = [null, undefined, 5, 'chalk', [], {}, { kind: 'nope' }, { kind: 'along' }, { kind: 'along', custom: [[0, 0, 1, 1]] }, { kind: 'stamp', shape: 'custom' }];
    const noisy = (t: BrushTip): Record<string, unknown> => {
      const o: Record<string, unknown> = { ...t };
      const keys = Object.keys(o).filter((k) => k !== 'kind');
      for (const k of keys) {
        const r = rnd();
        if (r < 0.1) o[k] = 'x';
        else if (r < 0.2 && typeof o[k] === 'number') o[k] = (o[k] as number) * 50 - 10;
        else if (r < 0.25) o[k] = null;
        else if (r < 0.3) delete o[k];
      }
      if (rnd() < 0.3) o.dry = 'chalk';
      if (rnd() < 0.2) o.fixedSize = true;
      if (rnd() < 0.2) o.custom = [[0, 0, 1, 1, 1, 0], [0, 0, 5, 1, 1, 0], [0.12345, 0.5, 1, 'a', 1, 0], [0, 0, 1, 1, 1, 0, 3], []];
      return o;
    };
    for (const t of tips) {
      raws.push(JSON.parse(JSON.stringify(t)));
      raws.push(noisy(t));
      raws.push(noisy(t));
    }
    writeGolden('tip', 'read', raws.map((raw) => ({ raw: raw === undefined ? null : raw, out: readTip(raw) ?? null })));

    // sameTip over pairs: the same, seed changes, small changes, other kinds.
    const pairs: { a: BrushTip | null; b: BrushTip | null }[] = [{ a: null, b: null }, { a: tips[0], b: null }, { a: null, b: tips[0] }];
    for (const t of tips) {
      pairs.push({ a: t, b: t });
      pairs.push({ a: t, b: { ...t, seed: 4242 } });
      pairs.push({ a: t, b: { ...t, amount: (t.amount ?? 0) + 1e-7 } });
      pairs.push({ a: t, b: { ...t, amount: (t.amount ?? 0) + 0.01 } });
      pairs.push({ a: t, b: randomTip(rnd, t.kind) });
      pairs.push({ a: t, b: { ...t, matte: 0.2 } });
    }
    writeGolden('tip', 'same_tip', pairs.map((p) => ({ ...p, out: sameTip(p.a ?? undefined, p.b ?? undefined) })));

    // color.ts
    const colours = ['#000000', '#ffffff', '#336699', '#abc', '#ABCDEF', ' #123456 ', '#12', 'red', '#12345g', '', '#1234567', '#a1b2c3'];
    const mixes: unknown[] = [];
    for (const a of colours) {
      mixes.push({ fn: 'parse', a, out: parseHex(a) });
      for (const b of ['#000000', '#ffffff', '#336699']) for (const t of [0, 0.3, 0.66, 0.7, 1, -1, 2]) mixes.push({ fn: 'mix', a, b, t, out: mix(a, b, t) });
    }
    writeGolden('tip', 'color', mixes);
  });
});
