/**
 * Reference runs for the native (Rust) pixel workspace: the maths of today's `src/pixel/` and `src/canvas/pixels.ts`, the starter
 * pixel brushes, and the pixel tools run through the real store. The Rust side (native/crates/fl-pixel, and app/draw/pixel in fl-app)
 * is held to what is written here:
 *
 *   units.json.gz    plain function runs: lines, the clean line slopes, rectangles, ellipses, polygons and outlines (`raster.ts`,
 *                    `thick.ts`), brush footprints, pixel perfect, mirror points, dither patterns, spray cells, palette sums, inks.
 *   starters.json    every pixel brush starter (`pixelStarters.ts`): id, name, group and the brush as saved.
 *   scenes.json.gz   the pixel tools through the real store (pencil, eraser, shade, dither, spray, line, rectangle, ellipse, fill,
 *                    the pixel selection): each scene's document, its actions and, after each, the pixels and the undo lists.
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/pixel):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/pixel.gen.test.ts
 */
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest';
import { PIXEL_GROUPS, PIXEL_STARTERS } from '../../src/brushes/pixelStarters';
import { DEFAULT_DAB } from '../../src/dab/maths';
import { STARTER_PALETTES } from '../../src/pixel/builtin';
import { bresenham, brushSpans, pixelLine, pixelPerfect, pixelSizeThroughCamera, type PxPt } from '../../src/canvas/pixels';
import { coveredCells, dragBox, edgeRing, plotEllipse, plotLine, plotPolygon, plotRect, plotRectInside, snapCleanLine } from '../../src/pixel/raster';
import { brushReach, clampOutline, insetBox, outlineThickness, plotCornerStroke, plotThickEllipse, plotThickLine, plotThickPolygon, plotThickRect } from '../../src/pixel/thick';
import { DITHER_PATTERNS, GRADIENT_DITHERS, ditherOn, gradientThreshold } from '../../src/pixel/dither';
import { SPRAY_DENSITY, seeded, sprayCells } from '../../src/pixel/spray';
import { colorDistance, exactIndex, insertColor, luma, makeRamp, moveColor, nearestIndex, paletteAlpha, paletteRgb, rampOf, ramps, reduceToPalette, removeColor, shadeStep, toggleRampStart } from '../../src/pixel/palette';
import { ditherInk, lockedInk, makeMirror, mirrorPoints, shadeInk, snapToPalette, solidInk, type Ink } from '../../src/pixel/ink';
import { clearPixels, clipToMask, combineMasks, extractPixels, invertMask, maskBounds, maskCount, maskEdges, overlayPixels, polygonMask, rectMask, shiftMask, wandMask, type Mask, type SelectOp } from '../../src/select/mask';
import { applyInSelection } from '../../src/select/ops';
import { flipH, flipV } from '../../src/pixel/transform';
import { parseGpl, parseHexList, parseJascPal, parsePaletteFile, sortForRamps, toGpl, toHexList, toJascPal } from '../../src/pixel/palette-io';
import type { Doc, DocPalette, PixelDrawing } from '../../src/core/format';
import { newDoc, setUidSource } from '../../src/core/doc';
import { setChoice, setChoiceAsker } from '../../src/core/choices';
import type { Tool, ToolContext, ToolPointer } from '../../src/core/registry';
import { resetStore, setHistorySteps, store } from '../../src/core/store';
import { resetPen } from '../../src/tablet/settings';
import { pencilTool } from '../../src/tools/pencil';
import { eraserTool } from '../../src/tools/eraser';
import { ellipseTool, lineTool, rectTool } from '../../src/tools/shapes';
import { fillTool } from '../../src/tools/fill';
import { setFillOptions } from '../../src/tools/fill-options';
import { forgetLastPixelEnd } from '../../src/tools/pixelStroke';
import { resetToolSettings, setToolSettings } from '../../src/tools/settings';
import { ditherTool, shadeTool, sprayTool } from '../../src/pixel/tools';
import { DEFAULT_PIXEL_SETTINGS, setPixelSettings } from '../../src/pixel/settings';
import { setViewSettings } from '../../src/canvas/viewSettings';
import { clearToasts, toasts } from '../../src/ui/toast';
import { gridPixels } from '../../src/core/pixelBounds';
import { pixelGrid } from '../../src/core/doc';
import '../../src/pixel';
import { pixelSelectTools } from '../../src/select/pixel-tool';
import { isFloating, pixelSelection, resetPixelSelection } from '../../src/select/pixel-state';
import { getCommand } from '../../src/core/registry';
import '../../src/tools/edit-commands';
import '../../src/select/commands';

const run = process.env.NATIVE_GOLDENS === '1';
const OUT = join(__dirname, '../../native/goldens/pixel');

function writeGz(name: string, data: unknown): void {
  writeFileSync(join(OUT, name), gzipSync(Buffer.from(JSON.stringify(data)), { level: 9 }));
}

/** The pixel and its mirror images as a flat list. */
function mirrorPointsOf(mode: 'off' | 'h' | 'v' | 'both', w: number, h: number, ax: number | null, ay: number | null, x: number, y: number): number[] {
  const out = new Int32Array(8);
  const n = mirrorPoints(makeMirror(mode, w, h, ax, ay), x, y, out);
  return [...out.slice(0, n * 2)];
}

const flat = (pts: { x: number; y: number }[]) => pts.flatMap((p) => [p.x, p.y]);
const record = (f: (plot: (x: number, y: number) => void) => void): number[] => {
  const out: number[] = [];
  f((x, y) => void out.push(x, y));
  return out;
};

