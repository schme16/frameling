/**
 * Reference files for native/crates/fl-geom (quickshape.rs): today's TypeScript run over wobbly hand-drawn shapes,
 * written to native/goldens/geom/quickshape/.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/geom-quickshape.gen.test.ts
 */
import { describe, it } from 'vitest';
import { dragQuick, pathLength, quickCentre, quickName, quickPath, recogniseShape, resample, type QPt, type QuickShape } from '../../src/geometry/quickshape';
import { runGoldens, seeded, writeGolden } from './geomShared';

const circle = (cx: number, cy: number, r: number, n = 90, from = 0, turns = 1.03): QPt[] => Array.from({ length: n }, (_, i) => ({ x: cx + Math.cos(from + (i / (n - 1)) * turns * Math.PI * 2) * r, y: cy + Math.sin(from + (i / (n - 1)) * turns * Math.PI * 2) * r }));
const ellipse = (cx: number, cy: number, rx: number, ry: number, ang: number, n = 90): QPt[] =>
  circle(0, 0, 1, n, 0.4, 1.02).map((p) => ({ x: cx + p.x * rx * Math.cos(ang) - p.y * ry * Math.sin(ang), y: cy + p.x * rx * Math.sin(ang) + p.y * ry * Math.cos(ang) }));
function walk(corners: QPt[], per = 26): QPt[] {
  const all: QPt[] = [];
  const n = corners.length;
  for (let i = 0; i < n; i++) {
    const a = corners[i];
    const b = corners[(i + 1) % n];
    for (let k = 0; k < per; k++) all.push({ x: a.x + ((b.x - a.x) * k) / per, y: a.y + ((b.y - a.y) * k) / per });
  }
  const off = Math.floor(per / 3);
  return [...all.slice(off), ...all.slice(0, off + 1)];
}
const rect = (x: number, y: number, w: number, h: number, ang = 0): QPt[] => {
  const c = { x: x + w / 2, y: y + h / 2 };
  const cs = [{ x, y }, { x: x + w, y }, { x: x + w, y: y + h }, { x, y: y + h }].map((p) => {
    const dx = p.x - c.x;
    const dy = p.y - c.y;
    return { x: c.x + dx * Math.cos(ang) - dy * Math.sin(ang), y: c.y + dx * Math.sin(ang) + dy * Math.cos(ang) };
  });
  return walk(cs);
};
const line = (a: QPt, b: QPt, n = 40): QPt[] => Array.from({ length: n }, (_, i) => ({ x: a.x + ((b.x - a.x) * i) / (n - 1), y: a.y + ((b.y - a.y) * i) / (n - 1) }));

