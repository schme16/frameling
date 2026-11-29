/**
 * Reference files for native/crates/fl-geom (hit.rs, pen.rs): today's TypeScript run over seeded subpaths, inputs and
 * outputs written to native/goldens/geom/hit/ and /pen/.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/geom-pen.gen.test.ts
 */
import { describe, it } from 'vitest';
import type { SubPath } from '../../src/core/format';
import { flattenSubPath, pathsBounds, pointInPaths } from '../../src/geometry/hit';
import { deletePoint, dragHandles, fromAnchors, handlesInLine, insertPoint, isSmooth, moveAnchor, moveHandle, nearestOnPath, segment, segmentCount, toAnchors, toggleSmooth, type Anchor } from '../../src/geometry/pen';
import { randomSubPath, runGoldens, seeded, writeGolden } from './geomShared';

describe.skipIf(!runGoldens)('geom hit and pen goldens', () => {
  it('writes them', () => {
    const rnd = seeded(11);
    const paths: SubPath[] = [
      { points: [], closed: true },
      { points: [{ x: 1, y: 1 }], closed: false },
      { points: [{ x: 0, y: 0 }, { x: 10, y: 0 }], closed: true },
      { points: [{ x: 0, y: 0 }, { x: 10, y: 0 }, { x: 10, y: 10 }, { x: 0, y: 10 }], closed: true },
      { points: [{ x: 0, y: 0 }, { x: 10, y: 0 }, { x: 10, y: 10 }, { x: 0, y: 10 }], closed: false },
      { points: [{ x: 0, y: 0 }, { x: 10, y: 0, c1: { x: 10, y: 0 }, c2: { x: 10, y: 0 } }, { x: 10, y: 10 }], closed: true },
    ];
    for (let k = 0; k < 20; k++) paths.push(randomSubPath(rnd, 2 + Math.floor(rnd() * 7), rnd() < 0.7));

    writeGolden('hit', 'flatten_sub_path', paths.map((sp) => ({ sp, out: flattenSubPath(sp) })));

    const groups: SubPath[][] = [[], paths.slice(0, 1), paths.slice(3, 4), paths.slice(3, 5)];
    for (let k = 0; k < 20; k++) groups.push(Array.from({ length: 1 + Math.floor(rnd() * 3) }, () => randomSubPath(rnd, 3 + Math.floor(rnd() * 6), true)));
    writeGolden('hit', 'paths_bounds', groups.map((g) => ({ paths: g, out: pathsBounds(g) })));
    const pip: unknown[] = [];
    for (const g of groups) for (let k = 0; k < 8; k++) {
      const x = rnd() * 110 - 5;
      const y = rnd() * 110 - 5;
      pip.push({ paths: g, x, y, out: pointInPaths(g, x, y) });
    }
    // Points straight on corners and edges of the square.
    for (const [x, y] of [[0, 0], [10, 10], [5, 0], [5, 10], [0, 5], [10, 5], [5, 5], [-1, 5], [11, 5]]) pip.push({ paths: [paths[3]], x, y, out: pointInPaths([paths[3]], x, y) });
    writeGolden('hit', 'point_in_paths', pip);

    // pen
    const anchorSets: Anchor[][] = [];
    const toA: unknown[] = [];
    for (const sp of paths) {
      const a = toAnchors(sp);
      toA.push({ sp, out: a });
      if (a.length) anchorSets.push(a);
    }
    writeGolden('pen', 'to_anchors', toA);
    const fromA: unknown[] = [];
    for (const a of anchorSets) for (const closed of [true, false]) fromA.push({ anchors: a, closed, out: fromAnchors(a, closed) });
    writeGolden('pen', 'from_anchors', fromA);

    const misc: unknown[] = [];
    for (const a of anchorSets) {
      for (let i = 0; i < a.length; i++) {
        misc.push({ fn: 'isSmooth', anchors: a, i, out: isSmooth(a[i]) }, { fn: 'handlesInLine', anchors: a, i, out: handlesInLine(a[i]) });
      }
      for (const closed of [true, false]) misc.push({ fn: 'segmentCount', anchors: a, closed, out: segmentCount(a, closed) });
      if (a.length >= 2) for (let i = 0; i < a.length; i++) misc.push({ fn: 'segment', anchors: a, i, out: segment(a, i).map((p) => ({ x: p.x, y: p.y })) });
    }
    for (let k = 0; k < 10; k++) {
      const at = { x: rnd() * 100, y: rnd() * 100 };
      const pointer = { x: rnd() * 100, y: rnd() * 100 };
      misc.push({ fn: 'dragHandles', at, pointer, out: dragHandles(at, pointer) });
    }
    // Symmetric handles, to hit the "in line" branch.
    const sym: Anchor = { x: 5, y: 5, hin: { x: 3, y: 5 }, hout: { x: 7, y: 5 } };
    misc.push({ fn: 'handlesInLine', anchors: [sym], i: 0, out: handlesInLine(sym) });
    writeGolden('pen', 'misc', misc);

    const near: unknown[] = [];
    for (const a of anchorSets) for (const closed of [true, false]) for (let k = 0; k < 2; k++) {
      const p = { x: rnd() * 120 - 10, y: rnd() * 120 - 10 };
      near.push({ anchors: a, closed, p, out: nearestOnPath(a, closed, p) });
    }
    writeGolden('pen', 'nearest_on_path', near);

    const edits: unknown[] = [];
    for (const a of anchorSets) {
      const n = a.length;
      for (let k = 0; k < 1; k++) {
        const i = Math.floor(rnd() * n);
        const seg = Math.floor(rnd() * Math.max(1, n));
        const t = rnd();
        const to = { x: rnd() * 100, y: rnd() * 100 };
        if (n >= 2) edits.push({ fn: 'insertPoint', anchors: a, seg, t, out: insertPoint(a, seg, t) });
        edits.push({ fn: 'deletePoint', anchors: a, i, out: deletePoint(a, i) });
        for (const closed of [true, false]) edits.push({ fn: 'toggleSmooth', anchors: a, i, closed, out: toggleSmooth(a, i, closed) });
        edits.push({ fn: 'moveAnchor', anchors: a, i, to, out: moveAnchor(a, i, to) });
        for (const which of ['hin', 'hout'] as const) for (const mirror of [true, false]) edits.push({ fn: 'moveHandle', anchors: a, i, which, to, mirror, out: moveHandle(a, i, which, to, mirror) });
      }
    }
    // A curve then toggled twice: corner, smooth, corner.
    const sq: Anchor[] = [{ x: 0, y: 0 }, { x: 10, y: 0 }, { x: 10, y: 10 }];
    const sm = toggleSmooth(sq, 1, true);
    edits.push({ fn: 'toggleSmooth', anchors: sq, i: 1, closed: true, out: sm }, { fn: 'toggleSmooth', anchors: sm, i: 1, closed: true, out: toggleSmooth(sm, 1, true) });
    writeGolden('pen', 'edits', edits);
  });
});