function units() {
  const lines = [
    [0, 0, 0, 0], [0, 0, 7, 0], [0, 0, 0, -6], [2, 3, 9, 5], [9, 5, 2, 3], [-3, 4, 5, -2], [0, 0, 13, 4], [1, 1, 4, 11], [5, 5, 5, 9], [0, 0, 6, 6], [10, 2, -4, 2],
  ];
  const clean: unknown[] = [];
  for (const [ax, ay] of [[0, 0], [5, 5]])
    for (let bx = -14; bx <= 14; bx += 3) for (let by = -14; by <= 14; by += 5) clean.push({ a: [ax, ay], b: [ax + bx, ay + by], out: flat([snapCleanLine({ x: ax, y: ay }, { x: ax + bx, y: ay + by })]) });
  const boxes = [[0, 0, 0, 0], [0, 0, 5, 3], [4, 4, 1, 1], [2, 2, 2, 7], [0, 0, 8, 8], [-2, 1, 3, 4]];
  const ellipses = [[0, 0, 0, 0], [0, 0, 4, 4], [0, 0, 5, 3], [1, 1, 12, 8], [3, 3, 3, 9], [0, 0, 9, 9], [10, 2, 2, 10], [0, 0, 1, 1], [0, 0, 20, 6], [2, 0, 3, 14], [-3, -3, 4, 4], [0, 0, 6, 7]];
  const polys = [
    { pts: [{ x: 1, y: 1 }, { x: 8.4, y: 1.2 }, { x: 5, y: 9 }], closed: true },
    { pts: [{ x: 0.5, y: 0.5 }, { x: 6.5, y: 0.5 }, { x: 6.5, y: 6.5 }, { x: 0.5, y: 6.5 }], closed: true },
    { pts: [{ x: 5, y: 0 }, { x: 6.2, y: 3.8 }, { x: 10, y: 3.8 }, { x: 7, y: 6 }, { x: 8, y: 10 }, { x: 5, y: 7.6 }, { x: 2, y: 10 }, { x: 3, y: 6 }, { x: 0, y: 3.8 }, { x: 3.8, y: 3.8 }], closed: true },
    { pts: [{ x: 1, y: 1 }, { x: 4.5, y: 6 }, { x: 9, y: 2 }], closed: false },
    { pts: [{ x: 2.2, y: 3.1 }], closed: false },
    { pts: [{ x: 0, y: 0 }, { x: 10, y: 0 }, { x: 0, y: 10 }, { x: 10, y: 10 }], closed: true },
  ];
  const thick = [undefined, { size: 1, shape: 'square' }, { size: 2, shape: 'square' }, { size: 3, shape: 'round' }, { size: 4, shape: 'round' }, { size: 5, shape: 'square' }] as const;
  const walks = [0, 1, 2, 3].map((s) => {
    const r = seeded(s + 5);
    const pts: PxPt[] = [{ x: 4, y: 4 }];
    for (let i = 0; i < 40; i++) {
      const p = pts[pts.length - 1];
      pts.push({ x: p.x + Math.floor(r() * 3) - 1, y: p.y + Math.floor(r() * 3) - 1 });
    }
    return pts;
  });
  const dsize = 10;
  const spray = [[0, 0, 3, SPRAY_DENSITY, 1], [5, 5, 4, 0.5, 7], [2, 9, 0.2, 1, 3], [0, 0, 6, 0.12, 99]].map(([cx, cy, r, d, seed]) => ({ in: [cx, cy, r, d, seed], out: flat(sprayCells(cx, cy, r, d, seeded(seed))) }));
  const pal: DocPalette = { name: 'T', colors: ['#000000', '#444444', '#888888', '#cccccc', '#ff0000', '#aa0000', '#550000'], ramps: [4] };
  const palA: DocPalette = { name: 'A', colors: ['#10101080', '#ffeedd', '#336699', '#99ccff', '#ff990040'], ramps: [2] };
  const rgb = paletteRgb(pal.colors);
  const samples: [number, number, number][] = [[0, 0, 0], [10, 10, 10], [70, 70, 70], [140, 140, 140], [200, 200, 200], [255, 0, 0], [180, 10, 10], [90, 5, 5], [250, 250, 250], [12, 200, 90], [128, 128, 129], [255, 255, 255]];
  const px: [number, number, number, number][] = [[0, 0, 0, 0], [0, 0, 0, 255], [68, 68, 68, 255], [136, 136, 136, 255], [204, 204, 204, 255], [255, 0, 0, 255], [170, 0, 0, 128], [1, 2, 3, 255], [85, 0, 0, 255], [17, 34, 51, 0]];
  const inkRun = (ink: Ink, w: number) => {
    const out: (number[] | null)[] = [];
    for (let i = 0; i < px.length; i++) {
      const base = new Uint8ClampedArray(px[i]);
      const o = new Uint8Array(4);
      const x = (i * 3) % w;
      const y = i % 4 === 0 ? -i : i;
      out.push(ink.color(x, y, base, 0, o) ? [o[0], o[1], o[2], o[3]] : null);
    }
    return out;
  };
  const inks = [
    { name: 'solid', out: inkRun(solidInk([200, 30, 40, 255]), 8) },
    { name: 'shade-light', out: inkRun(shadeInk(pal, true), 8) },
    { name: 'shade-dark', out: inkRun(shadeInk(pal, false), 8) },
    ...DITHER_PATTERNS.map((p) => ({ name: `dither-${p.id}`, out: inkRun(ditherInk(p.id, [10, 20, 30, 255], [250, 240, 230, 255]), 11) })),
    { name: 'dither-nofill', out: inkRun(ditherInk('checker', [10, 20, 30, 255], null), 11) },
    { name: 'locked-solid', out: inkRun(lockedInk(solidInk([200, 30, 40, 255]), pal), 8) },
    { name: 'locked-clear', out: inkRun(lockedInk(solidInk([0, 0, 0, 0]), pal), 8) },
    { name: 'locked-alpha', out: inkRun(lockedInk(solidInk([30, 60, 200, 255]), palA), 8) },
  ];
  const reduce = (() => {
    const src = new Uint8ClampedArray([10, 10, 10, 255, 250, 20, 20, 100, 200, 200, 200, 127, 128, 128, 128, 128, 1, 1, 1, 0, 90, 4, 4, 255]);
    const a = reduceToPalette(src, rgb);
    const b = reduceToPalette(src, paletteRgb(palA.colors), paletteAlpha(palA.colors));
    return { src: [...src], a: { pixels: [...a.pixels], changed: a.changed }, b: { pixels: [...b.pixels], changed: b.changed } };
  })();
  return {
    bresenham: lines.map(([a, b, c, d]) => ({ in: [a, b, c, d], out: flat(bresenham(a, b, c, d)) })),
    pixelLine: lines.map(([a, b, c, d]) => ({ in: [a, b, c, d], out: flat(pixelLine(a, b, c, d, true)) })),
    plotLine: lines.map(([a, b, c, d]) => ({ in: [a, b, c, d], out: record((p) => plotLine(a, b, c, d, p)) })),
    cleanLine: clean,
    rect: boxes.flatMap(([a, b, c, d]) => [true, false].map((f) => ({ in: [a, b, c, d, f], out: record((p) => plotRect(a, b, c, d, f, p)) }))),
    rectInside: boxes.map(([a, b, c, d]) => ({ in: [a, b, c, d], out: record((p) => plotRectInside(a, b, c, d, p)) })),
    ellipse: ellipses.map(([a, b, c, d]) => {
      const edge: number[] = [];
      const fill: number[] = [];
      plotEllipse(a, b, c, d, (x, y) => void edge.push(x, y), (x, y) => void fill.push(x, y));
      return { in: [a, b, c, d], edge, fill };
    }),
    dragBox: [[0, 0, 5, 3], [4, 4, 1, 7], [2, 2, 2, 2], [6, 1, 0, 0]].flatMap(([a, b, c, d]) =>
      [[false, false], [true, false], [false, true], [true, true]].map(([s, al]) => ({ in: [a, b, c, d, s, al], out: dragBox({ x: a, y: b }, { x: c, y: d }, s, al).flatMap((p) => [p.x, p.y]) })),
    ),
    polygon: polys.map((p) => {
      const edge: number[] = [];
      const fill: number[] = [];
      plotPolygon(p.pts, p.closed, (x, y) => void edge.push(x, y), (x, y) => void fill.push(x, y));
      return { pts: flat(p.pts), closed: p.closed, edge, fill, covered: p.closed ? flat(coveredCells(p.pts)) : [] };
    }),
    edgeRing: polys.filter((p) => p.closed).flatMap((p) => [1, 2, 3].map((d) => ({ pts: flat(p.pts), depth: d, out: flat(edgeRing(coveredCells(p.pts), d)) }))),
    thickLine: lines.flatMap(([a, b, c, d]) => thick.map((t) => ({ in: [a, b, c, d], t: t ?? null, out: record((p) => plotThickLine(a, b, c, d, t, p)) }))),
    thickRect: boxes.flatMap(([a, b, c, d]) =>
      thick.map((t) => {
        const edge: number[] = [];
        const fill: number[] = [];
        plotThickRect(a, b, c, d, t, (x, y) => void edge.push(x, y), (x, y) => void fill.push(x, y));
        return { in: [a, b, c, d], t: t ?? null, edge, fill };
      }),
    ),
    thickEllipse: ellipses.slice(0, 9).flatMap(([a, b, c, d]) =>
      thick.map((t) => {
        const edge: number[] = [];
        const fill: number[] = [];
        plotThickEllipse(a, b, c, d, t, (x, y) => void edge.push(x, y), (x, y) => void fill.push(x, y));
        return { in: [a, b, c, d], t: t ?? null, edge, fill };
      }),
    ),
    thickPolygon: polys.flatMap((p) =>
      thick.map((t) => {
        const edge: number[] = [];
        const fill: number[] = [];
        plotThickPolygon(p.pts, p.closed, t, (x, y) => void edge.push(x, y), p.closed ? (x, y) => void fill.push(x, y) : undefined);
        return { pts: flat(p.pts), closed: p.closed, t: t ?? null, edge, fill };
      }),
    ),
    cornerStroke: polys.flatMap((p) => [1, 2, 3, 6].map((n) => ({ pts: flat(p.pts), closed: p.closed, size: n, out: record((pl) => plotCornerStroke(p.pts, p.closed, n, pl)) }))),
    insetBox: [[0, 0, 9, 9, 3], [0, 0, 3, 3, 4], [5, 5, 1, 2, 2], [0, 0, 0, 0, 1]].map(([a, b, c, d, s]) => ({ in: [a, b, c, d, s], out: insetBox(a, b, c, d, s) })),
    reach: [1, 2, 3, 4, 7, 8].map((s) => ({ size: s, out: brushReach(s) })),
    clampOutline: [0, 1, 2.6, 16, 40, NaN, 'x'].map((v) => ({ in: typeof v === 'number' && Number.isNaN(v) ? 'nan' : v, out: clampOutline(v) })),
    outlineThickness: [[true, 1], [true, 3], [false, 3], [true, 2.4]].map(([on, s]) => ({ in: [on, s], out: outlineThickness(on as boolean, s as number, 'round') ?? null })),
    brushSpans: [1, 2, 3, 4, 5, 6, 7, 8, 9, 12, 15, 16, 31, 64].flatMap((n) => (['square', 'round'] as const).map((shape) => ({ size: n, shape, out: brushSpans(n, shape).flatMap((s) => [s.y, s.x0, s.x1]) }))),
    throughCamera: [[1, 1], [4, 0.5], [4, 2], [8, 0.5], [3, 1.5], [1, 3], [5, 0.3], [2.5, 1], [4, 0], [7, -1]].map(([s, f]) => ({ in: [s, f], out: pixelSizeThroughCamera(s, f) })),
    pixelPerfect: walks.map((w) => ({ in: flat(w), out: flat(pixelPerfect(w)) })),
    mirror: ['off', 'h', 'v', 'both'].flatMap((mode) =>
      [[16, 16, null, null], [15, 9, 4, 3.5], [8, 8, 3.5, 2]].flatMap(([w, h, ax, ay]) =>
        [[0, 0], [3, 5], [7, 7], [8, 8], [2, 12]].map(([x, y]) => ({ mode, w, h, ax, ay, at: [x, y], out: mirrorPointsOf(mode as 'off', w as number, h as number, ax as number | null, ay as number | null, x, y) })),
      ),
    ),
    ditherOn: DITHER_PATTERNS.map((p) => ({ id: p.id, rows: Array.from({ length: 13 }, (_, j) => Array.from({ length: 17 }, (_, i) => (ditherOn(p.id, i - 4, j - 4) ? 1 : 0)).join('')) })),
    gradientThreshold: GRADIENT_DITHERS.map((g) => ({ id: g.id, out: Array.from({ length: 12 * 12 }, (_, k) => gradientThreshold(g.id, (k % 12) - 3, Math.floor(k / 12) - 3)) })),
    spray,
    palette: {
      pal,
      palA,
      rgb: [...rgb],
      alpha: [...paletteAlpha(palA.colors)],
      distance: samples.map(([r, g, b]) => ({ in: [r, g, b], d: colorDistance(r, g, b, 90, 40, 200), near: nearestIndex(rgb, r, g, b), exact: exactIndex(rgb, r, g, b) })),
      rampOf: [0, 1, 3, 4, 6].map((i) => ({ i, out: rampOf(pal, i) })),
      ramps: ramps(pal),
      shade: [0, 1, 2, 3, 4, 5, 6].flatMap((i) => [true, false].map((l) => ({ i, lighter: l, out: shadeStep(pal, rgb, i, l) }))),
      luma: [[0, 0, 0], [255, 255, 255], [12, 200, 90]].map(([r, g, b]) => ({ in: [r, g, b], out: luma(r, g, b) })),
      reduce,
      snap: [[200, 30, 40, 255], [0, 0, 0, 0], [40, 40, 40, 255], [250, 250, 250, 20]].map((c) => ({ in: c, out: snapToPalette(c as [number, number, number, number], pal), outA: snapToPalette(c as [number, number, number, number], palA) })),
      insert: [[pal, '#123456', 1], [pal, '#123456', -1], [pal, '#123456', 3], [pal, '#123456', 99], [{ ...pal, names: ['a', 'b', 'c', 'd', 'e', 'f', 'g'], rampNames: { 4: 'Reds' } }, '#abcdef', 2]].map(([p, c, at]) => ({ p, c, at, out: insertColor(p as DocPalette, c as string, at as number) })),
      remove: [[pal, 0], [pal, 3], [pal, 4], [pal, 9], [{ ...pal, names: ['a', 'b', 'c', 'd', 'e', 'f', 'g'], rampNames: { 4: 'Reds' } }, 2]].map(([p, i]) => ({ p, i, out: removeColor(p as DocPalette, i as number) })),
      move: [[pal, 0, 3], [pal, 5, 1], [pal, 2, 2], [pal, 6, 99], [{ ...pal, names: ['a', 'b', 'c', 'd', 'e', 'f'] }, 1, 4]].map(([p, f, t]) => ({ p, from: f, to: t, out: moveColor(p as DocPalette, f as number, t as number) })),
      toggle: [[pal, 0], [pal, 4], [pal, 2], [{ ...pal, rampNames: { 4: 'Reds' } }, 4], [pal, 7]].map(([p, i]) => ({ p, i, out: toggleRampStart(p as DocPalette, i as number) })),
      makeRamp: [['#d64034', 5], ['#336699', 3], ['#ffffff', 1], ['#000000', 7], ['zzz', 4]].map(([c, n]) => ({ c, n, out: makeRamp(c as string, n as number) })),
    },
    inks,
    paletteFiles: paletteFiles(),
    masks: masks(),
  };
}