describe.skipIf(!runGoldens)('geom quickshape goldens', () => {
  it('writes them', () => {
    const rnd = seeded(31);
    const wobble = (pts: QPt[], amount: number): QPt[] => pts.map((p) => ({ x: p.x + (rnd() - 0.5) * amount * 2, y: p.y + (rnd() - 0.5) * amount * 2 }));
    const strokes: { pts: QPt[]; zoom: number }[] = [];
    const add = (pts: QPt[], zoom = 1) => strokes.push({ pts, zoom });
    add([]);
    add([{ x: 0, y: 0 }, { x: 1, y: 1 }]);
    add(line({ x: 0, y: 0 }, { x: 100, y: 0 }, 5));
    add(line({ x: 0, y: 0 }, { x: 30, y: 0 }));
    add(line({ x: 0, y: 0 }, { x: 30, y: 0 }), 4);
    for (let k = 0; k < 14; k++) {
      const ang = rnd() * Math.PI * 2;
      const len = 60 + rnd() * 300;
      add(wobble(line({ x: 50, y: 50 }, { x: 50 + Math.cos(ang) * len, y: 50 + Math.sin(ang) * len }, 20 + Math.floor(rnd() * 40)), 0.5 + rnd() * 2));
    }
    // Level and upright lines, a touch off.
    for (const a of [0, 2, -3, 90, 87, 93, 180, 177, -90, 45, 30]) add(wobble(line({ x: 10, y: 10 }, { x: 10 + Math.cos((a * Math.PI) / 180) * 200, y: 10 + Math.sin((a * Math.PI) / 180) * 200 }), 0.6));
    for (let k = 0; k < 18; k++) add(wobble(circle(rnd() * 300, rnd() * 300, 15 + rnd() * 200, 40 + Math.floor(rnd() * 80), rnd() * 6.28, 1 + rnd() * 0.15), 1 + rnd() * 3));
    add(wobble(circle(200, 150, 80), 2.5));
    add(wobble(circle(0, 0, 60, 120, 2.2, 1.12), 1.5));
    for (let k = 0; k < 14; k++) add(wobble(ellipse(rnd() * 200, rnd() * 200, 40 + rnd() * 120, 20 + rnd() * 80, rnd() * 3.14, 60 + Math.floor(rnd() * 60)), 1 + rnd() * 2));
    for (let k = 0; k < 14; k++) add(wobble(rect(rnd() * 100, rnd() * 100, 40 + rnd() * 200, 40 + rnd() * 200, k % 3 ? 0 : (rnd() - 0.5) * 1.5), 1 + rnd() * 3));
    add(wobble(rect(0, 0, 100, 100), 1));
    add(wobble(rect(0, 0, 200, 100, 0.03), 1));
    // Triangles and other polygons.
    for (let k = 0; k < 10; k++) add(wobble(walk([{ x: 0, y: 100 }, { x: 100 + rnd() * 100, y: 100 }, { x: 40 + rnd() * 60, y: -rnd() * 100 }]), 1 + rnd() * 2));
    for (const sides of [5, 6, 7]) for (let k = 0; k < 3; k++) add(wobble(walk(Array.from({ length: sides }, (_, i) => ({ x: Math.cos((i / sides) * 6.2832) * (80 + k * 30), y: Math.sin((i / sides) * 6.2832) * (80 + k * 30) }))), 1.2));
    // Things that are not shapes: arcs, an S, a spiral, a "U", a hook, scribbles.
    add(circle(0, 0, 100, 60, 0, 0.5));
    add(Array.from({ length: 80 }, (_, i) => ({ x: i * 4, y: Math.sin(i / 6) * 40 })));
    add(Array.from({ length: 100 }, (_, i) => ({ x: Math.cos(i / 8) * (10 + i), y: Math.sin(i / 8) * (10 + i) })));
    add(walk([{ x: 0, y: 0 }, { x: 0, y: 100 }, { x: 100, y: 100 }, { x: 100, y: 0 }]).slice(0, 70));
    for (let k = 0; k < 8; k++) add(Array.from({ length: 50 }, () => ({ x: rnd() * 200, y: rnd() * 200 })));

    writeGolden('quickshape', 'recognise_shape', strokes.map((s) => ({ ...s, out: recogniseShape(s.pts, s.zoom) })));
    writeGolden('quickshape', 'resample', strokes.filter((s, i) => s.pts.length > 1 && i % 4 === 0).flatMap((s) => [2, 7, 40].map((n) => ({ pts: s.pts, n, out: resample(s.pts, n) }))));
    writeGolden('quickshape', 'path_length', strokes.filter((_, i) => i % 5 === 0).map((s) => ({ pts: s.pts, out: pathLength(s.pts) })));

    const shapes = strokes.map((s) => recogniseShape(s.pts, s.zoom)).filter((q): q is QuickShape => !!q);
    // Plus a few built by hand, so every kind and tilt is there.
    shapes.push(
      { kind: 'ellipse', cx: 10, cy: 20, rx: 30, ry: 12, rot: 0.7 },
      { kind: 'ellipse', cx: 10, cy: 20, rx: 30, ry: 30, rot: 0 },
      { kind: 'rect', cx: 50, cy: 40, w: 80, h: 30, rot: -0.3 },
      { kind: 'rect', cx: 50, cy: 40, w: 50, h: 50, rot: 0 },
      { kind: 'polygon', pts: [{ x: 0, y: 0 }, { x: 10, y: 0 }, { x: 5, y: 9 }] },
      { kind: 'line', a: { x: 0, y: 0 }, b: { x: 30, y: 40 } },
    );
    writeGolden('quickshape', 'quick_name', shapes.map((q) => ({ q, out: quickName(q) })));
    writeGolden('quickshape', 'quick_path', shapes.map((q) => ({ q, out: quickPath(q) })));
    writeGolden('quickshape', 'quick_centre', shapes.map((q) => ({ q, out: quickCentre(q) })));
    const drags: unknown[] = [];
    for (const q of shapes) {
      for (let k = 0; k < 1; k++) {
        const from = { x: rnd() * 200, y: rnd() * 200 };
        const to = { x: rnd() * 200, y: rnd() * 200 };
        for (const even of [false, true]) drags.push({ q, from, to, even, out: dragQuick(q, from, to, even) });
      }
    }
    writeGolden('quickshape', 'drag_quick', drags);
  });
});
