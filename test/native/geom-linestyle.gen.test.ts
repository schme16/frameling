/**
 * Reference files for native/crates/fl-geom (line_style.rs, width_edit.rs, stroke_to_path.rs): today's TypeScript run over
 * seeded outlines, written to native/goldens/geom/{linestyle,widthedit,stroketopath}/. The brush outline and the curve
 * fitters are recorded with each case (Rust is handed them back; they are ported elsewhere).
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/geom-linestyle.gen.test.ts
 */
import { describe, it } from 'vitest';
import type { PathShape, PathStroke, Shape, SubPath, WidthStop } from '../../src/core/format';
import { setUidSource } from '../../src/core/doc';
import { runGoldens, seeded, writeGolden, randomSubPath } from './geomShared';
import { clean, outlinesOf, randomPath, randomShapes, randomStroke, resetIds, uidStub } from './geomBoolShared';
import * as L from '../../src/geometry/lineStyle';
import * as W from '../../src/geometry/widthEdit';
import * as S from '../../src/geometry/strokeToPath';
import { fitClosed, sampleMidpointSpline } from '../../src/export/curve-fit';
import { strokeOutlineWhole } from '../../src/core/render';

/** A patch with the keys set to undefined written as null, so Rust can tell "take it away" from "not in the patch". */
const jp = (p: L.StylePatch) => Object.fromEntries(Object.keys(p).map((k) => [k, (p as Record<string, unknown>)[k] === undefined ? null : (p as Record<string, unknown>)[k]]));

const HEADS = ['triangle', 'open', 'dot', 'bar'] as const;
const pick = <T>(rnd: () => number, a: readonly T[]): T => a[Math.floor(rnd() * a.length)];

function styledStroke(rnd: () => number, k: number): PathStroke {
  const st: PathStroke = { color: '#336699', width: k % 7 === 0 ? 0 : 0.5 + rnd() * 9, join: pick(rnd, ['round', 'miter', 'bevel'] as const), cap: pick(rnd, ['round', 'butt', 'square'] as const) };
  const r = rnd();
  if (r < 0.3) st.dash = pick(rnd, [[3, 2], [L.DOT, 2], [4, 2, L.DOT, 2], [1.5], [0, 0], [-1, 2], [2, 1, 3], [0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1, 1.1, 1.2, 1.3, 1.4, 1.5]]);
  if (st.dash && rnd() < 0.5) st.dashOffset = (rnd() - 0.3) * 8;
  if (rnd() < 0.35) st.arrowEnd = pick(rnd, HEADS);
  if (rnd() < 0.25) st.arrowStart = pick(rnd, HEADS);
  if ((st.arrowEnd || st.arrowStart) && rnd() < 0.5) st.arrowSize = rnd() < 0.2 ? -2 : 1 + rnd() * 40;
  if (rnd() < 0.3) st.widths = pick(rnd, [...Object.values(L.WIDTH_PRESETS).map((p) => p.widths).filter(Boolean), [{ at: 0.5, w: 12 }, { at: 0.2, w: -1 }], [{ at: 0, w: 1 }], [{ at: 0.4, w: 2 }, { at: 0.4, w: 0.1 }]] as WidthStop[][]);
  if (rnd() < 0.15) st.trim = pick(rnd, [{ start: 0, end: 60, offset: 0 }, { start: 20, end: 90, offset: 10 }, { start: 0, end: 100, offset: 0 }, { start: 70, end: 30, offset: 0 }]);
  return st;
}

function styledPath(rnd: () => number, k: number, id: string): PathShape {
  const paths: SubPath[] = Array.from({ length: 1 + (k % 4 === 0 ? 1 : 0) }, () => randomSubPath(rnd, 2 + Math.floor(rnd() * 5), rnd() < 0.3, 0.5));
  const sh: PathShape = { id, type: 'path', paths, fill: rnd() < 0.4 ? '#ffaa00' : null, stroke: styledStroke(rnd, k + 1), opacity: 0.9 };
  if (rnd() < 0.2) sh.strokeGradient = { kind: 'linear', stops: [{ at: 0, color: '#000000' }, { at: 1, color: '#ffffff' }], from: { x: 0, y: 0 }, to: { x: 100, y: 0 } };
  if (rnd() < 0.15) sh.group = 'g';
  if (rnd() < 0.15) sh.origin = 'orig';
  return sh;
}