/** Reading and writing palette files: text in, the palette (or the words of what went wrong) out. */
function paletteFiles() {
  const gpl = 'GIMP Palette\nName: Sunset\nColumns: 4\n#\n255 100   0\tOrange\n 20  30  40 dark\n300 0 5 over\n# a comment\n\n0 0 0\n';
  const hex = '#FF0000\n00ff00\n  0000ffaa  \nnot a colour\n123\nABCDEF\n';
  const pal = 'JASC-PAL\r\n0100\r\n3\r\n255 0 0\r\n0 255 0\r\n0 0 255\r\n9 9 9\r\n';
  const run = (f: () => DocPalette) => {
    try {
      return { ok: f() };
    } catch (e) {
      return { error: (e as Error).message };
    }
  };
  const texts: [string, string][] = [['sunset.gpl', gpl], ['list.hex', hex], ['tiny.txt', hex], ['fire.pal', pal], ['mystery', gpl], ['mystery', pal], ['mystery', hex], ['bad.gpl', 'nope'], ['bad.pal', 'JASC'], ['empty.hex', 'zzz'], ['dir/sub/My Palette.gpl', gpl]];
  const p: DocPalette = { name: 'Out', colors: ['#ff6400', '#141e28', '#000000', '#abcdef'] };
  const many: DocPalette = { name: 'Many', colors: Array.from({ length: 300 }, (_, i) => '#' + (i * 3000).toString(16).padStart(6, '0').slice(-6)) };
  return {
    parse: texts.map(([name, text]) => ({ name, text, out: run(() => parsePaletteFile(name, text)) })),
    gpl: run(() => parseGpl('GIMP Palette\n1 2 3', 'F')),
    hexList: run(() => parseHexList('ff00ff', 'H')),
    jasc: run(() => parseJascPal('JASC-PAL\n0100\n2\n1 2 3\n4 5 6', 'J')),
    many: run(() => parseHexList(many.colors.map((c) => c.slice(1)).join('\n'), 'M')).ok?.colors.length,
    write: { p, gpl: toGpl(p), hex: toHexList(p), pal: toJascPal(p), gplOne: toGpl({ name: 'One', colors: ['#010203'] }) },
    sort: [[0xff0000, 0x00ff00, 0x0000ff, 0x808080, 0x101010, 0xf0f0f0, 0xffff00, 0x330000, 0xff8800, 0x8800ff]].map((k) => ({ in: k, out: sortForRamps(k) })),
  };
}

