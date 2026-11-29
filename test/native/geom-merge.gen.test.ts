/**
 * Reference files for native/crates/fl-geom (merge.rs, boolean.rs, regions.rs): today's TypeScript run over seeded shapes,
 * written to native/goldens/geom/{merge,boolean,regions}/. `uid` is stubbed (prefix + a counter restarted per case) and
 * every brush stroke's outline is recorded with the case, so Rust is handed the outline back instead of porting it here.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/geom-merge.gen.test.ts
 */
import { describe, it } from 'vitest';
import { setUidSource } from '../../src/core/doc';
import type { Shape, SubPath } from '../../src/core/format';
import { runGoldens, seeded, writeGolden, randomSubPath } from './geomShared';
import { clean, outlinesOf, randomPoly, randomShapes, resetIds, uidStub } from './geomBoolShared';
import * as M from '../../src/geometry/merge';
import * as B from '../../src/geometry/boolean';
import * as R from '../../src/geometry/regions';


const jsonShapes = (s: readonly Shape[]) => clean(s);
const bx = (b: M.Box | null) => b ?? null;

describe.skipIf(!runGoldens)('geom merge, boolean and regions goldens', () => {
  it('writes them', () => {
    setUidSource(uidStub);
    const rnd = seeded(907);

    // ---- merge: small pure things
    const rings: unknown[] = [];
    for (let k = 0; k < 40; k++) {
      const sp = randomSubPath(rnd, 2 + Math.floor(rnd() * 6), k % 2 === 0, 0.6);
      rings.push({ sp, out: M.flattenRing(sp) });
    }
    rings.push({ sp: { points: [], closed: true }, out: [] }, { sp: { points: [{ x: 1, y: 2 }], closed: true }, out: M.flattenRing({ points: [{ x: 1, y: 2 }], closed: true }) });
    writeGolden('merge', 'flatten_ring', clean(rings));

    const lineCases: unknown[] = [];
    const joins = ['round', 'miter', 'bevel'] as const;
    const caps = ['round', 'butt', 'square'] as const;
    for (let k = 0; k < 60; k++) {
      const n = k < 3 ? k : 2 + Math.floor(rnd() * 7);
      const ring = Array.from({ length: n }, () => [Math.round(rnd() * 10000) / 100, Math.round(rnd() * 10000) / 100] as [number, number]);
      if (k % 9 === 4 && n > 2) ring[1] = [...ring[0]] as [number, number];
      const closed = k % 3 === 0;
      const width = k % 11 === 0 ? 0 : 1 + rnd() * 12;
      const join = joins[k % 3];
      const cap = caps[Math.floor(k / 3) % 3];
      lineCases.push({ ring, closed, width, join, cap, out: M.lineArea(ring, closed, width, join, cap) });
    }
    writeGolden('merge', 'line_area', clean(lineCases));

    const areaCases: unknown[] = [];
    for (let k = 0; k < 40; k++) {
      const paths: SubPath[] = Array.from({ length: 1 + Math.floor(rnd() * 3) }, () => randomSubPath(rnd, 3 + Math.floor(rnd() * 4), rnd() < 0.8, 0.3));
      areaCases.push({ paths, out: M.areaOfPaths(paths) });
    }
    writeGolden('merge', 'area_of_paths', clean(areaCases));

    // ---- shape parts, boxes, measuring
    const partCases: unknown[] = [];
    for (let k = 0; k < 40; k++) {
      resetIds();
      const shapes = randomShapes(rnd, 4);
      const outlines = outlinesOf(shapes);
      for (const s of shapes) {
        const parts = M.shapeParts(s);
        partCases.push({ shape: s, outlines, parts, box: bx(M.shapeBox(s)), mergeable: M.mergeable(s), rubbable: M.rubbable(s), combinable: B.combinable(s), cover: B.coverOf(s), areas: parts.map((p) => [M.geomArea(p.geom), M.geomBox(p.geom)]) });
      }
    }
    writeGolden('merge', 'shape_parts', clean(partCases));

    const pg: unknown[] = [];
    for (let k = 0; k < 20; k++) {
      const pts = randomPoly(rnd, 50, 50, 30, k % 7);
      pg.push({ pts, out: M.polygonGeom(pts) });
    }
    for (let k = 0; k < 20; k++) {
      const a = { x: rnd() * 100, y: rnd() * 100 };
      const b = k % 5 === 0 ? { ...a } : { x: rnd() * 100, y: rnd() * 100 };
      const radius = 1 + rnd() * 10;
      pg.push({ a, b, radius, sweep: M.sweepGeom(a, b, radius) });
    }
    writeGolden('merge', 'polygon_and_sweep', clean(pg));

    // ---- merge scenarios
    const mergeCases: unknown[] = [];
    for (let k = 0; k < 70; k++) {
      resetIds();
      const have = randomShapes(rnd, 1 + Math.floor(rnd() * 5), 50, k % 3 === 0 ? 'fills' : 'all');
      const incoming = randomShapes(rnd, 1 + Math.floor(rnd() * 2), 50);
      const opts: M.MergeOptions = k % 4 === 1 ? { under: true } : k % 5 === 2 ? { at: Math.floor(rnd() * 4) - 1 } : {};
      const outlines = outlinesOf([...have, ...incoming]);
      const r = M.mergeShapes(have, incoming, opts);
      mergeCases.push({ have, incoming, opts, outlines, out: { shapes: r.shapes, added: r.added } });
    }
    writeGolden('merge', 'merge_shapes', clean(mergeCases));

    const placeCases: unknown[] = [];
    for (let k = 0; k < 25; k++) {
      resetIds();
      const have = randomShapes(rnd, 3 + Math.floor(rnd() * 3), 50, 'all');
      const moved = have.filter(() => rnd() < 0.5).map((s) => ({ ...s, paths: (s as { paths?: SubPath[] }).paths?.map((sp) => ({ ...sp, points: sp.points.map((p) => ({ ...p, x: p.x + 7 })) })) ?? undefined }) as Shape);
      const movedFixed = moved.map((s) => (s.type === 'stroke' ? { ...s, points: s.points.map((p) => ({ ...p, x: p.x + 7 })) } : s)) as Shape[];
      const outlines = outlinesOf([...have, ...movedFixed]);
      const r = M.placeMoved(have, movedFixed);
      placeCases.push({ have, moved: movedFixed, outlines, out: { shapes: r.shapes, added: r.added } });
    }
    writeGolden('merge', 'place_moved', clean(placeCases));

    const areaOps: unknown[] = [];
    for (let k = 0; k < 70; k++) {
      resetIds();
      const have = randomShapes(rnd, 2 + Math.floor(rnd() * 4), 50, k % 3 === 0 ? 'fills' : 'all');
      const area = M.sweepGeom({ x: 20 + rnd() * 60, y: 20 + rnd() * 60 }, { x: 20 + rnd() * 60, y: 20 + rnd() * 60 }, 4 + rnd() * 14);
      const outlines = outlinesOf(have);
      const selected = have.filter(() => rnd() < 0.7).map((s) => s.id);
      const a = M.eraseArea(have.slice(), area);
      resetIds();
      const b = M.eraseBits(have.slice(), area);
      resetIds();
      const c = M.cutOut(have.slice(), new Set(selected), area);
      areaOps.push({
        have, area, selected, outlines,
        eraseArea: { shapes: a.shapes, changed: a.changed },
        eraseBits: { shapes: b.shapes, changed: b.changed },
        cutOut: { shapes: c.shapes, lifted: c.lifted },
        touches: have.map((s) => M.shapeTouchesArea(s, area)),
        inside: have.map((s) => M.shapeInsideArea(s, area)),
      });
    }
    writeGolden('merge', 'area_ops', clean(areaOps));

    // ---- boolean
    const ringCases: unknown[] = [];
    for (let k = 0; k < 60; k++) {
      const n = k % 10 === 0 ? 3 : 6 + Math.floor(rnd() * 90);
      const smooth = k % 3 !== 0;
      const ring: [number, number][] = [];
      for (let i = 0; i < n; i++) {
        const a = (i / n) * Math.PI * 2;
        const rr = smooth ? 20 + 3 * Math.sin(a * 3) : 20 + rnd() * 8;
        ring.push([Math.round((50 + Math.cos(a) * rr) * 100) / 100, Math.round((50 + Math.sin(a) * rr * (k % 4 === 1 ? 0.6 : 1)) * 100) / 100]);
      }
      if (k % 4 === 3) ring.push([...ring[0]] as [number, number]);
      if (k % 6 === 5) for (let i = 0; i < ring.length; i += 2) ring[i] = [Math.round(ring[i][0] / 10) * 10, Math.round(ring[i][1] / 10) * 10];
      const fit = k % 5 === 0 ? 0.5 : undefined;
      const flat = k % 7 === 0 ? 0.1 : undefined;
      ringCases.push({ ring, fit: fit ?? null, flat: flat ?? null, out: B.ringToSubPath(ring, fit, flat) });
    }
    writeGolden('boolean', 'ring_to_sub_path', clean(ringCases));

    const toSub: unknown[] = [];
    for (let k = 0; k < 40; k++) {
      resetIds();
      const shapes = randomShapes(rnd, 3, 50, 'fills');
      const g = M.union(B.coverOf(shapes[0]), B.coverOf(shapes[1]), B.coverOf(shapes[2])) ?? [];
      const opts = k % 3 === 0 ? { minArea: 0.01, fit: 0.05, flat: 0.01 } : {};
      toSub.push({ geom: g, opts, out: B.geomToSubPaths(g, opts) });
    }
    writeGolden('boolean', 'geom_to_sub_paths', clean(toSub));

    const wear: unknown[] = [];
    for (let k = 0; k < 40; k++) {
      const [look] = randomShapes(rnd, 1);
      const paths: SubPath[] = [randomSubPath(rnd, 4, true, 0.3)];
      wear.push({ look, paths, out: B.wearLook(look, paths) });
    }
    const [open] = [{ id: 'op', type: 'path', paths: [{ closed: false, points: [{ x: 1, y: 1 }, { x: 5, y: 5 }] }], fill: null, stroke: null, opacity: 1 } as Shape];
    wear.push({ look: open, paths: [], out: B.wearLook(open, []) });
    writeGolden('boolean', 'wear_look', clean(wear));

    const looks: unknown[] = [];
    for (let k = 0; k < 40; k++) {
      const shapes = randomShapes(rnd, 3 + (k % 3));
      const ids = shapes.filter(() => rnd() < 0.8).map((s) => s.id);
      looks.push({ shapes, ids, out: B.looksDiffer(shapes, new Set(ids)) });
    }
    const same = randomShapes(rnd, 1);
    looks.push({ shapes: [same[0], { ...same[0], id: 'dup' }], ids: [same[0].id, 'dup'], out: B.looksDiffer([same[0], { ...same[0], id: 'dup' }], new Set([same[0].id, 'dup'])) });
    writeGolden('boolean', 'looks_differ', clean(looks));

    const combos: unknown[] = [];
    for (let k = 0; k < 120; k++) {
      resetIds();
      const shapes = randomShapes(rnd, 2 + Math.floor(rnd() * 4), 40, k % 4 === 0 ? 'fills' : 'all');
      const ids = shapes.filter(() => rnd() < 0.8).map((s) => s.id);
      const op = B.COMBINE_OPS[k % 4];
      const look = k % 2 ? 'top' : 'bottom';
      const outlines = outlinesOf(shapes);
      const r = B.combineShapes(shapes, new Set(ids), op, look);
      combos.push({ shapes, ids, op, look, outlines, out: typeof r === 'string' ? r : { shapes: r.shapes, ids: r.ids, used: r.used, skipped: r.skipped } });
    }
    writeGolden('boolean', 'combine_shapes', clean(combos));

    // ---- regions
    const regionCases: unknown[] = [];
    for (let k = 0; k < 60; k++) {
      resetIds();
      const shapes = randomShapes(rnd, 2 + Math.floor(rnd() * 5), 40, k % 3 === 0 ? 'fills' : 'all');
      const outlines = outlinesOf(shapes);
      const a = R.buildRegions(shapes);
      const probes = Array.from({ length: 12 }, () => ({ x: rnd() * 100, y: rnd() * 100 }));
      const at = probes.map((p, i) => R.regionAt(a, p.x, p.y, i % 3 === 0 ? i % Math.max(1, a.regions.length) : i % 3 === 1 ? null : undefined)?.id ?? null);
      const cluster = probes.slice(0, 4).map((p) => R.clusterAt(shapes, p.x, p.y).map((s) => s.id));
      // plans
      const ids = a.regions.map((r) => r.id);
      const plans = Array.from({ length: 6 }, (_, j) => {
        const join = ids.filter(() => rnd() < (j % 2 ? 0.5 : 0.25));
        const remove = ids.filter(() => rnd() < 0.2);
        if (j === 5) join.push(99);
        const out: Record<string, unknown> = { join, remove };
        out.nothing = R.plansNothing(a, { join, remove });
        const jj = [...new Set(join)].filter((i) => a.regions[i]);
        out.matters = jj.length ? R.lookMatters(a, jj) : null;
        for (const look of ['dragged', 'bottom'] as const) {
          resetIds();
          let n = 0;
          const r = R.applyBuild(shapes, a, { join, remove }, look, () => `n${++n}`);
          out[look] = typeof r === 'string' ? r : { shapes: r.shapes, made: r.made, ids: r.ids, joined: r.joined, removed: r.removed };
        }
        return out;
      });
      regionCases.push({ shapes, outlines, regions: a.regions.map((r) => ({ id: r.id, members: r.members, geom: r.geom, box: r.box, area: r.area })), kept: a.shapes.map((s) => s.id), probes, at, cluster, plans });
    }
    writeGolden('regions', 'regions', clean(regionCases));

    const along: unknown[] = [];
    for (let k = 0; k < 30; k++) {
      const a = { x: rnd() * 100, y: rnd() * 100 };
      const b = k % 6 === 0 ? { ...a } : { x: rnd() * 300, y: rnd() * 300 };
      const step = k % 4 === 0 ? 0 : 1 + rnd() * 6;
      const cap = k % 5 === 0 ? undefined : 10 + Math.floor(rnd() * 100);
      along.push({ a, b, step, cap: cap ?? null, out: R.along(a, b, step, cap) });
    }
    writeGolden('regions', 'along', clean(along));
    const pig: unknown[] = [];
    for (let k = 0; k < 40; k++) {
      const shapes = randomShapes(rnd, 2, 40, 'fills');
      const g = M.union(B.coverOf(shapes[0]), B.coverOf(shapes[1])) ?? [];
      const pts = Array.from({ length: 8 }, () => ({ x: rnd() * 100, y: rnd() * 100 }));
      pig.push({ geom: g, pts, out: pts.map((p) => R.pointInGeom(g, p.x, p.y)) });
    }
    writeGolden('regions', 'point_in_geom', clean(pig));
    setUidSource(null);
    void jsonShapes;
  });
});
