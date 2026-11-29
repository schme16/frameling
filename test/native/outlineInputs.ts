/** Seeded strokes and brushes shared by the outline and tip goldens. */
import type { BrushSettings, StrokePoint, StrokeShape } from '../../src/core/format';

export type Rnd = () => number;

/** A hand-drawn looking line: a wandering walk, sometimes with sharp turns, sometimes dead straight, sometimes a loop. */
export function wander(rnd: Rnd, n: number, kind: number, pressure: 'mid' | 'varied' | 'ramp'): StrokePoint[] {
  const pts: StrokePoint[] = [];
  let x = 20 + rnd() * 160;
  let y = 20 + rnd() * 160;
  let a = rnd() * Math.PI * 2;
  const step = 1 + rnd() * 9;
  for (let i = 0; i < n; i++) {
    const p = pressure === 'mid' ? 0.5 : pressure === 'ramp' ? Math.min(1, 0.1 + (i / Math.max(1, n - 1)) * 0.9) : Math.round(rnd() * 100) / 100;
    pts.push({ x, y, p });
    if (kind === 0) a += (rnd() - 0.5) * 0.4;
    else if (kind === 1) a += (rnd() - 0.5) * 2.6;
    else if (kind === 2) a += 0.25;
    else if (kind === 3) a += rnd() < 0.15 ? Math.PI * (0.6 + rnd() * 0.8) : (rnd() - 0.5) * 0.2;
    const s = step * (0.3 + rnd() * 1.4);
    x += Math.cos(a) * s;
    y += Math.sin(a) * s;
  }
  return pts;
}

export function randomBrush(rnd: Rnd): BrushSettings {
  const pick = <T,>(xs: T[]) => xs[Math.floor(rnd() * xs.length)];
  return {
    size: pick([1, 2, 4, 6, 8, 12, 20, 36, 0.5 + rnd() * 30]),
    thinning: pick([0, 0, 0.5, 0.6, -0.4, 1, -1, rnd() * 2 - 1]),
    smoothing: pick([0.5, 0.5, 0, 1, rnd()]),
    streamline: pick([0.5, 0.5, 0, 1, rnd()]),
    taperStart: pick([0, 0, 0, 5, 12, rnd() * 40]),
    taperEnd: pick([0, 0, 0, 5, 12, rnd() * 40]),
    capStart: rnd() < 0.7,
    capEnd: rnd() < 0.7,
  };
}

export function strokeOf(points: StrokePoint[], brush: BrushSettings, extra: Partial<StrokeShape> = {}): StrokeShape {
  return { id: 's', type: 'stroke', points, brush, color: '#000000', opacity: 1, ...extra } as StrokeShape;
}

import type { BrushTip, TipKind } from '../../src/core/format';

export const TIP_KINDS: TipKind[] = ['chalk', 'charcoal', 'watercolour', 'stamp', 'nib', 'along', 'edged', 'bristle'];

/** A closed drawing 1 unit across, as a flat list, with a bit of noise so tiles are not all alike. */
export function randomRing(rnd: Rnd, n = 6 + Math.floor(rnd() * 8)): number[] {
  const o: number[] = [];
  for (let i = 0; i < n; i++) {
    const a = (i / n) * Math.PI * 2;
    const r = 0.25 + rnd() * 0.25;
    o.push(Math.round(Math.cos(a) * r * 2 * 10000) / 10000 * 0.5, Math.round(Math.sin(a) * r * 10000) / 10000);
  }
  return o;
}

/** A tip of the given kind with random (valid) settings; about half of the optional fields are left to their defaults. */
export function randomTip(rnd: Rnd, kind: TipKind): BrushTip {
  const some = (p = 0.55) => rnd() < p;
  const t: BrushTip = { kind };
  const pick = <T,>(xs: T[]) => xs[Math.floor(rnd() * xs.length)];
  if (some()) t.amount = rnd();
  if (some()) t.grain = 0.5 + rnd() * 2.5;
  if (kind === 'chalk' || kind === 'charcoal') {
    if (some(0.4)) t.dry = pick(['chalk', 'vine-charcoal', 'compressed-charcoal'] as const);
    if (some(0.3)) t.paper = pick(['smooth', 'fine', 'medium', 'laid', 'rough'] as const);
    if (some(0.3)) t.streak = rnd();
  }
  if (kind === 'stamp') {
    if (some()) t.shape = pick(['dot', 'leaf', 'star', 'diamond', 'dash', 'heart', 'paw', 'custom'] as const);
    if (some()) t.spacing = 0.2 + rnd() * 3.8;
    if (some()) t.jitter = rnd();
    if (some()) t.angle = pick(['follow', 'upright', 'random'] as const);
    if (some()) t.scatter = rnd() * 2;
    if (some(0.4) || t.shape === 'custom') t.custom = [randomRing(rnd), ...(some(0.3) ? [randomRing(rnd)] : [])];
    if (some(0.3)) t.turn = rnd();
    if (some(0.3)) t.fixedSize = true;
    if (some(0.3)) t.gapVary = rnd();
  }
  if (kind === 'nib') {
    if (some()) t.roundness = 0.05 + rnd() * 0.95;
    if (some()) t.nibAngle = Math.round(rnd() * 180 - 90);
    if (some()) t.angle = pick(['follow', 'upright'] as const);
  }
  if (kind === 'along' || kind === 'edged') {
    t.custom = [randomRing(rnd, 8 + Math.floor(rnd() * 8))];
    if (kind === 'along' && some()) t.fit = pick(['stretch', 'repeat'] as const);
    if (kind === 'edged') {
      const pieces: NonNullable<BrushTip['pieces']> = {};
      if (some(0.5)) pieces.start = [randomRing(rnd)];
      if (some(0.5)) pieces.end = [randomRing(rnd)];
      if (some(0.5)) pieces.inner = [[-0.5, -0.5, 0.5, -0.5, -0.5, 0.5]];
      if (some(0.5)) pieces.outer = [[-0.5, -0.5, 0.5, -0.5, 0.5, -0.03, -0.03, -0.03, -0.03, 0.5, -0.5, 0.5]];
      if (Object.keys(pieces).length) t.pieces = pieces;
    }
  }
  if (kind === 'bristle') {
    if (some()) t.count = 3 + Math.floor(rnd() * 30);
    if (some()) t.stiffness = rnd();
    if (some()) t.body = rnd() * 2 - 1;
    if (some()) t.tone = rnd();
  }
  if (some(0.2)) t.matte = rnd();
  if (kind === 'stamp' || kind === 'bristle') if (some(0.7)) t.seed = 1 + Math.floor(rnd() * 100000);
  return t;
}