// ---------------------------------------------------------------------------------------------------------------------
// The tool scenes

type Ptr = ToolPointer;
const mouse = (x: number, y: number, extra: Partial<Ptr> = {}): Ptr => ({ x, y, pressure: 0.5, hasPressure: false, shift: false, alt: false, mod: false, button: 0, pointerType: 'mouse', time: 0, ...extra });
const path = (pts: [number, number][], extra: Partial<Ptr> = {}): Ptr[] => pts.map(([x, y], i) => mouse(x, y, { time: i * 8, ...extra }));
const drag = (a: [number, number], b: [number, number], extra: Partial<Ptr> = {}, n = 5): Ptr[] =>
  Array.from({ length: n }, (_, i) => mouse(a[0] + ((b[0] - a[0]) * i) / (n - 1), a[1] + ((b[1] - a[1]) * i) / (n - 1), { time: i * 8, ...extra }));
const click = (x: number, y: number, extra: Partial<Ptr> = {}): Ptr[] => [mouse(x, y, extra), mouse(x, y, { time: 4, ...extra })];

type Action =
  | { do: 'stroke'; tool: string; ptrs: Ptr[] }
  | { do: 'cancel'; tool: string; ptrs: Ptr[] }
  | { do: 'ui'; patch: Record<string, unknown> }
  | { do: 'pixelSettings'; patch: Record<string, unknown> }
  | { do: 'toolSettings'; patch: Record<string, unknown> }
  | { do: 'fillOptions'; patch: Record<string, unknown> }
  | { do: 'choice'; id: string; value: string | null }
  | { do: 'cmd'; id: string }
  | { do: 'undo' }
  | { do: 'redo' };

interface Scene {
  name: string;
  doc: Doc;
  actions: Action[];
}

const PAL: DocPalette = { name: 'Test', colors: ['#000000', '#444444', '#888888', '#cccccc', '#ff0000', '#aa0000', '#550000'], ramps: [4] };

/** A pixel document: `grid` art pixels each way at `ps` document pixels each; optionally locked to a palette. */
function pixDoc(grid: number, ps: number, opts: { lock?: boolean; palette?: DocPalette; length?: number } = {}): Doc {
  const d = newDoc({ width: grid * ps, height: grid * ps, pixel: { pixelSize: ps } });
  if (opts.length) d.length = opts.length;
  if (opts.palette) d.palette = opts.palette;
  if (opts.lock) for (const l of d.layers) if (l.kind === 'pixel') l.paletteLock = true;
  return JSON.parse(JSON.stringify(d));
}

