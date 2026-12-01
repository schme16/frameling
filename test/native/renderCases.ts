/**
 * The documents and cases behind native/goldens/render: small, focused pictures, each isolating one thing today's renderer
 * (src/core/render.ts) does, so the Rust renderer (native/crates/fl-render) can be held to them one by one. Used by
 * render.gen.test.ts; the pictures themselves come from scripts/native/render-goldens.cjs (real Chromium, software drawing).
 *
 * Left out, and why, is listed in `skipped` and written into cases.json.
 */
import { newDoc, newPixelDrawing, newTilemapDrawing, newTilemapLayer, newPixelLayer, uid } from '../../src/core/doc';
import type { BlendMode, CameraView, LayerEffect, Doc, FillShape, Gradient, InstanceShape, Layer, LayerFolder, PathShape, PathStroke, PixelDrawing, Shape, StrokeShape, SubPath, SymbolDef, Tween } from '../../src/core/format';
import { TILE_FLIP_D, TILE_FLIP_X, TILE_FLIP_Y } from '../../src/core/format';
import { kitchenSinkDoc } from '../../src/export/kitchenSink';
import { defaultValues } from '../../src/effects/model';
import { addTile, ensureTileset, makeCell } from '../../src/tiles/model';
import { particleDocs } from './particlesCases';
import { addVectorLayer, ellipsePath, emptyOf, hold, linePath, rectPath, smoothClosed, stroke, vectorDrawing } from '../../src/templates/build';

export interface Tolerance {
  /** The most one 8-bit channel may differ before a pixel counts as wrong. */
  maxChannel: number;
  /** The share (0 to 1) of pixels allowed to be wrong. */
  maxShare: number;
}

export interface RenderCase {
  name: string;
  /** Key into `docs`. */
  doc: string;
  frame: number;
  scale: number;
  /** The serialisable part of RenderOptions (render.ts): background, includeHidden, camera. */
  options: { background?: boolean; includeHidden?: boolean; camera?: boolean };
  tolerance: Tolerance;
  /** Which phase of the plan the renderer needs to reach before this case can match (3 = the picture, 8 = effects and the rest). */
  phase: 3 | 8;
  /** What the case isolates. */
  group: string;
  note?: string;
}

/** Whole-pixel shapes with no smoothing to disagree about: gradients, blends, pixel layers and tiles. A rounding step of leeway. */
export const FLAT: Tolerance = { maxChannel: 3, maxShare: 0 };
/** Shapes with curved or slanted edges: the smoothing at the edge differs between Skia and tiny-skia, the inside must not. */
export const EDGES: Tolerance = { maxChannel: 40, maxShare: 0.04 };
/** Brush lines and anything built from many small pieces: more edge, so more leeway. */
export const BRUSH: Tolerance = { maxChannel: 48, maxShare: 0.07 };
/** Pictures drawn through a transform that resamples (symbols as pictures, the kitchen sink). */
export const LOOSE: Tolerance = { maxChannel: 56, maxShare: 0.1 };

export interface Skipped {
  name: string;
  why: string;
}

const INK = '#1d1b26';
const RED = '#e5484d';
const GREEN = '#30a46c';
const BLUE = '#3e63dd';
const YELLOW = '#f5c542';
const PURPLE = '#8e4ec6';
const WHITE = '#ffffff';

interface Build {
  docs: Record<string, Doc>;
  cases: RenderCase[];
}

/** A blank document with no layers. `bg` null is a see-through page. */
function mk(name: string, w: number, h: number, o: { length?: number; bg?: string | null } = {}): Doc {
  return emptyOf(newDoc({ name, width: w, height: h, fps: 12, length: o.length ?? 8, background: o.bg === undefined ? WHITE : o.bg }));
}

/** A vector layer holding one drawing for the whole timeline. */
function vec(doc: Doc, name: string, shapes: Shape[], extra: Partial<Layer> = {}): Layer {
  const l = addVectorLayer(doc, name);
  hold(l, vectorDrawing(doc, shapes as never).id, 0, doc.length);
  return Object.assign(l, extra);
}

const rect = (x: number, y: number, w: number, h: number, fill: string, opacity = 1): PathShape => ({ id: uid('s'), type: 'path', paths: [rectPath(x, y, w, h)], fill, stroke: null, opacity });
const line = (pts: [number, number][], st: Partial<PathStroke> & { color: string; width: number }): PathShape => ({
  id: uid('s'),
  type: 'path',
  paths: [linePath(pts)],
  fill: null,
  stroke: { join: 'round', cap: 'round', ...st },
  opacity: 1,
});
const poly = (pts: [number, number][]): SubPath => ({ closed: true, points: pts.map(([x, y]) => ({ x, y })) });
const stops = (...cs: string[]) => cs.map((color, i) => ({ at: cs.length === 1 ? 0 : i / (cs.length - 1), color }));
const grad = (kind: Gradient['kind'], from: [number, number], to: [number, number], ...cs: string[]): Gradient => ({ kind, stops: stops(...cs), from: { x: from[0], y: from[1] }, to: { x: to[0], y: to[1] } });

