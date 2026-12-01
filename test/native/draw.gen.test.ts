// @vitest-environment jsdom
/**
 * Reference runs for the native (Rust) drawing tools: the vector brush, the pencil and the vector eraser
 * (src/tools/brush.ts, pencil.ts, eraser.ts, vectorStroke.ts, edit.ts), driven the way the canvas drives them: a press,
 * the moves, a release, each a ToolPointer, exactly what the pen path hands a tool. The document after every action is
 * written beside what Undo and Redo hold, so native/crates/fl-app (app/draw) can be held to the very same steps: the
 * stroke's points, widths and opacity, which drawing it lands in, the labels and what Undo takes back.
 *
 *   scenes.json.gz   every scene: its start document, its settings, its actions and, after each action, the document,
 *                    the Undo and Redo lists, the hints the tool gave and the selection.
 *
 * What the scenes leave out, because the native tools leave it out for now: pixel layers, merge layers, mirror drawing,
 * Hold to tidy, pulling the ends onto lines and the page (the scenes turn "snap while drawing" off), the clean line, and tips that need the dab engine.
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/draw):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/draw.gen.test.ts
 */
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest';
import type { Doc } from '../../src/core/format';
import { setUidSource } from '../../src/core/doc';
import { setChoice, setChoiceAsker } from '../../src/core/choices';
import type { Tool, ToolContext, ToolPointer } from '../../src/core/registry';
import { resetStore, store } from '../../src/core/store';
import { resetPen, setToolPen, setPenDevice } from '../../src/tablet/settings';
import { brushTool } from '../../src/tools/brush';
import { eraserTool } from '../../src/tools/eraser';
import { pencilTool } from '../../src/tools/pencil';
import { forgetLastVectorEnd } from '../../src/tools/vectorStroke';
import { resetToolSettings, setToolSettings } from '../../src/tools/settings';
import { setHistorySteps } from '../../src/core/store';
import { setViewSettings } from '../../src/canvas/viewSettings';

const OUT = join(__dirname, '../../native/goldens/draw');
const run = process.env.NATIVE_GOLDENS === '1';