const stroke = (tool: string, ptrs: Ptr[]): Action => ({ do: 'stroke', tool, ptrs });
const px = (x: number, y: number, ps = 1) => [x * ps + ps / 2, y * ps + ps / 2] as [number, number];
const cells = (pts: [number, number][], ps = 1, extra: Partial<Ptr> = {}) => path(pts.map(([x, y]) => px(x, y, ps)), extra);

function toolScenes(add: (name: string, doc: Doc, actions: Action[]) => void): void {
  const ui = (patch: Record<string, unknown>): Action => ({ do: 'ui', patch });
  const set = (patch: Record<string, unknown>): Action => ({ do: 'pixelSettings', patch });
  const ts = (patch: Record<string, unknown>): Action => ({ do: 'toolSettings', patch });
  const red = ui({ color: '#d64034' });
  const g = (n = 32, ps = 1, o: Parameters<typeof pixDoc>[2] = {}) => pixDoc(n, ps, o);

  // The pixel pencil.
  add('pencil-freehand', g(), [red, stroke('pencil', cells([[2, 2], [3, 2], [4, 3], [5, 3], [6, 4], [7, 4], [8, 5]])), stroke('pencil', cells([[2, 8], [3, 8], [3, 9], [4, 9], [4, 10], [5, 10]])), { do: 'undo' }, { do: 'redo' }]);
  add('pencil-no-perfect', g(), [red, ts({ pixelPerfect: false }), stroke('pencil', cells([[2, 8], [3, 8], [3, 9], [4, 9], [4, 10], [5, 10], [5, 11]])), stroke('pencil', cells([[10, 4], [10, 4]]))]);
  add('pencil-zoomed-cells', g(16, 8), [red, stroke('pencil', path([[10, 10], [30, 12], [50, 40], [90, 44], [110, 100]])), stroke('pencil', click(60, 60))]);
  add('pencil-sizes', g(), [red, ts({ pixelBrushSize: 3, pixelBrushShape: 'round' }), stroke('pencil', cells([[6, 6], [12, 6], [16, 10]])), ts({ pixelBrushSize: 4, pixelBrushShape: 'square' }), stroke('pencil', cells([[6, 20], [20, 22]])), ts({ pixelBrushSize: 9, pixelBrushShape: 'round' }), stroke('pencil', click(24, 8))]);
  add('pencil-shift-line', g(), [red, stroke('pencil', cells([[3, 3], [4, 3]])), stroke('pencil', path([px(20, 12)].map(([x, y]) => [x, y] as [number, number]), { shift: true }).concat(path([px(20, 12)], { shift: true, time: 8 } as Partial<Ptr>))), stroke('pencil', [mouse(5, 25, { shift: true }), mouse(26, 28, { shift: true, time: 8 })])]);
  add('pencil-alpha', g(), [ui({ color: '#d6403480' }), stroke('pencil', cells([[2, 2], [8, 2]])), ui({ color: '#33aa5540' }), stroke('pencil', cells([[5, 2], [5, 6]]))]);
  add('pencil-palette-lock', g(32, 1, { lock: true, palette: PAL }), [ui({ color: '#e03030' }), stroke('pencil', cells([[2, 2], [10, 2]])), ui({ color: '#90a0b0' }), stroke('pencil', cells([[2, 5], [10, 5]])), ui({ color: '#1010ff55' }), stroke('pencil', cells([[2, 8], [10, 8]]))]);
  add('pencil-mirror', g(), [red, set({ symmetry: 'h' }), stroke('pencil', cells([[4, 4], [8, 6], [10, 12]])), set({ symmetry: 'both', axisX: 14, axisY: 20 }), stroke('pencil', cells([[6, 16], [9, 18]])), set({ symmetry: 'v', axisX: null, axisY: null }), stroke('pencil', cells([[20, 2], [22, 4]]))]);
  add('pencil-cancel', g(), [red, stroke('pencil', cells([[2, 2], [6, 6]])), { do: 'cancel', tool: 'pencil', ptrs: cells([[8, 8], [12, 12]]) }, { do: 'undo' }]);
  add('pencil-held-frame', g(32, 1, { length: 12 }), [red, stroke('pencil', cells([[2, 2], [8, 8]])), ui({ frame: 5 }), { do: 'choice', id: 'draw.heldFrame', value: 'new' }, stroke('pencil', cells([[10, 2], [14, 8]])), ui({ frame: 0 }), stroke('pencil', cells([[2, 12], [6, 12]]))]);

  // The eraser.
  const slab = (): Action[] => [red, ts({ pixelBrushSize: 1 }), set({ shapeFilled: true }), ui({ fillColor: '#d64034' }), stroke('rect', drag(px(4, 4), px(20, 16)))];
  add('eraser-pixels', g(), [...slab(), ts({ eraserPixelSize: 3, pixelBrushShape: 'square' }), stroke('eraser', cells([[3, 8], [12, 8], [22, 10]])), ts({ eraserPixelSize: 5, pixelBrushShape: 'round' }), stroke('eraser', click(10, 14)), { do: 'undo' }, { do: 'undo' }, { do: 'redo' }]);
  add('eraser-shift-line', g(), [...slab(), ts({ eraserPixelSize: 2 }), stroke('eraser', cells([[5, 5], [5, 5]])), stroke('eraser', [mouse(18.5, 14.5, { shift: true }), mouse(18.5, 14.5, { shift: true, time: 8 })])]);
  add('eraser-nothing', g(), [stroke('eraser', cells([[3, 3], [8, 8]])), { do: 'undo' }]);

  // Shade, dither and spray.
  const ramp = g(32, 1, { palette: PAL });
  add('shade', ramp, [ui({ color: '#444444' }), stroke('pencil', cells([[2, 2], [8, 2]])), ui({ color: '#ff0000' }), stroke('pencil', cells([[2, 4], [8, 4]])), ui({ color: '#123456' }), stroke('pencil', cells([[2, 6], [8, 6]])), set({ shadeLighter: true }), ts({ pixelBrushSize: 1 }), stroke('shade', cells([[1, 2], [10, 2]])), stroke('shade', cells([[1, 2], [10, 2]])), stroke('shade', cells([[1, 4], [10, 6]])), set({ shadeLighter: false }), stroke('shade', cells([[1, 2], [10, 2]]))]);
  add('shade-needs-palette', g(32, 1, { palette: { name: 'One', colors: ['#112233'] } }), [stroke('shade', cells([[2, 2], [4, 2]]))]);
  add('dither', g(), [ui({ color: '#102030', fillColor: '#f0e0d0' }), ...(['checker', 'light', 'heavy', 'bayer', 'lines', 'columns', 'grid'] as const).flatMap((p, i): Action[] => [set({ ditherPattern: p, ditherSize: 3 + (i % 3) }), stroke('dither', click(3 + (i % 4) * 7, 3 + Math.floor(i / 4) * 8))]), ui({ fillColor: null }), set({ ditherPattern: 'checker', ditherSize: 6 }), stroke('dither', cells([[4, 20], [20, 24]]))]);
  add('spray', g(), [red, set({ spraySize: 10 }), stroke('spray', cells([[8, 8], [20, 12], [24, 24]])), set({ spraySize: 3 }), stroke('spray', click(4, 26))]);

  // Lines and shapes.
  add('line', g(), [red, stroke('line', drag(px(2, 3), px(25, 10))), stroke('line', drag(px(3, 28), px(28, 14), { shift: true })), stroke('line', drag(px(16, 16), px(20, 25), { alt: true })), stroke('line', drag(px(2, 2), px(2, 2)))]);
  add('rect', g(), [ui({ color: '#102030', fillColor: '#ffc94a', strokeOn: true }), stroke('rect', drag(px(2, 2), px(12, 9))), stroke('rect', drag(px(20, 3), px(14, 12), { shift: true })), stroke('rect', drag(px(10, 20), px(14, 16), { alt: true })), ui({ fillColor: null }), stroke('rect', drag(px(2, 14), px(8, 28))), ui({ fillColor: '#ffc94a', strokeOn: false }), stroke('rect', drag(px(20, 20), px(28, 28))), ui({ fillColor: null, strokeOn: false }), stroke('rect', drag(px(1, 1), px(4, 4)))]);
  add('ellipse', g(), [ui({ color: '#102030', fillColor: '#ffc94a', strokeOn: true }), stroke('ellipse', drag(px(2, 2), px(14, 12))), stroke('ellipse', drag(px(18, 3), px(30, 10), { shift: true })), stroke('ellipse', drag(px(16, 22), px(20, 20), { alt: true })), ui({ fillColor: null }), stroke('ellipse', drag(px(2, 16), px(12, 30)))]);
  add('shapes-zoomed', g(16, 4), [ui({ color: '#102030', fillColor: '#ffc94a', strokeOn: true }), stroke('rect', drag([6, 6], [34, 22])), stroke('ellipse', drag([8, 30], [58, 60])), stroke('line', drag([40, 4], [60, 30]))]);
  add('shapes-mirror', g(), [ui({ color: '#102030', fillColor: '#ffc94a', strokeOn: true }), set({ symmetry: 'h' }), stroke('rect', drag(px(3, 3), px(9, 8))), set({ symmetry: 'both' }), stroke('line', drag(px(4, 12), px(10, 14)))]);
  add('shapes-palette-lock', g(32, 1, { lock: true, palette: PAL }), [ui({ color: '#e03030', fillColor: '#90a0b0', strokeOn: true }), stroke('rect', drag(px(2, 2), px(14, 10))), stroke('ellipse', drag(px(16, 12), px(28, 28)))]);

  // Selecting pixels, moving them, flipping them, painting inside a selection.
  const solid = (): Action[] => [ui({ color: '#102030', fillColor: '#ffc94a', strokeOn: true }), stroke('rect', drag(px(4, 4), px(16, 12))), ui({ fillColor: null }), stroke('rect', drag(px(20, 6), px(27, 20)))];
  const cmd = (id: string): Action => ({ do: 'cmd', id });
  add('select-box-move', g(), [...solid(), stroke('pixel-select', drag(px(2, 2), px(10, 9))), stroke('pixel-select', drag(px(5, 5), px(9, 7))), stroke('pixel-select', drag(px(5, 5), px(5, 5))), cmd('select.none'), { do: 'undo' }, { do: 'redo' }]);
  add('select-move-copy', g(), [...solid(), stroke('pixel-select', drag(px(2, 2), px(10, 9))), stroke('pixel-select', drag(px(4, 4), px(8, 8), { alt: true })), cmd('select.none'), { do: 'undo' }]);
  add('select-ops', g(), [...solid(), stroke('pixel-select', drag(px(2, 2), px(10, 9))), stroke('pixel-select', drag(px(8, 6), px(14, 14), { shift: true })), stroke('pixel-select', drag(px(6, 6), px(12, 10), { alt: true })), cmd('select.invert'), cmd('select.all'), cmd('select.none')]);
  add('select-wand', g(), [...solid(), stroke('pixel-select-wand', click(10, 8)), stroke('pixel-select-wand', click(21, 10, { shift: true })), cmd('select.invert'), stroke('pixel-select-wand', click(1, 1))]);
  add('select-lasso', g(), [...solid(), stroke('pixel-select-lasso', path([px(3, 3), px(12, 4), px(14, 12), px(5, 13), px(3, 6)])), stroke('pixel-select-lasso', drag(px(18, 3), px(18, 3)))]);
  add('select-polygon', g(), [...solid(), { do: 'stroke', tool: 'pixel-select-polygon', ptrs: click(...px(3, 3)) }, { do: 'stroke', tool: 'pixel-select-polygon', ptrs: click(...px(14, 4)) }, { do: 'stroke', tool: 'pixel-select-polygon', ptrs: click(...px(10, 14)) }, { do: 'stroke', tool: 'pixel-select-polygon', ptrs: click(...px(3, 3)) }]);
  add('select-nudge-flip', g(), [...solid(), stroke('pixel-select', drag(px(3, 3), px(17, 13))), cmd('select.nudgeRight'), cmd('select.nudgeRight'), cmd('select.nudgeDown'), cmd('select.nudgeUpMore'), cmd('pixel.flipH'), cmd('pixel.flipV'), cmd('select.none'), cmd('pixel.flipH')]);
  add('select-paint-inside', g(), [...solid(), ui({ color: '#d64034' }), stroke('pixel-select', drag(px(2, 2), px(14, 9))), stroke('pencil', cells([[0, 0], [20, 14]])), stroke('line', drag(px(0, 20), px(30, 3))), stroke('rect', drag(px(8, 6), px(24, 24))), ui({ fillColor: '#33aa55' }), stroke('fill', click(6, 6)), stroke('eraser', cells([[3, 3], [12, 8]]))]);
  add('select-tool-switch-drops', g(), [...solid(), stroke('pixel-select', drag(px(2, 2), px(10, 9))), stroke('pixel-select', drag(px(5, 5), px(9, 7))), ui({ tool: 'pencil' }), cmd('select.none')]);

  // The paint bucket.
  const walls = (): Action[] => [ui({ color: '#102030', fillColor: '#ffc94a', strokeOn: true }), stroke('rect', drag(px(2, 2), px(12, 12))), ui({ fillColor: null }), stroke('rect', drag(px(16, 4), px(26, 14)))];
  add('fill-empty-frame', g(), [ui({ fillColor: '#ffc94a' }), stroke('fill', click(8, 8)), { do: 'undo' }]);
  add('fill-inside', g(), [...walls(), ui({ fillColor: '#33aa55' }), stroke('fill', click(6, 6)), stroke('fill', click(20, 8)), stroke('fill', click(30, 30)), ui({ fillColor: '#33aa55' }), stroke('fill', click(30, 30)), { do: 'undo' }]);
  add('fill-all-of-colour', g(), [...walls(), ui({ fillColor: '#ff00ff' }), { do: 'fillOptions', patch: { allOfColour: true } }, stroke('fill', click(30, 30)), { do: 'fillOptions', patch: { allOfColour: false, tolerance: 60 } }, stroke('fill', click(2, 2)), ui({ fillColor: null }), stroke('fill', click(2, 20))]);
  add('fill-mirror-lock', g(32, 1, { lock: true, palette: PAL }), [...walls(), ui({ fillColor: '#10ff10' }), set({ symmetry: 'h' }), stroke('fill', click(6, 6)), set({ symmetry: 'off' }), stroke('fill', click(40, 40))]);
}

