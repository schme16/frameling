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
import { Histogram, clampColours, pickColours, tableOf } from '../../src/pixel/quantise';
import { parseAdobeSwatches } from '../../src/pixel/ase-swatches';
import { paletteFromPixels } from '../../src/pixel/palette-io';
import { ART_ZOOM_PRESETS, zoomForArtPercent } from '../../src/pixel/units';
import { SPRAY_DENSITY, seeded, sprayCells } from '../../src/pixel/spray';
import { gradientInk, gradientPosition, mixColors, paletteRamp, rampColor, rampFor, type GradientColours, type GradientShape } from '../../src/pixel/gradient';
import { pixelGradient } from '../../src/pixel/gradient-tool';
import { colorDistance, exactIndex, insertColor, luma, makeRamp, moveColor, nearestIndex, paletteAlpha, paletteRgb, rampOf, ramps, reduceToPalette, removeColor, shadeStep, toggleRampStart } from '../../src/pixel/palette';
import { ditherInk, lockedInk, makeMirror, mirrorPoints, shadeInk, snapToPalette, solidInk, type Ink } from '../../src/pixel/ink';
import { clearPixels, clipToMask, combineMasks, extractPixels, invertMask, maskBounds, maskCount, maskEdges, overlayPixels, polygonMask, rectMask, featherMask, growMask, shiftMask, wandMask, type Mask, type SelectOp } from '../../src/select/mask';
import { applyInSelection } from '../../src/select/ops';
import { hasColours, pixelStampFrom } from '../../src/brushes/stamps';
import { dabFromPencil } from '../../src/dab/pencil';
import { MagneticTrace, PixelEdges, pixelSource, snapToVertex, straighten, wireAlong } from '../../src/select/magnetic';
import { decodeCover, describeSaved, encodeCover, maskOf, savePixels } from '../../src/select/saved';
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
import { setTileUi } from '../../src/tiles/state';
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
import { clearPixelClipboard } from '../../src/select/commands';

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
    gradient: gradientUnits(),
    quantise: quantiseUnits(),
    swatches: swatchUnits(),
    artZoom: ART_ZOOM_PRESETS.flatMap((percent) => [1, 2, 3, 4, 8, 0.5].map((pixel) => ({ percent, pixel, out: zoomForArtPercent(percent, pixel) }))),
  };
}

/** A steady run of numbers both sides can make: a linear congruence on 32 bits. */
function lcg(seed: number): () => number {
  let x = seed >>> 0;
  return () => {
    x = (Math.imul(x, 1664525) + 1013904223) >>> 0;
    return x;
  };
}

/** Picture colours: what the palette is taken from, and the table and the colours picked at several limits. */
function quantiseUnits() {
  const make = (kind: 'noise' | 'clusters' | 'steps' | 'few' | 'see-through' | 'clear', n: number, seed: number): Uint8Array => {
    const r = lcg(seed);
    const out = new Uint8Array(n * 4);
    const centres = [[200, 40, 40], [40, 200, 60], [40, 60, 220], [240, 220, 40], [20, 20, 20], [250, 250, 250], [120, 70, 30], [200, 100, 220]];
    for (let i = 0; i < n; i++) {
      let rgb: number[];
      let a = 255;
      if (kind === 'noise') {
        const x = r();
        rgb = [(x >>> 24) & 255, (x >>> 16) & 255, (x >>> 8) & 255];
      } else if (kind === 'clusters') {
        const x = r();
        const c = centres[x >>> 29];
        rgb = [0, 1, 2].map((k) => Math.max(0, Math.min(255, c[k] + ((x >>> (k * 5)) & 31) - 16)));
      } else if (kind === 'steps') {
        const k = (i * 239) & 0xffffff;
        rgb = [(k >> 16) & 255, (k >> 8) & 255, k & 255];
      } else if (kind === 'few') {
        const c = centres[r() >>> 29];
        rgb = c;
      } else if (kind === 'see-through') {
        const x = r();
        rgb = [(x >>> 24) & 255, (x >>> 16) & 255, (x >>> 8) & 255];
        a = i % 3 === 0 ? 0 : i % 3 === 1 ? 127 : 128;
      } else {
        rgb = [1, 2, 3];
        a = 0;
      }
      out.set([rgb[0], rgb[1], rgb[2], a], i * 4);
    }
    return out;
  };
  const sum = (a: ArrayLike<number>) => Array.from(a as ArrayLike<number>).reduce((p, c) => p + c, 0);
  const cases: [string, 'noise' | 'clusters' | 'steps' | 'few' | 'see-through' | 'clear', number, number][] = [
    ['few', 'few', 500, 3], ['clusters', 'clusters', 4000, 7], ['noise', 'noise', 3000, 11], ['steps', 'steps', 70000, 1], ['see-through', 'see-through', 900, 5], ['clear', 'clear', 50, 1], ['clusters-big', 'clusters', 20000, 99],
  ];
  const limits = [2, 3, 5, 8, 16, 32, 64, 256];
  return {
    cases: cases.map(([name, kind, n, seed]) => {
      const px = make(kind, n, seed);
      const t = tableOf(px);
      const head = Array.from(t.keys.slice(0, 60));
      return {
        name, kind, n, seed, exact: t.exact, solid: t.solid, distinct: t.keys.length, head, headWeights: Array.from(t.weights.slice(0, 60)), weightSum: sum(t.weights), keySum: sum(Array.from(t.keys, (k) => k % 1000003)),
        picks: limits.map((max) => ({ max, out: pickColours(t, max) })),
        palette: limits.slice(0, 6).map((max) => {
          try {
            return { max, out: paletteFromPixels(px, 'From image', max) };
          } catch (e) {
            return { max, error: (e as Error).message };
          }
        }),
      };
    }),
    chunks: (() => {
      const px = make('clusters', 6000, 21);
      const h = new Histogram();
      for (let i = 0; i < px.length; i += 4096) h.add(px.subarray(i, i + 4096));
      const a = h.table();
      const b = tableOf(px);
      return { same: JSON.stringify([...a.keys]) === JSON.stringify([...b.keys]), keys: Array.from(a.keys) };
    })(),
    clamp: [2, 1, 300, 32.7, NaN, -5, 256, 1.9].map((v) => ({ in: Number.isNaN(v) ? 'nan' : v, out: clampColours(v) })),
  };
}