/** A small seeded random source, so the generated strokes are the same every run. */
function rng(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

// ---------------------------------------------------------------------------------------------------------------------
// The pointer streams

type Ptr = ToolPointer;

const mouse = (x: number, y: number, time: number, extra: Partial<Ptr> = {}): Ptr => ({ x, y, pressure: 0.5, hasPressure: false, shift: false, alt: false, mod: false, button: 0, pointerType: 'mouse', time, ...extra });
const pen = (x: number, y: number, time: number, pressure: number, extra: Partial<Ptr> = {}): Ptr => ({ x, y, pressure, hasPressure: true, shift: false, alt: false, mod: false, button: 0, pointerType: 'pen', time, ...extra });

/** A wavy hand-drawn line from (x0, y0) to (x1, y1). */
function wave(n: number, x0: number, y0: number, x1: number, y1: number, amp: number, seed: number, make: (x: number, y: number, t: number, k: number) => Ptr): Ptr[] {
  const r = rng(seed);
  const out: Ptr[] = [];
  for (let i = 0; i < n; i++) {
    const k = i / (n - 1);
    const wob = Math.sin(k * Math.PI * 3) * amp + (r() - 0.5) * amp * 0.2;
    out.push(make(x0 + (x1 - x0) * k, y0 + (y1 - y0) * k + wob, i * 8, k));
  }
  return out;
}

const mouseWave = (n: number, x0: number, y0: number, x1: number, y1: number, amp: number, seed: number, extra: Partial<Ptr> = {}) => wave(n, x0, y0, x1, y1, amp, seed, (x, y, t) => mouse(x, y, t, extra));
/** A pen stroke: pressure rises, holds and fades, and the pen leans a little. */
const penWave = (n: number, x0: number, y0: number, x1: number, y1: number, amp: number, seed: number, lean = true) =>
  wave(n, x0, y0, x1, y1, amp, seed, (x, y, t, k) => pen(x, y, t, Math.max(0.02, Math.sin(k * Math.PI) * 0.9 + 0.05), lean ? { tiltX: 10 + k * 40, tiltY: -20 + k * 30 } : {}));

// ---------------------------------------------------------------------------------------------------------------------
// The scenes

type Action =
  | { do: 'stroke'; tool: 'brush' | 'pencil' | 'eraser'; ptrs: Ptr[]; zoom?: number }
  | { do: 'cancel'; tool: 'brush' | 'pencil' | 'eraser'; ptrs: Ptr[]; zoom?: number }
  | { do: 'ui'; patch: Record<string, unknown> }
  | { do: 'toolSettings'; patch: Record<string, unknown> }
  | { do: 'penTool'; id: string; patch: Record<string, unknown> }
  | { do: 'choice'; id: string; value: string | null }
  | { do: 'undo' }
  | { do: 'redo' }
  | { do: 'wait'; ms: number };

interface Scene {
  name: string;
  doc: Doc;
  actions: Action[];
}

const stroke = (id: string, x: number, y: number, x2: number, y2: number) => ({
  id,
  type: 'stroke',
  points: [
    { x, y, p: 0.5 },
    { x: (x + x2) / 2, y: (y + y2) / 2, p: 0.5 },
    { x: x2, y: y2, p: 0.5 },
  ],
  brush: { size: 8, thinning: 0.6, smoothing: 0.5, streamline: 0.5, taperStart: 0, taperEnd: 0, capStart: true, capEnd: true },
  color: '#1d1b26',
  opacity: 1,
});

const box = (id: string, x: number, y: number, w: number, h: number) => ({
  id,
  type: 'path',
  paths: [{ closed: true, points: [{ x, y }, { x: x + w, y }, { x: x + w, y: y + h }, { x, y: y + h }] }],
  fill: '#ff0000',
  stroke: null,
  opacity: 1,
});

interface DocOpts {
  id: string;
  cels?: unknown[];
  drawings?: Record<string, unknown>;
  layers?: unknown[];
  length?: number;
  extraLayers?: unknown[];
  animated?: boolean;
}

function mkDoc(o: DocOpts): Doc {
  const layers = o.layers ?? [{ id: 'L1', name: 'Layer 1', kind: 'vector', visible: true, locked: false, opacity: 1, cels: o.cels ?? [] }];
  return {
    format: 'frameling',
    version: 5,
    lineage: true,
    id: o.id,
    name: 'Draw run',
    width: 400,
    height: 300,
    fps: 12,
    length: o.length ?? 24,
    ...(o.animated === undefined ? {} : { animated: o.animated }),
    background: '#ffffff',
    layers,
    drawings: o.drawings ?? {},
    clips: [],
    markers: [],
    swatches: [],
  } as unknown as Doc;
}

function scenes(): Scene[] {
  const out: Scene[] = [];
  const add = (name: string, doc: Doc, actions: Action[]) => out.push({ name, doc, actions });

  // A plain mouse stroke on an empty page makes a drawing, a key and a stroke, as one step.
  add('mouse-brush-empty', mkDoc({ id: 'd-mouse' }), [
    { do: 'stroke', tool: 'brush', ptrs: mouseWave(40, 40, 60, 360, 90, 25, 1) },
    { do: 'undo' },
    { do: 'redo' },
    { do: 'stroke', tool: 'brush', ptrs: mouseWave(25, 40, 160, 360, 200, 15, 2) },
  ]);

  // A click without a drag is a dot.
  add('dot', mkDoc({ id: 'd-dot' }), [
    { do: 'stroke', tool: 'brush', ptrs: [mouse(100, 100, 0), mouse(100, 100, 5)] },
    { do: 'stroke', tool: 'pencil', ptrs: [mouse(140, 100, 0), mouse(140, 100, 5)] },
  ]);

  // A pen: pressure sets the widths and the line says a real pen drew it.
  add('pen-brush', mkDoc({ id: 'd-pen' }), [
    { do: 'stroke', tool: 'brush', ptrs: penWave(60, 30, 80, 370, 120, 30, 3, false) },
    { do: 'stroke', tool: 'brush', ptrs: penWave(60, 30, 180, 370, 220, 20, 4, true) },
  ]);

  // Pressure that darkens the line: its opacity is the average strength along it.
  add('pen-opacity', mkDoc({ id: 'd-opacity' }), [
    { do: 'penTool', id: 'brush', patch: { opacity: true } },
    { do: 'stroke', tool: 'brush', ptrs: penWave(50, 30, 80, 370, 100, 20, 5, false) },
    { do: 'penTool', id: 'pencil', patch: { opacity: true, size: true } },
    { do: 'stroke', tool: 'pencil', ptrs: penWave(50, 30, 180, 370, 190, 20, 6, false) },
  ]);

  // Leaning: the tilt turns into the width (and the brush's thinning goes to full).
  add('pen-tilt', mkDoc({ id: 'd-tilt' }), [
    { do: 'penTool', id: 'brush', patch: { tilt: true } },
    { do: 'stroke', tool: 'brush', ptrs: penWave(50, 30, 80, 370, 100, 20, 7, true) },
    { do: 'penTool', id: 'pencil', patch: { tilt: true, size: true } },
    { do: 'stroke', tool: 'pencil', ptrs: penWave(50, 30, 200, 370, 190, 20, 8, true) },
  ]);

  // The pencil: its own thin settings, its size from the tool settings.
  add('pencil', mkDoc({ id: 'd-pencil' }), [
    { do: 'stroke', tool: 'pencil', ptrs: mouseWave(45, 40, 70, 360, 100, 20, 9) },
    { do: 'toolSettings', patch: { pencilSize: 6 } },
    { do: 'stroke', tool: 'pencil', ptrs: mouseWave(45, 40, 170, 360, 150, 20, 10) },
    { do: 'ui', patch: { color: '#ff3366' } },
    { do: 'stroke', tool: 'pencil', ptrs: penWave(45, 40, 230, 360, 250, 20, 11, true) },
  ]);

  // The brush as chosen in the options: size, thinning, tapers.
  add('brush-options', mkDoc({ id: 'd-options' }), [
    { do: 'ui', patch: { brush: { size: 20, thinning: 0, smoothing: 0.2, streamline: 0.8, taperStart: 10, taperEnd: 30, capStart: false, capEnd: true }, color: '#0044ff' } },
    { do: 'stroke', tool: 'brush', ptrs: mouseWave(40, 40, 80, 360, 120, 25, 12) },
    { do: 'ui', patch: { brush: { size: 4, thinning: 0.9, smoothing: 0.9, streamline: 0.1, taperStart: 0, taperEnd: 0, capStart: true, capEnd: false } } },
    { do: 'stroke', tool: 'brush', ptrs: penWave(40, 40, 180, 360, 220, 25, 13, false) },
  ]);

  // Points closer together than a third of a screen pixel are dropped, so zoom changes how many are kept.
  const dense = mouseWave(300, 40, 60, 80, 70, 4, 14);
  add('thinned-points', mkDoc({ id: 'd-thin' }), [
    { do: 'stroke', tool: 'brush', ptrs: dense, zoom: 1 },
    { do: 'stroke', tool: 'brush', ptrs: dense.map((p) => ({ ...p, y: p.y + 40 })), zoom: 0.25 },
    { do: 'stroke', tool: 'brush', ptrs: dense.map((p) => ({ ...p, y: p.y + 80 })), zoom: 8 },
  ]);

  // Shift+click lays a line from where the last stroke ended.
  add('shift-line', mkDoc({ id: 'd-shift' }), [
    { do: 'stroke', tool: 'brush', ptrs: mouseWave(20, 40, 60, 200, 100, 10, 15) },
    { do: 'stroke', tool: 'brush', ptrs: [mouse(300, 200, 0, { shift: true }), mouse(300, 200, 4, { shift: true })] },
    { do: 'stroke', tool: 'pencil', ptrs: [mouse(350, 40, 0, { shift: true }), mouse(350, 40, 4, { shift: true })] },
    { do: 'undo' },
    { do: 'stroke', tool: 'pencil', ptrs: [mouse(350, 40, 0, { shift: true }), mouse(350, 40, 4, { shift: true })] },
  ]);

  // Strokes on a key that already exists, and on another frame of a held key (the first answer, then each way).
  const held = (id: string) =>
    mkDoc({ id, cels: [{ id: 'c1', start: 0, length: 8, drawingId: 'fx1' }], drawings: { fx1: { id: 'fx1', kind: 'vector', shapes: [stroke('s1', 50, 50, 300, 60)] } } });
  add('held-new-key', held('d-held-new'), [
    { do: 'stroke', tool: 'brush', ptrs: mouseWave(20, 40, 120, 360, 130, 10, 16) },
    { do: 'ui', patch: { frame: 3 } },
    { do: 'stroke', tool: 'brush', ptrs: mouseWave(20, 40, 160, 360, 170, 10, 17) },
    { do: 'undo' },
    { do: 'redo' },
    { do: 'ui', patch: { frame: 3 } },
    { do: 'stroke', tool: 'pencil', ptrs: mouseWave(20, 40, 200, 360, 210, 10, 18) },
  ]);
  add('held-edit-held', held('d-held-edit'), [
    { do: 'choice', id: 'draw.heldFrame', value: 'edit-held' },
    { do: 'ui', patch: { frame: 5 } },
    { do: 'stroke', tool: 'brush', ptrs: mouseWave(20, 40, 160, 360, 170, 10, 19) },
    { do: 'undo' },
  ]);

  // An empty frame after a key: a new key reaching the end, or one frame, by the preference.
  add('empty-frame-key', held('d-empty-frame'), [
    { do: 'ui', patch: { frame: 10 } },
    { do: 'stroke', tool: 'brush', ptrs: mouseWave(20, 40, 160, 360, 170, 10, 20) },
    { do: 'ui', patch: { frame: 14 } },
    { do: 'choice', id: 'timeline.newKeyHold', value: 'one-frame' },
    { do: 'stroke', tool: 'brush', ptrs: mouseWave(20, 40, 100, 360, 110, 10, 21) },
    { do: 'ui', patch: { frame: 30 } },
    { do: 'stroke', tool: 'brush', ptrs: mouseWave(20, 40, 100, 360, 110, 10, 22) },
  ]);

  // An automatic hold: drawing on a later frame starts a new drawing there.
  add('auto-hold', mkDoc({ id: 'd-auto', cels: [{ id: 'c1', start: 0, length: 24, drawingId: 'fx1', autoHold: true }], drawings: { fx1: { id: 'fx1', kind: 'vector', shapes: [stroke('s1', 50, 50, 300, 60)] } } }), [
    { do: 'ui', patch: { frame: 6 } },
    { do: 'stroke', tool: 'brush', ptrs: mouseWave(20, 40, 160, 360, 170, 10, 23) },
    { do: 'ui', patch: { frame: 0 } },
    { do: 'stroke', tool: 'pencil', ptrs: mouseWave(20, 40, 200, 360, 190, 10, 24) },
  ]);

  // A drawing shown in two places: asked, then remembered; the 'own' answer gives this place a copy.
  const shared = (id: string) =>
    mkDoc({
      id,
      cels: [
        { id: 'c1', start: 0, length: 4, drawingId: 'fx1' },
        { id: 'c2', start: 8, length: 4, drawingId: 'fx1' },
      ],
      drawings: { fx1: { id: 'fx1', kind: 'vector', shapes: [stroke('s1', 50, 50, 300, 60)] } },
    });
  add('shared-everywhere', shared('d-shared-all'), [{ do: 'stroke', tool: 'brush', ptrs: mouseWave(20, 40, 160, 360, 170, 10, 25) }]);
  add('shared-own', shared('d-shared-own'), [
    { do: 'choice', id: 'draw.sharedDrawing', value: 'own' },
    { do: 'ui', patch: { frame: 8 } },
    { do: 'stroke', tool: 'brush', ptrs: mouseWave(20, 40, 160, 360, 170, 10, 26) },
    { do: 'undo' },
  ]);

  // A key with a tween after it. A shape tween (a morph) can't be cut in two, so drawing inside it says why; a plain one acts as a held key.
  const tweened = (id: string, kind: string) =>
    mkDoc({
      id,
      cels: [
        { id: 'c1', start: 0, length: 8, drawingId: 'fx1', tween: { kind, ease: 'linear' } },
        { id: 'c2', start: 8, length: 4, drawingId: 'fx2' },
      ],
      drawings: { fx1: { id: 'fx1', kind: 'vector', shapes: [stroke('s1', 50, 50, 300, 60)] }, fx2: { id: 'fx2', kind: 'vector', shapes: [stroke('s2', 50, 150, 300, 160)] } },
    });
  add('morph', tweened('d-morph', 'shape'), [
    { do: 'ui', patch: { frame: 4 } },
    { do: 'stroke', tool: 'brush', ptrs: mouseWave(20, 40, 220, 360, 230, 10, 27) },
    { do: 'ui', patch: { frame: 0 } },
    { do: 'stroke', tool: 'brush', ptrs: mouseWave(20, 40, 220, 360, 230, 10, 37) },
  ]);
  add('tween-held', tweened('d-tween', 'classic'), [
    { do: 'ui', patch: { frame: 4 } },
    { do: 'stroke', tool: 'brush', ptrs: mouseWave(20, 40, 220, 360, 230, 10, 27) },
  ]);

  // A layer that can't be drawn on: the hint is the reason, and nothing changes.
  const flags = (extra: Record<string, unknown>) => mkDoc({ id: 'd-flags' + Object.keys(extra)[0], layers: [{ id: 'L1', name: 'Layer 1', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [], ...extra }] });
  add('locked', flags({ locked: true }), [{ do: 'stroke', tool: 'brush', ptrs: mouseWave(10, 40, 60, 360, 90, 10, 28) }, { do: 'stroke', tool: 'eraser', ptrs: mouseWave(10, 40, 60, 360, 90, 10, 28) }]);
  add('hidden', flags({ visible: false }), [{ do: 'stroke', tool: 'pencil', ptrs: mouseWave(10, 40, 60, 360, 90, 10, 29) }]);
  add('bones', flags({ rig: { bones: [] } }), [{ do: 'stroke', tool: 'brush', ptrs: mouseWave(10, 40, 60, 360, 90, 10, 30) }]);
  add('no-layer', mkDoc({ id: 'd-nolayer', layers: [] }), [{ do: 'stroke', tool: 'brush', ptrs: mouseWave(10, 40, 60, 360, 90, 10, 31) }]);

  // Two layers: the picked one gets the stroke, and the doc grows its length to hold a key past the end.
  add(
    'two-layers',
    mkDoc({
      id: 'd-two',
      layers: [
        { id: 'L1', name: 'Layer 1', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [{ id: 'c1', start: 0, length: 24, drawingId: 'fx1' }] },
        { id: 'L2', name: 'Layer 2', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [] },
      ],
      drawings: { fx1: { id: 'fx1', kind: 'vector', shapes: [stroke('s1', 50, 50, 300, 60)] } },
    }),
    [
      { do: 'stroke', tool: 'brush', ptrs: mouseWave(10, 40, 60, 360, 90, 10, 32) },
      { do: 'ui', patch: { activeLayerId: 'L1' } },
      { do: 'stroke', tool: 'brush', ptrs: mouseWave(10, 40, 120, 360, 90, 10, 33) },
    ],
  );

  // A stroke given up half way leaves nothing, and a stroke on a still (animated off) page.
  add('cancel', mkDoc({ id: 'd-cancel' }), [{ do: 'cancel', tool: 'brush', ptrs: mouseWave(10, 40, 60, 360, 90, 10, 34) }, { do: 'stroke', tool: 'brush', ptrs: mouseWave(10, 40, 60, 360, 90, 10, 35) }]);
  add('still', mkDoc({ id: 'd-still', animated: false, length: 1 }), [{ do: 'stroke', tool: 'brush', ptrs: mouseWave(10, 40, 60, 360, 90, 10, 36) }]);

  // The eraser. A page with a few lines and a box on it.
  const lines = (id: string) =>
    mkDoc({
      id,
      cels: [{ id: 'c1', start: 0, length: 24, drawingId: 'fx1' }],
      drawings: { fx1: { id: 'fx1', kind: 'vector', shapes: [stroke('s1', 50, 50, 350, 60), stroke('s2', 50, 100, 350, 110), stroke('s3', 50, 150, 350, 140), box('b1', 100, 200, 120, 60)] } },
    });
  add('erase-bit', lines('d-erase-bit'), [
    { do: 'stroke', tool: 'eraser', ptrs: [mouse(200, 30, 0), mouse(200, 60, 8), mouse(200, 90, 16), mouse(200, 125, 24), mouse(200, 160, 32)] },
    { do: 'undo' },
    { do: 'redo' },
    { do: 'toolSettings', patch: { eraserSize: 40 } },
    { do: 'stroke', tool: 'eraser', ptrs: mouseWave(30, 60, 205, 300, 240, 8, 40) },
  ]);
  add('erase-whole', lines('d-erase-whole'), [
    { do: 'choice', id: 'eraser.vectorWay', value: 'whole' },
    { do: 'stroke', tool: 'eraser', ptrs: [mouse(200, 30, 0), mouse(200, 60, 8), mouse(200, 90, 16), mouse(200, 125, 24), mouse(200, 160, 32)] },
    { do: 'undo' },
    { do: 'stroke', tool: 'eraser', ptrs: [mouse(120, 220, 0), mouse(130, 225, 8), mouse(140, 225, 16)] },
  ]);
  add('erase-pen', lines('d-erase-pen'), [
    { do: 'penTool', id: 'eraser', patch: { size: true } },
    { do: 'stroke', tool: 'eraser', ptrs: [pen(200, 40, 0, 0.9), pen(200, 70, 8, 0.4), pen(200, 100, 16, 0.2), pen(200, 130, 24, 0.7), pen(200, 160, 32, 0.9)] },
  ]);
  add('erase-nothing', lines('d-erase-nothing'), [
    { do: 'stroke', tool: 'eraser', ptrs: [mouse(20, 280, 0), mouse(60, 285, 8), mouse(100, 285, 16)] },
    { do: 'ui', patch: { frame: 30 } },
    { do: 'stroke', tool: 'eraser', ptrs: [mouse(20, 280, 0), mouse(60, 285, 8), mouse(100, 285, 16)] },
  ]);
  add('erase-shift', lines('d-erase-shift'), [
    { do: 'stroke', tool: 'eraser', ptrs: [mouse(100, 20, 0), mouse(100, 40, 8), mouse(100, 60, 16)] },
    { do: 'stroke', tool: 'eraser', ptrs: [mouse(300, 160, 0, { shift: true }), mouse(300, 160, 8, { shift: true })] },
  ]);

  // A merge layer: strokes join and cut what they land on, and the eraser rubs out area.
  add(
    'merge-layer',
    mkDoc({
      id: 'd-merge',
      layers: [{ id: 'L1', name: 'Layer 1', kind: 'vector', visible: true, locked: false, opacity: 1, drawMode: 'merge', cels: [{ id: 'c1', start: 0, length: 24, drawingId: 'fx1' }] }],
      drawings: { fx1: { id: 'fx1', kind: 'vector', shapes: [box('b1', 100, 100, 150, 90)] } },
    }),
    [
      { do: 'stroke', tool: 'brush', ptrs: mouseWave(30, 60, 150, 320, 150, 0, 43) },
      { do: 'stroke', tool: 'eraser', ptrs: [mouse(180, 90, 0), mouse(180, 120, 8), mouse(180, 150, 16), mouse(180, 200, 24)] },
      { do: 'undo' },
      { do: 'undo' },
    ],
  );

  // Drawing then rubbing out in a row, with Undo walking back through both.
  add('draw-erase-undo', mkDoc({ id: 'd-mix' }), [
    { do: 'stroke', tool: 'brush', ptrs: mouseWave(40, 40, 100, 360, 100, 0, 41) },
    { do: 'stroke', tool: 'eraser', ptrs: [mouse(200, 70, 0), mouse(200, 100, 8), mouse(200, 130, 16)] },
    { do: 'wait', ms: 5000 },
    { do: 'stroke', tool: 'pencil', ptrs: mouseWave(40, 40, 140, 360, 140, 0, 42) },
    { do: 'undo' },
    { do: 'undo' },
    { do: 'undo' },
    { do: 'redo' },
    { do: 'redo' },
  ]);
  return out;
}

// ---------------------------------------------------------------------------------------------------------------------
// Running one

const tools: Record<string, Tool> = { brush: brushTool, pencil: pencilTool, eraser: eraserTool };

function ctxFor(zoom: number, hints: string[]): ToolContext {
  return { zoom, requestOverlay: () => {}, hint: (m) => void hints.push(m) };
}

/** What the store holds, as plain JSON. */
function snapshot(hints: string[]) {
  const s = store();
  const { done, undone } = s.historyList();
  const st = s.get();
  return {
    doc: JSON.parse(JSON.stringify(st.doc)),
    done: done.map((e) => e.label),
    undone: undone.map((e) => e.label),
    canUndo: s.canUndo(),
    canRedo: s.canRedo(),
    frame: st.ui.frame,
    activeLayerId: st.ui.activeLayerId,
    selection: st.ui.selection,
    dirty: st.ui.dirty,
    hints: [...hints],
  };
}

function runScene(sc: Scene) {
  let now = 1_000_000;
  const spy = vi.spyOn(Date, 'now').mockImplementation(() => now);
  // The same ids the Rust side hands out: the prefix then a count.
  let n = 0;
  setUidSource((p) => `${p}${++n}`);
  setHistorySteps(300);
  resetPen();
  resetToolSettings();
  forgetLastVectorEnd();
  // Pulling a stroke's ends onto the page, guides and other lines is not in the native tools yet, so the scenes run with it off.
  setViewSettings({ snapDraw: false });
  for (const id of ['draw.heldFrame', 'draw.sharedDrawing', 'draw.tweenFrame', 'eraser.vectorWay', 'timeline.newKeyHold']) setChoice(id, undefined);
  const s = resetStore(structuredClone(sc.doc));
  const after: unknown[] = [];
  const hints: string[] = [];
  try {
    for (const a of sc.actions) {
      hints.length = 0;
      switch (a.do) {
        case 'stroke':
        case 'cancel': {
          const t = tools[a.tool];
          const c = ctxFor(a.do === 'stroke' ? a.zoom ?? 1 : 1, hints);
          s.setUi({ tool: a.tool, zoom: a.zoom ?? 1 });
          t.down?.(a.ptrs[0], c);
          const last = a.ptrs[a.ptrs.length - 1];
          for (const p of a.ptrs.slice(1, -1)) t.move?.(p, c);
          if (a.do === 'stroke') t.up?.(last, c);
          else t.cancel?.(c);
          now += 1000;
          break;
        }
        case 'ui':
          s.setUi(a.patch as never);
          break;
        case 'toolSettings':
          setToolSettings(a.patch as never);
          break;
        case 'penTool':
          setToolPen(a.id as never, a.patch as never);
          break;
        case 'choice':
          setChoice(a.id, a.value ?? undefined);
          break;
        case 'undo':
          s.undo();
          break;
        case 'redo':
          s.redo();
          break;
        case 'wait':
          now += a.ms;
          break;
      }
      after.push(snapshot(hints));
    }
  } finally {
    spy.mockRestore();
    setUidSource(null);
  }
  return { name: sc.name, doc: sc.doc, actions: sc.actions, after };
}

describe('native draw goldens', () => {
  beforeAll(() => {
    setChoiceAsker(null);
  });
  afterAll(() => {
    setUidSource(null);
  });
  it.skipIf(!run)('writes the drawing tools reference runs', () => {
    void setPenDevice;
    rmSync(OUT, { recursive: true, force: true });
    mkdirSync(OUT, { recursive: true });
    const all = scenes().map(runScene);
    writeFileSync(join(OUT, 'scenes.json.gz'), gzipSync(Buffer.from(JSON.stringify({ scenes: all })), { level: 9 }));
    // Guards: the scenes did something (strokes landed, steps were made, the refusals said why).
    const by = (n: string) => all.find((s) => s.name === n)!;
    const shapesOf = (s: ReturnType<typeof runScene>) => Object.values((s.after[s.after.length - 1] as { doc: Doc }).doc.drawings).flatMap((d) => (d as { shapes: unknown[] }).shapes ?? []);
    expect(shapesOf(by('mouse-brush-empty')).length).toBe(2);
    expect(shapesOf(by('pen-brush')).length).toBe(2);
    expect((by('locked').after[0] as { hints: string[] }).hints.length).toBe(1);
    expect((by('erase-bit').after[0] as { done: string[] }).done).toContain('Erase part of a line');
    expect((by('erase-whole').after[1] as { done: string[] }).done).toContain('Erase lines');
  });
});
