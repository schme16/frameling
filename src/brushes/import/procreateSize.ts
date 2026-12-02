// How big Procreate draws a brush, worked out from the file's own numbers rather than measured off its picture
// (board doc procreate-rev-engineer-spec, sections 4 and 12). Pure functions, so the tests can hold them.

const clamp = (v: number, lo: number, hi: number): number => Math.min(hi, Math.max(lo, v));
const lerp = (a: number, b: number, t: number): number => a + (b - a) * t;

/** One unit of `maxSize` is a tip 256 pixels across (a radius of 128). */
export const PIXELS_PER_MAX_SIZE = 256;

/** Procreate caps the sizes by the spacing: a brush with close spacing is held to 1 unit, one at 2% or wider may go to 16. */
export const sizeCap = (plotSpacing: number): number => lerp(1, 16, clamp(plotSpacing / 0.02, 0, 1));

/** Where the size slider sits for the picture of a stroke: a share of the way from `minSize` to `maxSize`. */
export function previewSlider(o: { maxSize: number; previewSize: number; speedSize: number; stamp: boolean }): number {
  if (o.stamp) return clamp(o.previewSize, 0, 1);
  const speedBoost = Math.abs(o.speedSize) * 0.3;
  const smallBoost = o.maxSize < 4 ? (0.1 - Math.min(o.maxSize, 0.08)) * 9.5 : 0;
  return clamp(speedBoost + smallBoost + o.previewSize / Math.max(1, o.maxSize * 0.5), 0, 1);
}

/** How many pixels across the whole tip picture is at slider position `s` (the pressure is full). */
export function tipDiameter(o: { minSize: number; maxSize: number; plotSpacing: number }, s: number): number {
  const cap = sizeCap(o.plotSpacing);
  const lo = Math.min(o.minSize, cap);
  const hi = Math.min(o.maxSize, cap);
  return Math.max(0, lerp(lo, hi, clamp(s, 0, 1))) * PIXELS_PER_MAX_SIZE;
}

/** How much wider than the file's numbers a picture may read before it is taken for something other than haze. */
const WIDE_READ = 1.15;

/**
 * Which size to take: the one measured off Procreate's picture of the stroke, or the one the file's own numbers give.
 * The picture cannot say how wide the tip is when it is made of separate marks (stamps far apart, a pattern with gaps in it)
 * or when it has no width to measure (a stamp, a stroke that fills the picture), and the measure then comes out far too small.
 * Seen on Procreate's pictures: stamps, stipplers, cloth and lace patterns and sprays are all right with the numbers. A brush
 * with a taper is left on the picture, whose short start is what the file's numbers cannot see (Messy, Flat Oil).
 */
export function pickSize(o: { measured: number | null; formula: number | null; stamp: boolean; plotSpacing: number; tapered: boolean; soft?: boolean }): { size: number | null; fromFile: boolean } {
  const { measured, formula } = o;
  if (formula === null) return { size: measured, fromFile: false };
  // A soft round tip fades out gradually, so the picture's visible width is narrower than the tip itself: the file's numbers are the truer width.
  // A picture that reads a little wider than the file's numbers say is a haze or a ragged edge counted as tip: Velvet int reads 5% wide, and
  // Procreate's picture sits on the numbers. (Far wider, or a taper's short start, is a different matter: the picture is kept.)
  if (measured !== null && measured > formula && measured <= WIDE_READ * formula) return { size: formula, fromFile: true };
  const numbers = measured === null || o.stamp || o.plotSpacing >= 0.5 || (!o.tapered && measured < 0.75 * formula) || (!!o.soft && measured < formula);
  return numbers ? { size: formula, fromFile: true } : { size: measured, fromFile: false };
}