export function renderCases(): { docs: Record<string, Doc>; cases: RenderCase[]; skipped: Skipped[] } {
  const b: Build = { docs: {}, cases: [] };
  const skipped: Skipped[] = [];
  const add = (key: string, doc: Doc) => (b.docs[key] = doc);
  /** A case. `doc` defaults to a document of the same name. */
  const C = (name: string, group: string, o: Partial<Omit<RenderCase, 'name' | 'group'>> & { note?: string } = {}) =>
    b.cases.push({ name, group, doc: o.doc ?? name, frame: o.frame ?? 0, scale: o.scale ?? 1, options: o.options ?? {}, tolerance: o.tolerance ?? EDGES, phase: o.phase ?? 3, ...(o.note ? { note: o.note } : {}) });

  // ------------------------------------------------------------------------------------------ fills and paths
  {
    const d = mk('fill-shape', 96, 96);
    const blob: FillShape = { id: uid('f'), type: 'fill', paths: [smoothClosed([[20, 30], [48, 14], [78, 30], [70, 70], [40, 80], [18, 62]])], color: BLUE, opacity: 0.8 };
    vec(d, 'fill', [blob]);
    add('fill-shape', d);
    C('fill-shape', 'fills', { note: 'A paint-bucket fill with curved edges at 80 percent shape opacity.' });
  }
  {
    const d = mk('fill-shape-hole', 96, 96);
    const holed: FillShape = { id: uid('f'), type: 'fill', paths: [rectPath(10, 10, 76, 76), ellipsePath(48, 48, 22, 22)], color: GREEN, opacity: 1 };
    vec(d, 'fill', [holed]);
    add('fill-shape-hole', d);
    C('fill-shape-hole', 'fills', { note: 'A fill with a hole: even-odd, which is the only rule the format uses.' });
  }
  {
    const d = mk('path-fill-stroke', 96, 96);
    vec(d, 'p', [{ id: uid('s'), type: 'path', paths: [ellipsePath(48, 48, 34, 26)], fill: YELLOW, stroke: { color: INK, width: 6, join: 'round', cap: 'round' }, opacity: 1 }]);
    add('path-fill-stroke', d);
    C('path-fill-stroke', 'fills', { note: 'An ellipse of four curves with a fill and a plain 6 px outline.' });
  }
  {
    const d = mk('path-evenodd-holes', 96, 96);
    // Three nested squares, all the same way round: nonzero would fill all of them, even-odd leaves the middle ring out and the centre in.
    vec(d, 'p', [{ id: uid('s'), type: 'path', paths: [rectPath(6, 6, 84, 84), rectPath(22, 22, 52, 52), rectPath(36, 36, 24, 24)], fill: PURPLE, stroke: null, opacity: 1 }]);
    add('path-evenodd-holes', d);
    C('path-evenodd-holes', 'fills', { tolerance: FLAT, note: 'Nested outlines wound the same way: even-odd gives ring, gap, centre (nonzero would be solid).' });
  }
  {
    const d = mk('path-opposite-winding', 96, 96);
    const inner = rectPath(30, 30, 36, 36);
    inner.points.reverse();
    vec(d, 'p', [{ id: uid('s'), type: 'path', paths: [rectPath(10, 10, 76, 76), inner], fill: RED, stroke: null, opacity: 1 }]);
    add('path-opposite-winding', d);
    C('path-opposite-winding', 'fills', { tolerance: FLAT, note: 'A hole wound the opposite way: the same picture as the same-way one, because the rule is even-odd.' });
  }
  {
    const d = mk('path-open-curve', 96, 96);
    vec(d, 'p', [
      {
        id: uid('s'),
        type: 'path',
        paths: [{ closed: false, points: [{ x: 10, y: 80 }, { x: 48, y: 48, c1: { x: 10, y: 20 }, c2: { x: 40, y: 10 } }, { x: 86, y: 16, c1: { x: 60, y: 90 }, c2: { x: 80, y: 60 } }] }],
        fill: null,
        stroke: { color: BLUE, width: 5, join: 'round', cap: 'round' },
        opacity: 1,
      },
    ]);
    add('path-open-curve', d);
    C('path-open-curve', 'fills', { note: 'An open line of two cubic curves, stroke only.' });
  }

  // ------------------------------------------------------------------------------------------ brush strokes
  {
    const d = mk('stroke-simulated', 128, 80);
    vec(d, 's', [stroke([[12, 60], [40, 20], [70, 60], [100, 20], [118, 50]], INK, 12, { thinning: 0.6 })]);
    add('stroke-simulated', d);
    C('stroke-simulated', 'strokes', { tolerance: BRUSH, note: 'A freehand line with every pressure at 0.5, so widths come from the made-up speed (perfect-freehand simulatePressure).' });
  }
  {
    const d = mk('stroke-pressure', 128, 80);
    const pts = Array.from({ length: 24 }, (_, i) => ({ x: 10 + i * 4.8, y: 40 + Math.sin(i / 3.5) * 22, p: 0.1 + 0.9 * Math.sin((i / 23) * Math.PI) }));
    const s: StrokeShape = { id: uid('k'), type: 'stroke', points: pts, brush: { size: 16, thinning: 0.7, smoothing: 0.5, streamline: 0.4, taperStart: 0, taperEnd: 0, capStart: true, capEnd: true }, realPressure: true, color: RED, opacity: 1 };
    vec(d, 's', [s]);
    add('stroke-pressure', d);
    C('stroke-pressure', 'strokes', { tolerance: BRUSH, note: 'Real pen pressure rising and falling, kept as it is.' });
  }
  {
    const d = mk('stroke-taper', 128, 80);
    const s = stroke([[10, 40], [40, 20], [80, 60], [118, 36]], PURPLE, 18, { taperStart: 30, taperEnd: 40, thinning: 0 });
    vec(d, 's', [s]);
    add('stroke-taper', d);
    C('stroke-taper', 'strokes', { tolerance: BRUSH, note: 'Taper at both ends, constant pressure.' });
  }
  {
    const d = mk('stroke-flat-caps', 128, 80);
    const s = stroke([[14, 40], [64, 40], [114, 40]], GREEN, 20, { thinning: 0 });
    s.brush.capStart = false;
    s.brush.capEnd = false;
    vec(d, 's', [s]);
    add('stroke-flat-caps', d);
    C('stroke-flat-caps', 'strokes', { tolerance: BRUSH, note: 'Flat (not round) ends on a straight line.' });
  }
  {
    const d = mk('stroke-opacity-overlap', 128, 80);
    vec(d, 's', [stroke([[14, 20], [114, 60]], BLUE, 20, { opacity: 0.5, thinning: 0 }), stroke([[14, 60], [114, 20]], RED, 20, { opacity: 0.5, thinning: 0 })]);
    add('stroke-opacity-overlap', d);
    C('stroke-opacity-overlap', 'strokes', { tolerance: BRUSH, note: 'Two half-opaque lines crossing: each shape is blended on its own.' });
  }

  // ------------------------------------------------------------------------------------------ line styles
  {
    const d = mk('linestyle-dash', 128, 96);
    vec(d, 'p', [
      line([[10, 16], [118, 16]], { color: INK, width: 6, cap: 'butt', dash: [3, 2] }),
      line([[10, 40], [118, 40]], { color: BLUE, width: 6, cap: 'round', dash: [1, 1.5] }),
      line([[10, 64], [118, 64]], { color: RED, width: 6, cap: 'square', dash: [2, 2], dashOffset: 1 }),
      line([[10, 86], [118, 86]], { color: GREEN, width: 4, cap: 'round', dash: [0.01, 2] }),
    ]);
    add('linestyle-dash', d);
    C('linestyle-dash', 'linestyles', { tolerance: BRUSH, note: 'Dash lengths are in line widths: butt, round, square with an offset, and a dotted line (a dash of about 0 with round caps).' });
  }
  {
    const d = mk('linestyle-caps', 128, 96);
    vec(d, 'p', [
      line([[20, 16], [108, 16]], { color: INK, width: 14, cap: 'butt' }),
      line([[20, 48], [108, 48]], { color: BLUE, width: 14, cap: 'round' }),
      line([[20, 80], [108, 80]], { color: RED, width: 14, cap: 'square' }),
    ]);
    add('linestyle-caps', d);
    C('linestyle-caps', 'linestyles', { tolerance: EDGES, note: 'Butt, round and square caps on a thick straight line.' });
  }
  {
    const d = mk('linestyle-joins', 144, 96);
    const zig = (x: number): [number, number][] => [[x, 80], [x + 16, 16], [x + 32, 80]];
    vec(d, 'p', [
      line(zig(8), { color: INK, width: 12, join: 'miter', cap: 'butt' }),
      line(zig(56), { color: BLUE, width: 12, join: 'round', cap: 'butt' }),
      line(zig(104), { color: RED, width: 12, join: 'bevel', cap: 'butt' }),
    ]);
    add('linestyle-joins', d);
    C('linestyle-joins', 'linestyles', { tolerance: EDGES, note: 'Miter, round and bevel joins at a sharp corner.' });
  }
  {
    const d = mk('linestyle-arrows', 128, 112);
    vec(d, 'p', [
      line([[12, 16], [96, 16]], { color: INK, width: 4, cap: 'butt', arrowEnd: 'triangle' }),
      line([[12, 44], [96, 44]], { color: BLUE, width: 4, cap: 'butt', arrowStart: 'open', arrowEnd: 'open', arrowSize: 3 }),
      line([[12, 72], [96, 72]], { color: RED, width: 4, cap: 'butt', arrowStart: 'dot', arrowEnd: 'bar' }),
      line([[12, 98], [96, 98]], { color: GREEN, width: 3, cap: 'butt', arrowEnd: 'triangle', arrowSize: 6, dash: [3, 2] }),
    ]);
    add('linestyle-arrows', d);
    C('linestyle-arrows', 'linestyles', { tolerance: EDGES, note: 'Arrow heads: triangle, open, dot and bar, a different size, and one on a dashed line.' });
  }
  {
    const d = mk('linestyle-widths', 128, 80);
    vec(d, 'p', [
      line([[10, 40], [40, 20], [80, 60], [118, 40]], { color: PURPLE, width: 14, cap: 'round', widths: [{ at: 0, w: 0.2 }, { at: 0.5, w: 1 }, { at: 1, w: 0.1 }] }),
    ]);
    add('linestyle-widths', d);
    C('linestyle-widths', 'linestyles', { tolerance: BRUSH, note: 'Width stops along the line: thin, full, thin.' });
  }
  {
    const d = mk('linestyle-closed-dash', 96, 96);
    vec(d, 'p', [{ id: uid('s'), type: 'path', paths: [ellipsePath(48, 48, 36, 36)], fill: null, stroke: { color: INK, width: 5, join: 'round', cap: 'butt', dash: [2, 1.5], dashOffset: 0.5 }, opacity: 1 }]);
    add('linestyle-closed-dash', d);
    C('linestyle-closed-dash', 'linestyles', { tolerance: BRUSH, note: 'A dashed closed outline (a circle), with an offset into the pattern.' });
  }

  // ------------------------------------------------------------------------------------------ trims
  {
    const d = mk('trim-stroke', 128, 80);
    const s = stroke([[12, 60], [40, 20], [70, 60], [100, 20], [118, 50]], INK, 12, { thinning: 0 });
    s.trim = { start: 15, end: 75, offset: 0 };
    vec(d, 's', [s]);
    add('trim-stroke', d);
    C('trim-stroke', 'trims', { tolerance: BRUSH, note: 'A brush line showing only 15 to 75 percent of its length, with round tips where it is cut.' });
  }
  {
    const d = mk('trim-stroke-offset', 128, 80);
    const s = stroke([[12, 60], [40, 20], [70, 60], [100, 20], [118, 50]], RED, 12, { thinning: 0 });
    s.trim = { start: 0, end: 30, offset: 40 };
    vec(d, 's', [s]);
    add('trim-stroke-offset', d);
    C('trim-stroke-offset', 'trims', { tolerance: BRUSH, note: 'A 30 percent window slid 40 percent along an open line.' });
  }
  {
    const d = mk('trim-path-stroke', 96, 96);
    vec(d, 'p', [{ id: uid('s'), type: 'path', paths: [ellipsePath(48, 48, 34, 34)], fill: null, stroke: { color: BLUE, width: 7, join: 'round', cap: 'round', trim: { start: 0, end: 60, offset: 25 } }, opacity: 1 }]);
    add('trim-path-stroke', d);
    C('trim-path-stroke', 'trims', { tolerance: BRUSH, note: 'An outline trimmed to 60 percent and wrapped round a closed circle by an offset of 25.' });
  }

  // ------------------------------------------------------------------------------------------ tips
  const tipped = (name: string, kind: NonNullable<StrokeShape['brush']['tip']>, color: string, size = 16, note?: string) => {
    const d = mk(name, 128, 80);
    const s = stroke([[12, 56], [40, 22], [70, 56], [100, 22], [118, 44]], color, size, { thinning: 0 });
    s.brush.tip = kind;
    vec(d, 's', [s]);
    add(name, d);
    C(name, 'tips', { tolerance: BRUSH, ...(note ? { note } : {}) });
  };
  tipped('tip-stamp-star', { kind: 'stamp', shape: 'star', spacing: 1.1, angle: 'follow', seed: 7 }, PURPLE, 16, 'Stars stamped along the line, turning with it.');
  tipped('tip-stamp-dot-jitter', { kind: 'stamp', shape: 'dot', spacing: 0.8, jitter: 0.5, scatter: 0.4, seed: 11 }, RED, 14, 'Dots with size jitter and scatter, from a fixed seed.');
  tipped('tip-nib', { kind: 'nib', roundness: 0.25, nibAngle: 35, angle: 'upright' }, INK, 18, 'A flat calligraphy nib at a fixed 35 degrees.');
  tipped('tip-chalk', { kind: 'chalk', amount: 0.6, grain: 1, seed: 5 }, BLUE, 16, 'Chalk made of tiny shapes (no dry medium, so no paper tooth).');
  tipped('tip-watercolour', { kind: 'watercolour', amount: 0.5, seed: 3 }, GREEN, 18, 'A watercolour line with a darker edge.');
  tipped('tip-bristle', { kind: 'bristle', count: 12, stiffness: 0.6, amount: 0.2, tone: 0.3, seed: 9 }, YELLOW, 22, 'A bristle brush: many thin lines, a few gaps.');

  // ------------------------------------------------------------------------------------------ gradients
  const gradCase = (name: string, g: Gradient, note: string, shape: 'fill' | 'path' | 'stroke' = 'fill') => {
    const d = mk(name, 96, 96);
    if (shape === 'fill') vec(d, 'g', [{ id: uid('f'), type: 'fill', paths: [rectPath(0, 0, 96, 96)], color: g.stops[0].color, opacity: 1, gradient: g }]);
    else if (shape === 'path') vec(d, 'g', [{ id: uid('s'), type: 'path', paths: [rectPath(0, 0, 96, 96)], fill: g.stops[0].color, stroke: null, opacity: 1, fillGradient: g }]);
    else vec(d, 'g', [{ id: uid('s'), type: 'path', paths: [rectPath(16, 16, 64, 64)], fill: null, stroke: { color: INK, width: 16, join: 'miter', cap: 'butt' }, opacity: 1, strokeGradient: g }]);
    add(name, d);
    C(name, 'gradients', { tolerance: shape === 'stroke' ? EDGES : { maxChannel: 6, maxShare: 0.005 }, note });
  };
  gradCase('gradient-linear', grad('linear', [10, 10], [86, 86], RED, YELLOW, BLUE), 'Linear, three stops, on a diagonal.');
  gradCase('gradient-linear-hold', grad('linear', [30, 48], [66, 48], '#000000', WHITE), 'Linear over a short span: the first colour holds before it, the last after.');
  gradCase('gradient-radial', grad('radial', [48, 48], [48, 90], WHITE, GREEN, INK), 'Radial from the middle out.');
  gradCase('gradient-diamond', grad('diamond', [48, 48], [48, 84], YELLOW, RED, PURPLE), 'Diamond: a square turned on its corner (drawn as four gradients).');
  gradCase('gradient-angular', grad('angular', [48, 48], [90, 48], RED, YELLOW, GREEN, BLUE, RED), 'Angular (conic): once round, clockwise from the handle.');
  gradCase('gradient-path-fill', grad('linear', [0, 0], [96, 0], PURPLE, YELLOW), 'The fillGradient of a path shape (not a fill shape).', 'path');
  gradCase('gradient-stroke', grad('linear', [16, 16], [80, 80], RED, BLUE), 'A strokeGradient on a thick square outline.', 'stroke');
  {
    const d = mk('gradient-alpha-stops', 96, 96);
    vec(d, 'bg', [rect(0, 0, 48, 96, INK), rect(48, 0, 48, 96, WHITE)]);
    vec(d, 'g', [{ id: uid('f'), type: 'fill', paths: [rectPath(0, 0, 96, 96)], color: RED, opacity: 0.8, gradient: grad('linear', [0, 0], [96, 0], '#e5484d00', '#e5484dff') }]);
    add('gradient-alpha-stops', d);
    C('gradient-alpha-stops', 'gradients', { tolerance: { maxChannel: 6, maxShare: 0.005 }, note: 'A gradient from see-through to solid at 80 percent shape opacity, over a dark and a light half.' });
  }

  // ------------------------------------------------------------------------------------------ layers: opacity, order, hidden
  {
    const d = mk('layer-opacity', 96, 96);
    vec(d, 'under', [rect(0, 0, 96, 48, INK)]);
    vec(d, 'half', [rect(10, 10, 50, 50, RED), rect(36, 36, 50, 50, BLUE)], { opacity: 0.5 });
    add('layer-opacity', d);
    C('layer-opacity', 'layers', { tolerance: FLAT, note: 'A layer at 50 percent holding two overlapping shapes: the overlap does not show through (the layer fades as one picture).' });
  }
  {
    const d = mk('layer-opacity-and-shape', 96, 96);
    vec(d, 'half', [rect(10, 10, 50, 50, RED, 0.5), rect(36, 36, 50, 50, BLUE, 0.5)], { opacity: 0.5 });
    add('layer-opacity-and-shape', d);
    C('layer-opacity-and-shape', 'layers', { tolerance: FLAT, note: 'Shape opacity 50 percent inside a layer at 50 percent: the two multiply.' });
  }
  {
    const d = mk('layer-hidden', 96, 96);
    vec(d, 'a', [rect(10, 10, 50, 50, RED)]);
    vec(d, 'hidden', [rect(30, 30, 50, 50, BLUE)], { visible: false });
    vec(d, 'c', [rect(60, 10, 26, 26, GREEN)]);
    add('layer-hidden', d);
    C('layer-hidden', 'layers', { tolerance: FLAT, note: 'The middle layer is hidden and left out.' });
    C('layer-hidden-included', 'layers', { doc: 'layer-hidden', tolerance: FLAT, options: { includeHidden: true }, note: 'includeHidden: the same document with the hidden layer drawn.' });
  }
  {
    const d = mk('layer-order-and-cels', 96, 96, { length: 6 });
    // Layer 0 is at the back. A layer with a drawing from frame 2 only, and a gap before it.
    vec(d, 'back', [rect(0, 0, 96, 96, '#eef2ff')]);
    const l = addVectorLayer(d, 'late');
    hold(l, vectorDrawing(d, [rect(20, 20, 40, 40, RED)]).id, 2, 2);
    hold(l, vectorDrawing(d, [rect(36, 36, 40, 40, BLUE)]).id, 4, 2);
    add('layer-order-and-cels', d);
    C('layer-order-and-cels-f0', 'layers', { doc: 'layer-order-and-cels', frame: 0, tolerance: FLAT, note: 'Before the layer has a drawing: only the back layer.' });
    C('layer-order-and-cels-f3', 'layers', { doc: 'layer-order-and-cels', frame: 3, tolerance: FLAT, note: 'The second frame of the first drawing held on twos.' });
    C('layer-order-and-cels-f5', 'layers', { doc: 'layer-order-and-cels', frame: 5, tolerance: FLAT, note: 'The next drawing.' });
  }
  {
    const d = mk('cel-offset', 96, 96, { length: 4 });
    const l = addVectorLayer(d, 'moved');
    hold(l, vectorDrawing(d, [rect(10, 10, 30, 30, RED)]).id, 0, 4);
    l.cels[0].offset = { x: 20, y: 30 };
    add('cel-offset', d);
    C('cel-offset', 'layers', { tolerance: FLAT, note: 'A key moved by an offset of (20, 30) without a new drawing.' });
  }

  // ------------------------------------------------------------------------------------------ blend modes
  const modes: BlendMode[] = ['normal', 'multiply', 'screen', 'overlay', 'darken', 'lighten', 'color-dodge', 'color-burn', 'hard-light', 'soft-light', 'difference', 'exclusion', 'hue', 'saturation', 'color', 'luminosity', 'add', 'linear-dodge', 'subtract', 'divide'];
  for (const mode of modes) {
    const name = `blend-${mode}`;
    const d = mk(name, 64, 64, { bg: null });
    // A backdrop on the left two thirds (a ramp and colour bands), and a top layer that spills past it onto nothing.
    vec(d, 'under', [
      { id: uid('f'), type: 'fill', paths: [rectPath(0, 0, 42, 32)], color: '#000000', opacity: 1, gradient: grad('linear', [0, 0], [42, 0], '#000000', '#ffffff') },
      rect(0, 32, 14, 32, '#d04040'),
      rect(14, 32, 14, 32, '#40a050'),
      rect(28, 32, 14, 32, '#4060d0'),
    ]);
    vec(d, 'over', [rect(8, 8, 28, 28, '#d9a030'), rect(20, 24, 40, 32, '#7040b0')], { blend: mode });
    add(name, d);
    C(name, 'blends', { tolerance: { maxChannel: 4, maxShare: 0.002 }, note: `Layer blend '${mode}' over a ramp and colour bands, spilling onto see-through where there is nothing under it.` });
  }
  {
    const d = mk('blend-opacity-multiply', 64, 64);
    vec(d, 'under', [rect(0, 0, 64, 32, '#4060d0'), rect(0, 32, 64, 32, '#d9a030')]);
    vec(d, 'over', [rect(8, 8, 48, 48, '#d04040')], { blend: 'multiply', opacity: 0.6 });
    add('blend-opacity-multiply', d);
    C('blend-opacity-multiply', 'blends', { tolerance: { maxChannel: 4, maxShare: 0.002 }, note: 'Multiply on a layer at 60 percent.' });
  }
  {
    const d = mk('blend-clip-to-below', 64, 64, { bg: null });
    vec(d, 'base', [{ id: uid('s'), type: 'path', paths: [ellipsePath(32, 32, 22, 22)], fill: '#4060d0', stroke: null, opacity: 1 }]);
    vec(d, 'clipped', [rect(0, 24, 64, 20, RED)], { clipToBelow: true });
    add('blend-clip-to-below', d);
    C('blend-clip-to-below', 'blends', { tolerance: EDGES, note: 'A layer clipped to the one below: shows only where the circle has drawing.' });
  }
  {
    const mask = (m: 'show' | 'hide') => {
      const d = mk(`blend-mask-${m}`, 64, 64);
      vec(d, 'under', [rect(0, 0, 64, 64, '#4060d0')]);
      vec(d, 'mask', [{ id: uid('s'), type: 'path', paths: [ellipsePath(32, 32, 20, 20)], fill: '#000000', stroke: null, opacity: 1 }], { mask: m });
      add(`blend-mask-${m}`, d);
      C(`blend-mask-${m}`, 'blends', { tolerance: EDGES, note: `A mask layer set to '${m}': its drawing ${m === 'show' ? 'shows' : 'hides'} the layers under it.` });
    };
    mask('show');
    mask('hide');
  }

  // ------------------------------------------------------------------------------------------ folders
  const folder = (id: string, o: Partial<LayerFolder> = {}): LayerFolder => ({ id, name: id, visible: true, opacity: 1, ...o });
  {
    const d = mk('folder-opacity', 96, 96);
    d.folders = { f: folder('f', { opacity: 0.5 }) };
    vec(d, 'under', [rect(0, 0, 96, 48, INK)]);
    vec(d, 'a', [rect(10, 10, 50, 50, RED)], { folder: 'f' });
    vec(d, 'b', [rect(36, 36, 50, 50, BLUE)], { folder: 'f' });
    add('folder-opacity', d);
    C('folder-opacity', 'folders', { tolerance: FLAT, note: 'Two layers in a folder at 50 percent: they fade as one picture, so the overlap is solid blue.' });
  }
  {
    const d = mk('folder-nested', 96, 96);
    d.folders = { outer: folder('outer', { opacity: 0.8 }), inner: folder('inner', { opacity: 0.5, parent: 'outer', blend: 'multiply' }) };
    vec(d, 'under', [rect(0, 0, 96, 96, '#f5c542'), rect(0, 48, 96, 48, '#8bc4f0')]);
    vec(d, 'a', [rect(10, 10, 50, 50, RED)], { folder: 'inner' });
    vec(d, 'b', [rect(36, 36, 50, 50, BLUE)], { folder: 'inner', opacity: 0.7 });
    vec(d, 'c', [rect(60, 6, 28, 28, GREEN)], { folder: 'outer' });
    add('folder-nested', d);
    C('folder-nested', 'folders', { tolerance: { maxChannel: 4, maxShare: 0.002 }, note: 'A folder inside a folder: the inner one multiplies at 50 percent, the outer fades at 80, a layer inside is at 70 itself.' });
  }
  {
    const d = mk('folder-hidden', 96, 96);
    d.folders = { f: folder('f', { visible: false }) };
    vec(d, 'a', [rect(10, 10, 50, 50, RED)], { folder: 'f' });
    vec(d, 'b', [rect(40, 40, 40, 40, BLUE)]);
    add('folder-hidden', d);
    C('folder-hidden', 'folders', { tolerance: FLAT, note: 'A hidden folder takes its layers with it.' });
  }

  // ------------------------------------------------------------------------------------------ pixel layers
  const pixelDoc = (name: string, size: number, art: number, pixelSize: number, o: { x?: number; y?: number; opacity?: number; bg?: string | null } = {}) => {
    const d = mk(name, size, size, { bg: o.bg });
    const l = newPixelLayer('px', pixelSize);
    d.layers.push(l);
    const pd = newPixelDrawing(art, art);
    for (let y = 0; y < art; y++)
      for (let x = 0; x < art; x++) {
        const edge = x === 0 || y === 0 || x === art - 1 || y === art - 1;
        const diag = x === y;
        const c: [number, number, number, number] = edge ? [29, 27, 38, 255] : diag ? [229, 72, 77, 255] : (x + y) % 2 ? [62, 99, 221, 255] : x > art / 2 ? [48, 164, 108, 128] : [0, 0, 0, 0];
        pd.pixels.set(c, (y * art + x) * 4);
      }
    if (o.x || o.y) {
      pd.x = o.x ?? 0;
      pd.y = o.y ?? 0;
    }
    d.drawings[pd.id] = pd;
    hold(l, pd.id, 0, d.length);
    if (o.opacity !== undefined) l.opacity = o.opacity;
    add(name, d);
  };
  pixelDoc('pixel-size-1', 32, 16, 1, { x: 8, y: 8 });
  C('pixel-size-1', 'pixels', { tolerance: FLAT, note: 'A 16 x 16 pixel drawing at pixel size 1, placed at art pixel (8, 8), with solid, half see-through and empty pixels.' });
  pixelDoc('pixel-size-4', 64, 12, 4, { x: 2, y: 2 });
  C('pixel-size-4', 'pixels', { tolerance: FLAT, note: 'A 12 x 12 drawing at pixel size 4: every art pixel is a 4 x 4 block, edges not smoothed.' });
  pixelDoc('pixel-size-3', 48, 10, 3, { x: 3, y: 1 });
  C('pixel-size-3', 'pixels', { tolerance: FLAT, note: 'Pixel size 3 (not a power of two) with an art offset.' });
  pixelDoc('pixel-layer-opacity', 64, 12, 4, { x: 2, y: 2, opacity: 0.5 });
  C('pixel-layer-opacity', 'pixels', { tolerance: FLAT, note: 'A pixel layer at 50 percent over the white page.' });
  pixelDoc('pixel-transparent-page', 64, 12, 4, { x: 2, y: 2, bg: null });
  C('pixel-transparent-page', 'pixels', { tolerance: FLAT, note: 'Half see-through pixels on a see-through page: the alpha stays as it is.' });
  C('pixel-size-4-scale-2', 'pixels', { doc: 'pixel-size-4', scale: 2, tolerance: FLAT, note: 'The same drawing at scale 2: blocks stay hard-edged (image smoothing is off).' });

  // ------------------------------------------------------------------------------------------ tilemaps
  {
    const d = mk('tilemap', 64, 48, { length: 4 });
    ensureTileset(d, 8, 8);
    const tile = (name: string, paint: (x: number, y: number) => [number, number, number, number]) => {
      const t = addTile(d, { name });
      const pd = d.drawings[t.frames[0].drawingId] as PixelDrawing;
      for (let y = 0; y < 8; y++) for (let x = 0; x < 8; x++) pd.pixels.set(paint(x, y), (y * 8 + x) * 4);
      return t;
    };
    const grass = tile('grass', (x, y) => (y < 2 ? [48, 164, 108, 255] : [139, 94, 60, 255]));
    const arrow = tile('arrow', (x, y) => (x === 0 || y === 0 || x === y ? [229, 72, 77, 255] : x > y ? [245, 197, 66, 255] : [0, 0, 0, 0]));
    const water = tile('water', (x, y) => ((x + y) % 4 < 2 ? [62, 99, 221, 255] : [92, 129, 241, 255]));
    const water2 = newPixelDrawing(8, 8);
    for (let y = 0; y < 8; y++) for (let x = 0; x < 8; x++) water2.pixels.set((x + y) % 4 < 2 ? [92, 129, 241, 255] : [62, 99, 221, 255], (y * 8 + x) * 4);
    d.drawings[water2.id] = water2;
    water.frames = [{ drawingId: water.frames[0].drawingId, duration: 2 }, { drawingId: water2.id, duration: 2 }];
    const layer = newTilemapLayer('map', 1);
    d.layers.push(layer);
    const map = newTilemapDrawing(8, 6);
    for (let x = 0; x < 8; x++) map.cells[5 * 8 + x] = makeCell(grass.key);
    for (let x = 2; x < 6; x++) map.cells[4 * 8 + x] = makeCell(water.key);
    map.cells[1 * 8 + 1] = makeCell(arrow.key);
    map.cells[1 * 8 + 2] = makeCell(arrow.key, TILE_FLIP_X);
    map.cells[1 * 8 + 3] = makeCell(arrow.key, TILE_FLIP_Y);
    map.cells[1 * 8 + 4] = makeCell(arrow.key, TILE_FLIP_X | TILE_FLIP_Y);
    map.cells[2 * 8 + 1] = makeCell(arrow.key, TILE_FLIP_D);
    map.cells[2 * 8 + 2] = makeCell(arrow.key, TILE_FLIP_D | TILE_FLIP_X);
    map.cells[2 * 8 + 3] = makeCell(arrow.key, TILE_FLIP_D | TILE_FLIP_Y);
    map.cells[2 * 8 + 4] = makeCell(arrow.key, TILE_FLIP_D | TILE_FLIP_X | TILE_FLIP_Y);
    d.drawings[map.id] = map;
    hold(layer, map.id, 0, 4);
    add('tilemap', d);
    C('tilemap-f0', 'tilemaps', { doc: 'tilemap', frame: 0, tolerance: FLAT, note: 'An 8 x 6 map of 8 px tiles: a grass row, a water row, and an arrow tile in all eight flip and turn combinations.' });
    C('tilemap-f2', 'tilemaps', { doc: 'tilemap', frame: 2, tolerance: FLAT, note: 'Two frames on, the animated water tile has moved to its second picture.' });
    C('tilemap-scale-2', 'tilemaps', { doc: 'tilemap', frame: 0, scale: 2, tolerance: FLAT, note: 'The same map at scale 2.' });

    const d2 = mk('tilemap-pixel-size-2', 64, 48, { length: 1 });
    d2.tileset = JSON.parse(JSON.stringify(d.tileset));
    for (const t of d2.tileset!.tiles) for (const f of t.frames) d2.drawings[f.drawingId] = d.drawings[f.drawingId];
    const l2 = newTilemapLayer('map', 2);
    d2.layers.push(l2);
    const m2 = newTilemapDrawing(4, 3);
    m2.cells[0] = makeCell(grass.key);
    m2.cells[1] = makeCell(arrow.key, TILE_FLIP_X);
    m2.cells[6] = makeCell(water.key);
    m2.cells[11] = makeCell(arrow.key, TILE_FLIP_D | TILE_FLIP_X);
    d2.drawings[m2.id] = m2;
    hold(l2, m2.id, 0, 1);
    add('tilemap-pixel-size-2', d2);
    C('tilemap-pixel-size-2', 'tilemaps', { tolerance: FLAT, note: 'A map on a layer with pixel size 2: each tile pixel is 2 x 2 on the page, 16 px tiles.' });
  }

  // ------------------------------------------------------------------------------------------ symbols and tweens
  const symbolDoc = (name: string, length = 8) => {
    const d = mk(name, 128, 96, { length });
    // A symbol of two frames: a red square with a mark, then a blue circle. Origin in its middle.
    const sq = vectorDrawing(d, [rect(-16, -16, 32, 32, RED), rect(-4, -16, 8, 14, INK)]);
    const ci = vectorDrawing(d, [{ id: uid('s'), type: 'path', paths: [ellipsePath(0, 0, 16, 16)], fill: BLUE, stroke: { color: INK, width: 3, join: 'round', cap: 'round' }, opacity: 1 }]);
    const sl: Layer = { id: uid('l'), name: 'inside', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [] };
    hold(sl, sq.id, 0, 2);
    hold(sl, ci.id, 2, 2);
    const def: SymbolDef = { id: 'sym', name: 'Thing', layers: [sl], length: 4, origin: { x: 0, y: 0 } };
    d.symbols = { sym: def };
    return d;
  };
  const inst = (x: number, y: number, o: Partial<InstanceShape> & { rotation?: number; scale?: number; skew?: number } = {}): InstanceShape => ({
    id: 'inst-1',
    type: 'instance',
    symbolId: 'sym',
    transform: { x, y, scaleX: o.scale ?? 1, scaleY: o.scale ?? 1, rotation: o.rotation ?? 0, skew: o.skew ?? 0 },
    opacity: o.opacity ?? 1,
    play: o.play ?? 'loop',
    firstFrame: o.firstFrame ?? 0,
    ...(o.tint ? { tint: o.tint } : {}),
  });
  {
    const d = symbolDoc('symbol-static');
    vec(d, 'insts', [inst(30, 30), inst(64, 30, { scale: 1.5, rotation: 30 }), inst(100, 30, { skew: 25, opacity: 0.5 }), inst(30, 70, { tint: { color: YELLOW, amount: 0.5 } }), inst(64, 70, { firstFrame: 2 }), inst(100, 70, { scale: 0.6, rotation: -45, firstFrame: 3 })]);
    add('symbol-static', d);
    C('symbol-static', 'symbols', { tolerance: LOOSE, note: 'Six copies of one symbol: plain, scaled and turned, skewed at half opacity, tinted, on its second frame, shrunk and turned.' });
  }
  {
    const d = symbolDoc('symbol-play-modes', 8);
    vec(d, 'insts', [inst(30, 30, { play: 'loop' }), inst(64, 30, { play: 'once' }), inst(100, 30, { play: 'single', firstFrame: 1 }), inst(30, 70, { play: 'loop', firstFrame: 3 })]);
    add('symbol-play-modes', d);
    for (const f of [1, 2, 5]) C(`symbol-play-modes-f${f}`, 'symbols', { doc: 'symbol-play-modes', frame: f, tolerance: LOOSE, note: `Frame ${f}: a looping copy, a play-once copy (holds its last frame), a single-frame copy, and a loop that starts on frame 3.` });
  }
  {
    const d = symbolDoc('tween-classic', 9);
    const l = addVectorLayer(d, 'move');
    const k0 = vectorDrawing(d, [inst(24, 48, { play: 'single' })] as never);
    const k1 = vectorDrawing(d, [inst(104, 48, { play: 'single', scale: 1.6, rotation: 120, opacity: 0.4, tint: { color: GREEN, amount: 0.6 } })] as never);
    const tw: Tween = { ease: 'easeInOut', spin: 1 };
    l.cels.push({ id: uid('c'), start: 0, length: 8, drawingId: k0.id, tween: tw });
    l.cels.push({ id: uid('c'), start: 8, length: 1, drawingId: k1.id });
    add('tween-classic', d);
    for (const f of [0, 2, 4, 6]) C(`tween-classic-f${f}`, 'tweens', { doc: 'tween-classic', frame: f, tolerance: LOOSE, note: `Frame ${f} of an 8 frame move with ease in and out, a turn and a half, growing, fading and tinting.` });
  }
  {
    const d = symbolDoc('tween-linear-path', 9);
    const l = addVectorLayer(d, 'path');
    const k0 = vectorDrawing(d, [inst(20, 70, { play: 'single' })] as never);
    const k1 = vectorDrawing(d, [inst(108, 70, { play: 'single' })] as never);
    l.cels.push({ id: uid('c'), start: 0, length: 8, drawingId: k0.id, tween: { ease: 'linear', path: { orient: true, points: [{ x: 20, y: 70 }, { x: 64, y: 16, c1: { x: 30, y: 20 }, c2: { x: 40, y: 10 } }, { x: 108, y: 70, c1: { x: 90, y: 20 }, c2: { x: 100, y: 40 } }] } } });
    l.cels.push({ id: uid('c'), start: 8, length: 1, drawingId: k1.id });
    add('tween-linear-path', d);
    C('tween-linear-path-f3', 'tweens', { doc: 'tween-linear-path', frame: 3, tolerance: LOOSE, note: 'Frame 3 along a curved motion path, turning to face along it.' });
    C('tween-linear-path-f6', 'tweens', { doc: 'tween-linear-path', frame: 6, tolerance: LOOSE, note: 'Frame 6 of the same path.' });
  }
  {
    const d = mk('tween-cel-offset', 96, 96, { length: 5 });
    const l = addVectorLayer(d, 'off');
    const k0 = vectorDrawing(d, [rect(10, 10, 24, 24, RED)]);
    const k1 = vectorDrawing(d, [rect(10, 10, 24, 24, RED)]);
    l.cels.push({ id: uid('c'), start: 0, length: 4, drawingId: k0.id, tween: { ease: 'linear' }, offset: { x: 0, y: 0 } });
    l.cels.push({ id: uid('c'), start: 4, length: 1, drawingId: k1.id, offset: { x: 48, y: 40 } });
    add('tween-cel-offset', d);
    C('tween-cel-offset-f2', 'tweens', { doc: 'tween-cel-offset', frame: 2, tolerance: FLAT, note: 'Halfway through a tween between two cel offsets of the same drawing.' });
  }
  {
    const d = mk('tween-shape', 96, 96, { length: 5 });
    const l = addVectorLayer(d, 'morph');
    const sid = 'morph-1';
    const k0 = vectorDrawing(d, [{ id: sid, type: 'path', paths: [rectPath(14, 14, 36, 36)], fill: RED, stroke: { color: INK, width: 3, join: 'round', cap: 'round' }, opacity: 1 }]);
    const k1 = vectorDrawing(d, [{ id: sid, type: 'path', paths: [rectPath(46, 40, 36, 36)], fill: BLUE, stroke: { color: INK, width: 3, join: 'round', cap: 'round' }, opacity: 1 }]);
    l.cels.push({ id: uid('c'), start: 0, length: 4, drawingId: k0.id, tween: { kind: 'shape', ease: 'linear' } });
    l.cels.push({ id: uid('c'), start: 4, length: 1, drawingId: k1.id });
    add('tween-shape', d);
    C('tween-shape-f2', 'tweens', { doc: 'tween-shape', frame: 2, tolerance: EDGES, note: 'Halfway through a shape tween: the outline and the colour in between.' });
  }
  {
    const d = mk('tween-trim', 128, 80, { length: 5 });
    const l = addVectorLayer(d, 'draw');
    const a = stroke([[12, 60], [40, 20], [70, 60], [100, 20], [118, 50]], INK, 10, { thinning: 0 });
    a.id = 'ln';
    a.trim = { start: 0, end: 0, offset: 0 };
    const b2 = JSON.parse(JSON.stringify(a)) as StrokeShape;
    b2.trim = { start: 0, end: 100, offset: 0 };
    const k0 = vectorDrawing(d, [a]);
    const k1 = vectorDrawing(d, [b2]);
    l.cels.push({ id: uid('c'), start: 0, length: 4, drawingId: k0.id, tween: { ease: 'linear' } });
    l.cels.push({ id: uid('c'), start: 4, length: 1, drawingId: k1.id });
    add('tween-trim', d);
    C('tween-trim-f2', 'tweens', { doc: 'tween-trim', frame: 2, tolerance: BRUSH, note: 'A line drawing itself: half way between a 0 and a 100 percent trim.' });
  }

  // ------------------------------------------------------------------------------------------ camera
  const cameraDoc = (name: string, view: CameraView, extra?: (d: Doc) => void) => {
    const d = mk(name, 128, 96, { length: 5 });
    vec(d, 'sky', [rect(0, 0, 128, 96, '#dbe7ff'), rect(0, 64, 128, 32, '#9bd3a8')]);
    vec(d, 'things', [rect(16, 16, 28, 28, RED), { id: uid('s'), type: 'path', paths: [ellipsePath(88, 40, 22, 22)], fill: YELLOW, stroke: { color: INK, width: 4, join: 'round', cap: 'round' }, opacity: 1 }, line([[10, 80], [118, 80]], { color: INK, width: 4 })]);
    const cam = addVectorLayer(d, 'camera');
    (cam as unknown as { kind: string }).kind = 'camera';
    const cd = { id: uid('k'), kind: 'camera' as const, view };
    d.drawings[cd.id] = cd;
    hold(cam, cd.id, 0, d.length);
    extra?.(d);
    add(name, d);
    return d;
  };
  cameraDoc('camera-pan', { x: 84, y: 40, zoom: 1, rotation: 0 });
  C('camera-pan', 'camera', { tolerance: EDGES, note: 'Camera centred at (84, 40) instead of the middle: the stage slides left and down.' });
  cameraDoc('camera-zoom', { x: 64, y: 48, zoom: 2, rotation: 0 });
  C('camera-zoom', 'camera', { tolerance: EDGES, note: 'Camera zoomed in 2x on the middle.' });
  cameraDoc('camera-rotate', { x: 64, y: 48, zoom: 1, rotation: 25 });
  C('camera-rotate', 'camera', { tolerance: EDGES, note: 'Camera turned 25 degrees clockwise.' });
  cameraDoc('camera-all', { x: 80, y: 36, zoom: 1.5, rotation: -20 });
  C('camera-all', 'camera', { tolerance: EDGES, note: 'Pan, zoom and turn together.' });
  C('camera-all-ignored', 'camera', { doc: 'camera-all', options: { camera: false }, tolerance: EDGES, note: 'camera: false, the same document drawn with no camera (the editor view).' });
  C('camera-all-scale-2', 'camera', { doc: 'camera-all', scale: 2, tolerance: EDGES, note: 'The camera at scale 2.' });
  {
    const d = cameraDoc('camera-tween', { x: 64, y: 48, zoom: 1, rotation: 0 });
    const cam = d.layers.find((l) => (l as { kind: string }).kind === 'camera')!;
    const to = { id: uid('k'), kind: 'camera' as const, view: { x: 90, y: 30, zoom: 2, rotation: 40 } };
    d.drawings[to.id] = to;
    cam.cels = [];
    const from = Object.values(d.drawings).find((x) => x.kind === 'camera' && x.id !== to.id)!;
    cam.cels.push({ id: uid('c'), start: 0, length: 4, drawingId: from.id, tween: { ease: 'linear' } });
    cam.cels.push({ id: uid('c'), start: 4, length: 1, drawingId: to.id });
    C('camera-tween-f2', 'camera', { doc: 'camera-tween', frame: 2, tolerance: EDGES, note: 'Half way through a camera move (pan, zoom and turn between two keys).' });
  }
  cameraDoc('camera-parallax', { x: 84, y: 48, zoom: 1, rotation: 0 }, (d) => {
    d.layers.find((l) => l.name === 'sky')!.depth = 1;
    d.layers.find((l) => l.name === 'things')!.depth = -0.5;
  });
  C('camera-parallax', 'camera', { tolerance: EDGES, note: 'Layers at depth 1 (far, moves half as much) and -0.5 (near, moves more) under a panned camera.' });

  // ------------------------------------------------------------------------------------------ repeats
  {
    const d = mk('repeat-grid', 96, 96);
    const s = rect(8, 8, 14, 14, RED);
    (s as PathShape).repeat = { kind: 'grid', cols: 4, rows: 3, dx: 22, dy: 28 };
    vec(d, 'r', [s]);
    add('repeat-grid', d);
    C('repeat-grid', 'repeats', { tolerance: FLAT, note: 'A square repeated 4 across and 3 down.' });
  }
  {
    const d = mk('repeat-ring', 96, 96);
    const s: PathShape = { id: uid('s'), type: 'path', paths: [ellipsePath(48, 18, 8, 12)], fill: BLUE, stroke: null, opacity: 1, repeat: { kind: 'ring', count: 8, cx: 48, cy: 48 } };
    vec(d, 'r', [s]);
    add('repeat-ring', d);
    C('repeat-ring', 'repeats', { tolerance: EDGES, note: 'A petal turned into a ring of 8, each copy turned to follow the ring.' });
  }
  {
    const d = mk('repeat-ring-fan', 96, 96);
    const s: PathShape = { id: uid('s'), type: 'path', paths: [rectPath(44, 8, 8, 30)], fill: PURPLE, stroke: null, opacity: 1, repeat: { kind: 'ring', count: 5, cx: 48, cy: 60, sweep: 120, turn: false } };
    vec(d, 'r', [s]);
    add('repeat-ring-fan', d);
    C('repeat-ring-fan', 'repeats', { tolerance: EDGES, note: 'A fan of 5 through 120 degrees with the copies kept upright (turn off).' });
  }
  {
    const d = mk('repeat-mirror', 96, 96);
    const s: PathShape = { id: uid('s'), type: 'path', paths: [{ closed: true, points: [{ x: 10, y: 10 }, { x: 40, y: 20 }, { x: 24, y: 60 }] }], fill: GREEN, stroke: { color: INK, width: 3, join: 'round', cap: 'round' }, opacity: 1, repeat: { kind: 'mirror', x: 48, y: 0 } };
    vec(d, 'r', [s]);
    add('repeat-mirror', d);
    C('repeat-mirror', 'repeats', { tolerance: EDGES, note: 'A mirror across the vertical line x = 48 (angle missing, so 90).' });
  }
  {
    const d = mk('repeat-mirror-point', 96, 96);
    const s: PathShape = { id: uid('s'), type: 'path', paths: [{ closed: true, points: [{ x: 10, y: 10 }, { x: 40, y: 20 }, { x: 24, y: 40 }] }], fill: YELLOW, stroke: null, opacity: 1, repeat: { kind: 'mirror', x: 48, y: 48, point: true } };
    vec(d, 'r', [s]);
    add('repeat-mirror-point', d);
    C('repeat-mirror-point', 'repeats', { tolerance: EDGES, note: 'A half turn about the middle point.' });
  }
  {
    const d = mk('repeat-stroke', 128, 80);
    const s = stroke([[10, 20], [30, 40], [50, 20]], INK, 8, { thinning: 0 });
    s.repeat = { kind: 'grid', cols: 3, rows: 2, dx: 38, dy: 34 };
    vec(d, 'r', [s]);
    add('repeat-stroke', d);
    C('repeat-stroke', 'repeats', { tolerance: BRUSH, note: 'A brush line repeated in a grid.' });
  }

  // ------------------------------------------------------------------------------------------ background and scale
  {
    const d = mk('background-colour', 64, 64, { bg: '#ffd8a8' });
    vec(d, 's', [rect(16, 16, 32, 32, BLUE, 0.5)]);
    add('background-colour', d);
    C('background-colour', 'background', { tolerance: FLAT, note: 'A coloured page with a half-opaque square on it.' });
    C('background-off', 'background', { doc: 'background-colour', options: { background: false }, tolerance: FLAT, note: 'background: false, the page colour left out: only the square, half see-through.' });
  }
  {
    const d = mk('background-transparent', 64, 64, { bg: null });
    vec(d, 's', [rect(16, 16, 32, 32, BLUE, 0.5), { id: uid('s'), type: 'path', paths: [ellipsePath(32, 32, 12, 12)], fill: RED, stroke: null, opacity: 1 }]);
    add('background-transparent', d);
    C('background-transparent', 'background', { tolerance: EDGES, note: 'No page colour: the picture keeps real alpha, the square at 50 percent, the circle edge partly see-through.' });
  }
  C('scale-2-shapes', 'scale', { doc: 'path-fill-stroke', scale: 2, tolerance: EDGES, note: 'The ellipse with outline drawn at scale 2 (192 x 192).' });
  C('scale-2-stroke', 'scale', { doc: 'stroke-simulated', scale: 2, tolerance: BRUSH, note: 'A freehand line at scale 2.' });
  C('scale-2-gradient', 'scale', { doc: 'gradient-radial', scale: 2, tolerance: { maxChannel: 6, maxShare: 0.005 }, note: 'A radial gradient at scale 2.' });
  C('scale-2-layer-opacity', 'scale', { doc: 'layer-opacity', scale: 2, tolerance: FLAT, note: 'A faded layer at scale 2 (it fades at the scaled size, so stays sharp).' });
  C('scale-1-5-shapes', 'scale', { doc: 'path-fill-stroke', scale: 1.5, tolerance: EDGES, note: 'A scale that is not a whole number: 96 px becomes 144.' });

  // ------------------------------------------------------------------------------------------ the kitchen sink
  {
    const full = kitchenSinkDoc();
    delete full.audio;
    const plain = kitchenSinkDoc();
    delete plain.audio;
    // The same document with every effect taken off (layers, folders and shapes), which is what phase 3 draws; the one with effects waits for phase 8.
    for (const l of plain.layers) delete l.effects;
    for (const f of Object.values(plain.folders ?? {})) delete f.effects;
    for (const s of Object.values(plain.symbols ?? {})) for (const l of s.layers) delete l.effects;
    for (const dr of Object.values(plain.drawings)) if (dr.kind === 'vector') for (const s of dr.shapes) delete (s as { effects?: unknown }).effects;
    add('kitchen-sink-no-effects', plain);
    add('kitchen-sink', full);
    for (const f of [0, 6, 12, 18]) C(`kitchen-sink-f${f}`, 'kitchen-sink', { doc: 'kitchen-sink-no-effects', frame: f, tolerance: LOOSE, note: `Frame ${f} of the kitchen sink with the effects taken off: tiles, folders, a mask, a clip, blend modes, symbols and tweens, a skeleton and a skinned sleeve.` });
    for (const f of [0, 12]) C(`kitchen-sink-effects-f${f}`, 'kitchen-sink', { doc: 'kitchen-sink', frame: f, tolerance: LOOSE, note: `Frame ${f} of the whole kitchen sink, effects on (outline, shadow, glow, blur, adjust).` });
  }

  // ------------------------------------------------------------------------------------------ added later (last, so the ids in the documents above stay as they were)
  {
    // A tile that is not square (12 x 8), turned on its diagonal: the turned tile is 8 wide and 12 tall in a slot 12 wide and 8 tall.
    const d = mk('tilemap-non-square', 64, 40, { length: 1 });
    ensureTileset(d, 12, 8);
    const t = addTile(d, { name: 'flag' });
    const pd = d.drawings[t.frames[0].drawingId] as PixelDrawing;
    pd.width = 12;
    pd.height = 8;
    pd.pixels = new Uint8ClampedArray(12 * 8 * 4);
    for (let y = 0; y < 8; y++)
      for (let x = 0; x < 12; x++) {
        const c: [number, number, number, number] = x === 0 || y === 0 ? [229, 72, 77, 255] : x * 2 === y * 3 ? [29, 27, 38, 255] : x * 2 > y * 3 ? [245, 197, 66, 255] : x < 4 ? [62, 99, 221, 255] : [0, 0, 0, 0];
        pd.pixels.set(c, (y * 12 + x) * 4);
      }
    const layer = newTilemapLayer('map', 1);
    d.layers.push(layer);
    const map = newTilemapDrawing(5, 4);
    const flips = [0, TILE_FLIP_X, TILE_FLIP_Y, TILE_FLIP_X | TILE_FLIP_Y, TILE_FLIP_D, TILE_FLIP_D | TILE_FLIP_X, TILE_FLIP_D | TILE_FLIP_Y, TILE_FLIP_D | TILE_FLIP_X | TILE_FLIP_Y];
    flips.forEach((f, i) => (map.cells[Math.floor(i / 4) * 5 + (i % 4)] = makeCell(t.key, f)));
    map.cells[2 * 5 + 4] = makeCell(t.key, TILE_FLIP_D);
    d.drawings[map.id] = map;
    hold(layer, map.id, 0, 1);
    add('tilemap-non-square', d);
    C('tilemap-non-square', 'tilemaps', { tolerance: FLAT, note: 'A map of 12 x 8 tiles (not square): the flag tile in all eight flip and turn combinations, and one more on its diagonal at the right edge. A tile turned a quarter way is 8 wide and 12 tall in its 12 x 8 slot.' });
    C('tilemap-non-square-scale-2', 'tilemaps', { doc: 'tilemap-non-square', scale: 2, tolerance: FLAT, note: 'The same map at scale 2.' });
  }
  {
    // A symbol whose layer is a pixel layer (pixel size 3, a 6 x 6 drawing): the blocks stay hard-edged inside the symbol.
    const d = mk('symbol-pixel-layer', 128, 96);
    const art = newPixelDrawing(6, 6);
    for (let y = 0; y < 6; y++)
      for (let x = 0; x < 6; x++) {
        const edge = x === 0 || y === 0 || x === 5 || y === 5;
        const c: [number, number, number, number] = edge ? [29, 27, 38, 255] : x === y ? [229, 72, 77, 255] : (x + y) % 2 ? [62, 99, 221, 255] : x > 3 ? [48, 164, 108, 128] : [0, 0, 0, 0];
        art.pixels.set(c, (y * 6 + x) * 4);
      }
    art.x = -3;
    art.y = -3;
    d.drawings[art.id] = art;
    const sl: Layer = { ...newPixelLayer('inside', 3), cels: [] };
    hold(sl, art.id, 0, 4);
    d.symbols = { sym: { id: 'sym', name: 'Thing', layers: [sl], length: 4, origin: { x: 0, y: 0 } } };
    vec(d, 'insts', [inst(30, 30), inst(64, 30, { scale: 2 }), inst(100, 30, { rotation: 30 }), inst(30, 70, { opacity: 0.5 }), inst(64, 70, { tint: { color: YELLOW, amount: 0.5 } }), inst(100, 70, { scale: 1.5, rotation: -20 })]);
    add('symbol-pixel-layer', d);
    C('symbol-pixel-layer', 'symbols', { tolerance: LOOSE, note: 'A symbol that holds a pixel layer (pixel size 3), six copies: plain, doubled, turned, half see-through, tinted, and grown and turned. The pixels stay hard blocks inside the symbol.' });
  }

  // ------------------------------------------------------------------------------------------ effects (phase 8, in the native renderer's `fx`)
  {
    const fx = (kind: LayerEffect['kind'], values: Record<string, number | string> = {}, extra: Partial<LayerEffect> = {}): LayerEffect => ({ id: uid('fx'), kind, values: { ...defaultValues(kind), ...values }, ...extra });
    /** A small picture with straight and curved edges, a see-through part and a thin line: what every effect is tried on. */
    const art = (d: Doc, effects: LayerEffect[], extra: Partial<Layer> = {}): Layer => {
      const blob: PathShape = { id: uid('s'), type: 'path', paths: [ellipsePath(84, 40, 22, 22)], fill: RED, stroke: null, opacity: 1 };
      const tri: PathShape = { id: uid('s'), type: 'path', paths: [poly([[60, 90], [86, 62], [112, 90]])], fill: YELLOW, stroke: null, opacity: 0.7 };
      return vec(d, 'art', [rect(14, 18, 40, 30, BLUE), blob, tri, line([[10, 84], [50, 66]], { color: INK, width: 4 })], { effects, ...extra });
    };
    const DARK = '#2a2740';
    // How much each effect may differ from Canvas2D (the numbers are in `tolerance.rs`, with the reason): the blur is a true gaussian where Skia
    // uses three box blurs, so its soft edge differs by a few levels; the rest is the same maths as the page's own kernels.
    const SOFT: Tolerance = { maxChannel: 40, maxShare: 0.05 };
    const note = (what: string) => `${what}`;
    const one = (name: string, bg: string | null, effects: LayerEffect[], o: Partial<Omit<RenderCase, 'name' | 'group'>> & { note?: string; w?: number; h?: number; length?: number; frame?: number } = {}) => {
      const d = mk(name, o.w ?? 128, o.h ?? 96, { bg, length: o.length });
      art(d, effects);
      add(name, d);
      C(name, 'effects', { tolerance: SOFT, ...o });
    };
    one('fx-blur', '#ffffff', [fx('blur', { radius: 4 })], { note: note('Soften at 4 px: every edge goes soft, colour and see-through alike.') });
    one('fx-blur-wide', '#ffffff', [fx('blur', { radius: 20 })], { note: note('Soften at 20 px: the wide blur, done on a smaller picture on the card.') });
    C('fx-blur-scale-2', 'effects', { doc: 'fx-blur', scale: 2, tolerance: SOFT, note: 'Soften at 4 px drawn at scale 2: the radius grows with the picture (8 px on screen).' });
    one('fx-glow', DARK, [fx('glow', { color: '#ffd76a', size: 12, strength: 1 })], { note: note('Glow: a soft yellow light round the drawing.') });
    one('fx-glow-strong', DARK, [fx('glow', { color: '#6ad7ff', size: 8, strength: 2.5 })], { note: note('Glow at strength 2.5: stacked, so it gets denser and not only wider.') });
    one('fx-shadow', '#ffffff', [fx('shadow', { color: '#000000', opacity: 0.5, x: 6, y: 6, softness: 5 })], { note: note('Shadow: 6 px across and down, 5 px soft, half strength.') });
    one('fx-shadow-hard', '#ffffff', [fx('shadow', { color: '#8e4ec6', opacity: 1, x: -5, y: 4, softness: 0 })], { note: note('A shadow with no softness, up and to the left, in purple.') });
    one('fx-adjust', '#ffffff', [fx('adjust', { hue: 70, saturation: 140, brightness: 110, contrast: 120 })], { note: note('Colour adjust: hue turned 70 degrees, a little more colourful, brighter and punchier.') });
    one('fx-adjust-grey', '#ffffff', [fx('adjust', { hue: 0, saturation: 0, brightness: 100, contrast: 100 })], { note: note('Colourfulness 0: the whole picture goes grey (the page stays white).') });
    one('fx-outline', '#ffffff', [fx('outline', { color: '#1d1b26', width: 3 })], { note: note('Outline 3 px round every shape, the see-through triangle and the thin line too.') });
    one('fx-outline-wide', DARK, [fx('outline', { color: '#ffffff', width: 9 })], { note: note('Outline 9 px, white, on a dark page: three rings of stamps, so no gaps.') });
    one('fx-pixelate', '#ffffff', [fx('pixelate', { size: 10 })], { note: note('Pixelate with 10 px squares lined up on the stage corner.') });
    one('fx-pixelate-odd', '#ffffff', [fx('pixelate', { size: 7 })], { note: note('Squares of 7 px at scale 1.5 (10.5 px): they do not land on whole pixels.'), scale: 1.5 });
    one('fx-grain', '#ffffff', [fx('grain', { amount: 40, size: 2, colour: 50, change: 1, seed: 3 })], { note: note('Film grain, 40 percent, 2 px specks, half of them coloured. Only where there is drawing.'), tolerance: { maxChannel: 6, maxShare: 0.02 } });
    one('fx-wave', '#ffffff', [fx('wave', { amount: 5, length: 30, phase: 40, angle: 20, ripple: 40 })], { note: note('Wave: 5 px bend every 30 px, turned 20 degrees, with a little ripple up and down.') });
    one('fx-fringe', '#ffffff', [fx('fringe', { distance: 4, angle: 25 })], { note: note('Colour fringe: red and blue pulled 4 px apart, along 25 degrees.') });
    one('fx-vignette', '#ffffff', [fx('vignette', { amount: 70, size: 55, softness: 60, color: '#000000' })], { note: note('Dark corners, 70 percent: it also fills see-through parts, so the page darkens too.') });
    one('fx-vignette-tint', '#ffffff', [fx('vignette', { amount: 60, size: 40, softness: 80, color: '#e5484d' })], { note: note('Dark corners tinted red.') });
    one('fx-motionblur', '#ffffff', [fx('motionblur', { length: 24, angle: 30, trail: 0 })], { note: note('Motion blur 24 px along 30 degrees, both ways.') });
    one('fx-motionblur-trail', '#ffffff', [fx('motionblur', { length: 24, angle: 0, trail: 100 })], { note: note('Motion blur with the whole smear trailing behind.') });
    one('fx-stack', '#ffffff', [fx('adjust', { hue: 0, saturation: 60, brightness: 100, contrast: 100 }), fx('outline', { color: '#1d1b26', width: 2 }), fx('shadow', { color: '#000000', opacity: 0.4, x: 5, y: 5, softness: 4 })], { note: note('A stack, in order: less colourful, then outlined, then the shadow of the outlined drawing.') });
    one('fx-off', '#ffffff', [fx('blur', { radius: 10 }, { on: false }), fx('glow', { size: 0, strength: 0 })], { tolerance: FLAT, note: note('An effect that is switched off and one that does nothing: the plain picture.') });
    {
      // Animated: radius 0 at frame 0, 12 at frame 8, so frame 4 is half way.
      const d = mk('fx-animated-blur', 128, 96, { bg: '#ffffff', length: 9 });
      art(d, [fx('blur', { radius: 2 }, { keys: [{ frame: 0, values: { radius: 0 } }, { frame: 8, values: { radius: 12 } }] })]);
      add('fx-animated-blur', d);
      for (const f of [0, 4, 8]) C(`fx-animated-blur-f${f}`, 'effects', { doc: 'fx-animated-blur', frame: f, tolerance: SOFT, note: `An animated Soften (0 px at frame 0, 12 px at frame 8), at frame ${f}.` });
    }
    {
      // A folder that softens its two layers as one picture, and a layer under it that does not.
      const d = mk('fx-folder', 128, 96, { bg: '#ffffff' });
      vec(d, 'under', [rect(0, 70, 128, 12, GREEN)]);
      const a = vec(d, 'a', [rect(20, 14, 50, 40, BLUE)]);
      const b = vec(d, 'b', [{ id: uid('s'), type: 'path', paths: [ellipsePath(70, 44, 24, 24)], fill: RED, stroke: null, opacity: 1 }]);
      const fid = uid('f');
      d.folders = { [fid]: { id: fid, name: 'Soft', visible: true, opacity: 1, effects: [fx('blur', { radius: 3 }), fx('shadow', { color: '#000000', opacity: 0.4, x: 4, y: 4, softness: 3 })] } };
      a.folder = fid;
      b.folder = fid;
      add('fx-folder', d);
      C('fx-folder', 'effects', { tolerance: SOFT, note: 'A folder with Soften and Shadow: its two layers are one picture, so the blue and the red blur into each other and the shadow follows the pair.' });
    }
    {
      // A shape with its own effects among shapes without, and a layer effect on top of that.
      const d = mk('fx-shape', 128, 96, { bg: '#ffffff' });
      const glowing: PathShape = { id: uid('s'), type: 'path', paths: [ellipsePath(40, 48, 22, 22)], fill: YELLOW, stroke: null, opacity: 1 };
      (glowing as { effects?: LayerEffect[] }).effects = [fx('shadow', { color: '#000000', opacity: 0.5, x: 5, y: 5, softness: 4 }), fx('outline', { color: '#1d1b26', width: 2 })];
      const plain = rect(70, 20, 40, 50, BLUE);
      const soft: PathShape = { id: uid('s'), type: 'path', paths: [rectPath(84, 40, 34, 30)], fill: GREEN, stroke: null, opacity: 1 };
      (soft as { effects?: LayerEffect[] }).effects = [fx('blur', { radius: 3 })];
      vec(d, 'shapes', [glowing, plain, soft]);
      add('fx-shape', d);
      C('fx-shape', 'effects', { tolerance: SOFT, note: 'Effects on single shapes: the yellow circle has an outline and a shadow (shape effects run in order), the green square is soft, the blue one is plain and sits between them.' });
    }
    {
      // A soft mask: the mask layer has Soften on it, so the cut has a soft edge. And a clipped layer with an effect.
      const d = mk('fx-mask-soft', 96, 64, { bg: '#ffffff' });
      const base = vec(d, 'base', [rect(0, 0, 96, 64, BLUE)]);
      const m = vec(d, 'mask', [{ id: uid('s'), type: 'path', paths: [ellipsePath(48, 32, 22, 22)], fill: INK, stroke: null, opacity: 1 }], { mask: 'show', effects: [fx('blur', { radius: 6 })] });
      const fid = uid('f');
      d.folders = { [fid]: { id: fid, name: 'Masked', visible: true, opacity: 1 } };
      base.folder = fid;
      m.folder = fid;
      add('fx-mask-soft', d);
      C('fx-mask-soft', 'effects', { tolerance: SOFT, note: 'A mask layer with Soften on it: the blue shows through a soft-edged circle.' });
    }
    {
      // Paper tooth on a whole layer: the picture catches on the paper.
      one('fx-tooth-layer', '#ffffff', [fx('tooth', { press: 60, tooth: 100, paper: 2, grain: 1, seed: 4 })], { note: note('Paper tooth on a whole layer: solid parts are pressed hard and fill, the see-through triangle only catches the paper\'s peaks.'), tolerance: { maxChannel: 8, maxShare: 0.02 } });
    }
  }

  {
    // A symbol whose layers carry a look: an outline on one, a multiply layer over it, a clipped layer. Three copies, one turned and grown.
    const d = mk('fx-symbol', 128, 96, { bg: '#ffffff', length: 4 });
    const fxo = (kind: LayerEffect['kind'], values: Record<string, number | string>): LayerEffect => ({ id: uid('fx'), kind, values: { ...defaultValues(kind), ...values } });
    const base = vectorDrawing(d, [{ id: uid('s'), type: 'path', paths: [ellipsePath(0, 0, 14, 14)], fill: YELLOW, stroke: null, opacity: 1 }]);
    const shade = vectorDrawing(d, [rect(-20, 0, 40, 24, BLUE)]);
    const a: Layer = { id: uid('l'), name: 'face', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [], effects: [fxo('outline', { color: '#1d1b26', width: 2 }), fxo('shadow', { color: '#000000', opacity: 0.4, x: 3, y: 3, softness: 2 })] };
    const b: Layer = { id: uid('l'), name: 'shade', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [], clipToBelow: true, blend: 'multiply' };
    hold(a, base.id, 0, 4);
    hold(b, shade.id, 0, 4);
    d.symbols = { sym: { id: 'sym', name: 'Face', layers: [a, b], length: 4, origin: { x: 0, y: 0 } } };
    const mkInst = (x: number, y: number, scale: number, rotation: number): InstanceShape => ({ id: uid('i'), type: 'instance', symbolId: 'sym', transform: { x, y, scaleX: scale, scaleY: scale, rotation, skew: 0 }, opacity: 1, play: 'loop', firstFrame: 0 });
    vec(d, 'insts', [mkInst(30, 40, 1, 0), mkInst(76, 40, 1.4, 25), mkInst(110, 70, 0.7, -20)]);
    add('fx-symbol', d);
    C('fx-symbol', 'effects', { tolerance: LOOSE, note: 'Effects, a blend and a clip inside a symbol: its layers are composed as one picture of their own (outline and shadow on the face, a multiply shade clipped to it), then placed three times, one grown and turned.' });
  }

  // ------------------------------------------------------------------------------------------ particles (last, so no other document's ids move)
  {
    const set = particleDocs();
    for (const [key, doc] of Object.entries(set.docs)) add(key, doc);
    for (const c of set.cases) C(c.name, 'particles', { doc: c.doc, frame: c.frame, tolerance: LOOSE, note: c.note });
  }

  skipped.push(
    { name: 'onion skins', why: 'RenderOptions has no onion setting: onion skins are drawn by the editor canvas (src/canvas), not by render.ts, so there is nothing for the renderer to be checked against.' },
    { name: 'layerFilter option', why: 'It is a function, so it cannot be written down in cases.json. Its effect is the same as hiding layers, which layer-hidden covers.' },
    { name: 'reference layers and layer pictures', why: 'Drawn by the editor canvas only; render.ts never shows them.' },
  );

  return { docs: b.docs, cases: b.cases, skipped };
}
