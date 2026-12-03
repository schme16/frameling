// A second brush laid through each dab of the first (`laid.each`, how Procreate's dual brush speckles a line): one dab comes out
// speckled, a run of them fills in. The same checks the native engine holds (native/crates/fl-dab/tests/each_dual.rs).
import { describe, expect, it } from 'vitest';
import { cleanDab } from '../../src/dab/maths';
import { cleanLaid } from '../../src/dab/dualLaid';
import { bufferSurface, DabStroke } from '../../src/dab/stroke';

const W = 120;
const H = 60;

/** A 4 by 4 picture of which a quarter of the cells hold paint, one every other row and column. */
const sparseTip = () => {
  const cells = new Array(16).fill(0);
  for (let y = 0; y < 4; y += 2) for (let x = 0; x < 4; x += 2) cells[y * 4 + x] = 1;
  return { w: 4, h: 4, colours: ['#000000ff'], cells };
};

const brush = (each: boolean) =>
  cleanDab({
    tip: 'square', size: 40, hardness: 1, spacing: 0.05, aliased: false,
    dual: { tip: 'round', size: 1, density: 1, cut: false, laid: { tip: 'picture', picture: sparseTip(), size: 1.5, spacing: 0.5, scatter: 1, angleJitter: 1, each } },
  });

function paint(each: boolean, from: number, to: number): Uint8ClampedArray {
  const px = new Uint8ClampedArray(W * H * 4);
  const s = new DabStroke(bufferSurface(px, W, H), { brush: brush(each), color: [0, 0, 0, 255], edge: 'smooth', seed: 3 });
  for (let x = from; x <= to; x++) s.moveTo({ x, y: 30 }, 40, 1, { pressure: 1, speed: 0.1 });
  s.finish();
  return px;
}

/** The share of pixels in the box x 40..80, y 15..45 that carry any paint, and that are nearly solid. */
function covered(px: Uint8ClampedArray): { any: number; solid: number } {
  let any = 0;
  let solid = 0;
  let n = 0;
  for (let y = 15; y < 45; y++)
    for (let x = 40; x < 80; x++) {
      const a = px[(y * W + x) * 4 + 3];
      n++;
      if (a > 10) any++;
      if (a > 230) solid++;
    }
  return { any: any / n, solid: solid / n };
}

describe('a second brush laid through each dab', () => {
  it('is kept when read back, and left out when it is not asked for', () => {
    expect(cleanLaid({ tip: 'round', size: 1, each: true })?.each).toBe(true);
    expect(cleanLaid({ tip: 'round', size: 1, each: 'yes' })).not.toHaveProperty('each');
    expect(cleanLaid({ tip: 'round', size: 1 })).not.toHaveProperty('each');
  });

  it('one dab comes out speckled', () => {
    const { any, solid } = covered(paint(true, 60, 60));
    expect(any).toBeGreaterThan(0.3);
    expect(solid).toBeLessThan(0.6);
  });

  it('a run of dabs fills the middle of the line in', () => {
    const one = covered(paint(true, 60, 60));
    const run = covered(paint(true, 20, 100));
    expect(run.solid).toBeGreaterThan(one.solid + 0.2);
    expect(run.solid).toBeGreaterThan(0.8);
  });

  it('laid once over the whole line, the second brush does not fill in the same way', () => {
    expect(covered(paint(true, 20, 100)).solid).toBeGreaterThan(covered(paint(false, 20, 100)).solid);
  });
});
