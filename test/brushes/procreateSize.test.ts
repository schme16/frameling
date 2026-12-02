import { describe, expect, it } from 'vitest';
import { pickSize, previewSlider, sizeCap, tipDiameter } from '../../src/brushes/import/procreateSize';

describe('the size Procreate draws a brush at', () => {
  it('caps the sizes by the spacing: 1 unit when close, up to 16 from 2% on', () => {
    expect(sizeCap(0)).toBe(1);
    expect(sizeCap(0.02)).toBe(16);
    expect(sizeCap(0.5)).toBe(16);
    expect(sizeCap(0.01)).toBeCloseTo(8.5, 6);
  });

  it('puts the preview slider where the spec says, a small brush boosted and a stamp at its preview size', () => {
    expect(previewSlider({ maxSize: 0.206, previewSize: 0.498, speedSize: 0, stamp: false })).toBeCloseTo(0.688, 3);
    expect(previewSlider({ maxSize: 4.5, previewSize: 0.3, speedSize: 0, stamp: false })).toBeCloseTo(0.3 / 2.25, 6);
    expect(previewSlider({ maxSize: 1, previewSize: 0.7, speedSize: 1, stamp: true })).toBe(0.7);
    expect(previewSlider({ maxSize: 4, previewSize: 1, speedSize: -1, stamp: false })).toBe(0.8);
  });

  it('is 256 pixels across at a maxSize of 1, and holds the tip to the cap', () => {
    expect(tipDiameter({ minSize: 0, maxSize: 1, plotSpacing: 0.1 }, 1)).toBe(256);
    // Coloring Pen: 37 pixels across in Procreate's own picture of its stroke
    expect(tipDiameter({ minSize: 0.003, maxSize: 0.206, plotSpacing: 0.01 }, 0.688)).toBeCloseTo(36.7, 0);
    // close spacing holds a maxSize of 3 to 1 unit
    expect(tipDiameter({ minSize: 0, maxSize: 3, plotSpacing: 0 }, 1)).toBe(256);
  });

  it('takes the file numbers where the picture cannot be measured, and the picture where it can', () => {
    const base = { stamp: false, plotSpacing: 0.01, tapered: false };
    expect(pickSize({ ...base, measured: 40, formula: 42 })).toEqual({ size: 40, fromFile: false });
    expect(pickSize({ ...base, measured: null, formula: 42 })).toEqual({ size: 42, fromFile: true });
    expect(pickSize({ ...base, measured: 100, formula: 232 })).toEqual({ size: 232, fromFile: true });
    expect(pickSize({ ...base, tapered: true, measured: 100, formula: 232 })).toEqual({ size: 100, fromFile: false });
    expect(pickSize({ ...base, stamp: true, measured: 6, formula: 218 }).size).toBe(218);
    expect(pickSize({ ...base, plotSpacing: 0.95, measured: 52, formula: 150 }).size).toBe(150);
    expect(pickSize({ ...base, measured: 7, formula: null })).toEqual({ size: 7, fromFile: false });
    // a soft round tip fades out, so the picture reads narrower than the tip is
    expect(pickSize({ ...base, soft: true, measured: 97, formula: 127 })).toEqual({ size: 127, fromFile: true });
    expect(pickSize({ ...base, measured: 97, formula: 127 })).toEqual({ size: 97, fromFile: false });
    // a picture that reads a touch wide (Velvet int, 95 against 90) sits on the numbers; one far wider stays
    expect(pickSize({ ...base, tapered: true, measured: 95, formula: 90 })).toEqual({ size: 90, fromFile: true });
    expect(pickSize({ ...base, tapered: true, measured: 120, formula: 90 })).toEqual({ size: 120, fromFile: false });
  });
});
