import { describe, expect, it } from 'vitest';
import { grainFollow, readTip, sameTip } from '../../src/geometry/tip';
import { STARTERS } from '../../src/brushes/starters';
import { toothEffects } from '../../src/tools/vectorStroke';
import { DEFAULT_BRUSH } from '../../src/core/doc';

describe('the grain of a paper brush follows its size', () => {
  it('is 1 at the size it was set at, and grows and shrinks from there within limits', () => {
    expect(grainFollow(30, 30)).toBe(1);
    expect(grainFollow(60, 30)).toBe(2);
    expect(grainFollow(3, 30)).toBe(0.25);
    expect(grainFollow(900, 30)).toBe(4);
    expect(grainFollow(30, undefined)).toBe(1);
  });

  it('a brush with no size to follow keeps the same grain at every size, as brushes did before', () => {
    const brush = { ...DEFAULT_BRUSH, size: 90, tip: { kind: 'chalk' as const, amount: 0.5, grain: 1, dry: 'chalk' as const } };
    expect(toothEffects(brush, 1)![0].values.grain).toBe(1);
    expect(toothEffects({ ...brush, tip: { ...brush.tip, grainAt: 30 } }, 1)![0].values.grain).toBe(3);
  });

  it('the starters with a stick on paper come out as written at their own size', () => {
    const pastel = STARTERS.find((s) => s.id === 'starter:soft-pastel')!;
    expect(pastel.brush.tip?.grainAt).toBe(pastel.brush.size);
    expect(toothEffects(pastel.brush, 1)![0].values.grain).toBe(1);
  });

  it('is read back from a saved brush, and does not make it a different brush', () => {
    const t = readTip({ kind: 'chalk', dry: 'chalk', grainAt: 24 })!;
    expect(t.grainAt).toBe(24);
    expect(readTip({ kind: 'chalk', dry: 'chalk', grainAt: 'big' })!.grainAt).toBeUndefined();
    expect(sameTip(t, { ...t, grainAt: undefined })).toBe(true);
  });
});