describe.skipIf(!runGoldens)('geom line style, width edit and stroke to path goldens', () => {
  it('writes them', () => {
    setUidSource(uidStub);
    const rnd = seeded(5150);

    // ---- tables and small things
    writeGolden('linestyle', 'presets', clean([{ dash: L.DASH_PRESETS, width: L.WIDTH_PRESETS, heads: L.ARROW_HEADS, dot: L.DOT }]));
    const kinds: unknown[] = [];
    const dashes: (number[] | undefined)[] = [undefined, [], [3, 2], [3, 2.0000001], [L.DOT, 2], [4, 2, L.DOT, 2], [1, 1], [3, 2, 1]];
    for (const d of dashes) kinds.push({ dash: d ?? null, out: L.dashKindOf(d) });
    const widthSets: (WidthStop[] | undefined)[] = [undefined, [], ...Object.values(L.WIDTH_PRESETS).map((p) => p.widths), [{ at: 0, w: 0.2 }, { at: 0.5, w: 1.6 }, { at: 1, w: 0.21 }]];
    for (const w of widthSets) kinds.push({ widths: w ?? null, wout: L.widthKindOf(w) });
    for (const k of Object.keys(L.DASH_PRESETS) as L.DashKind[]) kinds.push({ dashKind: k, patch: jp(L.dashPatch(k)) });
    for (const k of Object.keys(L.WIDTH_PRESETS) as L.WidthKind[]) kinds.push({ widthKind: k, patch: jp(L.widthPatch(k)) });
    writeGolden('linestyle', 'kinds', clean(kinds));

    const strokes: PathStroke[] = Array.from({ length: 80 }, (_, k) => styledStroke(rnd, k));
    const styleCases = strokes.map((st, k) => {
      const choice = k % 3 === 0 ? {} : { lineDash: pick(rnd, ['solid', 'dashed', 'dotted', 'dashdot', 'bogus']), lineWidth: pick(rnd, ['even', 'swell', 'pinch', 'taper', 'taperStart', 'brush', 'nope']), arrowStart: pick(rnd, ['triangle', 'open', 'dot', 'bar', 'zzz', undefined]), arrowEnd: pick(rnd, ['triangle', 'open', 'dot', 'bar', 'zzz', undefined]) };
      const patches: L.StylePatch[] = [{ dash: undefined, dashOffset: undefined }, { arrowEnd: 'triangle', arrowSize: 6 }, { widths: undefined, cap: 'round' }, { dash: [2, 2], dashOffset: 1 }, { arrowStart: undefined, arrowEnd: undefined }, { trim: { start: 0, end: 50, offset: 0 } }, { trim: undefined }, {}];
      return {
        st,
        choice,
        withStyle: L.strokeWithStyle(st, choice),
        patches: patches.map((p) => ({ patch: jp(p), out: L.applyPatch(st, p) })),
        dashPx: L.dashPx(st) ?? null,
        dashOffsetPx: L.dashOffsetPx(st),
        cleanWidths: L.cleanWidths(st.widths) ?? null,
        clean: L.cleanStrokeStyle(st),
        has: L.hasLineStyle(st),
        reach: L.styleReach(st),
        headLength: L.headLength(st),
      };
    });
    writeGolden('linestyle', 'strokes', clean(styleCases));

    // ---- flatten, dashes, widths
    const flat: unknown[] = [];
    for (let k = 0; k < 50; k++) {
      const sp = randomSubPath(rnd, k % 10 === 0 ? 1 : 2 + Math.floor(rnd() * 6), k % 3 === 0, 0.5);
      flat.push({ sp, out: L.flatten(sp) });
    }
    flat.push({ sp: { points: [], closed: false }, out: L.flatten({ points: [], closed: false }) });
    writeGolden('linestyle', 'flatten', clean(flat));

    const dw: unknown[] = [];
    for (let k = 0; k < 60; k++) {
      const pattern = pick(rnd, [[3, 2], [4, 2, 0.01, 2], [1], [10, 5, 1, 5], [0.3, 0.2, 0.1, 0.7], [0, 0.0001], [0, 0]]).map((v) => v * (1 + rnd() * 3));
      const total = k % 13 === 0 ? 0 : rnd() * 300;
      const offset = (rnd() - 0.5) * 40;
      dw.push({ total, pattern, offset, out: L.dashWindows(total, pattern, offset) });
    }
    dw.push({ total: 100000, pattern: [1, 1], offset: 0, out: L.dashWindows(100000, [1, 1], 0) });
    writeGolden('linestyle', 'dash_windows', clean(dw));
    const wa: unknown[] = [];
    for (const stops of [null, ...Object.values(L.WIDTH_PRESETS).map((p) => p.widths).filter(Boolean), [{ at: 0.3, w: 2 }, { at: 0.3, w: 5 }]] as (WidthStop[] | null)[])
      wa.push({ stops, out: [-0.2, 0, 0.1, 0.3, 0.45, 0.5, 0.7, 0.99, 1, 1.5].map((t) => L.widthAt(stops, t)) });
    writeGolden('linestyle', 'width_at', clean(wa));

    // ---- areas and heads
    const areas: unknown[] = [];
    for (let k = 0; k < 90; k++) {
      const paths = Array.from({ length: 1 + (k % 5 === 0 ? 1 : 0) }, () => randomSubPath(rnd, 2 + Math.floor(rnd() * 5), k % 4 === 0, 0.5));
      const st = styledStroke(rnd, k + 1);
      if (k % 3 === 0) st.widths = pick(rnd, Object.values(L.WIDTH_PRESETS).map((p) => p.widths).filter(Boolean)) as WidthStop[];
      if (k % 4 === 1 && !st.dash) st.dash = [3, 2];
      const bake = k % 2 === 0;
      areas.push({ paths, st, bake, out: L.lineAreaStyled(paths, st, bake) });
    }
    writeGolden('linestyle', 'line_area_styled', clean(areas));

    const ends: unknown[] = [];
    for (let k = 0; k < 60; k++) {
      const sp = randomSubPath(rnd, 2 + Math.floor(rnd() * 5), false, 0.5);
      const d = k % 5 === 0 ? 0 : rnd() * 120;
      const st = styledStroke(rnd, k + 1);
      st.width = 1 + rnd() * 6;
      ends.push({ sp, d, st, trimEnd: L.trimEnd(sp, d), reverse: L.reversePath(sp), heads: HEADS.map((h) => L.headFor(sp, h, st)) });
    }
    writeGolden('linestyle', 'ends_and_heads', clean(ends));

    const expands: unknown[] = [];
    for (let k = 0; k < 120; k++) {
      const s = styledPath(rnd, k, `p${k}`);
      const opts = { bakeDashes: k % 2 === 0, split: k % 3 === 0 };
      expands.push({ shape: s, opts, out: L.expandStroke(s, opts) });
    }
    writeGolden('linestyle', 'expand_stroke', clean(expands));

    const restyles: unknown[] = [];
    for (let k = 0; k < 30; k++) {
      const shapes: Shape[] = [...randomShapes(rnd, 3), styledPath(rnd, k, `q${k}`), styledPath(rnd, k + 1, `r${k}`)];
      const ids = shapes.filter(() => rnd() < 0.7).map((s) => s.id);
      const patch: L.StylePatch = k % 2 ? { dash: [3, 2], cap: 'butt' } : { arrowEnd: 'open', arrowSize: 3 };
      const a = L.restyleShapes(shapes, new Set(ids), patch);
      const b = L.restyleShapes(shapes, new Set(ids), (st) => (st.width > 4 ? { dash: undefined } : { widths: [{ at: 0, w: 1 }, { at: 1, w: 0.4 }] }));
      restyles.push({ shapes, ids, patch: jp(patch), constant: { shapes: a.shapes, changed: a.changed, skipped: a.skipped }, byWidth: { shapes: b.shapes, changed: b.changed, skipped: b.skipped } });
    }
    writeGolden('linestyle', 'restyle', clean(restyles));

    // ---- width edit
    const spots: unknown[] = [];
    for (let k = 0; k < 60; k++) {
      const sp = randomSubPath(rnd, k % 12 === 0 ? 1 : 2 + Math.floor(rnd() * 5), k % 3 === 0, 0.5);
      const p = { x: rnd() * 100, y: rnd() * 100 };
      const ts = [-0.3, 0, 0.2, 0.5, 0.77, 1, 1.4];
      const stops = pick(rnd, [undefined, [], ...Object.values(L.WIDTH_PRESETS).map((q) => q.widths)]) as WidthStop[] | undefined;
      const lineWidth = 1 + rnd() * 10;
      const near = W.nearestSpot(sp, p);
      spots.push({ sp, p, ts, stops: stops ?? null, lineWidth, nearest: near ?? null, at: ts.map((t) => W.spotAt(sp, t)), handles: W.stopHandles(sp, stops, lineWidth), drag: near ? { grab: W.grabOffset(near, p, 0.8, lineWidth), w: W.widthFromDrag(near, p, 0.4, lineWidth), w0: W.widthFromDrag(near, p, -3, 0) } : null });
    }
    writeGolden('widthedit', 'spots', clean(spots));

    const edits: unknown[] = [];
    const stopSets: (WidthStop[] | undefined)[] = [undefined, [], [{ at: 0, w: 1 }, { at: 1, w: 1 }], ...Object.values(L.WIDTH_PRESETS).map((p) => p.widths), [{ at: 0.5, w: 12 }, { at: 0.2, w: 0.01 }]];
    for (const stops of stopSets)
      for (let j = 0; j < 6; j++) {
        const t = j === 5 ? 0.5 : rnd();
        const w = (rnd() - 0.1) * 12;
        const s = stops ?? [];
        const add = W.addStopHere(stops, t);
        edits.push({
          stops: stops ?? null,
          t,
          w,
          near: [0.015, 0.3, 1e-9].map((tol) => W.stopNear(stops, t, tol)),
          nearDefault: W.stopNear(stops, t),
          set: W.setWidthAt(stops, t, w),
          add,
          move: s.length ? [-1, 0, Math.floor(s.length / 2), s.length - 1, s.length].map((i) => ({ i, a: W.moveStop(s, i, w), b: W.moveStop(s, i, w, t) })) : [],
          remove: s.length ? [-1, 0, s.length - 1, s.length].map((i) => ({ i, out: W.removeStop(s, i) })) : [],
          even: W.isEven(stops),
        });
      }
    writeGolden('widthedit', 'edits', clean(edits));

    // ---- stroke to path
    const stray: unknown[] = [];
    for (const sm of [0, 0.25, 0.5, 1, 2, -1, Number.NaN, Number.POSITIVE_INFINITY]) for (const size of [1, 8, 40]) stray.push({ smoothness: sm, size, out: S.strayFor(sm, size) });
    writeGolden('stroketopath', 'stray', clean(stray));

    const turned: unknown[] = [];
    for (let k = 0; k < 40; k++) {
      resetIds();
      const shapes: Shape[] = [];
      for (let i = 0; i < 1 + (k % 4); i++) {
        const s = rnd() < 0.7 ? randomStroke(rnd, `k${k}_${i}`) : randomPath(rnd, `k${k}_${i}`);
        if (s.type === 'stroke' && rnd() < 0.3) s.group = 'grp';
        if (s.type === 'stroke' && rnd() < 0.2) s.origin = 'o';
        if (s.type === 'stroke' && rnd() < 0.2) s.ext = { a: 1 };
        if (s.type === 'stroke' && rnd() < 0.2) s.effects = [{ id: 'e', kind: 'blur', values: { radius: 2 } }];
        if (s.type === 'stroke' && k % 9 === 0) s.points = s.points.slice(0, 1);
        shapes.push(s);
      }
      const smoothness = pick(rnd, [0, 0.3, 0.6, 1]);
      const ids = shapes.filter(() => rnd() < 0.8).map((s) => s.id);
      const calls: unknown[] = [];
      const seen = new Set<string>();
      for (const s of shapes) {
        if (s.type !== 'stroke') continue;
        const outline = strokeOutlineWhole(s);
        if (outline.length < 4 || seen.has(JSON.stringify(outline))) continue;
        seen.add(JSON.stringify(outline));
        const sampled = sampleMidpointSpline(outline, 0.75);
        const tol = S.strayFor(smoothness, s.brush.size);
        calls.push({ outline, sampled, stray: tol, cubics: fitClosed(sampled, tol) });
      }
      const single = shapes.find((s) => s.type === 'stroke');
      const t = S.turnStrokes(shapes, new Set(ids), smoothness);
      turned.push({ shapes, ids, smoothness, outlines: outlinesOf(shapes), calls, single: single && single.type === 'stroke' ? S.strokeToPath(single, smoothness) : null, turned: { shapes: t.shapes, changed: t.changed }, counts: shapes.map((s) => S.pointCount(s)) });
    }
    writeGolden('stroketopath', 'turn', clean(turned));
    setUidSource(null);
  });
});