/** Adobe swatch files: bytes built here, and what the reader makes of them. */
function swatchUnits() {
  const be16 = (n: number) => [(n >> 8) & 255, n & 255];
  const be32 = (n: number) => [(n >>> 24) & 255, (n >>> 16) & 255, (n >>> 8) & 255, n & 255];
  const f32 = (v: number) => {
    const b = new DataView(new ArrayBuffer(4));
    b.setFloat32(0, v);
    return [b.getUint8(0), b.getUint8(1), b.getUint8(2), b.getUint8(3)];
  };
  const name = (s: string) => [...be16(s.length + 1), ...[...s].flatMap((c) => be16(c.charCodeAt(0))), 0, 0];
  const block = (type: number, body: number[]) => [...be16(type), ...be32(body.length), ...body];
  const colour = (n: string, model: string, v: number[], kind = 2) => block(0x0001, [...name(n), ...[...model.padEnd(4, ' ')].map((c) => c.charCodeAt(0)), ...v.flatMap(f32), ...be16(kind)]);
  const group = (n: string) => block(0xc001, name(n));
  const end = () => block(0xc002, []);
  const file = (blocks: number[][], count = blocks.length) => Uint8Array.from([0x41, 0x53, 0x45, 0x46, 0, 1, 0, 0, ...be32(count), ...blocks.flat()]);
  const many = Array.from({ length: 300 }, (_, i) => colour(`c${i}`, 'RGB', [(i % 20) / 20, ((i * 7) % 20) / 20, ((i * 3) % 20) / 20]));
  const files: [string, Uint8Array][] = [
    ['rgb', file([colour('Red', 'RGB', [1, 0, 0]), colour('Mid', 'RGB', [0.2, 0.4, 0.6]), colour('', 'RGB', [0.5, 0.5, 0.5])])],
    ['models', file([colour('Cyan', 'CMYK', [1, 0, 0, 0]), colour('Rich black', 'CMYK', [0.6, 0.4, 0.4, 1]), colour('Lab', 'LAB', [0.5, 20, -30]), colour('Lab white', 'LAB', [1, 0, 0]), colour('Lab dark', 'LAB', [0.05, -10, 10]), colour('Grey', 'Gray', [0.25]), colour('Spot', 'XYZ ', [0.1, 0.2, 0.3])])],
    ['groups', file([group('Skin'), colour('a', 'RGB', [0.9, 0.7, 0.6]), colour('b', 'RGB', [0.8, 0.6, 0.5]), end(), group('Sky'), colour('c', 'RGB', [0.2, 0.5, 0.9]), colour('d', 'RGB', [0.1, 0.3, 0.8]), end(), colour('loose', 'RGB', [0, 1, 0])])],
    ['starts-with-group', file([group('First'), colour('a', 'RGB', [1, 1, 0]), end(), group(''), colour('b', 'RGB', [0, 1, 1]), end()])],
    ['many', file(many)],
    ['count-short', file([colour('a', 'RGB', [1, 0, 0]), colour('b', 'RGB', [0, 1, 0])], 1)],
    ['count-long', file([colour('a', 'RGB', [1, 0, 0])], 9)],
    ['none', file([group('Empty'), end()])],
    ['clamped', file([colour('over', 'RGB', [2, -1, 0.5])])],
    ['not-ase', Uint8Array.from([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12])],
    ['too-short', Uint8Array.from([0x41, 0x53, 0x45, 0x46])],
  ];
  return files.map(([n, bytes]) => {
    try {
      const r = parseAdobeSwatches(bytes, 'File');
      return { name: n, bytes: Buffer.from(bytes).toString('base64'), ok: { palette: r.palette, total: r.total, cut: r.cut, skipped: r.skipped, groups: r.groups } };
    } catch (e) {
      return { name: n, bytes: Buffer.from(bytes).toString('base64'), error: (e as Error).message };
    }
  });
}

