// Procreate's own way of laying a grain picture (a moving grain) and its Height blends: the numbers they come from, and a real stroke.
import { describe, expect, it } from 'vitest';
import { bufferSurface, DabStroke } from '../../src/dab/stroke';
import { DEFAULT_DAB, type DabBrush } from '../../src/dab/maths';
import { cleanGrain, placeTilePx, riseCut, tileMips, type Grain, type GrainPlace } from '../../src/dab/texture';
import { grainTileFromPicture, pictureFromBytes } from '../../src/dab/texturePicture';

const place = (o: Partial<GrainPlace> = {}): GrainPlace => ({ scale: 1, zoom: 1, drift: 1, crisp: true, jitter: false, ...o });

describe('where a Procreate grain picture lies under a dab', () => {
  it('fixed to the page (zoom 1) is 362 pixels a repeat at scale 1, whatever the dab', () => {
    expect(placeTilePx(place(), 20)).toBeCloseTo(362.04, 1);
    expect(placeTilePx(place(), 200)).toBeCloseTo(362.04, 1);
    expect(placeTilePx(place({ scale: 2 }), 50)).toBeCloseTo(724.08, 1);
  });

  it('following the dab (zoom 0) grows with the dab and with the scale', () => {
    expect(placeTilePx(place({ zoom: 0 }), 50)).toBeCloseTo(2 * 50 * Math.SQRT2, 1);
    expect(placeTilePx(place({ zoom: 0 }), 100)).toBeCloseTo(2 * placeTilePx(place({ zoom: 0 }), 50), 6);
    expect(placeTilePx(place({ zoom: 0, scale: 2.5 }), 50)).toBeCloseTo(2.5 * 2 * 50 * Math.SQRT2, 1);
  });

  it('is read back from a saved brush, within range, and only with a picture', () => {
    const pic = pictureFromBytes(8, new Uint8Array(64).fill(200));
    const g = cleanGrain({ picture: pic, depth: 1, scale: 1, moving: false, thin: true, place: { scale: 99, zoom: -2, drift: 0.5, crisp: true, turn: -1 }, rise: 'height' });
    expect(g?.place).toEqual({ scale: 16, zoom: 0, drift: 0.5, crisp: true, jitter: false, turn: -1 });
    expect(g?.rise).toBe('height');
    expect(cleanGrain({ depth: 1, scale: 1, moving: false, place: { scale: 1 }, rise: 'height' })).not.toHaveProperty('place');
  });
});

describe('the Height blends', () => {
  it('a solid dab stays solid and the picture shows only where the paint is thin', () => {
    expect(riseCut(1, 1, 1, 'height')).toBe(1);
    expect(riseCut(0.02, 0.9, 1, 'height')).toBe(0);
    expect(riseCut(0.02, 0.1, 1, 'height')).toBeGreaterThan(0.1);
  });

  it('dark parts of the picture let paint through before light ones', () => {
    for (const mode of ['height', 'linear'] as const) expect(riseCut(0.05, 0.2, 1, mode)).toBeGreaterThan(riseCut(0.05, 0.8, 1, mode));
  });

  it('depth scales the paint it starts from', () => {
    expect(riseCut(0.05, 0.3, 0.5, 'height')).toBeLessThan(riseCut(0.05, 0.3, 1, 'height'));
  });
});

describe('tile mips', () => {
  it('halves the tile down to one pixel, each pixel the average of four', () => {
    const tile = new Uint8Array(256 * 256);
    for (let i = 0; i < tile.length; i++) tile[i] = (i & 1) * 200; // fine stripes
    const m = tileMips(tile);
    expect(m.length).toBe(9);
    expect(m[1].length).toBe(128 * 128);
    expect(m[1][0]).toBe(100);
    expect(m[8].length).toBe(1);
  });
});

describe('a stroke with a placed picture', () => {
  const stripes = (): Grain => {
    // 8 across, 1 pixel stripes: white, black, white, black...
    const b = new Uint8Array(64);
    for (let y = 0; y < 8; y++) for (let x = 0; x < 8; x++) b[y * 8 + x] = x % 2 ? 0 : 255;
    return { picture: pictureFromBytes(8, b), depth: 1, scale: 1, moving: false, thin: true, place: place({ zoom: 1, scale: 0.0625 * 8 }) };
  };
  const brush = (grain: Grain | null): DabBrush => ({ ...DEFAULT_DAB, tip: 'square', size: 40, hardness: 1, spacing: 0.1, dynamics: [], taper: null, grain });
  const draw = (grain: Grain | null): Uint8ClampedArray => {
    const px = new Uint8ClampedArray(120 * 80 * 4).fill(255);
    const s = new DabStroke(bufferSurface(px, 120, 80), { brush: brush(grain), color: [0, 0, 0, 255], edge: 'smooth', seed: 3 });
    for (let i = 0; i <= 10; i++) s.moveTo({ x: 30 + i * 6, y: 40 }, 40, 1);
    s.finish();
    return px;
  };
  it('lays paint in stripes where the picture is light and none where it is dark', () => {
    const g = stripes();
    const px = draw(g);
    // Picture pixels: 8 across at tile = 362 * 0.5 = 181 page pixels, so each picture pixel is 22.6 page pixels; stripes are wide.
    const row = (x: number): number => px[(40 * 120 + x) * 4];
    const values = new Set<number>();
    for (let x = 20; x < 100; x++) values.add(row(x) < 128 ? 1 : 0);
    expect(values.size).toBe(2);
  });

  it('is the same stroke every time (the picture is fixed to the page)', () => {
    expect(Buffer.from(draw(stripes()))).toEqual(Buffer.from(draw(stripes())));
  });

  it('a picture with no grain placing is drawn as before', () => {
    const g = stripes();
    const { place: _p, ...plain } = g;
    expect(Buffer.from(draw(plain)).equals(Buffer.from(draw(g)))).toBe(false);
  });

  it('the grain tile of the picture is the picture, light parts high', () => {
    const t = grainTileFromPicture(stripes().picture!, false, true);
    expect(t[0]).toBe(255);
    expect(t[1]).toBe(0);
  });
});
