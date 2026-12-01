/**
 * Reference files for native/crates/fl-doc (marks.rs): today's `src/notes/marks.ts` run over seeded values, written to
 * native/goldens/geom/marks. What a mark is made of, which show on a frame, the arrowhead and the scribble's line, and what a
 * click lands on. (The changes to the file are held by the `marks-*` scripts of test/native/timeline-edit.gen.test.ts.)
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/marks.gen.test.ts
 */
import { describe, it } from 'vitest';
import type { CanvasMark, Doc } from '../../src/core/format';
import { arrowHead, capPoints, countMarks, haloFor, headLength, hitMark, makeMark, markAt, simplify, smoothPath, textBox, textSize, visibleMarks, worthKeeping, type MarkKind } from '../../src/notes/marks';
import { runGoldens, seeded, writeGolden } from './geomShared';

describe.skipIf(!runGoldens)('marks goldens', () => {
  it('writes them', () => {
    const rnd = seeded(77);
    const pick = <T>(xs: readonly T[]): T => xs[Math.floor(rnd() * xs.length)];
    const coord = (): number => Math.round((rnd() * 400 - 100) * 100) / 100;
    const kinds: MarkKind[] = ['arrow', 'circle', 'scribble', 'text'];
    const ptsFor = (k: MarkKind): number[] => {
      if (k === 'scribble') return Array.from({ length: 2 * (2 + Math.floor(rnd() * 40)) }, coord);
      if (k === 'text') return [coord(), coord()];
      return [coord(), coord(), coord(), coord()];
    };
    const colours = ['#ff3b5c', '#FF3B5C', '#3b82f6', '#fff', '#FFF', '#abc', '#12345678', 'red', '#12', '#1d1b26', '#ffffff', '#ffd60a', undefined];

    writeGolden('marks', 'make_mark', Array.from({ length: 140 }, () => {
      const kind = pick(kinds);
      const pin = pick(['frame', 'page', 'layer', 'layer', 'frame'] as const);
      const spec = { id: 'm' + Math.floor(rnd() * 99), kind, pts: ptsFor(kind), color: pick(colours), w: pick([undefined, 1, 3, 3.4, 0, -2, 7.5, 16, 40, 2.5]), text: pick(['hello', 'a\nb', '', 'x'.repeat(600), undefined]), pin, frame: pick([0, 3, 7.5, -4, 100.4]), layer: pick(['L1', undefined, '']), board: pick(['b1', undefined]) };
      return { spec, out: makeMark(spec as never) };
    }));

    writeGolden('marks', 'worth_keeping', Array.from({ length: 120 }, () => {
      const kind = pick(kinds);
      const pts = kind === 'text' ? pick([[1, 2], [], [1]]) : pick([ptsFor(kind), [5, 5, 5, 5], [0, 0, 3, 3], [0, 0, 6, 0], [0, 0, 5.9, 0], [1, 1, 1, 1, 9, 1]]);
      const minLen = pick([0.5, 6, 12, 60]);
      return { kind, pts, minLen, out: worthKeeping(kind, pts, minLen) };
    }));

    writeGolden('marks', 'arrow_head', Array.from({ length: 100 }, () => {
      const [x1, y1, x2, y2] = pick([[coord(), coord(), coord(), coord()], [5, 5, 5, 5], [0, 0, 0.0000001, 0], [0, 0, 100, 0], [0, 0, 1, 1]]);
      const w = pick([1, 3, 6, 16]);
      const spread = pick([undefined, undefined, 20, 45]);
      return { x1, y1, x2, y2, len: headLength(w), spread: spread ?? 26, out: arrowHead(x1, y1, x2, y2, headLength(w), spread) };
    }));

    writeGolden('marks', 'simplify', Array.from({ length: 80 }, () => {
      const pts = pick([ptsFor('scribble'), Array.from({ length: 2 * 60 }, (_, i) => (i % 2 ? Math.sin(i / 7) * 12 : i)), [0, 0], [0, 0, 5, 5], [0, 0, 1, 0, 2, 0, 3, 0]]);
      const tol = pick([0, 0.1, 0.6, 2, 10]);
      return { pts, tol, out: simplify(pts, tol), smooth: smoothPath(pts) };
    }));

    writeGolden('marks', 'cap_points', [10, 100, 2500, 5000, 4001].map((n) => {
      const pts = Array.from({ length: n * 2 }, (_, i) => (i % 2 ? Math.round(Math.sin(i / 3) * 100) / 10 : i / 2));
      const max = pick([undefined, 50, 2000, 3]);
      return { pts, max: max ?? 2000, out: capPoints(pts, max) };
    }));

    const marksOf = (n: number): CanvasMark[] => Array.from({ length: n }, (_, i) => {
      const kind = pick(kinds);
      const m: CanvasMark = { id: 'k' + i, kind, pts: ptsFor(kind) };
      if (kind === 'text') m.text = pick(['one', 'two words', 'a\nlong second line here', 'x']);
      if (rnd() < 0.4) m.w = pick([1, 5, 8, 16]);
      return m;
    });
    const hits: unknown[] = [];
    for (let i = 0; i < 90; i++) {
      const marks = marksOf(1 + Math.floor(rnd() * 4));
      const x = coord();
      const y = coord();
      const tol = pick([1, 4, 8, 20]);
      hits.push({ marks, x, y, tol, hit: marks.map((m) => hitMark(m, x, y, tol)), at: markAt(marks, x, y, tol)?.id ?? null });
    }
    // Points right on the line, the ring and the words.
    for (let i = 0; i < 40; i++) {
      const marks = marksOf(3);
      const m = pick(marks);
      const p = m.pts;
      const x = m.kind === 'circle' ? (p[0] + p[2]) / 2 : p[0] + (p[2] ?? p[0] - p[0]) * rnd();
      const y = m.kind === 'circle' ? Math.min(p[1], p[3]) : p[1] + ((p[3] ?? p[1]) - p[1]) * 0.3;
      const tol = pick([2, 8]);
      hits.push({ marks, x, y, tol, hit: marks.map((k) => hitMark(k, x, y, tol)), at: markAt(marks, x, y, tol)?.id ?? null });
    }
    writeGolden('marks', 'hit', hits);
    writeGolden('marks', 'text', marksOf(40).filter((m) => m.kind === 'text').concat([{ id: 't', kind: 'text', pts: [1, 2], text: 'héllo 🙂\nz', w: 9 }]).map((m) => ({ mark: m, size: textSize(m), box: textBox(m, textSize(m)) })));
    writeGolden('marks', 'halo', ['#ff3b5c', '#ff9f1c', '#ffd60a', '#2ec27e', '#3b82f6', '#a855f7', '#1d1b26', '#ffffff', '#fff', '#000', '#abc', '#12345678', '#ffffffaa', 'red', '#zzz', '#', ''].map((c) => ({ color: c, out: haloFor(c) })));

    // Which show where.
    const docs = Array.from({ length: 60 }, () => {
      const layers = [{ id: 'L1', cels: [{ start: 0, length: 4 }] }, { id: 'L2', cels: [{ start: 3, length: 3 }, { start: 8, length: 2 }] }];
      const d: Record<string, unknown> = { layers, marks: [] as unknown[] };
      if (rnd() < 0.5) {
        d.artboards = [{ id: 'b1', layers: [] }, { id: 'b2', layers: [] }];
        if (rnd() < 0.5) d.activeArtboard = pick(['b1', 'b2', 'gone']);
      }
      if (rnd() < 0.15) d.editing = [{ symbolId: 's' }];
      const n = Math.floor(rnd() * 8);
      d.marks = Array.from({ length: n }, (_, i) => {
        const pin = pick(['frame', 'page', 'layer', 'layer'] as const);
        const m: Record<string, unknown> = { id: 'v' + i, kind: 'arrow', pts: [0, 0, 5, 5] };
        if (pin === 'frame') Object.assign(m, { pin, frame: Math.floor(rnd() * 10) });
        if (pin === 'layer') Object.assign(m, { pin, layer: pick(['L1', 'L2', 'nope']) });
        if (d.artboards && rnd() < 0.6) m.board = pick(['b1', 'b2', 'gone']);
        return m;
      });
      if (rnd() < 0.1) delete d.marks;
      return d;
    });
    writeGolden('marks', 'visible', docs.flatMap((doc) => [0, 2, 3, 5, 8, 12].map((frame) => ({ doc, frame, visible: visibleMarks(doc as unknown as Doc, frame).map((m) => m.id), count: countMarks(doc as unknown as Doc, frame) }))));
  });
});