const tools: Record<string, Tool> = { ...Object.fromEntries(pixelSelectTools.map((t) => [t.id, t])), pencil: pencilTool, eraser: eraserTool, rect: rectTool, ellipse: ellipseTool, line: lineTool, fill: fillTool, shade: shadeTool, dither: ditherTool, spray: sprayTool };

const b64 = (a: Uint8ClampedArray | Uint8Array): string => Buffer.from(a.buffer, a.byteOffset, a.byteLength).toString('base64');

/** What the store holds that the pixel tools change: the layer's drawings by frame, the undo lists. */
function snapshot(hints: string[]) {
  const s = store();
  const st = s.get();
  const { done, undone } = s.historyList();
  const layer = st.doc.layers.find((l) => l.id === st.ui.activeLayerId) ?? st.doc.layers[st.doc.layers.length - 1];
  const cels = layer.cels.map((c) => {
    const d = st.doc.drawings[c.drawingId] as PixelDrawing | undefined;
    const g = layer.kind === 'pixel' ? pixelGrid(st.doc, layer) : { width: 0, height: 0 };
    const whole = d && d.kind === 'pixel' && d.width > 0 ? gridPixels(d, g.width, g.height) : null;
    return { start: c.start, length: c.length, block: d && d.kind === 'pixel' ? { x: d.x ?? 0, y: d.y ?? 0, width: d.width, height: d.height, pixels: b64(d.pixels) } : null, grid: whole ? b64(whole) : null };
  });
  const sel = pixelSelection();
  return { selection: sel ? { w: sel.width, h: sel.height, bits: b64(sel.bits) } : null, floating: isFloating(), cels, done: done.map((e) => e.label), undone: undone.map((e) => e.label), canUndo: s.canUndo(), canRedo: s.canRedo(), frame: st.ui.frame, hints: [...hints], says: toasts.get().map((t) => t.message) };
}

