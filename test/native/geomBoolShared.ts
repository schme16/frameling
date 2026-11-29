/**
 * Seeded shapes and a steady id counter for the geom-bool goldens (merge, boolean, regions, line style, width edit,
 * stroke to path). `uid` is stubbed with `prefix + n`, restarted for every case, so ids don't churn and Rust can count the same way.
 */
import type { FillShape, Gradient, PathPoint, PathShape, PathStroke, Shape, StrokeShape, SubPath } from '../../src/core/format';
import { strokeOutlineWhole } from '../../src/core/render';

/** The stub the writers vi.mock `uid` with: `uidStub('f')` is 'f1', then 'f2' ... until `resetIds()`. */
export const uidStub = (p = ''): string => p + ((globalThis as { __uidN?: number }).__uidN = ((globalThis as { __uidN?: number }).__uidN ?? 0) + 1);
export const resetIds = (): void => {
  (globalThis as { __uidN?: number }).__uidN = 0;
};

type P = { x: number; y: number };
const KAPPA = 0.5522847498307936;

/** An ellipse as four curved points. */
export function ellipse(cx: number, cy: number, rx: number, ry: number): SubPath {
  const kx = rx * KAPPA;
  const ky = ry * KAPPA;
  return {
    closed: true,
    points: [
      { x: cx + rx, y: cy, c1: { x: cx + rx, y: cy - ky }, c2: { x: cx + kx, y: cy - ry } },
      { x: cx, y: cy + ry, c1: { x: cx + rx, y: cy + ky }, c2: { x: cx + kx, y: cy + ry } },
      { x: cx - rx, y: cy, c1: { x: cx - kx, y: cy + ry }, c2: { x: cx - rx, y: cy + ky } },
      { x: cx, y: cy - ry, c1: { x: cx - rx, y: cy - ky }, c2: { x: cx - kx, y: cy - ry } },
    ],
  };
}

export const rect = (x: number, y: number, w: number, h: number): SubPath => ({ closed: true, points: [{ x, y }, { x: x + w, y }, { x: x + w, y: y + h }, { x, y: y + h }] });

/** A wobbly polygon round a centre. */
export function blob(rnd: () => number, cx: number, cy: number, r: number, n: number): SubPath {
  const points: PathPoint[] = [];
  for (let i = 0; i < n; i++) {
    const a = (i / n) * Math.PI * 2;
    const rr = r * (0.6 + rnd() * 0.5);
    points.push({ x: cx + Math.cos(a) * rr, y: cy + Math.sin(a) * rr });
  }
  return { closed: true, points };
}

const COLORS = ['#ff0000', '#00ff00', '#0000ff', '#FF0000', '#ffcc00', '#223344'];
const GRADS: Gradient[] = [
  { kind: 'linear', stops: [{ at: 0, color: '#ff0000' }, { at: 1, color: '#0000FF' }], from: { x: 0, y: 0 }, to: { x: 100, y: 0 } },
  { kind: 'radial', stops: [{ at: 0, color: '#ffffff' }, { at: 0.5, color: '#00ff00' }, { at: 1, color: '#000000' }], from: { x: 50, y: 50 }, to: { x: 80, y: 50.04 } },
];
const pick = <T>(rnd: () => number, a: readonly T[]): T => a[Math.floor(rnd() * a.length)];

const base = { thinning: 0.6, smoothing: 0.5, streamline: 0.5, taperStart: 0, taperEnd: 0, capStart: true, capEnd: true };

let counter = 0;
/** A fill from one or two outlines. */
export function randomFill(rnd: () => number, id: string, spread = 50): FillShape {
  const cx = 25 + rnd() * spread;
  const cy = 25 + rnd() * spread;
  const r = 10 + rnd() * 22;
  const k = rnd();
  const paths: SubPath[] = [k < 0.3 ? rect(cx - r, cy - r * 0.8, r * 2, r * 1.6) : k < 0.6 ? ellipse(cx, cy, r, r * (0.6 + rnd() * 0.4)) : blob(rnd, cx, cy, r, 5 + Math.floor(rnd() * 6))];
  if (rnd() < 0.2) paths.push(ellipse(cx, cy, r * 0.3, r * 0.3));
  const s: FillShape = { id, type: 'fill', paths, color: pick(rnd, COLORS), opacity: rnd() < 0.2 ? 0.5 : 1 };
  if (rnd() < 0.15) s.gradient = pick(rnd, GRADS);
  return s;
}

