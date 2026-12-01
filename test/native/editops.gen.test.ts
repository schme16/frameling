/**
 * Reference files for native/crates/fl-doc (edit_ops.rs): today's units, Align and Space out, Position and size maths and the
 * page-anchor maths run over seeded values, written to native/goldens/geom/editops.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/editops.gen.test.ts
 */
import { describe, it } from 'vitest';
import { alignShifts, alignTarget, gapsOf, spreadShifts, unionBox, type AlignKind, type Axis, type Boxed } from '../../src/select/align';
import { moveBoxTo, sizeBoxTo, slantBoxBy, turnBoxBy } from '../../src/select/numbers';
import { anchorOffset, clampSize, type Anchor } from '../../src/canvas/resize';
import { cleanDpi, formatLength, formatSize, pxTo, roundIn, showNumber, toPx, type Unit } from '../../src/core/units';
import { runGoldens, seeded, writeGolden } from './geomShared';

const nul = <T>(v: T | undefined): T | null => (v === undefined ? null : v);
const shifts = (m: Map<string, { dx: number; dy: number }>): unknown => [...m.entries()].map(([id, s]) => ({ id, dx: s.dx, dy: s.dy }));

describe.skipIf(!runGoldens)('edit ops goldens', () => {
  it('writes them', () => {
    const rnd = seeded(77);
    const pick = <T>(xs: readonly T[]): T => xs[Math.floor(rnd() * xs.length)];
    const int = (n: number): number => Math.floor(rnd() * n);
    const val = (): number => pick([0, 1, -1, 0.5, 2.5, 96, 100, 1280, 7.123456, rnd() * 400 - 100, rnd() * 20, Math.round(rnd() * 50)]);
    const UNITS: Unit[] = ['px', 'mm', 'cm', 'in', 'pt'];

    writeGolden('editops', 'units', Array.from({ length: 160 }, () => {
      const v = val();
      const unit = pick(UNITS);
      const dpi = pick([96, 72, 300, 150, 0, -3, 1e6, 96.5, 1]);
      return { v, unit, dpi, clean: cleanDpi(dpi), px_to: pxTo(v, unit, dpi), to_px: toPx(v, unit, dpi), round: roundIn(v, unit), show: showNumber(pxTo(v, unit, dpi), unit), length: formatLength(v, unit, dpi), size: formatSize(v, val(), unit, dpi) };
    }));

    const boxes = (n: number): Boxed[] => Array.from({ length: n }, (_, i) => ({ id: `s${i}`, box: { x: Math.round(rnd() * 300) / (rnd() < 0.3 ? 3 : 1), y: Math.round(rnd() * 300) / (rnd() < 0.3 ? 3 : 1), w: Math.round(rnd() * 120) + 1, h: Math.round(rnd() * 120) + 1 } }));
    const KINDS: AlignKind[] = ['left', 'centre', 'right', 'top', 'middle', 'bottom'];
    writeGolden('editops', 'align', Array.from({ length: 120 }, () => {
      const bs = boxes(1 + int(5));
      const kind = pick(KINDS);
      const wanted = pick(['selection', 'page'] as const);
      // A few already lined up.
      if (rnd() < 0.2 && bs.length > 1) bs[1].box = { ...bs[1].box, x: bs[0].box.x };
      const to = alignTarget(bs.length, wanted);
      const page = { x: 0, y: 0, w: 1280, h: 720 };
      const target = to === 'page' ? page : unionBox(bs)!;
      return { boxes: bs, kind, wanted, to, union: nul(unionBox(bs)), shifts: shifts(alignShifts(bs, kind, target)) };
    }));
    writeGolden('editops', 'spread', Array.from({ length: 120 }, () => {
      const bs = boxes(2 + int(6));
      const axis: Axis = pick(['across', 'down']);
      const gap = pick([undefined, undefined, null, 0, 10, -5, 12.5]);
      return { boxes: bs, axis, gap: nul(gap), shifts: shifts(spreadShifts(bs, axis, gap)), gaps: gapsOf(bs, axis) };
    }));

    const rect = () => ({ x: Math.round(rnd() * 200) - 50, y: Math.round(rnd() * 200) - 50, w: pick([0, 1e-9, 10, 33.3, 100, 250]), h: pick([0, 1e-9, 10, 40, 80, 120.5]) });
    const typed = (): number | null => pick([null, null, 0, 0.005, 0.01, 50, 64, 200, -4, NaN, Infinity, rnd() * 300]);
    writeGolden('editops', 'numbers', Array.from({ length: 200 }, () => {
      const b = rect();
      const x = typed(), y = typed(), w = typed(), h = typed();
      const keep = rnd() < 0.5;
      const deg = pick([0, 360, 720, 15, -30, 90, 45.5, 180, 85, 100, -100, NaN]);
      const pivot = rnd() < 0.3 ? { x: rnd() * 100, y: rnd() * 100 } : undefined;
      const axis = pick(['x', 'y'] as const);
      return { box: b, x, y, w, h, keep, deg, pivot: nul(pivot), axis, move: nul(moveBoxTo(b, x, y)), size: nul(sizeBoxTo(b, w, h, keep)), turn: nul(turnBoxBy(b, deg, pivot)), slant: nul(slantBoxBy(b, deg, pivot, axis)) };
    }));

    const ANCH: Anchor[] = ['nw', 'n', 'ne', 'w', 'c', 'e', 'sw', 's', 'se'];
    writeGolden('editops', 'anchor', Array.from({ length: 120 }, () => {
      const ow = 1 + int(500), oh = 1 + int(500), nw = 1 + int(900), nh = 1 + int(900);
      const a = pick(ANCH);
      const v = pick([0, -4, 0.4, 0.5, 1.5, 99999, NaN, 640.5, 20000]);
      return { ow, oh, nw, nh, anchor: a, offset: anchorOffset(ow, oh, nw, nh, a), v, clamp: clampSize(v) };
    }));
  });
});