const settle = () => new Promise<void>((r) => setTimeout(r, 0));

async function runScene(sc: Scene) {
  let now = 1_000_000;
  const spy = vi.spyOn(Date, 'now').mockImplementation(() => now);
  let n = 0;
  setUidSource((p) => `${p}${++n}`);
  setHistorySteps(300);
  resetPen();
  resetToolSettings();
  setPixelSettings({ ...DEFAULT_PIXEL_SETTINGS });
  forgetLastPixelEnd();
  resetPixelSelection();
  setFillOptions({ gap: 'small', onTop: false, allOfColour: false, allLayers: false, tolerance: 0 });
  setViewSettings({ snap: false, snapDraw: false, snapAllLayers: false, grid: 'off', gridSize: 32, guides: false });
  for (const id of ['draw.heldFrame', 'draw.sharedDrawing', 'draw.tweenFrame', 'timeline.newKeyHold']) setChoice(id, undefined);
  const s = resetStore(structuredClone(sc.doc));
  s.setUi({ color: '#000000', fillColor: '#ffc94a', strokeOn: true, frame: 0 });
  const after: unknown[] = [];
  const hints: string[] = [];
  try {
    for (const a of sc.actions) {
      hints.length = 0;
      clearToasts();
      switch (a.do) {
        case 'stroke':
        case 'cancel': {
          const t = tools[a.tool];
          const c: ToolContext = { zoom: 1, requestOverlay: () => {}, hint: (m) => void hints.push(m) };
          s.setUi({ tool: a.tool, zoom: 1 });
          t.down?.(a.ptrs[0], c);
          const last = a.ptrs[a.ptrs.length - 1];
          for (const p of a.ptrs.slice(1, -1)) t.move?.(p, c);
          if (a.do === 'stroke') t.up?.(last, c);
          else t.cancel?.(c);
          now += 1000;
          break;
        }
        case 'ui':
          s.setUi(a.patch as never);
          break;
        case 'pixelSettings':
          setPixelSettings(a.patch as never);
          break;
        case 'toolSettings':
          setToolSettings(a.patch as never);
          break;
        case 'fillOptions':
          setFillOptions(a.patch as never);
          break;
        case 'choice':
          setChoice(a.id, a.value ?? undefined);
          break;
        case 'cmd':
          getCommand(a.id)!.run();
          break;
        case 'undo':
          s.undo();
          break;
        case 'redo':
          s.redo();
          break;
      }
      await settle();
      after.push(snapshot(hints));
    }
  } finally {
    spy.mockRestore();
    setUidSource(null);
    setChoiceAsker(null);
  }
  return { name: sc.name, doc: sc.doc, actions: sc.actions, after };
}