/** A path shape: filled, outlined, or an open line. */
export function randomPath(rnd: () => number, id: string, spread = 50): PathShape {
  const kind = rnd();
  const joins = ['round', 'miter', 'bevel'] as const;
  const caps = ['round', 'butt', 'square'] as const;
  const cx = 25 + rnd() * spread;
  const cy = 25 + rnd() * spread;
  const r = 10 + rnd() * 20;
  const stroke: PathStroke = { color: pick(rnd, COLORS), width: 1 + rnd() * 7, join: pick(rnd, joins), cap: pick(rnd, caps) };
  if (kind < 0.35) return { id, type: 'path', paths: [rnd() < 0.5 ? ellipse(cx, cy, r, r * 0.8) : rect(cx - r, cy - r, r * 2, r * 1.4)], fill: pick(rnd, COLORS), stroke: rnd() < 0.5 ? stroke : null, opacity: rnd() < 0.2 ? 0.7 : 1 };
  if (kind < 0.6) return { id, type: 'path', paths: [blob(rnd, cx, cy, r, 5 + Math.floor(rnd() * 5))], fill: null, stroke, opacity: 1 };
  // open lines, some with curves
  const pts: PathPoint[] = [{ x: cx - r, y: cy }];
  const n = 2 + Math.floor(rnd() * 4);
  for (let i = 1; i < n; i++) {
    const p: PathPoint = { x: cx - r + (i * 2 * r) / (n - 1), y: cy + (rnd() - 0.5) * r * 1.5 };
    if (rnd() < 0.4) {
      p.c1 = { x: pts[i - 1].x + r * 0.3, y: pts[i - 1].y + (rnd() - 0.5) * r };
      p.c2 = { x: p.x - r * 0.3, y: p.y + (rnd() - 0.5) * r };
    }
    pts.push(p);
  }
  const s: PathShape = { id, type: 'path', paths: [{ closed: false, points: pts }], fill: null, stroke, opacity: 1 };
  if (rnd() < 0.2) s.strokeGradient = pick(rnd, GRADS);
  return s;
}

/** A brush line. */
export function randomStroke(rnd: () => number, id: string, spread = 50): StrokeShape {
  const x0 = 15 + rnd() * spread;
  const y0 = 15 + rnd() * spread;
  const n = 5 + Math.floor(rnd() * 10);
  const points = Array.from({ length: n }, (_, i) => ({ x: x0 + i * (2 + rnd() * 3), y: y0 + Math.sin(i * 0.7) * 8 + rnd() * 2, p: 0.3 + rnd() * 0.7 }));
  const s: StrokeShape = { id, type: 'stroke', points, brush: { size: 4 + Math.floor(rnd() * 14), ...base, taperStart: rnd() < 0.3 ? 5 : 0 }, color: pick(rnd, COLORS), opacity: rnd() < 0.2 ? 0.6 : 1 };
  return s;
}

/** A mixed set of shapes, back to front, with the odd group, origin, ext, effect and symbol. */
export function randomShapes(rnd: () => number, n: number, spread = 50, mix: 'all' | 'fills' | 'paths' = 'all'): Shape[] {
  const out: Shape[] = [];
  for (let i = 0; i < n; i++) {
    const id = `s${++counter}`;
    const k = rnd();
    let s: Shape;
    if (mix === 'fills' || (mix === 'all' && k < 0.35)) s = randomFill(rnd, id, spread);
    else if (mix === 'paths' || k < 0.7) s = randomPath(rnd, id, spread);
    else s = randomStroke(rnd, id, spread);
    if (rnd() < 0.12) (s as { group?: string }).group = `g${Math.floor(rnd() * 2)}`;
    if (rnd() < 0.1) (s as { origin?: string }).origin = `o${id}`;
    if (rnd() < 0.08) (s as { ext?: Record<string, unknown> }).ext = { note: { a: 1 } };
    if (rnd() < 0.08) (s as { effects?: unknown }).effects = [{ id: `e${id}`, kind: 'blur', values: { radius: 4 } }];
    out.push(s);
  }
  return out;
}

/** Every stroke's whole outline as today's TypeScript draws it, by shape id, for Rust to be handed back. */
export function outlinesOf(shapes: readonly Shape[]): Record<string, number[][]> {
  const o: Record<string, number[][]> = {};
  for (const s of shapes) if (s.type === 'stroke') o[s.id] = strokeOutlineWhole(s);
  return o;
}

/** A random ring of points (a lasso or area), as a polygon geometry input. */
export function randomPoly(rnd: () => number, cx: number, cy: number, r: number, n: number): P[] {
  return Array.from({ length: n }, (_, i) => {
    const a = (i / n) * Math.PI * 2;
    const rr = r * (0.5 + rnd() * 0.6);
    return { x: cx + Math.cos(a) * rr, y: cy + Math.sin(a) * rr };
  });
}

/** JSON the way Rust reads it back: undefined keys are gone, and non-finite numbers become strings. */
export const clean = <T>(x: T): T => JSON.parse(JSON.stringify(x, (_k, v) => (typeof v === 'number' && !Number.isFinite(v) ? String(v) : v)));
