/**
 * Reference runs for the native gradient wells (src/core/gradient.ts): laying a style over a box, reading the style back, and what a set
 * of shapes holds on one side. Only runs with NATIVE_GOLDENS=1 (it writes native/goldens/gradient-wells):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/gradient-wells.gen.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, it } from 'vitest';
import type { Gradient, GradientKind } from '../../src/core/format';
import { colorAt, firstColor, placeGradient, sharedColour, sharedPaint, starterStops, stopsKey, styleOf, type GradientStyle } from '../../src/core/gradient';

const OUT = join(__dirname, '../../native/goldens/gradient-wells');
const RUN = process.env.NATIVE_GOLDENS === '1';

describe.skipIf(!RUN)('gradient wells goldens', () => {
  it('writes them', () => {
    const kinds: GradientKind[] = ['linear', 'radial', 'angular', 'diamond'];
    const stopSets = [
      [{ at: 0, color: '#ff0000' }, { at: 1, color: '#0000ff' }],
      [{ at: 1, color: '#00ff00' }, { at: 0.25, color: '#ffffff' }, { at: 0, color: '#000000' }],
      [{ at: -1, color: '#123456' }, { at: 2, color: '#abcdef80' }],
      [{ at: 0.5, color: '#fff' }, { at: 0.5, color: '#000' }],
    ];
    const boxes = [{ x0: 0, y0: 0, x1: 100, y1: 50 }, { x0: -20, y0: 10, x1: 20, y1: 90 }, { x0: 5, y0: 5, x1: 5, y1: 5 }, { x0: 10, y0: 10, x1: 11, y1: 300 }, { x0: 0, y0: 0, x1: 1.5, y1: 0.25 }];
    const angles = [0, 30, 45, 90, 135, 180, 270, 359, 360, -45, 720.5];
    const placed: unknown[] = [];
    for (const kind of kinds) for (const stops of stopSets) for (const box of boxes) for (const angle of angles) {
      const style: GradientStyle = { kind, stops, angle };
      placed.push({ style, box, out: placeGradient(style, box) });
    }
    const styles = placed.slice(0, 120).map((p: any) => ({ g: p.out as Gradient, out: styleOf(p.out) }));
    const gs = placed.map((p: any) => p.out as Gradient);
    const lists: (Gradient | undefined)[][] = [
      [], [undefined], [undefined, undefined], [gs[0]], [gs[0], gs[0]], [gs[0], undefined], [gs[0], gs[1]], [gs[0], gs[55]], [gs[3], gs[3 + 55 * 0]], [gs[10], gs[10], gs[10]],
      [{ ...gs[0], stops: gs[0].stops.map((s) => ({ ...s, color: s.color.toUpperCase() })) }, gs[0]], [gs[200], gs[201], gs[202]], [undefined, gs[5]],
    ];
    const shared = lists.map((l) => ({ list: l.map((g) => g ?? null), out: sharedPaint(l) }));
    const keys = gs.slice(0, 60).map((g) => ({ g, out: stopsKey(g) }));
    const colourLists = [[], ['#ff0000'], ['#FF0000', '#ff0000'], ['#ff0000', '#00ff00'], ['#ff0000', '#ff0000', '#00ff00']].map((l) => ({ list: l, out: sharedColour(l) }));
    const bases = ['#ff0000', '#1d1b26', '#ffc94a', '#ffffff', '#00000000', '#12345678', 'red', ''];
    const starters = bases.map((b) => ({ base: b, out: starterStops(b), other: starterStops(b, '#000000') }));
    const lighter = bases.map((c) => ({ c, out: colorAt([{ at: 0, color: c.slice(0, 7) }, { at: 1, color: '#ffffff' }], 0.65) }));
    const firsts = stopSets.map((stops) => ({ stops, out: firstColor({ kind: 'linear', stops, angle: 0 }) }));
    mkdirSync(OUT, { recursive: true });
    writeFileSync(join(OUT, 'gradient-wells.json.gz'), gzipSync(JSON.stringify({ placed, styles, shared, keys, colourLists, starters, lighter, firsts }) + '\n', { level: 9 }));
  });
});
