// A fine paper (`fine`): each pixel reads a 2 by 2 patch of a paper twice as fine and averages, so very fine grit is soft grey, not dither.
import { describe, expect, it } from 'vitest';
import { bufferSurface, DabStroke } from '../../src/dab/stroke';
import { DEFAULT_DAB, cleanDab, type DabBrush } from '../../src/dab/maths';
import { cleanGrain, grainTile, sameGrain, tileSide, type Grain } from '../../src/dab/texture';

const base: Grain = { paper: 'fine', depth: 0.8, scale: 0.25, smooth: true, moving: false, hold: 0.1 };

function draw(grain: Grain): Uint8ClampedArray {
  const W = 120;
  const H = 40;
  const px = new Uint8ClampedArray(W * H * 4);
  const brush: DabBrush = cleanDab({ ...DEFAULT_DAB, size: 20, hardness: 0.3, flow: 0.4, spacing: 0.05, aliased: false, grain });
  const s = new DabStroke(bufferSurface(px, W, H), { brush, color: [20, 20, 20, 255], edge: 'smooth', seed: 2 });
  for (let x = 12; x <= 108; x += 2) s.moveTo({ x, y: 20 }, brush.size, brush.flow, { pressure: 1 });
  s.finish();
  return px;
}

/** How much a pixel differs from its neighbour along the row, over the painted part: dither is high, soft grey is low. */
function speckle(px: Uint8ClampedArray): number {
  const W = 120;
  let sum = 0;
  let n = 0;
  for (let y = 12; y < 28; y++)
    for (let x = 20; x < 100; x++) {
      const a = px[(y * W + x) * 4 + 3];
      const b = px[(y * W + x + 1) * 4 + 3];
      if (a > 0 || b > 0) {
        sum += Math.abs(a - b);
        n++;
      }
    }
  return sum / Math.max(1, n);
}

describe('a fine paper', () => {
  it('is kept when saved and read back, but only on a smooth paper', () => {
    expect(cleanGrain({ ...base, fine: true })).toMatchObject({ fine: true, smooth: true });
    expect(cleanGrain({ ...base, smooth: false, scale: 1, fine: true })).not.toHaveProperty('fine');
    expect(cleanGrain({ ...base })).not.toHaveProperty('fine');
    expect(cleanDab({ ...DEFAULT_DAB, grain: { ...base, fine: true } }).grain).toMatchObject({ fine: true });
  });

  it('counts in whether two grains are the same', () => {
    expect(sameGrain(base, { ...base })).toBe(true);
    expect(sameGrain(base, { ...base, fine: true })).toBe(false);
  });

  it('builds its tile at twice the scale, so a page pixel has a 2 by 2 patch to read', () => {
    expect(tileSide(grainTile({ ...base, fine: true }))).toBe(2 * tileSide(grainTile(base)));
  });

  it('draws soft grey where one reading per pixel is dither: neighbouring pixels differ less', () => {
    expect(speckle(draw({ ...base, fine: true }))).toBeLessThan(speckle(draw(base)) * 0.85);
  });

  it('paints about as much as the plain one, give or take: it softens the grit and does not thin it away', () => {
    const total = (px: Uint8ClampedArray): number => {
      let t = 0;
      for (let i = 3; i < px.length; i += 4) t += px[i];
      return t;
    };
    const a = total(draw(base));
    const b = total(draw({ ...base, fine: true }));
    expect(b).toBeGreaterThan(a * 0.7);
    expect(b).toBeLessThan(a * 1.6);
  });
});
