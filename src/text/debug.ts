// With ?debug: today's text layout, animation looks and SVG, for scripts/native/text-goldens.cjs (the native text code is held to them).
import type { TextShape } from '../core/format';
import { canvasMeasure, textBounds } from './draw';
import { cssFont, glyphLooks, layoutText, type Glyph } from './model';
import { textToSvg } from './exports';

if (typeof location !== 'undefined' && new URLSearchParams(location.search).has('debug')) {
  (window as unknown as { __framelingText: unknown }).__framelingText = {
    /** Loads the fonts a shape needs (every subset its letters use) and waits, so measuring is not done with a stand-in. */
    async load(shapes: TextShape[]) {
      for (const s of shapes) await document.fonts.load(cssFont(s, s.size), s.text);
      await document.fonts.ready;
    },
    /** The layout with real measuring, the width of every run it asked for (so the native logic can be run on the very same widths), the box on the stage and the SVG. */
    layout(s: TextShape) {
      const asked: [string, number][] = [];
      const l = layoutText(s, (t, f) => {
        const w = canvasMeasure(t, f);
        asked.push([t, w]);
        return w;
      });
      return { layout: l, asked, bounds: textBounds(s), svg: textToSvg(s), css: cssFont(s, s.size) };
    },
    /** Every glyph's look at a frame. */
    looks(s: TextShape, frames: number[]) {
      const l = layoutText(s, canvasMeasure);
      return frames.map((f) => ({ frame: f, looks: glyphLooks(s, l, f).map((x) => ({ ...x.look, cx: x.cx, cy: x.cy })) }));
    },
    /**
     * Today's Lottie, moving SVG and PDF (with a canvas, so text is written) of a saved `.frameling` file (base64), for the native
     * writers' text to be held to (scripts/native/text-goldens.cjs).
     */
    async exportsOf(fileBase64: string, pdfFrames: number[]) {
      const bin = atob(fileBase64);
      const bytes = new Uint8Array(bin.length);
      for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
      const [{ loadFile }, { loadShapeExports }, { lottieExport }, { animatedSvgExport }, { pdfFile }] = await Promise.all([
        import('../io/file'),
        import('../export/shapeExport'),
        import('../export/lottie'),
        import('../export/svg-anim'),
        import('../export/layered-run'),
      ]);
      await loadShapeExports();
      const doc = loadFile(bytes).doc;
      const lot = lottieExport(doc, { pictures: 'sharp' });
      const svg = animatedSvgExport(doc, {});
      const pdf = pdfFile(doc, pdfFrames, 1, false, false, () => undefined);
      let s = '';
      for (let i = 0; i < pdf.length; i += 0x8000) s += String.fromCharCode(...pdf.subarray(i, i + 0x8000));
      return { lottie: JSON.stringify(lot.data), lottieNotes: lot.notes, svg: svg.svg, svgNotes: svg.notes, pdf: btoa(s), pdfFrames };
    },
    /** The glyph list with the fields that matter, for a quick look. */
    glyphs(s: TextShape): Glyph[] {
      return layoutText(s, canvasMeasure).glyphs;
    },
    /** What a run measures. */
    measure(text: string, s: Pick<TextShape, 'font' | 'weight' | 'italic'>, size: number) {
      return canvasMeasure(text, cssFont(s, size));
    },
  };
}