// The sounds (src/ui/sounds/synth.ts): every cue's length and every 16th sample, for native/crates/fl-app (app/edit/cue.rs).
import { ALL_CUES, CUES, cueLength, synthCue } from '../../src/ui/sounds/synth';
describe.skipIf(!runGoldens)('cue goldens', () => {
  it('writes them', () => {
    writeGolden('editops', 'cues', ALL_CUES.map((cue) => {
      const s = synthCue(cue, 48000);
      return { cue, gap: CUES[cue].gap, decorative: !!CUES[cue].decorative, length: s.length, seconds: cueLength(cue), samples: Array.from(s).filter((_, i) => i % 16 === 0) };
    }));
  });
});

// Edit > Copy as SVG (src/clipboard/convert.ts): shapes without gradients or effects, for native/crates/fl-export (svg.rs).
import { shapesToSvg } from '../../src/clipboard/convert';
import { shapesBounds } from '../../src/canvas/geometry';
describe.skipIf(!runGoldens)('copy as svg goldens', () => {
  it('writes them', () => {
    const rnd = seeded(12);
    const r = (n: number): number => Math.round(rnd() * n * 100) / 100;
    const pt = () => ({ x: r(400), y: r(300) });
    const path = () => ({ closed: rnd() < 0.6, points: Array.from({ length: 3 + Math.floor(rnd() * 3) }, (_, i) => ({ ...pt(), ...(i > 0 && rnd() < 0.4 ? { c1: pt(), c2: pt() } : {}) })) });
    const shape = (id: string) => {
      const k = rnd();
      if (k < 0.35) return { id, type: 'stroke', points: Array.from({ length: 5 }, () => ({ ...pt(), p: rnd() })), color: '#336699', opacity: 1, brush: { size: r(10) + 2, thinning: 0.5, smoothing: 0.5, streamline: 0.5, taperStart: 0, taperEnd: 0, capStart: true, capEnd: true } };
      if (k < 0.6) return { id, type: 'fill', paths: [path()], color: '#cc3300', opacity: 0.8 };
      return { id, type: 'path', paths: [path()], fill: '#00aa55', stroke: rnd() < 0.7 ? { color: '#112233', width: r(5) + 1, join: 'round', cap: 'round' } : null, opacity: 1 };
    };
    const doc = { width: 400, height: 300, layers: [], drawings: {} } as never;
    writeGolden('editops', 'copysvg', Array.from({ length: 30 }, () => {
      const shapes = Array.from({ length: 1 + Math.floor(rnd() * 4) }, (_, i) => shape(`s${i}`));
      const b = shapesBounds(shapes as never);
      const out = shapesToSvg(doc, shapes as never);
      return { shapes, bounds: b, out };
    }));
  });
});

