// Chalk and charcoal with a stick are one thing: a dry line on paper, with the stick as its choice. The two kinds only differ in the
// numbers they start with, so they are one family here, and leaving a tip and coming back to it gives it back as you had it (its
// stick, grain and paper), not as it first comes. The same rules as native/crates/fl-doc/src/brush_tips.rs. Pure, no DOM.
import type { BrushTip, TipKind } from '../core/format';

/** The tips you left behind, one for each family. */
export type TipMemory = Readonly<Record<string, BrushTip>>;

/** The tip kinds that draw as a stick on paper. */
export const isDryKind = (kind: TipKind | undefined): boolean => kind === 'chalk' || kind === 'charcoal';

/** The family a kind is remembered under: both dry kinds are one, every other kind is its own. */
export const tipFamily = (kind: TipKind): string => (isDryKind(kind) ? 'dry' : kind);

/** Keeps a tip you are about to leave. A plain line has no tip, so there is nothing to keep. */
export function remember(mem: TipMemory, tip: BrushTip | undefined): TipMemory {
  return tip ? { ...mem, [tipFamily(tip.kind)]: tip } : mem;
}

/** The tip a kind gives: the one you last had of that family (as the kind asked for), or else the usual one for that kind. */
export function recall(mem: TipMemory, kind: TipKind, usual: BrushTip): BrushTip {
  const kept = mem[tipFamily(kind)];
  return kept && tipFamily(kept.kind) === tipFamily(kind) ? { ...kept, kind } : usual;
}

/** The tip with its stick set. Grain, amount and a paper of its own stay; the old stick's streak goes with it. Anything but a dry tip stays as it was. */
export function withStick(tip: BrushTip, dry: NonNullable<BrushTip['dry']>): BrushTip {
  if (!isDryKind(tip.kind)) return tip;
  const { streak: _streak, ...rest } = tip;
  return { ...rest, dry };
}

/** The stick a command that names a tip gives: Chalk is the chalk stick, Charcoal the compressed charcoal. */
export const stickNamedBy = (kind: TipKind): NonNullable<BrushTip['dry']> | undefined => (kind === 'chalk' ? 'chalk' : kind === 'charcoal' ? 'compressed-charcoal' : undefined);
