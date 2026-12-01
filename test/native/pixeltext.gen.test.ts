/**
 * Goldens for the native pixel text engine (native/crates/fl-text/src/pixel.rs): today's `layoutPixelText` over words and styles,
 * with the caret, the selection and the click-to-letter answers read from it.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/pixeltext.gen.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { caretRect, indexAt, insideText, layoutPixelText, selectionRects, type PixelTextStyle } from '../../src/text/pixel/font';

const OUT = join(__dirname, '../../native/goldens/text');
const run = process.env.NATIVE_GOLDENS === '1';

const texts = ['', 'Hello', 'Hello, World!', 'HELLO world\nsecond line\n\nfourth', 'Café über naïve “quotes” — dash…', 'Straße æ ø đ ł € £ © ¿', 'a\r\nb\rc', '你好 Ω', 'iiii MMMM jgpqy [braces] {x} <>'];
const styles: Partial<PixelTextStyle>[] = [
  {},
  { font: 'tiny' },
  { scale: 3, bold: true },
  { spacing: 2, lineGap: 3, align: 'center' },
  { font: 'tiny', align: 'right', scale: 2, lineGap: -1 },
  { bold: true, align: 'center', spacing: 1 },
];

describe.skipIf(!run)('native pixel text goldens', () => {
  it('writes pixeltext.json', () => {
    const cases: unknown[] = [];
    for (const text of texts)
      for (const style of styles) {
        const full = { font: 'classic', scale: 1, bold: false, spacing: 0, lineGap: 0, align: 'left', ...style } as PixelTextStyle;
        const layout = layoutPixelText(text, full);
        const norm = text.replace(/\r\n?/g, '\n');
        const n = [...norm].length;
        const carets = Array.from({ length: n + 1 }, (_, i) => caretRect(layout, i));
        const sels = [[0, n], [Math.min(2, n), Math.min(7, n)], [n, 0]].map(([a, b]) => ({ a, b, rects: selectionRects(layout, a, b) }));
        const probes = [[-3, -2], [0, 0], [4, 3], [10, 12], [30, 5], [layout.box.w + 5, 2], [2, layout.box.h + 2], [1, layout.pitch * 2 + 1]].map(([x, y]) => ({ x, y, index: indexAt(layout, x, y), inside: insideText(layout, x, y, 1) }));
        cases.push({ text, style: full, layout, carets, sels, probes });
      }
    mkdirSync(OUT, { recursive: true });
    writeFileSync(join(OUT, 'pixeltext.json'), JSON.stringify({ about: "Today's pixel text layout (src/text/pixel/font.ts).", cases }) + '\n');
    expect(cases.length).toBe(texts.length * styles.length);
  });
});