// Offset path, the shapes' Grow and Shrink (src/geometry/offset.ts) with the original replaced, for native/crates/fl-app (draw/offset_path.rs).
import { offsetShapes } from '../../src/geometry/offset';
import { setUidSource } from '../../src/core/doc';
describe.skipIf(!runGoldens)('offset path goldens', () => {
  it('writes them', () => {
    const rnd = seeded(21);
    const r = (n: number): number => Math.round(rnd() * n * 10) / 10;
    const box = (id: string, x: number, y: number, w: number, h: number, extra: Record<string, unknown> = {}) => ({ id, type: 'path', paths: [{ closed: true, points: [{ x, y }, { x: x + w, y }, { x: x + w, y: y + h }, { x, y: y + h }] }], fill: '#ff0000', stroke: null, opacity: 1, ...extra });
    const blob = (id: string) => ({ id, type: 'path', paths: [{ closed: true, points: [{ x: 50, y: 50 }, { x: 150 + r(40), y: 40, c1: { x: 90, y: 0 }, c2: { x: 130, y: 10 } }, { x: 200, y: 140 + r(30) }, { x: 120, y: 200, c1: { x: 180, y: 190 }, c2: { x: 150, y: 210 } }, { x: 60, y: 130 }] }], fill: '#00aa44', stroke: { color: '#000000', width: 3, join: 'round', cap: 'round' }, opacity: 1 });
    const fill = (id: string) => ({ id, type: 'fill', paths: [{ closed: true, points: [{ x: 10, y: 10 }, { x: 110, y: 20 }, { x: 90, y: 110 }, { x: 20, y: 100 }] }], color: '#3366cc', opacity: 1 });
    const line = (id: string) => ({ id, type: 'path', paths: [{ closed: false, points: [{ x: 10, y: 10 }, { x: 120, y: 60 }, { x: 200, y: 20 }] }], fill: null, stroke: { color: '#aa0000', width: 8, join: 'round', cap: 'round' }, opacity: 1 });
    const cases = Array.from({ length: 36 }, (_, i) => {
      const shapes = [box('a', 10, 10, 30 + r(60), 20 + r(60)), blob('b'), fill('c'), line('d'), { id: 'e', type: 'instance', symbolId: 's', transform: { x: 0, y: 0, scaleX: 1, scaleY: 1, rotation: 0, skew: 0, opacity: 1 } }];
      const ids = new Set(['a', 'b', 'c', 'd', 'e'].filter((_, k) => (i + k) % 3 !== 0 || i % 2 === 0));
      const d = [4, -4, 10, -10, 2.5, -2.5, 0.01, 40, -40, 100, -100, 12][i % 12];
      const corners = i % 2 ? 'sharp' : 'round';
      // A copy left beside the original, or the shape itself changed: both, with the ids the copies are given counted the way the native side counts.
      const keep = i % 3 === 1 ? 'copy' : 'replace';
      let n = 0;
      setUidSource((p) => `${p}u${++n}`);
      const out = offsetShapes(shapes as never, ids, d, corners as never, keep);
      setUidSource(null);
      return { shapes, ids: [...ids], d, corners, keep, out };
    });
    writeGolden('editops', 'offset', cases);
  });
});