describe('native pixel goldens', () => {
  beforeAll(() => {
    setChoiceAsker(null);
  });
  afterAll(() => {
    setUidSource(null);
  });
  it.skipIf(!run)('writes the pixel tool scenes', async () => {
    rmSync(OUT, { recursive: true, force: true });
    mkdirSync(OUT, { recursive: true });
    const all: Awaited<ReturnType<typeof runScene>>[] = [];
    const list: Scene[] = [];
    toolScenes((name, doc, actions) => list.push({ name, doc, actions }));
    for (const sc of list) all.push(await runScene(sc));
    writeGz('scenes.json.gz', { scenes: all });
    const by = (n: string) => all.find((x) => x.name === n)!;
    const last = (n: string) => by(n).after[by(n).after.length - 1] as ReturnType<typeof snapshot>;
    expect(last('pencil-freehand').cels.length).toBe(1);
    expect(last('rect').cels[0].block?.width).toBeGreaterThan(5);
  });

  it.skipIf(!run)('writes the pixel units and starters', () => {
    const u = units();
    writeGz('units.json.gz', u);
    const starters = PIXEL_STARTERS.map((p) => ({ id: p.id, name: p.name, group: p.group, tool: p.tool, pixel: p.pixel }));
    writeFileSync(join(OUT, 'starters.json'), JSON.stringify({ groups: PIXEL_GROUPS, defaultDab: DEFAULT_DAB, starters, palettes: STARTER_PALETTES }));
    expect(starters.length).toBeGreaterThan(50);
    expect(u.ellipse.length).toBeGreaterThan(5);
  });
});


const b64u = (a: Uint8Array | Uint8ClampedArray): string => Buffer.from(a.buffer, a.byteOffset, a.byteLength).toString('base64');
const maskOut = (m: Mask) => ({ w: m.width, h: m.height, bits: b64u(m.bits), soft: m.soft ? b64u(m.soft) : null });

/** A little picture of seeded colours, some of it clear, some see-through. */
function picture(w: number, h: number, seed: number): Uint8ClampedArray {
  const r = seeded(seed);
  const p = new Uint8ClampedArray(w * h * 4);
  for (let i = 0; i < w * h; i++) {
    const k = r();
    if (k < 0.4) continue;
    p.set([Math.floor(r() * 256), Math.floor(r() * 256), Math.floor(r() * 256), k < 0.55 ? Math.floor(r() * 255) + 1 : 255], i * 4);
  }
  return p;
}

/** The selection maths: boxes, lassos, the wand, combining, moving, and flipping the selected pixels. */
function masks() {
  const W = 12;
  const H = 9;
  const pic = picture(W, H, 3);
  const flat = new Uint8ClampedArray(W * H * 4);
  for (let y = 0; y < H; y++) for (let x = 0; x < W; x++) flat.set(x < 4 || (y > 5 && x < 9) ? [200, 30, 30, 255] : y === 2 ? [0, 0, 0, 0] : [30, 30, 200, 255], (y * W + x) * 4);
  const rects = [[1, 1, 4, 3], [4, 3, 1, 1], [-3, -2, 2, 2], [8, 6, 20, 20], [5, 5, 5, 5], [0, 0, 11, 8]].map(([a, b, c, d]) => ({ in: [a, b, c, d], out: maskOut(rectMask(W, H, a, b, c, d)) }));
  const polys = [
    [[1, 1], [8.5, 1.2], [4, 7]],
    [[0, 0], [12, 0], [12, 9], [0, 9]],
    [[2.2, 1], [9, 4.4], [2.2, 8], [5, 4.4]],
    [[1, 1], [2, 2]],
    [[-3, -3], [15, 2], [6, 14]],
  ].map((pts) => ({ pts, out: maskOut(polygonMask(W, H, pts.map(([x, y]) => ({ x, y })))) }));
  const wands = [
    [0, 0, 0, true], [5, 5, 0, true], [5, 5, 0, false], [1, 2, 0, true], [9, 7, 60, true], [11, 8, 255, false], [20, 20, 0, true], [4, 0, 0, true],
  ].map(([x, y, t, c]) => ({ in: [x, y, t, c], out: maskOut(wandMask(flat, W, H, x as number, y as number, { tolerance: t as number, contiguous: c as boolean })) }));
  const wandPic = [[2, 2, 0, true], [2, 2, 40, true], [3, 4, 100, false]].map(([x, y, t, c]) => ({ in: [x, y, t, c], out: maskOut(wandMask(pic, W, H, x as number, y as number, { tolerance: t as number, contiguous: c as boolean })) }));
  const a = rectMask(W, H, 1, 1, 6, 5);
  const b = polygonMask(W, H, [{ x: 4, y: 3 }, { x: 10, y: 3 }, { x: 7, y: 8 }]);
  const ops: SelectOp[] = ['replace', 'add', 'subtract', 'intersect'];
  const combos = ops.flatMap((op) => [{ op, a: maskOut(a), b: maskOut(b), out: maskOut(combineMasks(a, b, op)) }, { op, a: null, b: maskOut(b), out: maskOut(combineMasks(null, b, op)) }]);
  const other = rectMask(5, 5, 0, 0, 2, 2);
  combos.push({ op: 'add', a: maskOut(other), b: maskOut(b), out: maskOut(combineMasks(other, b, 'add')) });
  const shifts = [[0, 0], [2, 1], [-3, 2], [20, 0], [0, -20], [-1, -1]].map(([dx, dy]) => ({ in: [dx, dy], out: maskOut(shiftMask(b, dx, dy)) }));
  const sel = unionOf(a, b);
  const pix = {
    mask: maskOut(sel),
    count: maskCount(sel),
    bounds: maskBounds(sel),
    invert: maskOut(invertMask(sel)),
    edges: maskEdges(sel),
    extract: b64u(extractPixels(pic, sel)),
    clear: b64u(clearPixels(pic, sel)),
    clip: b64u(clipToMask(flat, pic, sel)),
    overlay: [[0, 0], [2, 1], [-2, 3], [5, -4]].map(([dx, dy]) => ({ in: [dx, dy], out: b64u(overlayPixels(pic, extractPixels(pic, sel), W, H, dx, dy)) })),
    pic: b64u(pic),
    flat: b64u(flat),
    flipsAround: [flipH, flipV].map((f) => b64u(f({ width: W, height: H, pixels: pic }, 'content'))),
    flipsCanvas: [flipH, flipV].map((f) => b64u(f({ width: W, height: H, pixels: pic }, 'canvas'))),
    flipSel: (['h', 'v'] as const).map((d) => {
      const r = applyInSelection({ width: W, height: H, pixels: pic }, sel, 'transform', (img, box) => (d === 'h' ? flipH(img, box) : flipV(img, box)))!;
      return { d, pixels: b64u(r.pixels), mask: maskOut(r.mask) };
    }),
  };
  return { W, H, rects, polys, wands, wandPic, combos, shifts, pix };
}

function unionOf(a: Mask, b: Mask): Mask {
  return combineMasks(a, b, 'add');
}
