/**
 * Reference files for native/crates/fl-doc (lost.rs): today's "Where did my drawing go?" (src/canvas/lost.ts, lostHint.ts) run on
 * hand-made documents that each hide a drawing a different way, written to native/goldens/geom/lost. Each case holds the causes found
 * at a frame, the nearest frame that shows something, the words, and the document after the one-click fix (through the real store).
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/lost.gen.test.ts
 */
import { describe, it, vi } from 'vitest';
import type { Doc } from '../../src/core/format';
import { resetStore, store } from '../../src/core/store';
import { findLost, lostFixLabel, lostMessage, nearestShown } from '../../src/canvas/lost';
import { runGoldens, writeGolden } from './geomShared';

vi.mock('../../src/canvas/controller', () => ({ center: () => undefined }));

const path = (id: string, x: number, y: number, extra: Record<string, unknown> = {}) => ({
  id,
  type: 'path',
  paths: [{ closed: true, points: [{ x, y }, { x: x + 30, y }, { x: x + 30, y: y + 20 }, { x, y: y + 20 }] }],
  fill: '#00ff00',
  stroke: null,
  opacity: 1,
  ...extra,
});

const layer = (id: string, drawingId: string, extra: Record<string, unknown> = {}) => ({
  id,
  name: `Layer ${id}`,
  kind: 'vector',
  visible: true,
  locked: false,
  opacity: 1,
  cels: [{ id: `c-${id}`, start: 0, length: 6, drawingId }],
  ...extra,
});

const vec = (id: string, shapes: unknown[]) => ({ id, kind: 'vector', shapes });

function doc(layers: unknown[], drawings: Record<string, unknown>, extra: Record<string, unknown> = {}): Doc {
  return {
    format: 'frameling',
    version: 5,
    lineage: true,
    id: 'dl',
    name: 'Lost',
    width: 200,
    height: 100,
    fps: 12,
    length: 6,
    background: '#ffffff',
    layers,
    drawings,
    clips: [],
    markers: [],
    swatches: [],
    ...extra,
  } as unknown as Doc;
}

const folder = (id: string, extra: Record<string, unknown> = {}) => ({ id, name: 'Folder', visible: true, opacity: 1, ...extra });

describe.skipIf(!runGoldens)('where did my drawing go goldens', () => {
  it('writes them', async () => {
    const { fixLost } = await import('../../src/canvas/lostHint');
    const cases: unknown[] = [];
    const add = (name: string, d: Doc, frame: number) => {
      const causes = findLost(d, frame);
      const near = nearestShown(d, frame);
      const fixes = (causes ?? []).map((c) => {
        resetStore(JSON.parse(JSON.stringify(d)));
        fixLost(c, frame);
        const s = store().get();
        return { kind: c.kind, label: lostFixLabel(c), message: lostMessage(c), doc: JSON.parse(JSON.stringify(s.doc)), undo: store().undoLabel?.() ?? null };
      });
      cases.push({ name, doc: d, frame, causes, near, fixes });
    };
    const art = vec('d1', [path('s1', 20, 20)]);
    add('shown', doc([layer('L1', 'd1')], { d1: art }), 0);
    add('hidden layer', doc([layer('L1', 'd1', { visible: false })], { d1: art }), 0);
    add('hidden folder', doc([layer('L1', 'd1', { folder: 'f1' })], { d1: art }, { folders: { f1: folder('f1', { visible: false }) } }), 0);
    add('clear layer', doc([layer('L1', 'd1', { opacity: 0 })], { d1: art }), 0);
    add('clear folder', doc([layer('L1', 'd1', { folder: 'f1' })], { d1: art }, { folders: { f1: folder('f1', { opacity: 0 }) } }), 0);
    add('nested hidden folder', doc([layer('L1', 'd1', { folder: 'f2' })], { d1: art }, { folders: { f1: folder('f1', { visible: false }), f2: folder('f2', { parent: 'f1' }) } }), 0);
    add('masked', doc([layer('L1', 'd1'), layer('M1', 'dm', { mask: 'show' })], { d1: art, dm: vec('dm', [path('m1', 150, 60)]) }), 0);
    add('mask over it', doc([layer('L1', 'd1'), layer('M1', 'dm', { mask: 'show' })], { d1: art, dm: vec('dm', [path('m1', 10, 10)]) }), 0);
    add('clear shapes', doc([layer('L1', 'dc')], { dc: vec('dc', [path('s1', 20, 20, { opacity: 0 }), path('s2', 80, 20, { opacity: 0.01 })]) }), 0);
    add('off the page', doc([layer('L1', 'do')], { do: vec('do', [path('s1', 500, 400)]) }), 0);
    add('off the page left', doc([layer('L1', 'do')], { do: vec('do', [path('s1', -300, -120)]) }), 0);
    add('empty', doc([layer('L1', 'de')], { de: vec('de', []) }), 0);
    add('several causes', doc([layer('L1', 'd1', { visible: false }), layer('L2', 'do'), layer('L3', 'dc', { opacity: 0 })], { d1: art, do: vec('do', [path('s1', 500, 400)]), dc: vec('dc', [path('s9', 5, 5)]) }), 0);
    // Frame 3 is empty here, and the drawing is on the frames either side.
    const gap = layer('L1', 'd1', { cels: [{ id: 'c1', start: 0, length: 2, drawingId: 'd1' }, { id: 'c2', start: 3, length: 3, drawingId: 'd1' }] });
    add('gap between', doc([gap], { d1: art }), 2);
    // A move in progress: see-through on a key with an in-between after it is on purpose.
    const moving = layer('L1', 'dk', { cels: [{ id: 'c1', start: 0, length: 3, drawingId: 'dk', tween: { easing: 'linear' } }, { id: 'c2', start: 3, length: 3, drawingId: 'dk2' }] });
    add('fading in', doc([moving], { dk: vec('dk', [path('s1', 20, 20, { opacity: 0 })]), dk2: vec('dk2', [path('s1', 20, 20)]) }), 1);
    add('camera only', doc([{ id: 'C', name: 'Camera', kind: 'camera', visible: true, locked: false, opacity: 1, cels: [{ id: 'cc', start: 0, length: 6, drawingId: 'dcam' }] }], { dcam: { id: 'dcam', kind: 'camera', view: { x: 0, y: 0, zoom: 1, rotation: 0 } } }), 0);
    add('tilemap hidden', doc([{ id: 'T', name: 'Tiles', kind: 'tilemap', pixelSize: 8, visible: false, locked: false, opacity: 1, cels: [{ id: 'ct', start: 0, length: 6, drawingId: 'dt' }] }], { dt: { id: 'dt', kind: 'tilemap', cols: 2, rows: 2, cells: [0, 1, 0, 0] } }), 0);
    writeGolden('lost', 'find', cases);
  });
});
