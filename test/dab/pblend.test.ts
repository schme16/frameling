// Procreate's blend modes on one number (grain and dual brush), and how a laid dual brush and a grain use them in a stroke.
import { describe, expect, it } from 'vitest';
import { blendChannel } from '../../src/dab/pblend';
import { cleanDab } from '../../src/dab/maths';
import { riseCut } from '../../src/dab/texture';
import { bufferSurface, DabStroke } from '../../src/dab/stroke';
import { cleanLaid } from '../../src/dab/dualLaid';

const near = (a: number, b: number): void => expect(Math.abs(a - b)).toBeLessThan(1e-9);

describe('blendChannel', () => {
  it('Color burn keeps solid paint and takes faint paint away where the blend is thin', () => {
    expect(blendChannel(10, 1, 0)).toBe(1);
    expect(blendChannel(10, 0.5, 0)).toBe(0);
    expect(blendChannel(10, 0.5, 1)).toBe(0.5);
    near(blendChannel(10, 0.8, 0.5), 0.6);
    expect(blendChannel(10, 0.2, 0.5)).toBe(0);
  });
  it('the plain modes', () => {
    expect(blendChannel(0, 0.3, 0.7)).toBe(0.7);
    near(blendChannel(1, 0.5, 0.5), 0.25);
    near(blendChannel(2, 0.5, 0.5), 0.75);
    expect(blendChannel(3, 0.7, 0.7)).toBe(1);
    near(blendChannel(7, 0.7, 0.2), 0.5);
    expect(blendChannel(7, 0.2, 0.7)).toBe(0);
    near(blendChannel(8, 0.7, 0.6), 0.3);
    expect(blendChannel(20, 0.5, 0.5)).toBe(1);
    expect(blendChannel(20, 0.4, 0.5)).toBe(0);
    near(blendChannel(26, 0.2, 0.5), 0.4);
    near(blendChannel(22, 0.5, 0.75), 1);
    expect(blendChannel(13, 0.4, 0.9)).toBe(0.9);
  });
});

describe('a grain blended by number', () => {
  it('mixes the paint toward its blend by the depth', () => {
    near(riseCut(1, 0.25, 1, 7), 0.75);
    expect(riseCut(1, 1, 1, 7)).toBe(0);
    near(riseCut(1, 0.5, 0.5, 7), 0.75);
    near(riseCut(0.8, 0.5, 1, 8), 0.3);
    expect(riseCut(0.6, 0.1, 0, 8)).toBe(0.6);
  });
});

const W = 160;
const H = 80;
function paint(blend: number | undefined, opacity: number): Uint8ClampedArray {
  const px = new Uint8ClampedArray(W * H * 4);
  const laid = { tip: 'round', size: 0.3, hardness: 1, spacing: 0.1, scatter: 0, angleJitter: 0, ...(blend ? { blend } : {}) };
  const brush = cleanDab({ tip: 'square', size: 60, hardness: 1, spacing: 0.05, aliased: false, opacity, dual: { tip: 'round', size: 1, density: 1, cut: false, laid } });
  const s = new DabStroke(bufferSurface(px, W, H), { brush, color: [0, 0, 0, 255], edge: 'smooth', seed: 3 });
  for (let x = 40; x <= 120; x++) s.moveTo({ x, y: 40 }, 60, 1, { pressure: 1, speed: 0.1 });
  s.finish();
  return px;
}
const alpha = (px: Uint8ClampedArray, x: number, y: number): number => px[(y * W + x) * 4 + 3];

describe('a laid dual brush and its blend', () => {
  it('is read and kept (1, Add and odd numbers are the default)', () => {
    expect(cleanLaid({ tip: 'round', blend: 10 })?.blend).toBe(10);
    for (const odd of [1, 3, 99, 'x', 2.5]) expect(cleanLaid({ tip: 'round', blend: odd })).not.toHaveProperty('blend');
  });
  it('Multiply holds the paint to the second stroke', () => {
    const px = paint(undefined, 1);
    expect(alpha(px, 80, 40)).toBeGreaterThan(240);
    expect(alpha(px, 80, 22)).toBe(0);
  });
  it('Color burn leaves solid paint alone', () => {
    const px = paint(10, 1);
    expect(alpha(px, 80, 40)).toBeGreaterThan(240);
    expect(alpha(px, 80, 22)).toBeGreaterThan(240);
  });
  it('Color burn takes faint paint away where the second stroke is not, and keeps it where it is', () => {
    const px = paint(10, 0.5);
    const mid = alpha(px, 80, 40);
    expect(mid).toBeGreaterThanOrEqual(120);
    expect(mid).toBeLessThanOrEqual(135);
    expect(alpha(px, 80, 22)).toBe(0);
  });
});
