import { describe, expect, it } from 'vitest';
import type { BrushTip } from '../../src/core/format';
import { isDryKind, recall, remember, stickNamedBy, tipFamily, withStick } from '../../src/brushes/dryTip';
import { defaultTip } from '../../src/geometry/tip';

const dry = (kind: 'chalk' | 'charcoal', stick: NonNullable<BrushTip['dry']>): BrushTip => ({ kind, amount: 0.5, grain: 1, dry: stick });

describe('tips you left behind', () => {
  it('give a dry tip back with its stick, grain and paper after a plain line', () => {
    const mine: BrushTip = { ...dry('chalk', 'sketch-pencil'), grain: 2, paper: 'rough' };
    let mem = remember({}, mine);
    mem = remember(mem, undefined);
    expect(recall(mem, 'chalk', defaultTip('chalk'))).toEqual(mine);
    // Chalk and charcoal are one family, so either asks for the same tip.
    expect(recall(mem, 'charcoal', defaultTip('charcoal'))).toEqual({ ...mine, kind: 'charcoal' });
    expect(tipFamily('chalk')).toBe(tipFamily('charcoal'));
  });

  it('give the usual tip for a kind that was never had, and keep the last of a family', () => {
    let mem = remember({}, dry('chalk', 'crayon'));
    expect(recall(mem, 'nib', defaultTip('nib'))).toEqual(defaultTip('nib'));
    mem = remember(mem, dry('charcoal', 'vine-charcoal'));
    expect(recall(mem, 'chalk', defaultTip('chalk')).dry).toBe('vine-charcoal');
    expect(Object.keys(mem)).toEqual(['dry']);
  });

  it('swap the stick and keep the grain, amount and paper', () => {
    const t: BrushTip = { ...dry('charcoal', 'compressed-charcoal'), grain: 1.8, paper: 'laid', streak: 0.9 };
    const out = withStick(t, 'colour-pencil');
    expect(out).toMatchObject({ kind: 'charcoal', dry: 'colour-pencil', grain: 1.8, amount: 0.5, paper: 'laid' });
    expect(out.streak).toBeUndefined();
    const nib = defaultTip('nib');
    expect(withStick(nib, 'chalk')).toBe(nib);
  });

  it('name the stick the Chalk and Charcoal commands give', () => {
    expect(stickNamedBy('chalk')).toBe('chalk');
    expect(stickNamedBy('charcoal')).toBe('compressed-charcoal');
    expect(stickNamedBy('nib')).toBeUndefined();
    expect(isDryKind('stamp')).toBe(false);
  });
});
