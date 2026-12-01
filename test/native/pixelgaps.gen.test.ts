// @vitest-environment jsdom
/**
 * Reference runs for the pixel gaps pass (`wip/native-pixel-gaps`), from today's TypeScript. The Rust side is held to what is written here:
 *
 *   brush-from-shapes.json.gz  `makeBrushFromSelection` on a drawing layer (`src/brushes/tips.ts`): what the brush is afterwards (its size, thinning and
 *   stamp tip) and what the toast says, or the plain words for why it could not.
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/pixelgaps):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/pixelgaps.gen.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { beforeEach, describe, it } from 'vitest';
import '../../src/brushes';
import '../../src/tools';
import { DEFAULT_BRUSH } from '../../src/core/doc';
import { _resetChoicesForTests } from '../../src/core/choices';
import type { Shape } from '../../src/core/format';
import { store } from '../../src/core/store';
import { DEFAULT_TOOL_SETTINGS, setToolSettings } from '../../src/tools/settings';
import { makeBrushFromSelection } from '../../src/brushes/tips';
import { toasts } from '../../src/ui/toast';
import { addShapes, box, vectorStore } from '../tools/helpers';

const run = process.env.NATIVE_GOLDENS === '1';
const OUT = join(__dirname, '..', '..', 'native', 'goldens', 'pixelgaps');

function writeGz(name: string, data: unknown): void {
  mkdirSync(OUT, { recursive: true });
  writeFileSync(join(OUT, name), gzipSync(Buffer.from(JSON.stringify(data)), { level: 9 }));
}

const J = <T>(v: T): T => JSON.parse(JSON.stringify(v)) as T;

beforeEach(() => {
  localStorage.clear();
  _resetChoicesForTests();
  setToolSettings({ ...DEFAULT_TOOL_SETTINGS });
  vectorStore();
  toasts.set(() => []);
});

describe('native pixel gaps goldens', () => {
  it.skipIf(!run)('a brush made from picked shapes', () => {
    const text = { id: 't', type: 'text', text: 'hi', x: 0, y: 0, font: 'sans-serif', size: 12, weight: 400, align: 'left', color: '#000000', opacity: 1, transform: { x: 0, y: 0, rotation: 0, scaleX: 1, scaleY: 1, skew: 0 } } as unknown as Shape;
    const cases: { shapes: Shape[]; selection: string[] }[] = [
      { shapes: [], selection: [] },
      { shapes: [box('a', 10, 10, 60, 30)], selection: [] },
      { shapes: [box('a', 10, 10, 60, 30), box('b', 200, 200, 10, 10)], selection: ['a'] },
      { shapes: [box('a', 10, 10, 60, 30), box('b', 200, 200, 10, 10)], selection: ['a', 'b'] },
      { shapes: [box('a', 10, 10, 2, 2)], selection: ['a'] },
      { shapes: [box('a', 0, 0, 400, 300)], selection: ['a'] },
      { shapes: [box('a', 10, 10, 40, 40), text], selection: ['a', 't'] },
      { shapes: [text], selection: ['t'] },
      { shapes: [box('a', 10, 10, 40, 40)], selection: ['nothing-here'] },
    ];
    const out = cases.map((c) => {
      vectorStore();
      toasts.set(() => []);
      if (c.shapes.length) addShapes(...c.shapes);
      store().setUi({ selection: c.selection, brush: { ...DEFAULT_BRUSH, size: 9, thinning: 0.6 } });
      const ok = makeBrushFromSelection();
      const t = toasts.get().at(-1);
      return { shapes: J(c.shapes), selection: c.selection, ok, brush: J(store().get().ui.brush), toast: t ? { message: t.message, kind: t.kind ?? null } : null };
    });
    writeGz('brush-from-shapes.json.gz', out);
  });
});
