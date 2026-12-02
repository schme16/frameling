// A pixel brush made from a selection lays copies as far apart as the picture is wide when you drag, whether it keeps its
// own colours or paints in the one you picked. A square or round brush still smears. The picture is the F shape the
// native app's stamp-after-deselect check uses, so both apps can be compared cell for cell.
import { afterEach, describe, expect, it } from 'vitest';
import { newDoc } from '../../src/core/doc';
import type { PixelDrawing, PixelLayer } from '../../src/core/format';
import { gridPixels } from '../../src/core/pixelBounds';
import { resetStore, store } from '../../src/core/store';
import { setLive } from '../../src/canvas/controller';
import { setPixelSelection } from '../../src/select/pixel-state';
import { setTileUi } from '../../src/tiles/state';
import { stampSpacing, type PixelStamp } from '../../src/brushes/stamps';
import { PixelStroke } from '../../src/tools/pixelStroke';

const W = 24;
const H = 16;
const SHAPE = ['XXXXX', 'X....', 'XXX..', 'X....', 'X...X'];
const stampOf = (keep: boolean): PixelStamp => ({
  w: 5,
  h: 5,
  colours: keep ? ['#141414', '#1e5adc'] : ['#141414'],
  cells: SHAPE.flatMap((r, y) => [...r].map((c) => (c === 'X' ? (keep && y === 0 ? 2 : 1) : 0))),
  keep,
});

afterEach(() => setLive(null));

function paint(stamp: PixelStamp | undefined, path: [number, number][]): string[] {
  setPixelSelection(null);
  setTileUi({ tileMode: false });
  resetStore(newDoc({ width: W, height: H, pixel: { pixelSize: 1 } }));
  const { doc } = store().get();
  const s = new PixelStroke(doc, doc.layers[0] as PixelLayer, 0, { color: [208, 32, 48, 255], size: 5, shape: 'square', perfect: false, stamp });
  s.begin({ x: path[0][0], y: path[0][1] });
  for (const [x, y] of path.slice(1)) s.moveTo({ x, y });
  s.commit('Stroke');
  const d = Object.values(store().get().doc.drawings).find((x) => x.kind === 'pixel') as PixelDrawing;
  const px = gridPixels(d, W, H);
  return Array.from({ length: H }, (_, y) =>
    Array.from({ length: W }, (_, x) => {
      const i = (y * W + x) * 4;
      if (!px[i + 3]) return '.';
      return px[i] === 208 ? 'R' : px[i + 2] > 150 ? 'B' : 'K';
    }).join(''),
  );
}

/** Rows 1 to 5 of a 24 wide picture, with the other rows clear. */
const rows = (five: string[]): string[] => ['.'.repeat(W), ...five.map((r) => r.padEnd(W, '.')), ...Array.from({ length: H - 6 }, () => '.'.repeat(W))];

describe('a stamp brush made from a selection', () => {
  it('lays copies as far apart as it is wide, painting in the colour picked', () => {
    expect(stampSpacing(stampOf(false))).toBe(5);
    expect(paint(stampOf(false), [[3, 3], [13, 3]])).toEqual(
      rows(['.RRRRRRRRRRRRRRR', '.R....R....R', '.RRR..RRR..RRR', '.R....R....R', '.R...RR...RR...R']),
    );
  });

  it('lays copies in its own colours when it keeps them', () => {
    expect(paint(stampOf(true), [[3, 3], [13, 3]])).toEqual(
      rows(['.BBBBBBBBBBBBBBB', '.K....K....K', '.KKK..KKK..KKK', '.K....K....K', '.K...KK...KK...K']),
    );
  });

  it('stamps one whole copy on a click, and none are skipped by a short drag', () => {
    const one = rows(['.RRRRR', '.R', '.RRR', '.R', '.R...R']);
    expect(paint(stampOf(false), [[3, 3]])).toEqual(one);
    expect(paint(stampOf(false), [[3, 3], [4, 3], [5, 3], [6, 3], [7, 3]])).toEqual(one);
  });

  it('keeps smearing a plain square brush', () => {
    const solid = Array.from({ length: 5 }, () => '.RRRRRRRRRRRRRRR');
    expect(paint(undefined, [[3, 3], [13, 3]])).toEqual(rows(solid));
  });
});
