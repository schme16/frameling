// The little pictures in the brush picker: a short dab for the tip, and a long stroke for the row. Both are drawn by
// the one renderer (render.ts), the same way a line on the page is, so chalk shows grain, watercolour a wash and a
// stamp its shapes. A picture is kept once drawn: a list of hundreds is only ever drawn as far as it has been seen, and
// scrolling back over a brush costs a copy, not a redraw.
import type { BrushSettings, StrokePoint } from '../core/format';
import { drawShapeFx } from '../core/render';
import { getDry } from '../dry/settings';
import { PAPERS, type PaperKind } from '../dry/paper';
import { buildStroke } from '../tools/vectorStroke';

/** The points of the long sample: one slow wave with a swell in the middle, as wide as the box. */
export function samplePoints(w: number, h: number): StrokePoint[] {
  const pad = Math.min(14, w * 0.06);
  const pts: StrokePoint[] = [];
  for (let i = 0; i <= 48; i++) {
    const t = i / 48;
    pts.push({ x: pad + t * (w - pad * 2), y: h / 2 + Math.sin(t * Math.PI * 2) * h * 0.2, p: 0.25 + 0.6 * Math.sin(t * Math.PI) });
  }
  return pts;
}

/** Which stick the paper tooth streaks come from in every picture, so a brush's picture never changes between draws. */
export const PREVIEW_SEED = 7;

/**
 * Draws a sample line the way the canvas draws a real one: through the shape's own effects, so a chalk or charcoal line
 * catches on the paper's tooth here exactly as it does on the page. Every preview of a brush goes through this.
 */
export function drawPreviewStroke(g: CanvasRenderingContext2D, points: StrokePoint[], brush: BrushSettings, color: string, paper?: PaperKind): void {
  // The line already catches on the brush's own paper when it keeps one, else the sheet's (toothEffects).
  const shape = buildStroke(points, brush, color, 1, false, PREVIEW_SEED);
  // A picture can be drawn on a paper of its own (the stick pictures use the smoothest), not the sheet's.
  const at = paper ? PAPERS.findIndex((p) => p.id === paper) : -1;
  const effects = at >= 0 ? shape.effects?.map((e) => (e.kind === 'tooth' ? { ...e, values: { ...e.values, paper: at } } : e)) : undefined;
  drawShapeFx(g, effects ? { ...shape, effects } : shape);
}

/** The paper a picture of this brush is drawn on: only a line that catches on paper (a stick) has one to tell. */
export const paperOf = (brush: BrushSettings, paper?: PaperKind): string => (brush.tip?.dry ? (paper ?? brush.tip.paper ?? getDry().paper) : '');

/** The size the long sample is drawn at: the brush's own, scaled down to fit the row and capped so a fat brush stays inside. */
export const sampleSize = (size: number, h: number): number => Math.max(1.2, Math.min(size * 0.6, h * 0.66));

/**
 * The points of the short dab: centred in the box with room round the tip for a rough edge, a wash or a stamp to spread,
 * and a tiny slant so it looks made by a hand. A fat brush leaves little line (a tip), a thin one a short stroke.
 * A bristle tip has no sensible single dab (see `bristles`), so its dab is a short stroke across the box.
 */
export function dabPoints(w: number, h: number, size: number, bristles = false): StrokePoint[] {
  if (bristles) {
    // Bristles are hairs that run along the line, so one touch is a handful of dots: a small lined square. They get a
    // short wave across the box instead, which is what a bristle brush is.
    const pad = 5;
    const len = Math.max(4, w - 2 * pad);
    return Array.from({ length: 21 }, (_, i) => ({ x: pad + (len * i) / 20, y: h / 2 + Math.sin((i / 20) * Math.PI * 2) * h * 0.15, p: 0.7 }));
  }
  const room = size / 2 + Math.max(4, size * 0.3);
  const len = Math.max(4, w - 2 * room);
  const pts: StrokePoint[] = [];
  for (let i = 0; i <= 10; i++) {
    const t = i / 10;
    pts.push({ x: w / 2 - len / 2 + t * len, y: h / 2 + (0.5 - t) * Math.min(h * 0.18, len * 0.2), p: 0.7 });
  }
  return pts;
}

/** The size the dab is drawn at: the brush's own, as long as it fits the box with room to spare. */
export const dabSize = (size: number, h: number): number => Math.max(1.4, Math.min(size, h * 0.6));

/** What a picture is made from: the dab or the long sample. */
export type ThumbKind = 'dab' | 'stroke';

/** The brush as the picture draws it: sized to fit, the taper kept short so the whole tip shows. */
export function thumbBrush(brush: BrushSettings, kind: ThumbKind, h: number): BrushSettings {
  const drawn = kind === 'dab' ? { ...brush, size: dabSize(brush.size, h), taperStart: 0, taperEnd: 0, capStart: true, capEnd: true } : { ...brush, size: sampleSize(brush.size, h), taperStart: brush.taperStart * 0.5, taperEnd: brush.taperEnd * 0.5 };
  // The picture is drawn smaller than the brush, but a stick keeps the grain it has at its real size, so the picture shows the grain the line carries.
  if (drawn.tip?.grainAt) drawn.tip = { ...drawn.tip, grainAt: drawn.tip.grainAt * (drawn.size / brush.size) };
  return drawn;
}

/** What makes two pictures the same: the brush's looks (not its name), the box, the screen's sharpness, the ink colour and, for a line that catches on paper, the paper. */
export function thumbKey(brush: BrushSettings, kind: ThumbKind, w: number, h: number, dpr: number, color: string, paper?: PaperKind): string {
  const { size, thinning, smoothing, streamline, taperStart, taperEnd, capStart, capEnd, tip } = brush;
  return JSON.stringify([kind, w, h, dpr, color, size, thinning, smoothing, streamline, taperStart, taperEnd, capStart, capEnd, tip ?? null, paperOf(brush, paper)]);
}

/** Most pictures kept. A hundred rows at two sizes and both themes fit with room to spare, and each is a few KB. */
export const THUMB_CACHE_MAX = 600;
const cache = new Map<string, HTMLCanvasElement>();
let drawn = 0;

/** How many pictures have been drawn from scratch (not copied from the cache). For tests and measuring. */
export const thumbsDrawn = (): number => drawn;
export const thumbsKept = (): number => cache.size;
export function clearThumbs(): void {
  cache.clear();
}

/** The picture for a brush at a size, from the cache or drawn now. Null where there is no canvas to draw on. */
export function thumbFor(brush: BrushSettings, kind: ThumbKind, w: number, h: number, dpr: number, color: string, paper?: PaperKind): HTMLCanvasElement | null {
  if (typeof document === 'undefined' || w < 1 || h < 1) return null;
  const key = thumbKey(brush, kind, w, h, dpr, color, paper);
  const have = cache.get(key);
  if (have) {
    // Most recently used goes to the back, so the oldest is what gets dropped.
    cache.delete(key);
    cache.set(key, have);
    return have;
  }
  const c = document.createElement('canvas');
  c.width = Math.round(w * dpr);
  c.height = Math.round(h * dpr);
  const g = c.getContext('2d');
  if (!g) return null;
  g.setTransform(dpr, 0, 0, dpr, 0, 0);
  const used = thumbBrush(brush, kind, h);
  const pts = kind === 'dab' ? dabPoints(w, h, used.size, brush.tip?.kind === 'bristle') : samplePoints(w, h);
  drawPreviewStroke(g, pts, used, color, paper);
  drawn++;
  cache.set(key, c);
  if (cache.size > THUMB_CACHE_MAX) cache.delete(cache.keys().next().value as string);
  return c;
}