/** The pixel gradient's sums: how far along each pixel sits, the ramps through a palette, the mixes, and whole inks run over a few pixels. */
function gradientUnits() {
  const shapes: GradientShape[] = ['linear', 'radial', 'angular', 'diamond'];
  const lines = [[2, 3, 20, 9], [10, 10, 10, 2], [14.5, 6.25, 3, 14], [0, 0, 0, 0], [5, 5, 5.2, 5], [20, 20, 1, 1]];
  const position = shapes.flatMap((shape) =>
    lines.map(([x0, y0, x1, y1]) => ({ shape, line: [x0, y0, x1, y1], out: Array.from({ length: 12 * 12 }, (_, i) => gradientPosition(shape, { x0, y0, x1, y1 }, (i % 12) * 2 - 2, Math.floor(i / 12) * 2 - 2)) })),
  );
  const hexes = ['#000000', '#444444', '#888888', '#cccccc', '#ff0000', '#aa0000', '#550000', '#ffcc00', '#00aa44', '#2255ff', '#ffffff'];
  const pals = [hexes, hexes.slice(0, 4), ['#102030'], [], ['#ff0000', '#00ff00', '#0000ff', '#ffff00', '#ff00ff', '#00ffff', '#000000', '#ffffff', '#804000']];
  const ends: [number[], number[]][] = [[[255, 0, 0, 255], [0, 0, 0, 255]], [[255, 255, 255, 255], [0, 0, 0, 255]], [[255, 0, 0, 255], [255, 204, 0, 255]], [[40, 40, 40, 255], [255, 0, 0, 255]], [[0, 170, 68, 255], [34, 85, 255, 255]], [[255, 0, 0, 128], [0, 0, 255, 30]]];
  const ramps = pals.flatMap((colors) => ends.map(([a, b]) => ({ colors, a, b, out: (() => { const r = paletteRamp(a as never, b as never, colors); return { colors: r.colors.map((c) => [...c]), at: r.at }; })() })));
  const mixes = ends.flatMap(([a, b]) => [0, 0.1, 0.33, 0.5, 0.9, 1].map((t) => ({ a, b, t, out: [...mixColors(a as never, b as never, t)] })));
  const dithers = ['bands', 'chunky', 'classic', 'smooth', 'grainy'] as const;
  const colourModes: GradientColours[] = ['palette', 'two', 'blend'];
  const px: number[][] = [[0, 0, 0, 0], [10, 20, 30, 255], [255, 255, 255, 128], [200, 40, 40, 255]];
  const inks = colourModes.flatMap((colours) =>
    dithers.flatMap((dither) =>
      shapes.flatMap((shape) =>
        [false, true].map((paintedOnly) => {
          const [a, b] = ends[(colours.length + dither.length + shape.length) % ends.length];
          const spec = { shape, line: { x0: 1.5, y0: 2, x1: 17, y1: 11.5 }, from: a as never, to: b as never, colours, dither, palette: pals[(dither.length + shape.length) % pals.length], paintedOnly };
          const ink = gradientInk(spec);
          const out: (number[] | null)[] = [];
          const o = new Uint8Array(4);
          for (let y = -2; y < 14; y += 3)
            for (let x = -2; x < 20; x += 3) {
              const base = new Uint8ClampedArray(px[(x + y + 40) % px.length]);
              out.push(ink.color(x, y, base, 0, o) ? [o[0], o[1], o[2], o[3]] : null);
            }
          return { spec: { ...spec, line: [1.5, 2, 17, 11.5] }, out };
        }),
      ),
    ),
  );
  const rampFors = pals.flatMap((palette) => colourModes.map((colours) => ({ palette, colours, out: (() => { const r = rampFor({ from: [255, 0, 0, 255], to: [0, 0, 0, 255], colours, palette }); return { colors: r.colors.map((c) => [...c]), at: r.at }; })() })));
  const ramp = [0, 0.05, 0.3, 0.5, 0.77, 1].map((t) => ({ t, out: [0.1, 0.5, 0.9].map((thr) => [...rampColor(paletteRamp([255, 0, 0, 255], [0, 0, 0, 255], hexes), t, thr)]) }));
  return { position, ramps, mixes, inks, rampFors, ramp };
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
  | { do: 'tile'; on: boolean }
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

  // The gradient tool.
  const grad = (patch: Record<string, unknown>): Action => set(patch);
  const rb = ui({ color: '#ff0000', fillColor: '#000000' });
  add('gradient-linear', g(32, 1, { palette: PAL }), [rb, stroke('gradient', drag(px(2, 2), px(28, 6), {}, 6)), { do: 'undo' }, { do: 'redo' }, stroke('gradient', drag(px(30, 30), px(2, 4), {}, 4))]);
  add('gradient-dithers', g(24, 1, { palette: PAL }), [rb, ...(['classic', 'smooth', 'chunky', 'grainy', 'bands'] as const).flatMap((d, i): Action[] => [grad({ gradientDither: d }), stroke('gradient', drag(px(1, 1 + i), px(22, 20 - i), {}, 3))])]);
  add('gradient-shapes', g(24, 1, { palette: PAL }), [rb, ...(['radial', 'angular', 'diamond', 'linear'] as const).flatMap((sh, i): Action[] => [grad({ gradientShape: sh }), stroke('gradient', drag(px(8 + i, 9), px(20, 4 + i * 4), {}, 4))])]);
  add('gradient-colours', g(24, 1, { palette: PAL }), [rb, grad({ gradientColours: 'two' }), stroke('gradient', drag(px(1, 1), px(22, 3), {}, 4)), grad({ gradientColours: 'blend' }), stroke('gradient', drag(px(2, 22), px(20, 1), {}, 4)), grad({ gradientColours: 'palette', gradientDither: 'smooth', gradientShape: 'radial' }), ui({ color: '#ffffff', fillColor: '#000000' }), stroke('gradient', drag(px(12, 12), px(23, 12), {}, 4))]);
  add('gradient-no-palette', g(24, 1), [rb, stroke('gradient', drag(px(1, 1), px(22, 20), {}, 4)), ui({ color: '#2255ff', fillColor: '#ffcc00' }), stroke('gradient', drag(px(20, 3), px(2, 20), {}, 4))]);
  add('gradient-painted-only', g(24, 1, { palette: PAL }), [rb, stroke('gradient', click(3, 3)), { do: 'choice', id: 'pixelGradient.where', value: 'painted' }, stroke('gradient', drag(px(1, 1), px(22, 20), {}, 4)), ui({ color: '#102030' }), stroke('rect', drag(px(4, 4), px(14, 12))), stroke('gradient', drag(px(1, 1), px(22, 20), {}, 4)), { do: 'choice', id: 'pixelGradient.where', value: 'all' }, stroke('gradient', drag(px(1, 1), px(22, 20), {}, 4))]);
  add('gradient-selection', g(32, 1, { palette: PAL }), [rb, stroke('pixel-select', drag(px(4, 6), px(20, 16))), stroke('gradient', drag(px(4, 6), px(20, 16), {}, 4)), grad({ gradientShape: 'diamond' }), stroke('gradient', drag(px(12, 11), px(20, 16), {}, 4)), { do: 'cmd', id: 'select.none' }, stroke('gradient', drag(px(1, 28), px(30, 28), {}, 4))]);
  add('gradient-lock', g(32, 1, { lock: true, palette: PAL }), [ui({ color: '#e03030', fillColor: '#90a0b0' }), stroke('gradient', drag(px(2, 2), px(28, 24), {}, 4)), grad({ gradientColours: 'blend' }), stroke('gradient', drag(px(2, 28), px(28, 2), {}, 4))]);
  add('gradient-edges', g(24, 1, { palette: PAL }), [rb, stroke('gradient', drag(px(5, 5), px(5, 5), {}, 3)), stroke('gradient', drag(px(5, 5), px(6, 5), {}, 3)), stroke('gradient', drag(px(2, 2), px(22, 9), { shift: true }, 4)), ui({ fillColor: null }), stroke('gradient', drag(px(1, 1), px(22, 20), {}, 4)), ui({ color: 'zzz', fillColor: '#000000' }), stroke('gradient', drag(px(1, 1), px(22, 20), {}, 4)), ui({ color: '#ff0000' }), { do: 'cancel', tool: 'gradient', ptrs: drag(px(1, 1), px(22, 20), {}, 4) }]);
  add('gradient-zoomed', g(16, 8, { palette: PAL }), [rb, grad({ gradientShape: 'radial' }), stroke('gradient', drag([64, 64], [120, 100], {}, 5)), grad({ gradientShape: 'angular' }), stroke('gradient', drag([30, 30], [100, 20], {}, 5))]);
  add('gradient-frames', g(16, 1, { palette: PAL, length: 6 }), [rb, stroke('gradient', drag(px(1, 1), px(14, 14), {}, 4)), ui({ frame: 3 }), stroke('gradient', drag(px(14, 1), px(1, 14), {}, 4)), ui({ frame: 1 }), stroke('gradient', drag(px(1, 8), px(14, 8), {}, 4))]);

  // Tile mode: what goes off one edge comes back on the other.
  const tile = (on: boolean): Action => ({ do: 'tile', on });
  const ring = (): Action[] => [ui({ color: '#102030', fillColor: null, strokeOn: true }), stroke('rect', drag(px(4, 4), px(16, 12)))];
  add('tile-pencil', g(), [red, tile(true), stroke('pencil', cells([[28, 4], [31, 6], [34, 8], [36, 8]])), stroke('pencil', cells([[3, 28], [3, 31], [2, 34]])), ts({ pixelBrushSize: 4, pixelBrushShape: 'round' }), stroke('pencil', cells([[30, 20], [33, 22]])), tile(false), stroke('pencil', cells([[30, 26], [34, 28]])), { do: 'undo' }, { do: 'undo' }]);
  add('tile-shapes', g(), [ui({ color: '#102030', fillColor: '#ffc94a', strokeOn: true }), tile(true), stroke('rect', drag(px(26, 26), px(36, 35))), stroke('ellipse', drag(px(-4, 4), px(6, 12))), stroke('line', drag(px(28, 14), px(36, 18)))]);
  add('tile-brushes', g(), [red, tile(true), stroke('eraser', cells([[1, 1], [-2, 3]])), stroke('spray', cells([[30, 30], [33, 2]])), set({ ditherSize: 6, ditherPattern: 'checker' }), stroke('dither', cells([[0, 15], [-3, 15]])), ui({ fillColor: '#ffc94a' }), ts({ pixelBrushSize: 3 }), stroke('pencil', cells([[8, 8], [12, 8]])), stroke('shade', cells([[7, 8], [14, 8]]))]);
  add('tile-fill', g(), [...ring(), tile(true), ui({ fillColor: '#10ff10' }), stroke('fill', click(8, 8)), stroke('fill', click(40, 3)), stroke('fill', click(-4, -4)), tile(false), stroke('fill', click(40, 3))]);
  add('tile-gradient-select', g(), [rb, tile(true), stroke('gradient', drag(px(30, 4), px(36, 10), {}, 4)), stroke('pixel-select', drag(px(26, 26), px(36, 34)))]);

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

  // Copy, cut, paste and duplicate on pixels.
  add('copy-paste', g(), [...solid(), stroke('pixel-select', drag(px(3, 3), px(13, 11))), cmd('edit.copy'), cmd('select.none'), cmd('edit.paste'), stroke('pixel-select', drag(px(8, 8), px(12, 12))), cmd('select.none'), { do: 'undo' }, { do: 'redo' }]);
  add('copy-paste-twice', g(), [...solid(), stroke('pixel-select', drag(px(4, 4), px(16, 12))), cmd('edit.copy'), cmd('edit.paste'), cmd('select.nudgeRight'), cmd('select.nudgeDown'), cmd('edit.paste'), cmd('select.nudgeRightMore'), cmd('select.none')]);
  add('cut-paste', g(), [...solid(), stroke('pixel-select', drag(px(3, 3), px(13, 11))), cmd('edit.cut'), cmd('select.none'), stroke('pixel-select', drag(px(20, 20), px(22, 22))), cmd('edit.paste'), cmd('select.none'), { do: 'undo' }, { do: 'undo' }]);
  add('duplicate', g(), [...solid(), stroke('pixel-select', drag(px(4, 4), px(16, 12))), cmd('edit.duplicate'), cmd('select.nudgeRight'), cmd('edit.duplicate'), cmd('select.none'), { do: 'undo' }]);
  add('paste-undo', g(), [...solid(), stroke('pixel-select', drag(px(3, 3), px(13, 11))), cmd('edit.copy'), cmd('edit.paste'), { do: 'undo' }, cmd('edit.paste'), cmd('select.none')]);
  add('copy-while-lifted', g(), [...solid(), stroke('pixel-select', drag(px(3, 3), px(13, 11))), cmd('select.nudgeRightMore'), cmd('edit.copy'), cmd('select.none'), cmd('edit.paste'), cmd('select.none')]);
  add('copy-nothing', g(), [...solid(), cmd('edit.copy'), cmd('edit.paste'), cmd('edit.cut'), cmd('edit.duplicate'), stroke('pixel-select', drag(px(40, 40), px(44, 44))), cmd('edit.copy'), cmd('edit.paste'), cmd('select.none')]);
  add('paste-lasso-soft', g(), [...solid(), stroke('pixel-select-lasso', path([px(3, 3), px(12, 4), px(14, 12), px(5, 13), px(3, 6)])), cmd('edit.copy'), cmd('select.none'), cmd('edit.paste'), cmd('select.nudgeDownMore'), cmd('select.none')]);

  // The paint bucket.
  const walls = (): Action[] => [ui({ color: '#102030', fillColor: '#ffc94a', strokeOn: true }), stroke('rect', drag(px(2, 2), px(12, 12))), ui({ fillColor: null }), stroke('rect', drag(px(16, 4), px(26, 14)))];
  add('fill-empty-frame', g(), [ui({ fillColor: '#ffc94a' }), stroke('fill', click(8, 8)), { do: 'undo' }]);
  add('fill-inside', g(), [...walls(), ui({ fillColor: '#33aa55' }), stroke('fill', click(6, 6)), stroke('fill', click(20, 8)), stroke('fill', click(30, 30)), ui({ fillColor: '#33aa55' }), stroke('fill', click(30, 30)), { do: 'undo' }]);
  add('fill-all-of-colour', g(), [...walls(), ui({ fillColor: '#ff00ff' }), { do: 'fillOptions', patch: { allOfColour: true } }, stroke('fill', click(30, 30)), { do: 'fillOptions', patch: { allOfColour: false, tolerance: 60 } }, stroke('fill', click(2, 2)), ui({ fillColor: null }), stroke('fill', click(2, 20))]);
  add('fill-mirror-lock', g(32, 1, { lock: true, palette: PAL }), [...walls(), ui({ fillColor: '#10ff10' }), set({ symmetry: 'h' }), stroke('fill', click(6, 6)), set({ symmetry: 'off' }), stroke('fill', click(40, 40))]);
}

