/**
 * Reference files for native/crates/fl-geom (tip.rs, tip_shapes.rs, tip_ribbon.rs, tips.rs, color.rs): today's brush tip
 * code run over seeded tips and strokes, written to native/goldens/geom/tip/.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/geom-tip.gen.test.ts
 */
import { describe, it } from 'vitest';
import type { BrushSettings, BrushTip, Drawing, LayerEffect, Shape, StrokeShape } from '../../src/core/format';
import { strokeOutline } from '../../src/core/render';
import { brushForLine, defaultTip, isDry, isGrainy, plainBrush, readTip, resolveTip, sameTip, startBattlements, startLink, startRibbon, startVine, tipName, tipReach, withSeed } from '../../src/geometry/tip';
import { mix, parseHex } from '../../src/ui/themes/color';
import { runGoldens, seeded, writeGolden } from './geomShared';
import { randomBrush, randomTip, strokeOf, TIP_KINDS, wander } from './outlineInputs';
import { strokeParts, withTips } from '../../src/core/tips';
import { tipShapes } from '../../src/geometry/tipShapes';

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

  it('writes the tip shapes', () => {
    const rnd = seeded(2024);
    const outlineOf = (s: StrokeShape, b: BrushSettings) => strokeOutline(b === s.brush ? s : { ...s, brush: b });
    const colours = ['#336699', '#e0a030', '#000000', '#ffffff', '#abc', 'red', 'rgb(1 2 3)'];
    const lengths = [1, 2, 3, 5, 12, 30, 60];
    const cases: { stroke: StrokeShape; out: Shape[] | null }[] = [];
    for (let k = 0; k < 220; k++) {
      const kind = TIP_KINDS[k % TIP_KINDS.length];
      const n = lengths[Math.floor(rnd() * lengths.length)];
      const pressure = (['mid', 'varied', 'ramp'] as const)[Math.floor(rnd() * 3)];
      const pts = wander(rnd, n, Math.floor(rnd() * 4), pressure);
      const brush: BrushSettings = { ...randomBrush(rnd), tip: randomTip(rnd, kind) };
      if (rnd() < 0.5) brush.size = 4 + rnd() * 30;
      // Edged and along tips want some length to lie along.
      const extra: Partial<StrokeShape> = { color: colours[Math.floor(rnd() * colours.length)], opacity: rnd() < 0.5 ? 1 : 0.4 + rnd() * 0.5 };
      if (rnd() < 0.15) extra.realPressure = true;
      if (rnd() < 0.15) extra.trim = { start: 0, end: 70, offset: 0 };
      const s = strokeOf(pts, brush, extra);
      cases.push({ stroke: s, out: tipShapes(s, outlineOf) });
    }
    // Long lines for the grain, the corners of an edged brush, and many stamps.
    const edgedWith = (pieces: BrushTip['pieces']): BrushTip => ({ ...randomTip(rnd, 'edged'), pieces });
    for (let k = 0; k < 14; k++) {
      const pts: { x: number; y: number; p: number }[] = [];
      let x = 20;
      let y = 20;
      const dirs: [number, number][] = [[1, 0], [0, 1], [-1, 0], [0, 1], [1, 0]];
      for (const [dx, dy] of dirs) for (let i = 0; i < 12; i++) { pts.push({ x, y, p: 0.5 }); x += dx * (6 + k); y += dy * (6 + k); }
      const brush: BrushSettings = { size: 6 + k, thinning: 0, smoothing: 0.5, streamline: 0, taperStart: 0, taperEnd: 0, capStart: true, capEnd: true, tip: k % 2 ? edgedWith({ inner: [[-0.5, -0.5, 0.5, -0.5, -0.5, 0.5]], outer: [[-0.5, -0.5, 0.5, -0.5, 0.5, -0.03, -0.03, -0.03, -0.03, 0.5, -0.5, 0.5]], start: [[-0.5, -0.5, 0.5, -0.5, 0.5, 0.5, -0.5, 0.5]] }) : edgedWith({ inner: [[-0.5, -0.5, 0.5, -0.5, -0.5, 0.5]] }) };
      const s = strokeOf(pts, brush);
      cases.push({ stroke: s, out: tipShapes(s, outlineOf) });
    }
    for (let k = 0; k < 8; k++) {
      const pts = wander(rnd, 120, 2, 'mid').map((p, i) => ({ ...p, p: 0.5 }));
      const brush: BrushSettings = { size: 30 + k * 6, thinning: 0.3, smoothing: 0.5, streamline: 0.5, taperStart: 0, taperEnd: 0, capStart: true, capEnd: true, tip: randomTip(rnd, k % 2 ? 'chalk' : 'charcoal') };
      const s = strokeOf(pts, brush);
      cases.push({ stroke: s, out: tipShapes(s, outlineOf) });
    }
    writeGolden('tip', 'tip_shapes', cases);

    // strokeParts and withTips, with the effects that keep a line whole.
    const fx = (kind: string, on?: boolean): LayerEffect => ({ id: 'e', kind, ...(on === undefined ? {} : { on }), values: {} }) as LayerEffect;
    const parts: unknown[] = [];
    for (let k = 0; k < 40; k++) {
      const kind = TIP_KINDS[k % TIP_KINDS.length];
      const pts = wander(rnd, 20, 1, 'varied');
      const brush: BrushSettings = { ...randomBrush(rnd), size: 6 + rnd() * 20, tip: randomTip(rnd, kind) };
      const effects = [undefined, [fx('blur')], [fx('tooth')], [fx('blur', false)], [fx('tooth', false), fx('blur', false)]][k % 5];
      const s = strokeOf(pts, brush, effects ? { effects } : {});
      const plain = strokeOf(pts, { ...brush, tip: undefined });
      const d = { kind: 'vector', shapes: [plain, s, strokeOf(pts.slice(0, 3), brush)] } as unknown as Drawing & { shapes: Shape[] };
      parts.push({ stroke: s, parts: strokeParts(s), drawing: d.shapes, withTips: (withTips(d) as Drawing & { shapes: Shape[] }).shapes, same: withTips(d) === d });
    }
    writeGolden('tip', 'tips_core', parts);
  });
});
