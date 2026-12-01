/**
 * Reference files for native/crates/fl-doc (page_resize.rs): today's `resizeCanvas` and `scaleArtwork` (src/canvas/resize.ts) run on
 * documents with no pixel layers (shapes, symbols, a camera, bones, in-between paths, guides, effects), written to
 * native/goldens/geom/pageresize.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/pageresize.gen.test.ts
 */
import { describe, it } from 'vitest';
import type { Doc } from '../../src/core/format';
import { resizeCanvas, scaleArtwork, type Anchor } from '../../src/canvas/resize';
import { runGoldens, seeded, writeGolden } from './geomShared';

describe.skipIf(!runGoldens)('page resize goldens', () => {
  it('writes them', () => {
    const rnd = seeded(5);
    const pick = <T>(xs: readonly T[]): T => xs[Math.floor(rnd() * xs.length)];
    const r = (n: number): number => Math.round(rnd() * n * 100) / 100;
    const pt = () => ({ x: r(400), y: r(300) });
    const path = () => ({ closed: rnd() < 0.5, points: Array.from({ length: 3 + Math.floor(rnd() * 3) }, (_, i) => ({ ...pt(), ...(i > 0 && rnd() < 0.4 ? { c1: pt(), c2: pt() } : {}) })) });
    const shape = (id: string) => {
      const k = rnd();
      if (k < 0.3) return { id, type: 'stroke', points: Array.from({ length: 4 }, () => ({ ...pt(), p: rnd() })), brush: { size: r(12) + 1, taperStart: r(3), taperEnd: r(3), color: '#222222' } };
      if (k < 0.6) return { id, type: 'fill', paths: [path()], color: '#ff0000', ...(rnd() < 0.4 ? { gradient: { kind: 'linear', stops: [{ at: 0, color: '#000000' }, { at: 1, color: '#ffffff' }], from: pt(), to: pt() } } : {}) };
      if (k < 0.85) return { id, type: 'path', paths: [path()], fill: '#00ff00', stroke: rnd() < 0.7 ? { color: '#000000', width: r(6) + 1 } : null, opacity: 1, ...(rnd() < 0.3 ? { repeat: { kind: 'grid', cols: 2, rows: 2, dx: r(50), dy: r(50) } } : {}) };
      return { id, type: 'instance', symbolId: 's1', transform: { x: r(400), y: r(300), scaleX: 1 + r(1), scaleY: 1 + r(1), rotation: r(40), skew: 0, opacity: 1 } };
    };
    const effects = () => (rnd() < 0.5 ? [{ id: 'fx1', kind: 'blur', values: { radius: r(10) } }, { id: 'fx2', kind: 'shadow', values: { x: r(10), y: r(10), softness: r(8), color: '#000000' }, keys: [{ frame: 0, values: { x: 2, y: 3 } }] }, { id: 'fx3', kind: 'adjust', values: { brightness: 0 } }] : undefined);
    const docs = Array.from({ length: 24 }, (_, n) => {
      const w = pick([400, 640, 1280, 33]);
      const h = pick([300, 480, 720, 21]);
      const withRig = rnd() < 0.4;
      const doc: Record<string, unknown> = {
        format: 'frameling', version: 5, lineage: true, id: `d${n}`, name: 'Resize', width: w, height: h, fps: 12, length: 24, background: '#ffffff',
        layers: [
          { id: 'L1', name: 'Layer 1', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [{ id: 'c1', start: 0, length: 12, drawingId: 'd1', tween: { easing: 'linear', path: { points: [pt(), { ...pt(), c1: pt(), c2: pt() }] }, hints: [{ from: pt(), to: pt() }] } }, { id: 'c2', start: 12, length: 12, drawingId: 'd2' }], effects: effects(), ...(withRig ? { rig: { bones: [{ id: 'b1', name: 'Root', x: r(300), y: r(200), angle: 0, length: r(80) + 10 }, { id: 'b2', name: 'Arm', parent: 'b1', x: 0, y: 0, angle: 30, length: 40 }], poses: [{ id: 'p1', name: 'Pose', pose: { b1: { r: 10, x: r(20), y: r(30) }, b2: { r: 20 } } }] } } : {}) },
          { id: 'L2', name: 'Camera', kind: 'camera', visible: true, locked: false, opacity: 1, cels: [{ id: 'c3', start: 0, length: 24, drawingId: 'dc' }] },
        ],
        drawings: {
          d1: { id: 'd1', kind: 'vector', shapes: Array.from({ length: 4 }, (_, i) => shape(`s${i}`)), ...(withRig ? { pose: { b1: { r: 5, x: r(10), y: r(10) } } } : {}) },
          d2: { id: 'd2', kind: 'vector', shapes: [] },
          dc: { id: 'dc', kind: 'camera', view: { x: r(500), y: r(400), zoom: 1, rotation: 0 } },
          ds: { id: 'ds', kind: 'vector', shapes: [shape('t1')] },
        },
        symbols: { s1: { id: 's1', name: 'Symbol', layers: [{ id: 'SL', name: 'Inner', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [{ id: 'sc', start: 0, length: 12, drawingId: 'ds' }] }], length: 12 } },
        clips: [], markers: [], swatches: [],
        ...(rnd() < 0.6 ? { guides: [{ id: 'g1', axis: 'x', at: r(300) }, { id: 'g2', axis: 'y', at: r(200) }] } : {}),
        ...(rnd() < 0.4 ? { folders: { f1: { id: 'f1', name: 'Folder', effects: [{ id: 'fx9', kind: 'glow', values: { size: 8, color: '#ffffff' } }] } } } : {}),
      };
      return doc;
    });
    const ANCH: Anchor[] = ['nw', 'n', 'ne', 'w', 'c', 'e', 'sw', 's', 'se'];
    const cases = docs.map((doc) => {
      const w = pick([100, 399, 640, 1000, 2000, 7, 1280.5]);
      const h = pick([100, 301, 480, 700, 1500, 9]);
      const anchor = pick(ANCH);
      return { doc, w, h, anchor, canvas: resizeCanvas(doc as unknown as Doc, w, h, anchor), scale: scaleArtwork(doc as unknown as Doc, w, h) };
    });
    writeGolden('pageresize', 'resize', cases);
  });
});