const tools: Record<string, Tool> = { ...Object.fromEntries(pixelSelectTools.map((t) => [t.id, t])), gradient: pixelGradient as unknown as Tool, pencil: pencilTool, eraser: eraserTool, rect: rectTool, ellipse: ellipseTool, line: lineTool, fill: fillTool, shade: shadeTool, dither: ditherTool, spray: sprayTool };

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
  setTileUi({ tileMode: false });
  forgetLastPixelEnd();
  resetPixelSelection();
  clearPixelClipboard();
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
        case 'tile':
          setTileUi({ tileMode: a.on });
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

  it.skipIf(!run)('writes the pixel edges the magnetic lasso clings to', () => {
    const r = seeded(31);
    // A picture of blobs: a filled box, a ring, a faint patch and a see-through hole.
    const make = (w: number, h: number): Uint8ClampedArray => {
      const px = new Uint8ClampedArray(w * h * 4);
      const put = (x: number, y: number, c: number[]) => px.set(c, (y * w + x) * 4);
      for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
        if (x >= 3 && x < 10 && y >= 2 && y < 8) put(x, y, [200, 40, 40, 255]);
        const d = Math.hypot(x - 20, y - 10);
        if (d > 3 && d < 6) put(x, y, [30, 160, 80, 255]);
        if (x >= 26 && x < 30 && y >= 3 && y < 12) put(x, y, [100, 100, 110, 20 + Math.floor(r() * 5)]);
        if (x >= 12 && x < 15 && y >= 12 && y < 15) put(x, y, [10, 10, 200, 255]);
      }
      return px;
    };
    const W = 32;
    const H = 18;
    const wide = 140;
    const pics = [
      { w: W, h: H, pixels: make(W, H) },
      { w: wide, h: 6, pixels: (() => { const p = new Uint8ClampedArray(wide * 6 * 4); for (let x = 0; x < wide; x++) for (let y = 1; y < 5; y++) p.set([255, 255, 255, 255], (y * wide + x) * 4); return p; })() },
    ];
    const pt = (x: number, y: number) => ({ x, y });
    const out = pics.map((pic, n) => {
      const e = new PixelEdges(pic.pixels, pic.w, pic.h);
      const snaps: unknown[] = [];
      for (let k = 0; k < 160; k++) {
        const p = pt(r() * (pic.w + 4) - 2, r() * (pic.h + 4) - 2);
        const reach = [0.5, 1, 2, 3.5, 6][k % 5];
        snaps.push({ p, reach, got: snapToVertex(e, p, reach) });
      }
      const wires: unknown[] = [];
      const corners = [pt(3, 2), pt(10, 2), pt(10, 8), pt(3, 8), pt(14, 10), pt(26, 3), pt(20, 4), pt(26, 12), pt(12, 12), pt(15, 15), pt(0, 0), pt(5, 5), pt(2.5, 2), pt(3, 2), pt(1, 1), pt(130, 1), pt(4, 4), pt(136, 5)];
      const within = corners.filter((c) => c.x <= pic.w && c.y <= pic.h);
      for (const a of within) for (const b of within) wires.push({ a, b, got: wireAlong(e, a, b) });
      const sample = (n === 0 ? [] : []) as unknown[];
      const strengths: number[] = [];
      for (let j = 0; j <= pic.h; j++) for (let i = 0; i <= pic.w; i++) strengths.push(e.strength(i, j));
      return { w: pic.w, h: pic.h, pixels: Buffer.from(pic.pixels).toString('base64'), snaps, wires, strengths, sample, n };
    });
    const straight = [[], [pt(0, 0)], [pt(0, 0), pt(1, 0), pt(2, 0), pt(2, 1), pt(2, 2), pt(3, 2)], [pt(0, 0), pt(1, 0), pt(1, 1)]].map((pts) => ({ pts, got: straighten(pts) }));
    // Traces: a person drawing round the box and the ring, then going back and closing.
    const e0 = new PixelEdges(pics[0].pixels, pics[0].w, pics[0].h);
    const traces = [1, 4].map((size) => {
      const src = pixelSource(e0, size);
      const t = new MagneticTrace(src);
      const log: unknown[] = [];
      const snap = () => ({ pts: t.pts.map((p) => ({ ...p })), tail: t.tail.map((p) => ({ ...p })), target: t.target, fastened: t.fastened });
      const steps: { op: string; p?: { x: number; y: number }; reach?: number; zoom?: number }[] = [{ op: 'begin', p: pt(2.2 * size, 1.4 * size), reach: 2 * size }];
      for (let k = 0; k <= 20; k++) steps.push({ op: 'move', p: pt((2 + k * 0.4) * size, (1.6 + (k % 3) * 0.1) * size), reach: 2 * size, zoom: 1 });
      steps.push({ op: 'place', p: pt(10.3 * size, 2.2 * size), reach: 2 * size, zoom: 1 });
      for (let k = 0; k <= 12; k++) steps.push({ op: 'move', p: pt((10.4 - k * 0.1) * size, (3 + k * 0.5) * size), reach: 2 * size, zoom: 2 });
      steps.push({ op: 'place', p: pt(9.8 * size, 8.4 * size), reach: 2 * size, zoom: 2 });
      steps.push({ op: 'move', p: pt(30 * size, 16 * size), reach: 2 * size, zoom: 1 });
      steps.push({ op: 'back' });
      steps.push({ op: 'move', p: pt(5 * size, 8.3 * size), reach: 3 * size, zoom: 1 });
      steps.push({ op: 'back' });
      steps.push({ op: 'back' });
      steps.push({ op: 'back' });
      for (const st of steps) {
        let back: boolean | undefined;
        if (st.op === 'begin') t.begin(st.p!, st.reach!);
        else if (st.op === 'move') t.move(st.p!, st.reach!, st.zoom!);
        else if (st.op === 'place') t.place(st.p!, st.reach!, st.zoom!);
        else back = t.back();
        log.push({ ...st, back, after: snap(), outline: t.outline() });
      }
      return { size, log };
    });
    writeGz('magnetic.json.gz', { pics: out, straight, traces });
    expect(out.length).toBe(2);
  });

  it.skipIf(!run)('writes brush pictures made from a selection', () => {
    const r = seeded(5);
    const cases: unknown[] = [];
    const grid = (w: number, h: number, f: (x: number, y: number) => number[] | null): Uint8ClampedArray => {
      const p = new Uint8ClampedArray(w * h * 4);
      for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) { const c = f(x, y); if (c) p.set(c, (y * w + x) * 4); }
      return p;
    };
    const add = (name: string, w: number, h: number, pixels: Uint8ClampedArray, m: Mask) => {
      for (const keep of [false, true]) {
        const got = pixelStampFrom(pixels, w, m, keep);
        cases.push({ name, w, h, keep, pixels: Buffer.from(pixels).toString('base64'), bits: Buffer.from(m.bits).toString('base64'), got, hasColours: got.ok ? hasColours(got.stamp) : null, dab: got.ok ? dabFromPencil({ size: 1, shape: 'square', stamp: got.stamp }).picture : null, size: got.ok ? dabFromPencil({ size: 1, shape: 'square', stamp: got.stamp }).size : null });
      }
    };
    const whole = (w: number, h: number): Mask => ({ width: w, height: h, bits: new Uint8Array(w * h).fill(1) });
    add('one colour', 12, 10, grid(12, 10, (x, y) => (x > 2 && x < 8 && y > 1 && y < 7 ? [20, 40, 60, 255] : null)), rectMask(12, 10, 2, 1, 9, 8));
    add('several colours and see-through', 12, 10, grid(12, 10, (x, y) => (x > 2 && x < 8 && y > 1 && y < 7 ? [(x * 30) & 255, (y * 25) & 255, 90, x === 5 ? 128 : 255] : null)), rectMask(12, 10, 0, 0, 11, 9));
    add('only part selected', 12, 10, grid(12, 10, (x, y) => [x * 20, y * 20, 7, 255]), rectMask(12, 10, 4, 3, 6, 5));
    add('nothing drawn there', 12, 10, new Uint8ClampedArray(12 * 10 * 4), whole(12, 10));
    add('too big', 40, 40, grid(40, 40, () => [1, 2, 3, 255]), whole(40, 40));
    add('just fits', 40, 40, grid(40, 40, () => [1, 2, 3, 255]), rectMask(40, 40, 3, 3, 34, 34));
    add('too wide', 40, 40, grid(40, 40, () => [1, 2, 3, 255]), rectMask(40, 40, 3, 3, 35, 10));
    add('scattered', 20, 20, grid(20, 20, () => (r() < 0.4 ? [Math.floor(r() * 4) * 60, 5, 5, 255] : null)), polygonMask(20, 20, [{ x: 2, y: 2 }, { x: 18, y: 4 }, { x: 10, y: 17 }]));
    writeFileSync(join(OUT, 'stamps.json'), JSON.stringify({ cases }));
    expect(cases.length).toBe(16);
  });

  it.skipIf(!run)('writes saved selections of pixels', () => {
    const r = seeded(77);
    const covers: { w: number; h: number; cover: number[] }[] = [];
    const add = (w: number, h: number, f: (x: number, y: number, i: number) => number) => covers.push({ w, h, cover: Array.from({ length: w * h }, (_, i) => f(i % w, Math.floor(i / w), i)) });
    add(1, 1, () => 255);
    add(8, 6, () => 0);
    add(8, 6, () => 255);
    add(40, 30, (x, y) => ((x >> 2) + (y >> 2)) % 2 ? 255 : 0);
    add(40, 30, (x, y) => Math.max(0, Math.min(255, Math.round(255 - Math.hypot(x - 20, y - 15) * 14))));
    add(33, 17, () => Math.floor(r() * 256));
    add(200, 200, () => 255);
    add(300, 300, (x) => (x < 150 ? 255 : 0));
    const out = covers.map(({ w, h, cover }) => {
      const c = Uint8Array.from(cover);
      const text = encodeCover(c);
      const entry = savePixels('sel1', '  My   hair  ', maskOf({ id: 'a', name: 'a', kind: 'pixels', width: w, height: h, cover: text })!);
      return { w, h, cover, text, entry, back: Array.from(decodeCover(text, w * h) ?? []), described: describeSaved(entry), mask: maskOut(maskOf(entry)!), wrongSize: decodeCover(text, w * h + 1) === null };
    });
    const bad = ['', '!!!', 'AAAA', encodeCover(Uint8Array.from([1, 2, 3])).slice(0, 2)].map((t) => ({ t, ok: decodeCover(t, 3) !== null }));
    writeFileSync(join(OUT, 'saved.json'), JSON.stringify({ covers: out, bad }));
    expect(out.length).toBe(8);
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
  // Grow, shrink and feather on a bigger grid: a box, a lasso and a soft one already.
  const BW = 30;
  const BH = 22;
  const bases: [string, Mask][] = [
    ['box', rectMask(BW, BH, 5, 4, 20, 14)],
    ['lasso', polygonMask(BW, BH, [{ x: 3, y: 3 }, { x: 22.5, y: 2.2 }, { x: 27, y: 18 }, { x: 10, y: 20 }, { x: 8, y: 9 }])],
    ['edge-touching', rectMask(BW, BH, 0, 0, 12, BH - 1)],
    ['two', combineMasks(rectMask(BW, BH, 2, 2, 8, 8), rectMask(BW, BH, 12, 6, 24, 16), 'add')],
    ['soft', featherMask(rectMask(BW, BH, 6, 5, 22, 15), 6)],
  ];
  const reaches = [-3, 0, 0.4, 0.5, 1, 1.5, 2, 3, 5, 9, 150];
  const edges = bases.flatMap(([name, m]) => [
    ...reaches.map((r) => ({ name, way: 'grow', r, out: maskOut(growMask(m, r)) })),
    ...reaches.map((r) => ({ name, way: 'shrink', r, out: maskOut(growMask(m, -r)) })),
    ...reaches.map((r) => ({ name, way: 'feather', r, out: maskOut(featherMask(m, r)) })),
  ]);
  return { W, H, rects, polys, wands, wandPic, combos, shifts, pix, edges, BW, BH };
}

function unionOf(a: Mask, b: Mask): Mask {
  return combineMasks(a, b, 'add');
}
