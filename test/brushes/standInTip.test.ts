// The tips drawn to stand in for Procreate's own built in shapes that a .brush only names (src/brushes/import/standInTip.ts).
import { describe, expect, it } from 'vitest';
import { standInTip, type StandInTip } from '../../src/brushes/import/standInTip';

/** The paint grid of a tip, 0 to 1 a pixel. */
function grid(t: StandInTip): number[][] {
  return Array.from({ length: t.h }, (_, y) => Array.from({ length: t.w }, (_, x) => t.paint(x, y) / 255));
}
/** The mean difference between neighbours along `axis` (x: along each row, y: down each column), over the painted part. */
function roughness(g: number[][], axis: 'x' | 'y'): number {
  let sum = 0;
  let n = 0;
  for (let y = 1; y < g.length - 1; y++)
    for (let x = 1; x < g[0].length - 1; x++) {
      const here = g[y][x];
      const next = axis === 'x' ? g[y][x + 1] : g[y + 1][x];
      if (here > 0 || next > 0) {
        sum += Math.abs(here - next);
        n++;
      }
    }
  return sum / Math.max(1, n);
}

const NAMED = [
  'Brush-Preset-Mess.jpg',
  'Brush-Preset-Flat-Brush2.jpg',
  'Brush-Preset-Chinese-Ink.jpg',
  'Brush-Preset-Paint-Dab-2.jpg',
  'Acrylic-Dab-6.jpg',
  'Brush-Preset-Flat-Marker.jpg',
];

describe('the built in tips drawn from recipes', () => {
  it('draws every named shape, the same each time, with paint in it and some left bare', () => {
    for (const name of NAMED) {
      const a = standInTip(name);
      const b = standInTip(name);
      expect(a, name).not.toBeNull();
      const ga = grid(a!);
      expect(ga, name).toEqual(grid(b!));
      const flat = ga.flat();
      expect(Math.max(...flat), name).toBeGreaterThan(0.5);
      expect(flat.filter((v) => v === 0).length, name).toBeGreaterThan(flat.length * 0.02);
    }
  });

  it('the bristle tips run their streaks along the stroke: rows differ far more than steps along a row', () => {
    for (const name of ['Brush-Preset-Mess.jpg', 'Brush-Preset-Flat-Brush2.jpg', 'Brush-Preset-Flat-Marker.jpg']) {
      const t = standInTip(name)!;
      expect(t.streaks, name).toBe(true);
      const g = grid(t);
      expect(roughness(g, 'y'), name).toBeGreaterThan(roughness(g, 'x') * 2);
    }
  });

  it('the others do not ask for the random turn to be left off', () => {
    for (const name of ['Brush-Preset-Chinese-Ink.jpg', 'Brush-Preset-Paint-Dab-2.jpg', 'Acrylic-Dab-6.jpg', 'Brush-Preset-Blotch.jpg']) expect(standInTip(name)!.streaks, name).toBeFalsy();
  });

  it('a flat brush is wider across the line than along it', () => {
    const t = standInTip('Brush-Preset-Flat-Brush2.jpg')!;
    expect(t.h).toBeGreaterThan(t.w);
  });

  it('Oval is only drawn under a soft paper: the line art pens that name it keep the plain round', () => {
    expect(standInTip('Brush-Preset-Oval.png')).toBeNull();
    expect(standInTip('Brush-Preset-Oval.png', true)).not.toBeNull();
  });

  it('the presets that are only a round with a hardness are not drawn', () => {
    for (const name of ['Brush-Preset-Soft.png', 'Brush-Preset-Hard.png', 'Brush-Preset-Medium-Hard.png']) expect(standInTip(name), name).toBeNull();
  });

  it('a sponge has holes in it and a chinese ink has a fuzzy rim', () => {
    const sponge = grid(standInTip('Acrylic-Dab-6.jpg')!).flat();
    const inside = sponge.filter((v, i) => v === 0 && Math.hypot((i % 192) - 96, Math.floor(i / 192) - 96) < 60);
    expect(inside.length).toBeGreaterThan(50);
    const ink = standInTip('Brush-Preset-Chinese-Ink.jpg')!;
    const row = grid(ink)[ink.h / 2];
    expect(row.filter((v) => v > 0.05 && v < 0.95).length).toBeGreaterThan(4);
  });
  it('a splatter is a sparse round of blots, with nothing outside the round', () => {
    const made = standInTip('Gouache-Splatter.jpg')!;
    expect(made).not.toBeNull();
    let paint = 0;
    let outside = 0;
    for (let y = 0; y < made.h; y++)
      for (let x = 0; x < made.w; x++) {
        const v = made.paint(x, y) / 255;
        paint += v;
        if (Math.hypot((x - made.w / 2) / (made.w / 2), (y - made.h / 2) / (made.h / 2)) > 1.05) outside += v;
      }
    const cover = paint / (made.w * made.h);
    expect(cover).toBeGreaterThan(0.02);
    expect(cover).toBeLessThan(0.12);
    expect(outside).toBe(0);
  });
});
