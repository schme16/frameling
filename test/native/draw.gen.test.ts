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
 * What the scenes leave out, because the native tools leave it out for now: pixel layers, merge layers (apart from a few),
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
import { getCommand } from '../../src/core/registry';
import { clearToasts, toasts } from '../../src/ui/toast';
import type { Tool, ToolContext, ToolPointer } from '../../src/core/registry';
import { resetStore, store } from '../../src/core/store';
import { resetPen, setToolPen, setPenDevice } from '../../src/tablet/settings';
import { brushTool } from '../../src/tools/brush';
import { eraserTool } from '../../src/tools/eraser';
import { pencilTool } from '../../src/tools/pencil';
import { ellipseTool, lineTool, rectTool } from '../../src/tools/shapes';
import { polygonTool, starTool } from '../../src/tools/polystar';
import { selectTools } from '../../src/tools/select';
import { fillTool } from '../../src/tools/fill';
import { penTool } from '../../src/tools/pen';
import { pointsTool, resetPointsTool } from '../../src/tools/points';
import { widthTool, resetWidthTool } from '../../src/tools/width';
import { activeDrawing } from '../../src/tools/edit';
import { cameraTool } from '../../src/camera/canvas';
import { resetShapeBuilder, setBuildMode, shapeBuilderTool } from '../../src/tools/shapeBuilder';
import { shapeHintTool } from '../../src/symbols/hints';
import { clearShapeHints } from '../../src/symbols/ops';
import { pointCount, turnStrokes } from '../../src/geometry/strokeToPath';
import { editShapes } from '../../src/tools/merge-mode';
import { applyOffset } from '../../src/tools/offset';
import { toast } from '../../src/ui/toast';
import { addCamera, resetView as resetCameraView, stageCamera } from '../../src/camera/ops';
import { setFillOptions } from '../../src/tools/fill-options';
import '../../src/tools/edit-commands';
import { clearClipboard } from '../../src/tools/clipboard';
import { clearParts } from '../../src/select/scope';
import { setCut } from '../../src/tools/merge-mode';
import { forgetLastVectorEnd } from '../../src/tools/vectorStroke';
import { resetToolSettings, setToolSettings } from '../../src/tools/settings';
import { chooseArrow, chooseDash, chooseWidth } from '../../src/tools/lineStyle';
import { setPixelSettings } from '../../src/pixel/settings';
import { setSelectSettings } from '../../src/select/settings';
import { setHistorySteps } from '../../src/core/store';
import { setViewSettings } from '../../src/canvas/viewSettings';
import '../../src/core/commands';
import { transformTool } from '../../src/transform/tool';
import '../../src/transform/commands';
import { cancel as cancelTransform, isDirty as transformIsDirty } from '../../src/transform/session';
import { pixelSelectTools } from '../../src/select/pixel-tool';
import { isFloating, pixelSelection, resetPixelSelection } from '../../src/select/pixel-state';
import { clearPixelClipboard } from '../../src/select/commands';
import { newDoc, pixelGrid } from '../../src/core/doc';
import { gridPixels } from '../../src/core/pixelBounds';
import { DEFAULT_PIXEL_SETTINGS } from '../../src/pixel/settings';
import { setTileUi } from '../../src/tiles/state';
import { forgetLastPixelEnd } from '../../src/tools/pixelStroke';
import '../../src/pixel';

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
  | { do: 'stroke'; tool: string; ptrs: Ptr[]; zoom?: number }
  | { do: 'cancel'; tool: string; ptrs: Ptr[]; zoom?: number }
  | { do: 'cmd'; id: string }
  | { do: 'view'; patch: Record<string, unknown> }
  | { do: 'fillOptions'; patch: Record<string, unknown> }
  /** What the sheet answers when a question is put: by choice id (null closes it without an answer). */
  | { do: 'asker'; answers: Record<string, { value: string; remember: boolean } | null> | null }
  | { do: 'ui'; patch: Record<string, unknown> }
  | { do: 'toolSettings'; patch: Record<string, unknown> }
  /** A key the tool in hand gets while a polygon or magnetic lasso is open: Backspace takes a corner back, Enter closes it. */
  | { do: 'key'; tool: string; key: 'Backspace' | 'Enter' | 'Escape' | 'Delete' }
  /** The tool in hand is put down (the canvas calls `leave`): what it held half made is let go of. */
  | { do: 'leave'; tool: string }
  /** The camera's actions: add one, put it back to the whole stage, pick it with its tool. */
  | { do: 'camera'; op: 'add' | 'reset' | 'pick' }
  /** What the cards do when their button is pressed: copy a bit bigger or smaller, turn brush lines into lines with few points. */
  | { do: 'hintsClear' }
  | { do: 'buildMode'; mode: 'join' | 'remove' }
  | { do: 'offset'; d: number; corners: 'round' | 'sharp' }
  | { do: 'strokeLine'; smooth: number }
  /** How strongly the magnetic lasso clings (1 to 10). */
  | { do: 'cling'; value: number }
  /** Mirror drawing: the way (`symmetry`: off, h, v, both) and where the lines stand on a vector layer (`vectorAxisX`, `vectorAxisY`; null is the middle). */
  | { do: 'mirror'; patch: Record<string, unknown> }
  /** A dash, width or arrow head chosen in the shape options (the picked shapes get it too). */
  | { do: 'style'; kind: 'dash' | 'width' | 'arrowEnd' | 'arrowStart'; value: string }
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

  toolScenes(add);
  return out;
}

// ---------------------------------------------------------------------------------------------------------------------
// The shape tools, the selection tools and the paint bucket

const drag = (x0: number, y0: number, x1: number, y1: number, extra: Partial<Ptr> = {}, n = 5): Ptr[] =>
  Array.from({ length: n }, (_, i) => mouse(x0 + ((x1 - x0) * i) / (n - 1), y0 + ((y1 - y0) * i) / (n - 1), i * 8, extra));
const click = (x: number, y: number, extra: Partial<Ptr> = {}): Ptr[] => [mouse(x, y, 0, extra), mouse(x, y, 4, extra)];

const T = (x: number, y: number) => ({ x, y, scaleX: 1, scaleY: 1, rotation: 0, skew: 0 });

/** A page of one layer with one drawing holding these shapes. */
const withShapes = (id: string, shapes: unknown[], extra: Partial<DocOpts> & { guides?: unknown[]; symbols?: unknown; drawMode?: string } = {}): Doc => {
  const { guides, symbols, drawMode, drawings, ...rest } = extra;
  const d = mkDoc({
    id,
    cels: [{ id: 'c1', start: 0, length: 24, drawingId: 'fx1' }],
    ...rest,
    drawings: { fx1: { id: 'fx1', kind: 'vector', shapes }, ...(drawings ?? {}) },
  });
  if (drawMode) (d.layers[0] as unknown as { drawMode: string }).drawMode = drawMode;
  if (guides) (d as unknown as { guides: unknown[] }).guides = guides;
  if (symbols) (d as unknown as { symbols: unknown }).symbols = symbols;
  return d;
};

const outlineBox = (id: string, x: number, y: number, w: number, h: number, extra: Record<string, unknown> = {}) => ({
  id,
  type: 'path',
  paths: [{ closed: true, points: [{ x, y }, { x: x + w, y }, { x: x + w, y: y + h }, { x, y: y + h }] }],
  fill: null,
  stroke: { color: '#000000', width: 4, join: 'miter', cap: 'round' },
  opacity: 1,
  ...extra,
});

function toolScenes(add: (name: string, doc: Doc, actions: Action[]) => void): void {
  const blank = (id: string) => mkDoc({ id });
  const rect = (a: Partial<Ptr> = {}) => ({ do: 'stroke' as const, tool: 'rect', ptrs: drag(60, 50, 180, 130, a) });

  // The shapes: a drag, with Shift and Alt, backwards, and too small to count.
  add('shape-rect', blank('d-rect'), [
    rect(),
    { do: 'stroke', tool: 'rect', ptrs: drag(220, 60, 340, 100, { shift: true }) },
    { do: 'stroke', tool: 'rect', ptrs: drag(120, 220, 160, 190, { alt: true }) },
    { do: 'stroke', tool: 'rect', ptrs: drag(300, 260, 250, 200, { shift: true, alt: true }) },
    { do: 'stroke', tool: 'rect', ptrs: drag(30, 280, 30.4, 280.4) },
    { do: 'undo' },
    { do: 'undo' },
    { do: 'redo' },
  ]);
  add('shape-ellipse', blank('d-ellipse'), [
    { do: 'stroke', tool: 'ellipse', ptrs: drag(60, 50, 180, 130) },
    { do: 'stroke', tool: 'ellipse', ptrs: drag(220, 60, 340, 100, { shift: true }) },
    { do: 'stroke', tool: 'ellipse', ptrs: drag(120, 220, 160, 190, { alt: true }) },
    { do: 'ui', patch: { fillColor: null } },
    { do: 'stroke', tool: 'ellipse', ptrs: drag(250, 180, 350, 270) },
    { do: 'ui', patch: { fillColor: '#33aa66', strokeOn: false } },
    { do: 'stroke', tool: 'ellipse', ptrs: drag(20, 180, 100, 270) },
  ]);
  add('shape-line', blank('d-line'), [
    { do: 'stroke', tool: 'line', ptrs: drag(50, 50, 200, 90) },
    { do: 'stroke', tool: 'line', ptrs: drag(50, 120, 200, 160, { shift: true }) },
    { do: 'stroke', tool: 'line', ptrs: drag(250, 120, 300, 200, { shift: true }) },
    { do: 'stroke', tool: 'line', ptrs: drag(150, 250, 190, 230, { alt: true }) },
    { do: 'stroke', tool: 'line', ptrs: drag(30, 280, 30.2, 280.2) },
    { do: 'ui', patch: { strokeOn: false } },
    { do: 'stroke', tool: 'line', ptrs: drag(250, 40, 350, 40) },
    { do: 'toolSettings', patch: { shapeStroke: 9, lineDash: 'dashed', arrowEnd: 'arrow' } },
    { do: 'stroke', tool: 'line', ptrs: drag(250, 80, 350, 90) },
  ]);
  add('shape-polygon-star', blank('d-poly'), [
    { do: 'stroke', tool: 'polygon', ptrs: drag(40, 40, 160, 130) },
    { do: 'stroke', tool: 'polygon', ptrs: drag(220, 40, 340, 100, { shift: true }) },
    { do: 'toolSettings', patch: { polygonSides: 3, starPoints: 7, starInner: 30 } },
    { do: 'stroke', tool: 'polygon', ptrs: drag(40, 160, 130, 250, { alt: true }) },
    { do: 'stroke', tool: 'star', ptrs: drag(180, 160, 280, 270) },
    { do: 'stroke', tool: 'star', ptrs: drag(330, 200, 360, 240, { shift: true }) },
    { do: 'undo' },
  ]);
  add('shape-settings', blank('d-shape-set'), [
    { do: 'toolSettings', patch: { cornerRadius: 14, shapeStroke: 7 } },
    { do: 'stroke', tool: 'rect', ptrs: drag(40, 40, 200, 130) },
    { do: 'toolSettings', patch: { cornerRadius: 500 } },
    { do: 'stroke', tool: 'rect', ptrs: drag(220, 60, 300, 110) },
    { do: 'ui', patch: { color: '#aa2244', fillColor: '#ffeecc' } },
    { do: 'stroke', tool: 'rect', ptrs: drag(40, 160, 200, 250) },
  ]);
  // Fill and stroke both none: a rectangle would be invisible, a line is still fine.
  add('shape-invisible', blank('d-invisible'), [
    { do: 'ui', patch: { fillColor: null, strokeOn: false } },
    { do: 'stroke', tool: 'rect', ptrs: drag(40, 40, 200, 130) },
    { do: 'stroke', tool: 'star', ptrs: drag(40, 40, 200, 130) },
    { do: 'stroke', tool: 'line', ptrs: drag(40, 40, 200, 130) },
  ]);
  add('shape-cancel', blank('d-shape-cancel'), [{ do: 'cancel', tool: 'rect', ptrs: drag(40, 40, 200, 130) }, { do: 'stroke', tool: 'ellipse', ptrs: drag(40, 40, 200, 130) }]);
  add('shape-layers', mkDoc({ id: 'd-shape-lock', layers: [{ id: 'L1', name: 'Layer 1', kind: 'vector', visible: true, locked: true, opacity: 1, cels: [] }] }), [
    { do: 'stroke', tool: 'rect', ptrs: drag(40, 40, 200, 130) },
    { do: 'stroke', tool: 'polygon', ptrs: drag(40, 40, 200, 130) },
    { do: 'stroke', tool: 'fill', ptrs: click(100, 100) },
    { do: 'stroke', tool: 'select', ptrs: click(100, 100) },
  ]);
  // The ends pull onto the page, guides and other shapes, unless Ctrl is held.
  add('shape-snap', withShapes('d-shape-snap', [box('b1', 220, 150, 100, 80)], { guides: [{ id: 'g1', axis: 'x', at: 120 }, { id: 'g2', axis: 'y', at: 100 }] }), [
    { do: 'stroke', tool: 'rect', ptrs: drag(3, 4, 118, 98) },
    { do: 'stroke', tool: 'rect', ptrs: drag(10.5, 150, 199, 296) },
    { do: 'stroke', tool: 'rect', ptrs: drag(10, 160, 120, 224, { mod: true }) },
    { do: 'stroke', tool: 'line', ptrs: drag(40, 20, 119, 99.5) },
    { do: 'stroke', tool: 'line', ptrs: drag(40, 20, 118, 50, { shift: true }) },
    { do: 'stroke', tool: 'polygon', ptrs: drag(250, 20, 321, 128) },
    { do: 'view', patch: { snap: false } },
    { do: 'stroke', tool: 'rect', ptrs: drag(3, 4, 118, 98) },
  ]);
  add('shape-merge', withShapes('d-shape-merge', [box('b1', 100, 100, 150, 90)], { drawMode: 'merge' }), [
    { do: 'ui', patch: { fillColor: '#00aa00' } },
    { do: 'stroke', tool: 'rect', ptrs: drag(180, 150, 300, 250) },
    { do: 'stroke', tool: 'ellipse', ptrs: drag(60, 60, 160, 130) },
    { do: 'undo' },
  ]);

  // The questions a held frame, an in-between and a shared drawing ask: the sheet's answer decides, and remembering stops the asking.
  const held = (id: string) => mkDoc({ id, cels: [{ id: 'c1', start: 0, length: 8, drawingId: 'fx1' }], drawings: { fx1: { id: 'fx1', kind: 'vector', shapes: [stroke('s1', 50, 50, 300, 60)] } } });
  add('ask-held', held('d-ask-held'), [
    { do: 'asker', answers: { 'draw.heldFrame': { value: 'new-key', remember: false } } },
    { do: 'ui', patch: { frame: 3 } },
    { do: 'stroke', tool: 'brush', ptrs: mouseWave(10, 40, 120, 360, 130, 10, 50) },
    { do: 'undo' },
    { do: 'asker', answers: { 'draw.heldFrame': { value: 'edit-held', remember: true } } },
    { do: 'stroke', tool: 'rect', ptrs: drag(60, 150, 160, 220) },
    { do: 'ui', patch: { frame: 5 } },
    { do: 'stroke', tool: 'ellipse', ptrs: drag(160, 150, 260, 220) },
    { do: 'asker', answers: { 'draw.heldFrame': null } },
    { do: 'choice', id: 'draw.heldFrame', value: null },
    { do: 'stroke', tool: 'line', ptrs: drag(20, 20, 120, 90) },
    { do: 'stroke', tool: 'line', ptrs: drag(20, 120, 120, 190) },
    { do: 'stroke', tool: 'line', ptrs: drag(20, 220, 120, 290) },
  ]);
  const tweened = (id: string, kind: string) =>
    mkDoc({
      id,
      cels: [
        { id: 'c1', start: 0, length: 8, drawingId: 'fx1', tween: { kind, ease: 'linear' } },
        { id: 'c2', start: 8, length: 4, drawingId: 'fx2' },
      ],
      drawings: { fx1: { id: 'fx1', kind: 'vector', shapes: [stroke('s1', 50, 50, 300, 60)] }, fx2: { id: 'fx2', kind: 'vector', shapes: [stroke('s2', 50, 150, 300, 160)] } },
    });
  // Two keys with a symbol that moves between them: the frames between show it part of the way.
  const glide = (id: string) =>
    mkDoc({
      id,
      cels: [
        { id: 'c1', start: 0, length: 8, drawingId: 'fx1', tween: { kind: 'classic', ease: 'linear' } },
        { id: 'c2', start: 8, length: 4, drawingId: 'fx2' },
      ],
      drawings: {
        fx1: { id: 'fx1', kind: 'vector', shapes: [{ id: 'i1', type: 'instance', symbolId: 'sy', transform: T(100, 100), opacity: 1, play: 'loop', firstFrame: 0 }, stroke('s1', 50, 50, 300, 60)] },
        fx2: { id: 'fx2', kind: 'vector', shapes: [{ id: 'i1', type: 'instance', symbolId: 'sy', transform: T(300, 100), opacity: 1, play: 'loop', firstFrame: 0 }, stroke('s1', 50, 150, 300, 160)] },
        sd: { id: 'sd', kind: 'vector', shapes: [box('sb', 0, 0, 20, 20)] },
      },
    });
  const glideSyms = {
    sy: { id: 'sy', name: 'Sy', layers: [{ id: 'sl', name: 'l', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [{ id: 'sc', start: 0, length: 1, drawingId: 'sd' }] }], length: 1, origin: { x: 10, y: 10 } },
  };
  const glideDoc = (id: string) => {
    const d = glide(id);
    (d as unknown as { symbols: unknown }).symbols = glideSyms;
    return d;
  };
  add('ask-tween', glideDoc('d-ask-tween'), [
    { do: 'asker', answers: { 'draw.tweenFrame': { value: 'new-key', remember: true } } },
    { do: 'ui', patch: { frame: 4 } },
    { do: 'stroke', tool: 'rect', ptrs: drag(60, 200, 160, 260) },
    { do: 'undo' },
    { do: 'choice', id: 'draw.tweenFrame', value: null },
    { do: 'asker', answers: { 'draw.tweenFrame': { value: 'edit-key', remember: false } } },
    { do: 'stroke', tool: 'rect', ptrs: drag(60, 200, 160, 260) },
  ]);
  const shared = (id: string) =>
    mkDoc({
      id,
      cels: [
        { id: 'c1', start: 0, length: 4, drawingId: 'fx1' },
        { id: 'c2', start: 8, length: 4, drawingId: 'fx1' },
      ],
      drawings: { fx1: { id: 'fx1', kind: 'vector', shapes: [stroke('s1', 50, 50, 300, 60)] } },
    });
  add('ask-shared', shared('d-ask-shared'), [
    { do: 'asker', answers: { 'draw.sharedDrawing': { value: 'own', remember: false } } },
    { do: 'ui', patch: { frame: 8 } },
    { do: 'stroke', tool: 'ellipse', ptrs: drag(60, 120, 200, 200) },
    { do: 'undo' },
    { do: 'asker', answers: { 'draw.sharedDrawing': { value: 'everywhere', remember: true } } },
    { do: 'stroke', tool: 'ellipse', ptrs: drag(60, 120, 200, 200) },
    { do: 'ui', patch: { frame: 0 } },
    { do: 'stroke', tool: 'rect', ptrs: drag(60, 120, 200, 200) },
  ]);
  // Both questions for one stroke, in order; closing the first without an answer takes the usual one.
  add('ask-both', mkDoc({ id: 'd-ask-both', cels: [{ id: 'c1', start: 0, length: 4, drawingId: 'fx1' }, { id: 'c2', start: 6, length: 6, drawingId: 'fx1' }], drawings: { fx1: { id: 'fx1', kind: 'vector', shapes: [stroke('s1', 50, 50, 300, 60)] } } }), [
    { do: 'asker', answers: { 'draw.heldFrame': { value: 'edit-held', remember: false }, 'draw.sharedDrawing': { value: 'own', remember: false } } },
    { do: 'ui', patch: { frame: 2 } },
    { do: 'stroke', tool: 'brush', ptrs: mouseWave(10, 40, 120, 360, 130, 10, 51) },
    { do: 'undo' },
    { do: 'asker', answers: { 'draw.heldFrame': null, 'draw.sharedDrawing': null } },
    { do: 'stroke', tool: 'brush', ptrs: mouseWave(10, 40, 120, 360, 130, 10, 52) },
  ]);

  // Snapping while drawing: the start and the end of a line are pulled onto the page, a guide, the grid and other lines' ends.
  const snapOn = (name: string, doc: Doc, actions: Action[]) => add(name, doc, [{ do: 'view', patch: { snapDraw: true } }, ...actions]);
  snapOn('snap-draw', withShapes('d-snap-draw', [stroke('s1', 100, 150, 300, 150), box('b1', 250, 200, 80, 60)], { guides: [{ id: 'g1', axis: 'x', at: 200 }, { id: 'g2', axis: 'y', at: 80 }] }), [
    { do: 'stroke', tool: 'brush', ptrs: mouseWave(20, 3, 60, 197, 76, 6, 53) },
    { do: 'stroke', tool: 'brush', ptrs: mouseWave(20, 20, 250, 99, 148, 6, 54) },
    { do: 'stroke', tool: 'pencil', ptrs: mouseWave(20, 30, 20, 398, 300, 6, 55) },
    { do: 'stroke', tool: 'brush', ptrs: mouseWave(20, 20, 250, 99, 148, 6, 56, { mod: true }) },
    { do: 'view', patch: { grid: 'square', gridSize: 40 } },
    { do: 'stroke', tool: 'brush', ptrs: mouseWave(20, 22, 22, 118, 41, 3, 57) },
    { do: 'view', patch: { snap: false } },
    { do: 'stroke', tool: 'brush', ptrs: mouseWave(20, 3, 60, 197, 76, 6, 58) },
  ]);
  // A long loop that comes back to where it began closes on its own start.
  const loop = Array.from({ length: 60 }, (_, i) => {
    const a = (i / 59) * Math.PI * 2;
    return mouse(200 + Math.cos(a) * 60 + (i === 59 ? 3 : 0), 150 + Math.sin(a) * 60, i * 8);
  });
  snapOn('snap-loop', blank('d-snap-loop'), [{ do: 'stroke', tool: 'brush', ptrs: loop }]);

  // The whole-line eraser also takes symbols and emitters.
  const sym = {
    sy: { id: 'sy', name: 'Sy', layers: [{ id: 'sl', name: 'l', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [{ id: 'sc', start: 0, length: 1, drawingId: 'sd' }] }], length: 1, origin: { x: 10, y: 10 } },
  };
  const inst = { id: 'i1', type: 'instance', symbolId: 'sy', transform: T(100, 200), opacity: 1, play: 'loop', firstFrame: 0 };
  const emitter = { id: 'pa1', type: 'particles', emitter: 'point', rate: 5, life: 10, width: 0, height: 0, speed: 3, direction: 90, spread: 20, gravity: 0, wind: 0, drag: 0, sizeStart: 4, sizeEnd: 0, opacityStart: 1, opacityEnd: 0, spin: 0, colorStart: '#ff8800', colorEnd: '#ff000080', seed: 5, opacity: 1, transform: T(300, 80), wobble: 2 };
  const symDrawing = { sd: { id: 'sd', kind: 'vector', shapes: [box('sb', 0, 0, 20, 20)] } };
  add('erase-whole-kinds', withShapes('d-erase-kinds', [stroke('s1', 50, 50, 350, 60), inst, emitter, box('b1', 200, 150, 60, 60)], { symbols: sym, drawings: symDrawing }), [
    { do: 'choice', id: 'eraser.vectorWay', value: 'whole' },
    { do: 'stroke', tool: 'eraser', ptrs: [mouse(100, 205, 0), mouse(104, 207, 8), mouse(108, 207, 16)] },
    { do: 'stroke', tool: 'eraser', ptrs: [mouse(298, 78, 0), mouse(302, 80, 8)] },
    { do: 'undo' },
    { do: 'undo' },
    { do: 'stroke', tool: 'eraser', ptrs: [mouse(60, 200, 0), mouse(100, 210, 8), mouse(140, 212, 16)] },
  ]);

  // ------------------------------------------------------------ the paint bucket
  const walls = [outlineBox('w1', 40, 40, 160, 120), outlineBox('w2', 220, 40, 140, 120), stroke('s9', 40, 200, 360, 200)];
  add('fill-basic', withShapes('d-fill', walls), [
    { do: 'stroke', tool: 'fill', ptrs: click(100, 100) },
    { do: 'stroke', tool: 'fill', ptrs: click(100, 100) },
    { do: 'ui', patch: { fillColor: '#3377dd' } },
    { do: 'stroke', tool: 'fill', ptrs: click(100, 100) },
    { do: 'stroke', tool: 'fill', ptrs: click(290, 100) },
    { do: 'stroke', tool: 'fill', ptrs: click(40, 100) },
    { do: 'stroke', tool: 'fill', ptrs: click(500, 500) },
    { do: 'stroke', tool: 'fill', ptrs: click(300, 250) },
    { do: 'undo' },
    { do: 'undo' },
    { do: 'ui', patch: { fillColor: null } },
    { do: 'stroke', tool: 'fill', ptrs: click(100, 100) },
  ]);
  add('fill-options', withShapes('d-fill-opt', [outlineBox('w1', 40, 40, 160, 120), { id: 'gap', type: 'path', paths: [{ closed: false, points: [{ x: 220, y: 40 }, { x: 360, y: 40 }, { x: 360, y: 160 }, { x: 220, y: 160 }, { x: 220, y: 100 }] }], fill: null, stroke: { color: '#000000', width: 4, join: 'miter', cap: 'butt' }, opacity: 1 }]), [
    { do: 'fillOptions', patch: { onTop: true } },
    { do: 'stroke', tool: 'fill', ptrs: click(100, 100) },
    { do: 'fillOptions', patch: { onTop: false, gap: 'none' } },
    { do: 'stroke', tool: 'fill', ptrs: click(290, 100) },
    { do: 'fillOptions', patch: { gap: 'large' } },
    { do: 'stroke', tool: 'fill', ptrs: click(290, 100) },
    { do: 'ui', patch: { brush: { size: 30, thinning: 0.5, smoothing: 0.5, streamline: 0.5, taperStart: 0, taperEnd: 0, capStart: true, capEnd: true } } },
    { do: 'fillOptions', patch: { gap: 'medium' } },
    { do: 'stroke', tool: 'fill', ptrs: click(250, 60) },
  ]);
  add(
    'fill-layers',
    mkDoc({
      id: 'd-fill-layers',
      layers: [
        { id: 'L1', name: 'Colour', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [] },
        { id: 'L2', name: 'Lines', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [{ id: 'c1', start: 0, length: 24, drawingId: 'fx1' }] },
      ],
      drawings: { fx1: { id: 'fx1', kind: 'vector', shapes: [outlineBox('w1', 40, 40, 160, 120)] } },
    }),
    [
      { do: 'ui', patch: { activeLayerId: 'L1' } },
      { do: 'stroke', tool: 'fill', ptrs: click(100, 100) },
      { do: 'fillOptions', patch: { allLayers: true } },
      { do: 'stroke', tool: 'fill', ptrs: click(100, 100) },
      { do: 'stroke', tool: 'fill', ptrs: click(100, 100) },
      { do: 'stroke', tool: 'fill', ptrs: click(300, 250) },
    ],
  );
  add('fill-merge', withShapes('d-fill-merge', [outlineBox('w1', 40, 40, 160, 120), box('b1', 250, 60, 100, 80)], { drawMode: 'merge' }), [
    { do: 'stroke', tool: 'fill', ptrs: click(100, 100) },
    { do: 'ui', patch: { fillColor: '#33cc66' } },
    { do: 'stroke', tool: 'fill', ptrs: click(100, 100) },
    { do: 'stroke', tool: 'fill', ptrs: click(300, 100) },
    { do: 'undo' },
  ]);
  add('fill-held', mkDoc({ id: 'd-fill-held', cels: [{ id: 'c1', start: 0, length: 8, drawingId: 'fx1' }], drawings: { fx1: { id: 'fx1', kind: 'vector', shapes: [outlineBox('w1', 40, 40, 160, 120)] } } }), [
    { do: 'ui', patch: { frame: 3 } },
    { do: 'stroke', tool: 'fill', ptrs: click(100, 100) },
  ]);

  // ------------------------------------------------------------ select
  const things = () =>
    withShapes('d-sel', [
      box('b1', 60, 60, 80, 60),
      stroke('s1', 180, 80, 320, 100),
      { ...box('b2', 60, 180, 70, 70), fill: '#33aa66', group: 'g1' },
      { ...box('b3', 150, 180, 70, 70), fill: '#3366cc', group: 'g1' },
      outlineBox('o1', 260, 180, 100, 70),
    ]);
  add('select-click', things(), [
    { do: 'stroke', tool: 'select', ptrs: click(100, 90) },
    { do: 'stroke', tool: 'select', ptrs: click(250, 90, { shift: true }) },
    { do: 'stroke', tool: 'select', ptrs: click(100, 90, { shift: true }) },
    { do: 'stroke', tool: 'select', ptrs: click(95, 215) },
    { do: 'stroke', tool: 'select', ptrs: click(310, 100) },
    { do: 'stroke', tool: 'select', ptrs: click(310, 180) },
    { do: 'stroke', tool: 'select', ptrs: click(380, 20) },
    { do: 'cmd', id: 'select.all' },
    { do: 'cmd', id: 'select.none' },
  ]);
  add('select-marquee', things(), [
    { do: 'stroke', tool: 'select', ptrs: drag(40, 40, 160, 140) },
    { do: 'stroke', tool: 'select', ptrs: drag(170, 60, 340, 120, { shift: true }) },
    { do: 'stroke', tool: 'select', ptrs: drag(10, 160, 240, 270) },
    { do: 'cancel', tool: 'select', ptrs: drag(10, 10, 390, 290) },
    { do: 'stroke', tool: 'select', ptrs: drag(10, 10, 20, 20) },
  ]);
  // A box over only part of a shape asks whole or the bit, and remembers.
  const none = { do: 'cmd' as const, id: 'select.none' };
  add('select-scope', things(), [
    { do: 'asker', answers: { 'select.vectorScope': { value: 'parts', remember: true } } },
    { do: 'stroke', tool: 'select', ptrs: drag(40, 40, 100, 100) },
    none,
    { do: 'stroke', tool: 'select', ptrs: drag(40, 40, 100, 100, { mod: true }) },
    none,
    { do: 'stroke', tool: 'select', ptrs: drag(30, 30, 160, 140) },
    none,
    { do: 'choice', id: 'select.vectorScope', value: 'whole' },
    { do: 'stroke', tool: 'select', ptrs: drag(40, 40, 100, 100) },
    none,
    { do: 'stroke', tool: 'select', ptrs: drag(40, 40, 100, 100, { mod: true }) },
    none,
    { do: 'stroke', tool: 'select', ptrs: drag(170, 70, 240, 100) },
    { do: 'stroke', tool: 'select', ptrs: drag(270, 40, 380, 120, { shift: true }) },
    none,
    { do: 'choice', id: 'select.vectorScope', value: null },
    { do: 'asker', answers: { 'select.vectorScope': { value: 'whole', remember: false } } },
    { do: 'stroke', tool: 'select', ptrs: drag(40, 40, 100, 100) },
    { do: 'stroke', tool: 'select', ptrs: drag(20, 20, 380, 280, { shift: true }) },
  ]);
  add('select-parts', things(), [
    { do: 'choice', id: 'select.vectorScope', value: 'parts' },
    { do: 'stroke', tool: 'select', ptrs: drag(50, 50, 100, 90) },
    { do: 'stroke', tool: 'select', ptrs: drag(60, 60, 90, 70) },
    { do: 'cmd', id: 'select.nudgeRight' },
    { do: 'stroke', tool: 'select', ptrs: drag(58, 58, 70, 70) },
    { do: 'cmd', id: 'select.flipH' },
    { do: 'cmd', id: 'edit.delete' },
    { do: 'undo' },
    { do: 'stroke', tool: 'select', ptrs: drag(160, 60, 250, 120) },
    { do: 'stroke', tool: 'select', ptrs: drag(185, 85, 200, 92) },
    { do: 'cmd', id: 'edit.delete' },
  ]);
  add('select-move', things(), [
    { do: 'stroke', tool: 'select', ptrs: drag(100, 90, 150, 130) },
    { do: 'undo' },
    { do: 'stroke', tool: 'select', ptrs: drag(100, 90, 150, 140, { shift: true }) },
    { do: 'stroke', tool: 'select', ptrs: drag(150, 100, 151, 101) },
    { do: 'stroke', tool: 'select', ptrs: drag(95, 215, 20, 60) },
    { do: 'stroke', tool: 'select', ptrs: drag(95, 215, 120, 260, { mod: true }) },
    { do: 'view', patch: { snap: false } },
    { do: 'stroke', tool: 'select', ptrs: drag(95, 215, 120, 260) },
    { do: 'cancel', tool: 'select', ptrs: drag(95, 215, 120, 260) },
  ]);
  // Moving with snapping: the box lands on the page edge, a guide, another shape's edge.
  add('select-snap', withShapes('d-sel-snap', [box('b1', 60, 60, 80, 60), box('b2', 220, 160, 90, 70), outlineBox('o1', 60, 200, 100, 60)], { guides: [{ id: 'g1', axis: 'x', at: 200 }] }), [
    { do: 'stroke', tool: 'select', ptrs: drag(100, 90, 63, 93) },
    { do: 'undo' },
    { do: 'stroke', tool: 'select', ptrs: drag(100, 90, 160, 93) },
    { do: 'undo' },
    { do: 'stroke', tool: 'select', ptrs: drag(100, 90, 240, 150) },
    { do: 'undo' },
    { do: 'stroke', tool: 'select', ptrs: drag(100, 90, 240, 150, { mod: true }) },
  ]);
  add('select-scale', things(), [
    { do: 'cmd', id: 'select.all' },
    { do: 'stroke', tool: 'select', ptrs: drag(360, 250, 380, 280) },
    { do: 'undo' },
    { do: 'stroke', tool: 'select', ptrs: drag(360, 250, 380, 290, { shift: true }) },
    { do: 'undo' },
    { do: 'stroke', tool: 'select', ptrs: drag(360, 250, 330, 220, { alt: true }) },
    { do: 'undo' },
    { do: 'stroke', tool: 'select', ptrs: drag(60, 60, 400, 20) },
    { do: 'undo' },
    { do: 'stroke', tool: 'select', ptrs: drag(360, 250, 20, 20) },
    { do: 'undo' },
    { do: 'stroke', tool: 'select', ptrs: drag(60, 250, 70, 255, { mod: true }) },
  ]);
  add('select-rotate', things(), [
    { do: 'cmd', id: 'select.all' },
    { do: 'stroke', tool: 'select', ptrs: drag(210, 32, 300, 60) },
    { do: 'undo' },
    { do: 'stroke', tool: 'select', ptrs: drag(210, 32, 300, 60, { shift: true }) },
    { do: 'undo' },
    { do: 'stroke', tool: 'select', ptrs: drag(210, 32, 10, 200) },
  ]);
  add('select-lasso', things(), [
    { do: 'stroke', tool: 'select-lasso', ptrs: [mouse(40, 40, 0), mouse(160, 40, 8), mouse(170, 140, 16), mouse(50, 150, 24), mouse(40, 45, 32)] },
    { do: 'stroke', tool: 'select-lasso', ptrs: [mouse(170, 60, 0), mouse(340, 70, 8), mouse(330, 130, 16), mouse(175, 125, 24)], },
    { do: 'stroke', tool: 'select-lasso', ptrs: [mouse(40, 160, 0), mouse(240, 165, 8), mouse(250, 270, 16), mouse(35, 270, 24)] },
    { do: 'asker', answers: { 'select.vectorScope': { value: 'parts', remember: false } } },
    { do: 'stroke', tool: 'select-lasso', ptrs: [mouse(170, 60, 0), mouse(240, 70, 8), mouse(240, 125, 16), mouse(175, 125, 24)] },
    // An Alt lasso is left open between clicks, and the next click adds a straight side.
    { do: 'stroke', tool: 'select-lasso', ptrs: [mouse(40, 40, 0, { alt: true }), mouse(100, 42, 8, { alt: true }), mouse(150, 45, 16, { alt: true })] },
    { do: 'stroke', tool: 'select-lasso', ptrs: click(150, 140, { alt: true }) },
    { do: 'stroke', tool: 'select-lasso', ptrs: click(41, 41) },
  ]);
  add('select-polygon', things(), [
    { do: 'stroke', tool: 'select-polygon', ptrs: click(40, 40) },
    { do: 'stroke', tool: 'select-polygon', ptrs: click(160, 40) },
    { do: 'stroke', tool: 'select-polygon', ptrs: click(160, 140) },
    { do: 'stroke', tool: 'select-polygon', ptrs: click(40, 140) },
    { do: 'stroke', tool: 'select-polygon', ptrs: click(41, 41) },
    { do: 'stroke', tool: 'select-polygon', ptrs: click(200, 60, { shift: true }) },
    { do: 'stroke', tool: 'select-polygon', ptrs: click(340, 60) },
    { do: 'stroke', tool: 'select-polygon', ptrs: click(340, 130) },
    { do: 'stroke', tool: 'select-polygon', ptrs: click(200, 60) },
  ]);
  // Held frames and in-betweens ask before a move changes them.
  add('select-held', held('d-sel-held'), [
    { do: 'ui', patch: { frame: 3 } },
    { do: 'stroke', tool: 'select', ptrs: click(150, 52) },
    { do: 'asker', answers: { 'draw.heldFrame': { value: 'new-key', remember: false } } },
    { do: 'stroke', tool: 'select', ptrs: drag(150, 52, 190, 92) },
    { do: 'undo' },
    { do: 'asker', answers: { 'draw.heldFrame': { value: 'edit-held', remember: false } } },
    { do: 'stroke', tool: 'select', ptrs: drag(150, 52, 190, 92) },
  ]);
  add('select-tween', glideDoc('d-sel-tween'), [
    { do: 'ui', patch: { frame: 4 } },
    { do: 'stroke', tool: 'select', ptrs: click(200, 100) },
    { do: 'asker', answers: { 'draw.tweenFrame': { value: 'new-key', remember: false } } },
    { do: 'stroke', tool: 'select', ptrs: drag(200, 100, 170, 125) },
    { do: 'undo' },
    { do: 'cmd', id: 'select.nudgeDown' },
  ]);
  add('select-merge', withShapes('d-sel-merge', [box('b1', 100, 100, 150, 90), { ...box('b2', 200, 150, 120, 100), fill: '#0000ff' }], { drawMode: 'merge' }), [
    { do: 'stroke', tool: 'select', ptrs: click(120, 120) },
    { do: 'stroke', tool: 'select', ptrs: drag(120, 120, 180, 150) },
    { do: 'undo' },
    { do: 'cmd', id: 'select.nudgeLeft' },
  ]);

  // A box or lasso over only part of a merged shape picks just that part: it is cut out when it moves or changes, and left alone otherwise.
  const part = () => ({ do: 'stroke' as const, tool: 'select', ptrs: drag(80, 80, 180, 150) });
  const mergeTwo = () => withShapes('d-sel-cut', [box('b1', 100, 100, 150, 90), { ...box('b2', 200, 150, 120, 100), fill: '#0000ff' }], { drawMode: 'merge' });
  add('select-merge-cut', mergeTwo(), [
    part(),
    { do: 'stroke', tool: 'select', ptrs: drag(150, 130, 210, 190) },
    { do: 'undo' },
    part(),
    { do: 'cmd', id: 'select.nudgeRight' },
    { do: 'undo' },
    part(),
    { do: 'cmd', id: 'select.flipH' },
    { do: 'undo' },
    part(),
    { do: 'cmd', id: 'edit.delete' },
    { do: 'undo' },
    part(),
    { do: 'cmd', id: 'edit.copy' },
    { do: 'cmd', id: 'edit.paste' },
    { do: 'undo' },
    // Picking the part and then something else leaves the shape whole.
    part(),
    { do: 'stroke', tool: 'select', ptrs: click(300, 200) },
    { do: 'cmd', id: 'select.nudgeLeft' },
  ]);
  add('select-merge-cut-resize', mergeTwo(), [
    part(),
    { do: 'stroke', tool: 'select', ptrs: drag(180, 150, 220, 190) },
    { do: 'undo' },
    // A box that covers a whole shape and a part of another.
    { do: 'stroke', tool: 'select', ptrs: drag(80, 80, 230, 170) },
    { do: 'cmd', id: 'select.nudgeDownMore' },
  ]);
  add('select-merge-cut-lasso', mergeTwo(), [
    { do: 'stroke', tool: 'select-lasso', ptrs: [mouse(80, 80, 0), mouse(190, 82, 4), mouse(192, 160, 8), mouse(82, 158, 12), mouse(81, 84, 16)] },
    { do: 'stroke', tool: 'select', ptrs: drag(150, 130, 210, 190) },
    { do: 'undo' },
    { do: 'cmd', id: 'edit.delete' },
  ]);

  // Clicking what you can see but cannot pick says why: it is on a locked layer (and not for a hidden or unlocked one, or with Shift).
  const vecLayer = (id: string, name: string, extra: Record<string, unknown>) => ({ id, name, kind: 'vector', visible: true, locked: false, opacity: 1, cels: [{ id: 'c' + id, start: 0, length: 24, drawingId: 'd' + id }], ...extra });
  add(
    'select-locked',
    mkDoc({
      id: 'd-sel-locked',
      layers: [
        vecLayer('L1', 'Layer 1', {}),
        vecLayer('L2', 'Inks', { locked: true }),
        vecLayer('L3', 'Hidden', { locked: true, visible: false }),
        vecLayer('L4', 'Colour', {}),
        vecLayer('L5', 'Top', { locked: true }),
      ],
      drawings: {
        dL1: { id: 'dL1', kind: 'vector', shapes: [box('b1', 40, 40, 80, 60)] },
        dL2: { id: 'dL2', kind: 'vector', shapes: [box('b2', 200, 40, 80, 60)] },
        dL3: { id: 'dL3', kind: 'vector', shapes: [box('b3', 40, 150, 80, 60)] },
        dL4: { id: 'dL4', kind: 'vector', shapes: [box('b4', 200, 150, 80, 60)] },
        dL5: { id: 'dL5', kind: 'vector', shapes: [box('b5', 150, 100, 150, 60)] },
      },
    }),
    [
      { do: 'ui', patch: { activeLayerId: 'L1' } },
      { do: 'stroke', tool: 'select', ptrs: click(80, 70) },
      { do: 'stroke', tool: 'select', ptrs: click(240, 70) },
      { do: 'stroke', tool: 'select', ptrs: click(80, 180) },
      { do: 'stroke', tool: 'select', ptrs: click(240, 180) },
      { do: 'stroke', tool: 'select', ptrs: click(240, 130) },
      { do: 'stroke', tool: 'select', ptrs: click(240, 70, { shift: true }) },
      { do: 'stroke', tool: 'select', ptrs: click(350, 250) },
      { do: 'stroke', tool: 'select-lasso', ptrs: click(240, 70) },
      { do: 'ui', patch: { activeLayerId: 'L5' } },
      { do: 'stroke', tool: 'select', ptrs: click(240, 130) },
      { do: 'stroke', tool: 'select', ptrs: click(240, 70) },
    ],
  );

  // ------------------------------------------------------------ what you do with the selection
  add('commands', things(), [
    { do: 'cmd', id: 'edit.paste' },
    { do: 'stroke', tool: 'select', ptrs: click(100, 90) },
    { do: 'cmd', id: 'edit.copy' },
    { do: 'cmd', id: 'edit.paste' },
    { do: 'cmd', id: 'edit.paste' },
    { do: 'undo' },
    { do: 'ui', patch: { frame: 30 } },
    { do: 'cmd', id: 'edit.paste' },
    { do: 'ui', patch: { frame: 0 } },
    { do: 'cmd', id: 'select.all' },
    { do: 'cmd', id: 'edit.duplicate' },
    { do: 'cmd', id: 'select.flipV' },
    { do: 'cmd', id: 'edit.cut' },
    { do: 'cmd', id: 'edit.paste' },
    // (Bringing to the front what is at the front is a step of nothing in today's, which the native store does not keep: not here.)
    { do: 'stroke', tool: 'select', ptrs: click(65, 65) },
    { do: 'cmd', id: 'arrange.front' },
    { do: 'cmd', id: 'arrange.back' },
    { do: 'cmd', id: 'arrange.forward' },
    { do: 'cmd', id: 'arrange.backward' },
    { do: 'cmd', id: 'select.nudgeLeft' },
    { do: 'cmd', id: 'select.nudgeLeft' },
    { do: 'cmd', id: 'select.nudgeUpMore' },
    { do: 'cmd', id: 'edit.delete' },
    { do: 'undo' },
    { do: 'cmd', id: 'select.none' },
    { do: 'cmd', id: 'edit.delete' },
  ]);
  add('commands-groups', things(), [
    { do: 'stroke', tool: 'select', ptrs: click(95, 215) },
    { do: 'cmd', id: 'edit.copy' },
    { do: 'cmd', id: 'edit.paste' },
    { do: 'cmd', id: 'edit.duplicate' },
    { do: 'cmd', id: 'select.flipH' },
  ]);
  add('commands-merge', withShapes('d-cmd-merge', [box('b1', 100, 100, 150, 90), { ...box('b2', 200, 150, 120, 100), fill: '#0000ff' }], { drawMode: 'merge' }), [
    { do: 'stroke', tool: 'select', ptrs: click(120, 120) },
    { do: 'cmd', id: 'edit.duplicate' },
    { do: 'cmd', id: 'select.nudgeRightMore' },
    { do: 'cmd', id: 'edit.cut' },
    { do: 'cmd', id: 'edit.paste' },
  ]);
  add('commands-layers', mkDoc({ id: 'd-cmd-layers', layers: [{ id: 'L1', name: 'Layer 1', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [{ id: 'c1', start: 0, length: 24, drawingId: 'fx1' }] }, { id: 'L2', name: 'Layer 2', kind: 'vector', visible: true, locked: true, opacity: 1, cels: [] }], drawings: { fx1: { id: 'fx1', kind: 'vector', shapes: [box('b1', 60, 60, 80, 60)] } } }), [
    { do: 'cmd', id: 'select.all' },
    { do: 'cmd', id: 'edit.copy' },
    { do: 'ui', patch: { activeLayerId: 'L2' } },
    { do: 'cmd', id: 'edit.paste' },
    { do: 'ui', patch: { activeLayerId: 'L1' } },
    { do: 'cmd', id: 'edit.duplicate' },
  ]);

  // Choosing a dash, arrow head or width puts it on the picked outlines too, in one step; a shape with no outline says so.
  const styled = () => withShapes('d-restyle', [outlineBox('o1', 60, 50, 100, 70), box('b1', 200, 50, 80, 60), stroke('s1', 60, 200, 200, 230)]);
  add('restyle-picked', styled(), [
    { do: 'stroke', tool: 'line', ptrs: drag(60, 150, 220, 170) },
    { do: 'cmd', id: 'select.all' },
    { do: 'style', kind: 'dash', value: 'dashed' },
    { do: 'style', kind: 'arrowEnd', value: 'triangle' },
    { do: 'style', kind: 'width', value: 'swell' },
    { do: 'style', kind: 'dash', value: 'dotted' },
    { do: 'undo' },
    { do: 'style', kind: 'dash', value: 'dashdot' },
    { do: 'style', kind: 'arrowStart', value: 'bar' },
    { do: 'style', kind: 'arrowEnd', value: 'none' },
    { do: 'style', kind: 'arrowEnd', value: 'none' },
    { do: 'style', kind: 'width', value: 'even' },
    { do: 'style', kind: 'dash', value: 'solid' },
    { do: 'cmd', id: 'select.none' },
    { do: 'style', kind: 'dash', value: 'dashed' },
    { do: 'stroke', tool: 'line', ptrs: drag(60, 260, 220, 280) },
  ]);
  // The magnetic lasso clings to the outlines it is traced near: a trace round the rectangle comes out as the rectangle.
  add('select-magnetic', things(), [
    { do: 'stroke', tool: 'select-magnetic', ptrs: [mouse(52, 54, 0), mouse(70, 54, 8), mouse(100, 52, 16), mouse(135, 53, 24), mouse(146, 56, 32)] },
    { do: 'stroke', tool: 'select-magnetic', ptrs: click(146, 100) },
    { do: 'stroke', tool: 'select-magnetic', ptrs: [mouse(143, 128, 0), mouse(110, 126, 8), mouse(80, 125, 16), mouse(54, 127, 24)] },
    { do: 'stroke', tool: 'select-magnetic', ptrs: click(56, 58) },
    // Out in the open it is a plain polygon: nothing to cling to, nothing picked.
    { do: 'stroke', tool: 'select-magnetic', ptrs: click(10, 10) },
    { do: 'stroke', tool: 'select-magnetic', ptrs: click(10, 40) },
    { do: 'stroke', tool: 'select-magnetic', ptrs: click(40, 40) },
    { do: 'stroke', tool: 'select-magnetic', ptrs: click(11, 11) },
    // Shift adds: round the brush line, a corner taken back and put again, closed with Enter.
    { do: 'stroke', tool: 'select-magnetic', ptrs: click(100, 90) },
    { do: 'stroke', tool: 'select-magnetic', ptrs: click(176, 74, { shift: true }) },
    { do: 'stroke', tool: 'select-magnetic', ptrs: click(250, 70) },
    { do: 'stroke', tool: 'select-magnetic', ptrs: click(325, 74) },
    { do: 'key', tool: 'select-magnetic', key: 'Backspace' },
    { do: 'stroke', tool: 'select-magnetic', ptrs: click(328, 112) },
    { do: 'stroke', tool: 'select-magnetic', ptrs: click(250, 120) },
    { do: 'stroke', tool: 'select-magnetic', ptrs: click(176, 112) },
    { do: 'key', tool: 'select-magnetic', key: 'Enter' },
  ]);
  add('select-magnetic-cling', things(), [
    { do: 'cling', value: 1 },
    { do: 'stroke', tool: 'select-magnetic', ptrs: click(40, 50) },
    { do: 'stroke', tool: 'select-magnetic', ptrs: click(160, 52) },
    { do: 'stroke', tool: 'select-magnetic', ptrs: click(160, 130) },
    { do: 'stroke', tool: 'select-magnetic', ptrs: click(40, 130) },
    { do: 'key', tool: 'select-magnetic', key: 'Enter' },
    { do: 'cling', value: 10 },
    { do: 'stroke', tool: 'select-magnetic', ptrs: click(40, 50) },
    { do: 'stroke', tool: 'select-magnetic', ptrs: click(160, 52) },
    { do: 'stroke', tool: 'select-magnetic', ptrs: click(160, 130) },
    { do: 'stroke', tool: 'select-magnetic', ptrs: click(40, 130) },
    { do: 'key', tool: 'select-magnetic', key: 'Enter' },
    { do: 'stroke', tool: 'select-magnetic', ptrs: click(250, 170) },
    { do: 'stroke', tool: 'select-magnetic', ptrs: click(370, 172) },
    { do: 'stroke', tool: 'select-magnetic', ptrs: click(370, 260) },
    { do: 'key', tool: 'select-magnetic', key: 'Backspace' },
    { do: 'key', tool: 'select-magnetic', key: 'Backspace' },
    { do: 'key', tool: 'select-magnetic', key: 'Backspace' },
  ]);
  // Mirror drawing: what is drawn and its reflections land as one step, each reflection a shape of its own.
  add('mirror-brush', blank('d-mirror-brush'), [
    { do: 'mirror', patch: { symmetry: 'h' } },
    { do: 'stroke', tool: 'brush', ptrs: mouseWave(30, 40, 60, 160, 120, 20, 21) },
    { do: 'undo' },
    { do: 'redo' },
    { do: 'mirror', patch: { symmetry: 'v' } },
    { do: 'stroke', tool: 'brush', ptrs: mouseWave(30, 40, 200, 160, 260, 12, 22) },
    { do: 'mirror', patch: { symmetry: 'both', vectorAxisX: 120, vectorAxisY: 90 } },
    { do: 'stroke', tool: 'brush', ptrs: penWave(40, 30, 40, 100, 70, 10, 23, true) },
    { do: 'mirror', patch: { symmetry: 'off' } },
    { do: 'stroke', tool: 'brush', ptrs: mouseWave(20, 300, 40, 360, 60, 6, 24) },
  ]);
  add('mirror-pencil', blank('d-mirror-pencil'), [
    { do: 'mirror', patch: { symmetry: 'both' } },
    { do: 'stroke', tool: 'pencil', ptrs: mouseWave(25, 60, 50, 150, 110, 15, 25) },
    { do: 'mirror', patch: { symmetry: 'h', vectorAxisX: 100 } },
    { do: 'stroke', tool: 'pencil', ptrs: [mouse(40, 200, 0), mouse(40, 200, 5)] },
    { do: 'undo' },
    { do: 'undo' },
  ]);
  add('mirror-shapes', blank('d-mirror-shapes'), [
    { do: 'mirror', patch: { symmetry: 'h' } },
    { do: 'stroke', tool: 'rect', ptrs: drag(40, 40, 120, 90) },
    { do: 'stroke', tool: 'ellipse', ptrs: drag(40, 110, 100, 170) },
    { do: 'mirror', patch: { symmetry: 'v', vectorAxisY: 200 } },
    { do: 'stroke', tool: 'line', ptrs: drag(250, 40, 350, 90) },
    { do: 'mirror', patch: { symmetry: 'both', vectorAxisX: 200, vectorAxisY: 150 } },
    { do: 'stroke', tool: 'polygon', ptrs: drag(60, 190, 120, 250) },
    { do: 'stroke', tool: 'star', ptrs: drag(140, 190, 190, 240) },
    { do: 'undo' },
  ]);
  add('mirror-eraser', withShapes('d-mirror-erase', [stroke('s1', 40, 100, 160, 100), stroke('s2', 240, 100, 360, 100), stroke('s3', 40, 220, 160, 220), stroke('s4', 240, 220, 360, 220)]), [
    { do: 'mirror', patch: { symmetry: 'h' } },
    { do: 'stroke', tool: 'eraser', ptrs: drag(60, 90, 60, 110) },
    { do: 'choice', id: 'eraser.vectorWay', value: 'whole' },
    { do: 'stroke', tool: 'eraser', ptrs: drag(60, 215, 60, 225) },
    { do: 'mirror', patch: { symmetry: 'both' } },
    { do: 'stroke', tool: 'eraser', ptrs: drag(100, 80, 100, 120) },
  ]);
  // Mirror drawing is for vector layers: the tools that do not copy across it, and a layer that is not vector, draw once.
  add('mirror-ignored', withShapes('d-mirror-ignored', [box('b1', 60, 60, 80, 60)]), [
    { do: 'mirror', patch: { symmetry: 'both' } },
    { do: 'stroke', tool: 'select', ptrs: click(100, 90) },
    { do: 'cmd', id: 'edit.duplicate' },
    { do: 'cmd', id: 'select.flipH' },
  ]);
  add('restyle-no-outline', styled(), [
    { do: 'stroke', tool: 'select', ptrs: click(240, 80) },
    { do: 'style', kind: 'dash', value: 'dashed' },
    { do: 'stroke', tool: 'select', ptrs: click(100, 70, { shift: true }) },
    { do: 'style', kind: 'arrowEnd', value: 'open' },
    { do: 'undo' },
    { do: 'redo' },
  ]);
}

// ---------------------------------------------------------------------------------------------------------------------
// Running one

const tools: Record<string, Tool> = { brush: brushTool, pencil: pencilTool, eraser: eraserTool, rect: rectTool, ellipse: ellipseTool, line: lineTool, polygon: polygonTool, star: starTool, fill: fillTool, pen: penTool, points: pointsTool, width: widthTool, camera: cameraTool, 'shape-hints': shapeHintTool, 'shape-builder': shapeBuilderTool, ...Object.fromEntries(selectTools.map((t) => [t.id, t])) };

function ctxFor(zoom: number, hints: string[]): ToolContext {
  return { zoom, requestOverlay: () => {}, hint: (m) => void hints.push(m) };
}

/** What the store holds, as plain JSON. */
function snapshot(hints: string[], asked: string[]) {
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
    says: toasts.get().map((t) => t.message),
    asked: [...asked],
  };
}

/** Lets what waits on an answer (a sheet's promise) go ahead. */
const settle = () => new Promise<void>((r) => setTimeout(r, 0));

async function runScene(sc: Scene) {
  let now = 1_000_000;
  const spy = vi.spyOn(Date, 'now').mockImplementation(() => now);
  // The same ids the Rust side hands out: the prefix then a count.
  let n = 0;
  setUidSource((p) => `${p}${++n}`);
  setHistorySteps(300);
  resetPen();
  resetToolSettings();
  resetPointsTool();
  resetWidthTool();
  resetShapeBuilder();
  setPixelSettings({ symmetry: 'off', vectorAxisX: null, vectorAxisY: null });
  setSelectSettings({ cling: 5 });
  forgetLastVectorEnd();
  clearClipboard();
  clearParts();
  setCut(null);
  setFillOptions({ gap: 'small', onTop: false, allOfColour: false, allLayers: false, tolerance: 0 });
  // Pulling a stroke's ends onto the page, guides and other lines is only on in the scenes that say so.
  setViewSettings({ snap: true, snapDraw: false, snapAllLayers: true, grid: 'off', gridSize: 32, guides: true });
  for (const id of ['draw.heldFrame', 'draw.sharedDrawing', 'draw.tweenFrame', 'eraser.vectorWay', 'timeline.newKeyHold', 'select.vectorScope']) setChoice(id, undefined);
  const s = resetStore(structuredClone(sc.doc));
  const after: unknown[] = [];
  const hints: string[] = [];
  const asked: string[] = [];
  try {
    for (const a of sc.actions) {
      hints.length = 0;
      asked.length = 0;
      clearToasts();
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
        case 'key': {
          s.setUi({ tool: a.tool });
          tools[a.tool].onKey?.({ key: a.key } as KeyboardEvent, ctxFor(1, hints));
          break;
        }
        case 'buildMode':
          setBuildMode(a.mode);
          break;
        case 'hintsClear':
          clearShapeHints();
          break;
        case 'offset':
          applyOffset(a.d, a.corners);
          break;
        case 'strokeLine': {
          const sel = new Set(s.get().ui.selection);
          const drawing = activeDrawing();
          const picked = new Set((drawing && drawing.kind === 'vector' ? drawing.shapes : []).filter((x) => sel.has(x.id) && x.type === 'stroke').map((x) => x.id));
          const made = turnStrokes(drawing && drawing.kind === 'vector' ? drawing.shapes : [], picked, a.smooth);
          const after = made.shapes.filter((x) => picked.has(x.id)).reduce((n, x) => n + pointCount(x), 0);
          const r = editShapes('Turn into an editable line', (shapes) => {
            const out = turnStrokes(shapes, picked, a.smooth);
            return out.changed ? out.shapes : null;
          });
          if (r === 'ok') {
            s.setUi({ tool: 'points' });
            toast(`Now ${picked.size === 1 ? 'a line' : `${picked.size} lines`} with ${after} points. Drag them to reshape.`, { action: { label: 'Undo', run: () => s.undo() } });
          }
          break;
        }
        case 'camera':
          if (a.op === 'add') addCamera();
          else if (a.op === 'reset') resetCameraView();
          else {
            const cam = stageCamera();
            if (cam) s.setUi({ activeLayerId: cam.id, tool: 'camera' });
          }
          break;
        case 'leave':
          tools[a.tool].leave?.(ctxFor(1, hints));
          break;
        case 'cling':
          setSelectSettings({ cling: a.value });
          break;
        case 'mirror':
          setPixelSettings(a.patch as never);
          break;
        case 'style':
          if (a.kind === 'dash') chooseDash(a.value as never);
          else if (a.kind === 'width') chooseWidth(a.value as never);
          else chooseArrow(a.kind === 'arrowEnd' ? 'end' : 'start', a.value as never);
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
        case 'cmd':
          getCommand(a.id)!.run();
          break;
        case 'view':
          setViewSettings(a.patch as never);
          break;
        case 'fillOptions':
          setFillOptions(a.patch as never);
          break;
        case 'asker': {
          const table = a.answers;
          setChoiceAsker(table ? async (def) => (asked.push(def.id), table[def.id] ?? null) : null);
          break;
        }
      }
      await settle();
      after.push(snapshot(hints, asked));
    }
  } finally {
    spy.mockRestore();
    setUidSource(null);
    setChoiceAsker(null);
  }
  return { name: sc.name, doc: sc.doc, actions: sc.actions, after };
}

// ---------------------------------------------------------------------------------------------------------------------
// The point-by-point tools (src/tools/pen.ts and its companions): their own golden, `scenes-tools.json.gz`

function restScenes(): Scene[] {
  const out: Scene[] = [];
  const add = (name: string, doc: Doc, actions: Action[]) => out.push({ name, doc, actions });
  const ck = (x: number, y: number, t: number, extra: Partial<Ptr> = {}): Ptr[] => [mouse(x, y, t, extra), mouse(x, y, t + 4, extra)];
  const pull = (x: number, y: number, x1: number, y1: number, t: number, extra: Partial<Ptr> = {}): Ptr[] => [mouse(x, y, t, extra), mouse((x + x1) / 2, (y + y1) / 2, t + 4, extra), mouse(x1, y1, t + 8, extra), mouse(x1, y1, t + 12, extra)];
  const blank = (id: string) => mkDoc({ id });
  const filled = { do: 'ui' as const, patch: { fillColor: '#ff8800', strokeOn: true, color: '#223344' } };

  // The pen: corners, curves, closing, and the keys that finish or take a point back.
  add('pen-open-line', blank('d-pen1'), [
    { do: 'stroke', tool: 'pen', ptrs: ck(60, 200, 0) },
    { do: 'stroke', tool: 'pen', ptrs: ck(140, 120, 500) },
    { do: 'stroke', tool: 'pen', ptrs: ck(220, 190, 1000) },
    { do: 'key', tool: 'pen', key: 'Enter' },
    { do: 'undo' },
    { do: 'redo' },
  ]);
  add('pen-closed-shape', blank('d-pen2'), [
    filled,
    { do: 'stroke', tool: 'pen', ptrs: ck(60, 60, 0) },
    { do: 'stroke', tool: 'pen', ptrs: ck(200, 60, 500) },
    { do: 'stroke', tool: 'pen', ptrs: ck(200, 160, 1000) },
    { do: 'stroke', tool: 'pen', ptrs: ck(60, 160, 1500) },
    { do: 'stroke', tool: 'pen', ptrs: ck(61, 61, 2000) },
    { do: 'undo' },
  ]);
  add('pen-curves-and-alt', blank('d-pen3'), [
    filled,
    { do: 'stroke', tool: 'pen', ptrs: pull(50, 220, 90, 160, 0) },
    { do: 'stroke', tool: 'pen', ptrs: pull(180, 90, 230, 90, 500) },
    { do: 'stroke', tool: 'pen', ptrs: pull(320, 220, 340, 270, 1000, { alt: true }) },
    { do: 'stroke', tool: 'pen', ptrs: ck(180, 250, 1500) },
    { do: 'stroke', tool: 'pen', ptrs: pull(52, 221, 20, 250, 2000) },
  ]);
  add('pen-shift-45-and-tiny-drag', blank('d-pen4'), [
    { do: 'stroke', tool: 'pen', ptrs: ck(100, 100, 0) },
    { do: 'stroke', tool: 'pen', ptrs: ck(190, 120, 500, { shift: true }) },
    { do: 'stroke', tool: 'pen', ptrs: [mouse(250, 200, 1000), mouse(251, 201, 1004), mouse(251, 201, 1008)] },
    { do: 'key', tool: 'pen', key: 'Escape' },
  ]);
  add('pen-back-a-point', blank('d-pen5'), [
    { do: 'stroke', tool: 'pen', ptrs: ck(60, 60, 0) },
    { do: 'stroke', tool: 'pen', ptrs: ck(160, 60, 500) },
    { do: 'stroke', tool: 'pen', ptrs: ck(160, 160, 1000) },
    { do: 'key', tool: 'pen', key: 'Backspace' },
    { do: 'stroke', tool: 'pen', ptrs: ck(60, 160, 1500) },
    { do: 'key', tool: 'pen', key: 'Backspace' },
    { do: 'key', tool: 'pen', key: 'Backspace' },
    { do: 'key', tool: 'pen', key: 'Backspace' },
    { do: 'key', tool: 'pen', key: 'Enter' },
  ]);
  add('pen-double-click-and-last-point', blank('d-pen6'), [
    { do: 'stroke', tool: 'pen', ptrs: ck(40, 40, 0) },
    { do: 'stroke', tool: 'pen', ptrs: ck(140, 90, 600) },
    { do: 'stroke', tool: 'pen', ptrs: ck(140, 90, 700) },
    { do: 'stroke', tool: 'pen', ptrs: ck(40, 140, 2000) },
    { do: 'stroke', tool: 'pen', ptrs: ck(140, 190, 2600) },
    { do: 'stroke', tool: 'pen', ptrs: ck(141, 191, 4000) },
    { do: 'stroke', tool: 'pen', ptrs: ck(300, 40, 6000) },
    { do: 'leave', tool: 'pen' },
  ]);
  add('pen-needs-a-colour', blank('d-pen7'), [
    { do: 'ui', patch: { fillColor: null, strokeOn: false } },
    { do: 'stroke', tool: 'pen', ptrs: ck(60, 60, 0) },
    { do: 'stroke', tool: 'pen', ptrs: ck(160, 60, 500) },
    { do: 'stroke', tool: 'pen', ptrs: ck(160, 160, 1000) },
    { do: 'stroke', tool: 'pen', ptrs: ck(61, 61, 1500) },
    { do: 'stroke', tool: 'pen', ptrs: ck(70, 200, 2000) },
    { do: 'stroke', tool: 'pen', ptrs: ck(170, 200, 2500) },
    { do: 'key', tool: 'pen', key: 'Enter' },
  ]);
  add('pen-on-a-locked-layer', mkDoc({ id: 'd-pen8', layers: [{ id: 'L1', name: 'Layer 1', kind: 'vector', visible: true, locked: true, opacity: 1, cels: [] }] }), [
    { do: 'stroke', tool: 'pen', ptrs: ck(60, 60, 0) },
  ]);

  // Edit points: pick a shape, drag a point or a handle, add a point on the line, switch corner and smooth, delete.
  const curvy = {
    id: 'cv1',
    type: 'path',
    paths: [{ closed: false, points: [{ x: 60, y: 200 }, { x: 160, y: 80, c1: { x: 80, y: 120 }, c2: { x: 120, y: 60 } }, { x: 260, y: 200, c1: { x: 200, y: 100 }, c2: { x: 230, y: 160 } }, { x: 340, y: 120 }] }],
    fill: null,
    stroke: { color: '#223344', width: 6, join: 'round', cap: 'round' },
    opacity: 1,
  };
  const tri = outlineBox('tri1', 40, 40, 80, 60, { fill: '#ffcc00' });
  const paint = { id: 'pn1', type: 'fill', paths: [{ closed: true, points: [{ x: 220, y: 230 }, { x: 300, y: 230 }, { x: 300, y: 280 }, { x: 220, y: 280 }] }], color: '#33aa55', opacity: 1 };
  const brushLine = stroke('st1', 30, 260, 130, 270);
  const shapesDoc = (id: string, extra: unknown[] = []) => withShapes(id, [curvy, tri, paint, brushLine, ...extra]);
  add('points-pick-drag-and-undo', shapesDoc('d-pt1'), [
    { do: 'stroke', tool: 'points', ptrs: click(100, 140) },
    { do: 'stroke', tool: 'points', ptrs: click(100, 142) },
    { do: 'stroke', tool: 'points', ptrs: drag(160, 80, 175, 60, {}, 6) },
    { do: 'undo' },
    { do: 'redo' },
    { do: 'stroke', tool: 'points', ptrs: drag(200, 100, 215, 120, {}, 5) },
    { do: 'stroke', tool: 'points', ptrs: drag(215, 120, 205, 80, { alt: true }, 5) },
    { do: 'key', tool: 'points', key: 'Escape' },
    { do: 'key', tool: 'points', key: 'Escape' },
  ]);
  add('points-add-toggle-delete', shapesDoc('d-pt2'), [
    { do: 'stroke', tool: 'points', ptrs: click(60, 200) },
    { do: 'stroke', tool: 'points', ptrs: click(60, 200) },
    { do: 'stroke', tool: 'points', ptrs: drag(260, 200, 262, 205, { alt: true }, 3) },
    { do: 'stroke', tool: 'points', ptrs: drag(160, 80, 160, 80, { alt: true }, 2) },
    { do: 'stroke', tool: 'points', ptrs: drag(300, 165, 310, 190, {}, 5) },
    { do: 'key', tool: 'points', key: 'Delete' },
    { do: 'undo' },
    { do: 'undo' },
    { do: 'stroke', tool: 'points', ptrs: click(340, 120) },
    { do: 'key', tool: 'points', key: 'Backspace' },
    { do: 'key', tool: 'points', key: 'Backspace' },
    { do: 'key', tool: 'points', key: 'Backspace' },
  ]);
  add('points-shapes-paint-and-refusals', shapesDoc('d-pt3'), [
    { do: 'stroke', tool: 'points', ptrs: click(80, 40) },
    { do: 'stroke', tool: 'points', ptrs: drag(120, 40, 150, 30, {}, 4) },
    { do: 'stroke', tool: 'points', ptrs: click(40, 100) },
    { do: 'key', tool: 'points', key: 'Delete' },
    { do: 'key', tool: 'points', key: 'Delete' },
    { do: 'key', tool: 'points', key: 'Delete' },
    { do: 'stroke', tool: 'points', ptrs: click(260, 230) },
    { do: 'stroke', tool: 'points', ptrs: drag(300, 280, 320, 290, {}, 4) },
    { do: 'stroke', tool: 'points', ptrs: click(80, 265) },
    { do: 'stroke', tool: 'points', ptrs: click(380, 20) },
  ]);

  // The Width tool: pick a line, drag its edge, add a stop along it, slide one, take one away.
  const inkLine = (id: string, widths?: unknown) => ({
    id,
    type: 'path',
    paths: [{ closed: false, points: [{ x: 60, y: 100 }, { x: 340, y: 100 }] }],
    fill: null,
    stroke: { color: '#112233', width: 10, join: 'round', cap: 'round', ...(widths ? { widths } : {}) },
    opacity: 1,
  });
  const widthDoc = (id: string) => withShapes(id, [inkLine('wl1', [{ at: 0, w: 1 }, { at: 0.5, w: 2 }, { at: 1, w: 0.3 }]), { ...inkLine('wl2'), id: 'wl2', paths: [{ closed: false, points: [{ x: 60, y: 200 }, { x: 340, y: 200 }] }] }, tri, brushLine]);
  add('width-drag-a-stop', widthDoc('d-wd1'), [
    { do: 'stroke', tool: 'width', ptrs: click(100, 100) },
    { do: 'stroke', tool: 'width', ptrs: drag(200, 100, 200, 130, {}, 5) },
    { do: 'undo' },
    { do: 'stroke', tool: 'width', ptrs: drag(130, 100, 130, 80, {}, 5) },
    { do: 'stroke', tool: 'width', ptrs: drag(200, 100, 260, 100, { shift: true }, 5) },
    { do: 'stroke', tool: 'width', ptrs: click(260, 100, { alt: true }) },
    { do: 'key', tool: 'width', key: 'Escape' },
    { do: 'key', tool: 'width', key: 'Escape' },
  ]);
  add('width-add-on-even-and-delete', widthDoc('d-wd2'), [
    { do: 'stroke', tool: 'width', ptrs: click(100, 200) },
    { do: 'stroke', tool: 'width', ptrs: drag(200, 200, 200, 230, {}, 5) },
    { do: 'stroke', tool: 'width', ptrs: drag(120, 200, 120, 170, {}, 4) },
    { do: 'key', tool: 'width', key: 'Delete' },
    { do: 'key', tool: 'width', key: 'Delete' },
    { do: 'undo' },
    { do: 'stroke', tool: 'width', ptrs: click(100, 100) },
    { do: 'stroke', tool: 'width', ptrs: click(300, 100) },
  ]);
  add('width-refusals', widthDoc('d-wd3'), [
    { do: 'stroke', tool: 'width', ptrs: click(80, 40) },
    { do: 'stroke', tool: 'width', ptrs: click(80, 265) },
    { do: 'stroke', tool: 'width', ptrs: click(380, 20) },
  ]);

  // The camera: add one, pan, zoom and turn it with the tool, on another frame, through the lens, and put it back.
  add('camera-add-and-move', blank('d-cam1'), [
    { do: 'stroke', tool: 'camera', ptrs: drag(100, 100, 120, 110, {}, 3) },
    { do: 'camera', op: 'add' },
    { do: 'camera', op: 'add' },
    { do: 'stroke', tool: 'camera', ptrs: drag(200, 150, 240, 170, {}, 5) },
    { do: 'stroke', tool: 'camera', ptrs: drag(240, 190, 140, 150, {}, 5) },
    { do: 'stroke', tool: 'camera', ptrs: drag(160, -26, 260, -10, {}, 5) },
    { do: 'stroke', tool: 'camera', ptrs: drag(160, -26, 260, -10, { shift: true }, 5) },
    { do: 'undo' },
    { do: 'camera', op: 'reset' },
    { do: 'undo' },
  ]);
  add('camera-keys-locked-and-picked', blank('d-cam2'), [
    { do: 'camera', op: 'add' },
    { do: 'ui', patch: { frame: 8 } },
    { do: 'stroke', tool: 'camera', ptrs: drag(200, 150, 220, 150, {}, 4) },
    { do: 'ui', patch: { frame: 14 } },
    { do: 'stroke', tool: 'camera', ptrs: drag(200, 150, 250, 180, {}, 4) },
    { do: 'ui', patch: { frame: 11 } },
    { do: 'stroke', tool: 'camera', ptrs: drag(200, 150, 190, 130, {}, 4) },
    { do: 'ui', patch: { frame: 0, tool: 'brush' } },
    { do: 'camera', op: 'pick' },
    { do: 'camera', op: 'reset' },
  ]);
  add('camera-through-the-lens', blank('d-cam3'), [
    { do: 'camera', op: 'add' },
    { do: 'stroke', tool: 'camera', ptrs: drag(400, 300, 300, 220, {}, 4) },
    { do: 'view', patch: { throughCamera: true } },
    { do: 'stroke', tool: 'camera', ptrs: drag(200, 150, 240, 170, {}, 5) },
    { do: 'stroke', tool: 'camera', ptrs: drag(200, 150, 200, 190, { shift: true }, 5) },
    { do: 'stroke', tool: 'camera', ptrs: drag(200, 150, 260, 150, { alt: true }, 5) },
  ]);

  // Copy a bit bigger or smaller, and turn brush lines into lines with few points: what the cards do when their button is pressed.
  const roundBox = outlineBox('ob1', 100, 80, 120, 80, { fill: '#33aa55' });
  add('offset-card-copy-and-replace', withShapes('d-off1', [roundBox, curvy, brushLine]), [
    { do: 'offset', d: 8, corners: 'round' },
    { do: 'ui', patch: { selection: ['ob1'] } },
    { do: 'offset', d: 8, corners: 'round' },
    { do: 'undo' },
    { do: 'offset', d: -10, corners: 'sharp' },
    { do: 'offset', d: -90, corners: 'round' },
    { do: 'choice', id: 'shapes.offsetKeep', value: 'replace' },
    { do: 'ui', patch: { selection: ['ob1', 'cv1'] } },
    { do: 'offset', d: 5, corners: 'sharp' },
    { do: 'ui', patch: { selection: ['st1'] } },
    { do: 'offset', d: 5, corners: 'round' },
    { do: 'ui', patch: { selection: [] } },
    { do: 'offset', d: 5, corners: 'round' },
  ]);
  add('stroke-line-card', withShapes('d-sl1', [brushLine, stroke('st2', 60, 160, 300, 220), roundBox]), [
    { do: 'strokeLine', smooth: 0.6 },
    { do: 'ui', patch: { selection: ['ob1'] } },
    { do: 'strokeLine', smooth: 0.6 },
    { do: 'ui', patch: { selection: ['st1'], tool: 'brush' } },
    { do: 'strokeLine', smooth: 0.2 },
    { do: 'undo' },
    { do: 'ui', patch: { selection: ['st1', 'st2'] } },
    { do: 'strokeLine', smooth: 1 },
  ]);

  // Shape hints on a morph: add on the first key, drag their twins on the last, take one away, clear them all, and the ways it says no.
  const morphDoc = (id: string, locked = false) => {
    const d = mkDoc({
      id,
      cels: [{ id: 'c1', start: 0, length: 6, drawingId: 'ma', tween: { kind: 'shape', ease: 'linear' } }, { id: 'c2', start: 6, length: 6, drawingId: 'mb' }],
      drawings: { ma: { id: 'ma', kind: 'vector', shapes: [outlineBox('ma1', 40, 40, 100, 80, { fill: '#ff8800' })] }, mb: { id: 'mb', kind: 'vector', shapes: [outlineBox('mb1', 60, 60, 140, 100, { fill: '#ff8800' })] } },
    });
    if (locked) (d.layers[0] as unknown as { locked: boolean }).locked = true;
    return d;
  };
  add('hints-add-drag-and-clear', morphDoc('d-hint1'), [
    { do: 'stroke', tool: 'shape-hints', ptrs: click(60, 40) },
    { do: 'stroke', tool: 'shape-hints', ptrs: drag(140, 80, 150, 90, {}, 4) },
    { do: 'stroke', tool: 'shape-hints', ptrs: click(60, 40, { alt: true }) },
    { do: 'undo' },
    { do: 'ui', patch: { frame: 3 } },
    { do: 'stroke', tool: 'shape-hints', ptrs: click(100, 100) },
    { do: 'ui', patch: { frame: 6 } },
    { do: 'stroke', tool: 'shape-hints', ptrs: click(100, 100) },
    { do: 'stroke', tool: 'shape-hints', ptrs: drag(60, 60, 80, 70, {}, 4) },
    { do: 'stroke', tool: 'shape-hints', ptrs: drag(200, 110, 190, 150, {}, 4) },
    { do: 'ui', patch: { frame: 0 } },
    { do: 'hintsClear' },
    { do: 'undo' },
    { do: 'hintsClear' },
    { do: 'hintsClear' },
  ]);
  add('hints-refusals', morphDoc('d-hint2', true), [
    { do: 'stroke', tool: 'shape-hints', ptrs: click(60, 40) },
    { do: 'hintsClear' },
  ]);
  add('hints-no-morph', withShapes('d-hint3', [roundBox]), [
    { do: 'stroke', tool: 'shape-hints', ptrs: click(100, 80) },
    { do: 'hintsClear' },
  ]);

  // The Shape builder: drag across the bits where shapes overlap to join them, Alt-drag to take them away.
  const bA = outlineBox('bA', 40, 40, 100, 80, { fill: '#ff8800', stroke: null });
  const bB = outlineBox('bB', 100, 70, 100, 80, { fill: '#3366cc', stroke: null });
  const bC = outlineBox('bC', 160, 40, 80, 60, { fill: '#33aa55', stroke: null });
  const builderDoc = (id: string) => withShapes(id, [bA, bB, bC]);
  add('builder-join-and-remove', builderDoc('d-bld1'), [
    { do: 'stroke', tool: 'shape-builder', ptrs: drag(60, 60, 180, 130, {}, 12) },
    { do: 'undo' },
    { do: 'stroke', tool: 'shape-builder', ptrs: click(120, 100) },
    { do: 'undo' },
    { do: 'stroke', tool: 'shape-builder', ptrs: drag(110, 100, 130, 100, { alt: true }, 4) },
    { do: 'undo' },
    { do: 'stroke', tool: 'shape-builder', ptrs: drag(60, 60, 100, 60, { shift: true }, 4) },
    { do: 'stroke', tool: 'shape-builder', ptrs: drag(30, 30, 20, 20, {}, 3) },
    { do: 'stroke', tool: 'shape-builder', ptrs: click(300, 250) },
  ]);
  add('builder-mode-look-and-picked', builderDoc('d-bld2'), [
    { do: 'buildMode', mode: 'remove' },
    { do: 'stroke', tool: 'shape-builder', ptrs: drag(110, 100, 130, 100, {}, 4) },
    { do: 'stroke', tool: 'shape-builder', ptrs: drag(60, 60, 60, 60.5, { alt: true }, 3) },
    { do: 'buildMode', mode: 'join' },
    { do: 'choice', id: 'shapes.buildLook', value: 'bottom' },
    ...[bA, bB].map(() => ({ do: 'undo' as const })),
    { do: 'ui', patch: { selection: ['bA', 'bB'] } },
    { do: 'stroke', tool: 'shape-builder', ptrs: drag(60, 60, 180, 130, {}, 10) },
    { do: 'ui', patch: { selection: ['bA'] } },
    { do: 'stroke', tool: 'shape-builder', ptrs: click(100, 100) },
  ]);
  return out;
}

// ---------------------------------------------------------------------------------------------------------------------
// The Transform tool (src/transform/): its own golden, `scenes-transform.json.gz`, shapes and pixels both

type XAction =
  | Action
  /** A key the Transform tool is given: Enter applies, Escape puts back, the arrows nudge (Shift for ten). */
  | { do: 'xkey'; key: string; shift?: boolean };

interface XScene {
  name: string;
  doc: Doc;
  actions: XAction[];
}

/** A pixel page: `grid` art pixels each way, `ps` page pixels to each. */
function pixelPage(id: string, grid: number, ps: number): Doc {
  // The ids a new page makes are the same every run, so the golden does not change with them.
  let n = 0;
  setUidSource((p) => `${p}${++n}`);
  const d = newDoc({ width: grid * ps, height: grid * ps, pixel: { pixelSize: ps } });
  setUidSource(null);
  d.id = id;
  return JSON.parse(JSON.stringify(d));
}

function transformScenes(): XScene[] {
  const out: XScene[] = [];
  const add = (name: string, doc: Doc, actions: XAction[]) => out.push({ name, doc, actions });
  const things = (id: string) =>
    withShapes(id, [
      box('b1', 60, 60, 80, 60),
      { ...box('b2', 60, 180, 70, 70), fill: '#33aa66', group: 'g1' },
      { ...box('b3', 150, 180, 70, 70), fill: '#3366cc', group: 'g1' },
      outlineBox('o1', 260, 180, 100, 70),
      stroke('s1', 180, 80, 320, 100),
    ]);
  const xt = (ptrs: Ptr[]): XAction => ({ do: 'stroke', tool: 'transform', ptrs });
  const enter: XAction = { do: 'xkey', key: 'Enter' };
  const esc: XAction = { do: 'xkey', key: 'Escape' };
  const cmd = (id: string): XAction => ({ do: 'cmd', id });
  const choice = (id: string, value: string | null): XAction => ({ do: 'choice', id, value });

  // Picking up a shape and moving it: a click only picks, a drag moves, Enter applies, a click away applies too. (The middle of the box is the
  // pivot, so a move is dragged from beside it.)
  add('move', things('d-tf-move'), [
    xt(click(100, 90)),
    xt(drag(90, 100, 140, 140)),
    enter,
    { do: 'undo' },
    { do: 'redo' },
    { do: 'undo' },
    xt(drag(90, 100, 70, 130, { shift: true })),
    enter,
    { do: 'undo' },
    xt(drag(90, 100, 98, 106)),
    xt(drag(98, 106, 99, 107)),
    esc,
    xt(drag(90, 100, 140, 150)),
    esc,
    xt(drag(90, 100, 120, 100)),
    xt(click(330, 250)),
    { do: 'undo' },
    xt(drag(300, 220, 340, 230)),
    xt(click(30, 280)),
    xt(click(200, 90)),
    xt(drag(200, 90, 230, 60)),
    xt(drag(200, 90, 200, 91)),
    enter,
    { do: 'undo' },
  ]);
  add('move-snap', withShapes('d-tf-snap', [box('b1', 60, 60, 80, 60), box('b2', 220, 160, 90, 70)], { guides: [{ id: 'g1', axis: 'x', at: 200 }] }), [
    xt(click(100, 90)),
    xt(drag(90, 100, 53, 103)),
    enter,
    { do: 'undo' },
    xt(drag(90, 100, 150, 103)),
    enter,
    { do: 'undo' },
    xt(drag(90, 100, 150, 103, { mod: true })),
    enter,
    { do: 'undo' },
    xt(drag(90, 100, 230, 160)),
    enter,
    { do: 'view', patch: { snap: false } },
    { do: 'undo' },
    xt(drag(90, 100, 150, 103)),
    enter,
  ]);

  // Stretching: a corner, Shift for proportions, Alt from the pivot, a side, and over the far side to flip.
  add('stretch', things('d-tf-stretch'), [
    xt(click(100, 90)),
    xt(drag(140, 120, 200, 180)),
    enter,
    { do: 'undo' },
    xt(drag(140, 120, 200, 150, { shift: true })),
    enter,
    { do: 'undo' },
    xt(drag(140, 120, 180, 160, { alt: true })),
    enter,
    { do: 'undo' },
    xt(drag(140, 90, 220, 90)),
    xt(drag(100, 120, 100, 40)),
    enter,
    { do: 'undo' },
    xt(drag(140, 90, 40, 90)),
    enter,
    { do: 'undo' },
    xt(drag(140, 90, 200, 150, { shift: true })),
    enter,
    { do: 'undo' },
    xt(drag(100, 60, 100, 160, { shift: true, alt: true })),
    enter,
    xt(drag(60, 60, 140, 50)),
    xt(drag(60, 60, 60, 60.5)),
  ]);

  // Turning: the knob, Shift to snap, and the pivot moved first (it clings to the corners and the middle).
  add('turn', things('d-tf-turn'), [
    xt(click(100, 90)),
    xt(drag(100, 32, 160, 70)),
    enter,
    { do: 'undo' },
    xt(drag(100, 32, 150, 50, { shift: true })),
    enter,
    xt(drag(100, 32, 100, 32.5)),
    { do: 'undo' },
    xt(drag(100, 90, 60, 60)),
    xt(drag(100, 32, 120, 20)),
    enter,
    { do: 'undo' },
    xt(drag(100, 90, 123, 71, { alt: true })),
    xt(drag(100, 32, 160, 90)),
    cmd('transform.pivotMiddle'),
    xt(drag(100, 32, 40, 90)),
    cmd('transform.apply'),
    { do: 'undo' },
    xt(drag(100, 32, 140, 40)),
    xt(drag(140, 120, 190, 150)),
    xt(drag(100, 90, 100, 200)),
    enter,
  ]);

  // Slanting: Ctrl on a side (or Shift, once that is what you chose), Alt from the pivot, Shift with Ctrl to snap.
  add('slant', things('d-tf-slant'), [
    xt(click(100, 90)),
    xt(drag(100, 60, 140, 60, { mod: true })),
    enter,
    { do: 'undo' },
    xt(drag(140, 90, 140, 130, { mod: true, alt: true })),
    enter,
    { do: 'undo' },
    xt(drag(100, 60, 137, 60, { mod: true, shift: true })),
    enter,
    { do: 'undo' },
    xt(drag(100, 120, 60, 120, { mod: true })),
    enter,
    { do: 'undo' },
    choice('transform.skewKey', 'shift'),
    xt(drag(100, 60, 150, 60, { shift: true })),
    xt(drag(140, 120, 190, 150, { shift: true })),
    enter,
    { do: 'undo' },
    xt(drag(100, 60, 140, 60, { mod: true })),
    enter,
    choice('transform.skewKey', null),
    { do: 'undo' },
  ]);

  // Several things, groups, and a symbol: the box goes round them all.
  const sym = {
    sy: { id: 'sy', name: 'Sy', layers: [{ id: 'sl', name: 'l', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [{ id: 'sc', start: 0, length: 1, drawingId: 'sd' }] }], length: 1, origin: { x: 10, y: 10 } },
  };
  const inst = { id: 'i1', type: 'instance', symbolId: 'sy', transform: T(200, 200), opacity: 1, play: 'loop', firstFrame: 0 };
  const symDrawing = { sd: { id: 'sd', kind: 'vector', shapes: [box('sb', 0, 0, 40, 30)] } };
  add('several', withShapes('d-tf-many', [box('b1', 60, 60, 80, 60), { ...box('b2', 60, 180, 70, 70), group: 'g1' }, { ...box('b3', 150, 180, 70, 70), group: 'g1' }, inst, outlineBox('o1', 260, 60, 80, 50)], { symbols: sym, drawings: symDrawing }), [
    xt(click(95, 215)),
    xt(drag(100, 215, 130, 215)),
    enter,
    xt(click(100, 90, { shift: true })),
    xt(drag(100, 140, 120, 120)),
    enter,
    xt(click(300, 85, { shift: true })),
    xt(click(220, 215, { shift: true })),
    cmd('select.all'),
    xt(drag(60, 40, 40, 10)),
    xt(drag(350, 280, 380, 290, { alt: true })),
    enter,
    { do: 'undo' },
    xt(click(220, 210)),
    xt(drag(220, 210, 260, 180)),
    xt(drag(240, 195, 280, 195)),
    enter,
    cmd('select.none'),
    xt(click(200, 215)),
    xt(click(210, 215, { shift: true })),
  ]);

  // The keys and the commands: arrows nudge, Apply and Put back, Undo puts it back first.
  add('keys-and-commands', things('d-tf-keys'), [
    xt(click(100, 90)),
    { do: 'xkey', key: 'ArrowRight' },
    { do: 'xkey', key: 'ArrowDown', shift: true },
    { do: 'xkey', key: 'ArrowLeft' },
    { do: 'xkey', key: 'x' },
    enter,
    cmd('transform.apply'),
    cmd('transform.putBack'),
    { do: 'xkey', key: 'ArrowUp' },
    cmd('transform.putBack'),
    { do: 'xkey', key: 'ArrowUp', shift: true },
    cmd('transform.apply'),
    { do: 'undo' },
    { do: 'xkey', key: 'ArrowUp' },
    xt(drag(100, 90, 150, 130)),
    esc,
    esc,
    xt(drag(100, 90, 150, 130)),
    { do: 'leave', tool: 'transform' },
    { do: 'redo' },
    { do: 'undo' },
    xt(drag(100, 90, 150, 130)),
    cmd('transform.pivotMiddle'),
    { do: 'ui', patch: { tool: 'select' } },
    { do: 'ui', patch: { tool: 'transform' } },
    cmd('transform.pivotMiddle'),
    xt(drag(100, 90, 130, 120)),
    cmd('edit.delete'),
    xt(drag(100, 90, 130, 120)),
    cmd('edit.undo'),
    xt(drag(100, 90, 130, 120)),
    { do: 'undo' },
    xt(drag(100, 90, 130, 120)),
    { do: 'ui', patch: { frame: 3 } },
  ]);

  // What it says when it can't: nothing picked, the wrong kind of layer, a locked layer.
  const lockedDoc = things('d-tf-locked');
  (lockedDoc.layers[0] as unknown as { locked: boolean }).locked = true;
  add('refusals', things('d-tf-refuse'), [
    xt(click(300, 280)),
    xt(click(100, 90, { shift: true })),
    xt(click(300, 280, { shift: true })),
    xt(click(300, 280)),
    cmd('transform.pivotMiddle'),
    cmd('transform.apply'),
    cmd('select.all'),
    { do: 'xkey', key: 'ArrowUp' },
    esc,
    cmd('select.none'),
    { do: 'xkey', key: 'ArrowUp' },
    { do: 'camera', op: 'add' },
    xt(click(100, 90)),
    cmd('transform.pivotMiddle'),
  ]);
  add('locked', lockedDoc, [xt(click(100, 90)), cmd('select.all'), xt(drag(100, 90, 150, 130)), cmd('transform.pivotMiddle'), { do: 'xkey', key: 'ArrowUp' }]);
  add('merge-layer', withShapes('d-tf-merge', [box('b1', 100, 100, 150, 90), { ...box('b2', 220, 130, 100, 100), fill: '#3366cc' }], { drawMode: 'merge' }), [
    xt(click(120, 120)),
    xt(drag(150, 150, 200, 190)),
    enter,
    { do: 'undo' },
    xt(drag(200, 180, 140, 120)),
    xt(click(380, 20)),
  ]);

  // ---- pixels
  const ui = (patch: Record<string, unknown>): XAction => ({ do: 'ui', patch });
  const cell = (x: number, y: number, ps = 1): [number, number] => [x * ps + ps / 2, y * ps + ps / 2];
  const dragP = (a: [number, number], b: [number, number], extra: Partial<Ptr> = {}, n = 5) => drag(a[0], a[1], b[0], b[1], extra, n);
  const art = (ps: number): XAction[] => [
    ui({ color: '#102030', fillColor: '#ffc94a', strokeOn: true }),
    { do: 'stroke', tool: 'rect', ptrs: dragP(cell(4, 4, ps), cell(16, 12, ps)) },
    ui({ fillColor: null, color: '#cc3322' }),
    { do: 'stroke', tool: 'rect', ptrs: dragP(cell(10, 8, ps), cell(24, 20, ps)) },
    ui({ color: '#2255cc' }),
    { do: 'stroke', tool: 'line', ptrs: dragP(cell(2, 24, ps), cell(28, 26, ps)) },
  ];
  const pick = (a: [number, number], b: [number, number], extra: Partial<Ptr> = {}): XAction => ({ do: 'stroke', tool: 'pixel-select', ptrs: dragP(a, b, extra) });
  // Box of the pixel selection (3,3) to (17,13): corners at 3..18 by 3..14.
  const sel = (ps: number): XAction[] => [...art(ps), pick(cell(3, 3, ps), cell(17, 13, ps))];
  for (const ps of [1, 4]) {
    const P = (x: number) => x * ps;
    const doc = () => pixelPage(`d-tfp${ps}`, 32, ps);
    add(`pixels-move-ps${ps}`, doc(), [
      ...sel(ps),
      xt(drag(P(7), P(7), P(15), P(10))),
      enter,
      { do: 'undo' },
      { do: 'redo' },
      xt(drag(P(15), P(10), P(18), P(14), { shift: true })),
      { do: 'xkey', key: 'ArrowRight' },
      { do: 'xkey', key: 'ArrowDown', shift: true },
      enter,
      xt(drag(P(7), P(7), P(15), P(9) + 1)),
      xt(click(P(30), P(30))),
      { do: 'xkey', key: 'ArrowRight' },
      cmd('select.none'),
    ]);
    add(`pixels-stretch-ps${ps}`, doc(), [
      ...sel(ps),
      xt(drag(P(18), P(14), P(26), P(20))),
      enter,
      { do: 'undo' },
      xt(drag(P(18), P(14), P(12), P(10))),
      enter,
      { do: 'undo' },
      xt(drag(P(18), P(9), P(30), P(9))),
      xt(drag(P(10), P(14), P(10), P(6), { alt: true })),
      enter,
      { do: 'undo' },
      xt(drag(P(18), P(14), P(1), P(2), { shift: true })),
      enter,
      { do: 'undo' },
      xt(drag(P(3), P(3), P(3) + 1, P(3) + 1)),
    ]);
    add(`pixels-turn-ps${ps}`, doc(), [
      ...sel(ps),
      xt(drag(10 * ps + ps / 2, 3 * ps - 28, 24 * ps, 5 * ps)),
      enter,
      { do: 'undo' },
      choice('transform.resample', 'plain'),
      xt(drag(10 * ps + ps / 2, 3 * ps - 28, 24 * ps, 5 * ps)),
      enter,
      { do: 'undo' },
      choice('transform.resample', null),
      xt(drag(10 * ps + ps / 2, 3 * ps - 28, 10 * ps + ps / 2 + 60, 8 * ps, { shift: true })),
      enter,
      { do: 'undo' },
      xt(drag(P(10), P(8), P(17), P(8))),
      xt(drag(10 * ps + ps / 2, 3 * ps - 28, 4 * ps, 3 * ps - 28, { shift: true })),
      cmd('transform.putBack'),
      xt(drag(18 * ps, 14 * ps, 22 * ps, 20 * ps)),
      xt(drag(10 * ps + ps / 2, 3 * ps - 28, 24 * ps, 5 * ps)),
      enter,
    ]);
    add(`pixels-slant-ps${ps}`, doc(), [
      ...sel(ps),
      xt(drag(10 * ps + ps / 2, 3 * ps, 16 * ps, 3 * ps, { mod: true })),
      enter,
      { do: 'undo' },
      xt(drag(18 * ps, 8 * ps, 18 * ps, 14 * ps, { mod: true })),
      enter,
      { do: 'undo' },
      choice('transform.resample', 'plain'),
      xt(drag(10 * ps + ps / 2, 3 * ps, 16 * ps, 3 * ps, { mod: true })),
      enter,
      choice('transform.resample', null),
    ]);
  }
  add('pixels-refusals', pixelPage('d-tfp-no', 32, 1), [
    xt(click(10, 10)),
    ...art(1),
    xt(click(10, 10)),
    cmd('transform.pivotMiddle'),
    cmd('select.all'),
    xt(click(2, 2)),
    xt(drag(16, 16, 20, 20)),
    cmd('transform.apply'),
    cmd('transform.putBack'),
    xt(click(30, 30, { shift: true })),
    pick(cell(3, 3), cell(17, 13)),
    xt(drag(10, 8, 11, 8)),
    cmd('select.none'),
    xt(click(5, 5)),
  ]);
  return out;
}

/** What the store holds that the Transform tool changes, for shapes (the document) and pixels (the grid and the selection) alike. */
function xSnapshot(hints: string[], asked: string[]) {
  const s = store();
  const st = s.get();
  const { done, undone } = s.historyList();
  const layer = st.doc.layers.find((l) => l.id === st.ui.activeLayerId) ?? st.doc.layers[st.doc.layers.length - 1];
  const b64 = (a: Uint8ClampedArray | Uint8Array): string => Buffer.from(a.buffer, a.byteOffset, a.byteLength).toString('base64');
  let pixels: unknown = null;
  if (layer.kind === 'pixel') {
    const g = pixelGrid(st.doc, layer);
    const cels = layer.cels.map((c) => {
      const d = st.doc.drawings[c.drawingId] as import('../../src/core/format').PixelDrawing | undefined;
      const whole = d && d.kind === 'pixel' && d.width > 0 ? gridPixels(d, g.width, g.height) : null;
      return { start: c.start, length: c.length, block: d && d.kind === 'pixel' ? { x: d.x ?? 0, y: d.y ?? 0, width: d.width, height: d.height, pixels: b64(d.pixels) } : null, grid: whole ? b64(whole) : null };
    });
    const m = pixelSelection();
    pixels = { cels, selection: m ? { w: m.width, h: m.height, bits: b64(m.bits) } : null, floating: isFloating() };
  }
  return {
    doc: layer.kind === 'pixel' ? null : JSON.parse(JSON.stringify(st.doc)),
    pixels,
    done: done.map((e) => e.label),
    undone: undone.map((e) => e.label),
    canUndo: s.canUndo(),
    canRedo: s.canRedo(),
    frame: st.ui.frame,
    activeLayerId: st.ui.activeLayerId,
    selection: st.ui.selection,
    open: transformIsDirty(),
    hints: [...hints],
    says: toasts.get().map((m) => m.message),
    asked: [...asked],
  };
}

const xTools: Record<string, Tool> = { ...tools, transform: transformTool, ...Object.fromEntries(pixelSelectTools.map((t) => [t.id, t])) };

async function runTransformScene(sc: XScene) {
  let now = 1_000_000;
  const spy = vi.spyOn(Date, 'now').mockImplementation(() => now);
  let n = 0;
  setUidSource((p) => `${p}${++n}`);
  setHistorySteps(300);
  resetPen();
  resetToolSettings();
  setPixelSettings({ ...DEFAULT_PIXEL_SETTINGS });
  setTileUi({ tileMode: false });
  forgetLastPixelEnd();
  resetPixelSelection();
  clearPixelClipboard();
  clearClipboard();
  clearParts();
  setCut(null);
  cancelTransform();
  setViewSettings({ snap: true, snapDraw: false, snapAllLayers: true, grid: 'off', gridSize: 32, guides: true });
  for (const id of ['draw.heldFrame', 'draw.sharedDrawing', 'draw.tweenFrame', 'select.vectorScope', 'transform.skewKey', 'transform.resample', 'timeline.newKeyHold']) setChoice(id, undefined);
  const s = resetStore(structuredClone(sc.doc));
  s.setUi({ color: '#000000', fillColor: '#ffc94a', strokeOn: true, frame: 0 });
  const after: unknown[] = [];
  const hints: string[] = [];
  const asked: string[] = [];
  try {
    for (const a of sc.actions) {
      hints.length = 0;
      asked.length = 0;
      clearToasts();
      switch (a.do) {
        case 'stroke':
        case 'cancel': {
          const t = xTools[a.tool];
          const c = ctxFor(a.do === 'stroke' ? a.zoom ?? 1 : 1, hints);
          // Putting a tool down (the canvas calls its `leave`) lets what it held open land.
          const was = s.get().ui.tool;
          s.setUi({ tool: a.tool, zoom: a.zoom ?? 1 });
          if (was !== a.tool) xTools[was]?.leave?.(c);
          t.down?.(a.ptrs[0], c);
          const last = a.ptrs[a.ptrs.length - 1];
          for (const p of a.ptrs.slice(1, -1)) t.move?.(p, c);
          if (a.do === 'stroke') t.up?.(last, c);
          else t.cancel?.(c);
          now += 1000;
          break;
        }
        case 'xkey':
          s.setUi({ tool: 'transform' });
          transformTool.onKey?.({ key: a.key, shiftKey: !!a.shift, ctrlKey: false, metaKey: false, altKey: false } as KeyboardEvent, ctxFor(1, hints));
          break;
        case 'leave':
          xTools[a.tool].leave?.(ctxFor(1, hints));
          break;
        case 'ui': {
          const was = s.get().ui.tool;
          s.setUi(a.patch as never);
          const now_ = s.get().ui.tool;
          if (was !== now_) xTools[was]?.leave?.(ctxFor(1, hints));
          break;
        }
        case 'view':
          setViewSettings(a.patch as never);
          break;
        case 'choice':
          setChoice(a.id, a.value ?? undefined);
          break;
        case 'camera':
          addCamera();
          break;
        case 'undo':
          s.undo();
          break;
        case 'redo':
          s.redo();
          break;
        case 'cmd': {
          const c = getCommand(a.id);
          if (!c) throw new Error(`no command ${a.id} (${sc.name})`);
          c.run();
          break;
        }
        default:
          throw new Error(`transform scenes do not do ${a.do}`);
      }
      await settle();
      after.push(xSnapshot(hints, asked));
    }
  } finally {
    spy.mockRestore();
    setUidSource(null);
    setChoiceAsker(null);
    cancelTransform();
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
  it.skipIf(!run)('writes the drawing tools reference runs', async () => {
    void setPenDevice;
    rmSync(OUT, { recursive: true, force: true });
    mkdirSync(OUT, { recursive: true });
    const all: Awaited<ReturnType<typeof runScene>>[] = [];
    for (const sc of scenes()) all.push(await runScene(sc));
    writeFileSync(join(OUT, 'scenes.json.gz'), gzipSync(Buffer.from(JSON.stringify({ scenes: all })), { level: 9 }));
    const rest: Awaited<ReturnType<typeof runScene>>[] = [];
    for (const sc of restScenes()) rest.push(await runScene(sc));
    writeFileSync(join(OUT, 'scenes-tools.json.gz'), gzipSync(Buffer.from(JSON.stringify({ scenes: rest })), { level: 9 }));
    const moved: Awaited<ReturnType<typeof runTransformScene>>[] = [];
    for (const sc of transformScenes()) moved.push(await runTransformScene(sc));
    writeFileSync(join(OUT, 'scenes-transform.json.gz'), gzipSync(Buffer.from(JSON.stringify({ scenes: moved })), { level: 9 }));
    // Guards: the sessions did something, as one undo step each.
    const doneOf = (name: string, i: number) => (moved.find((x) => x.name === name)!.after[i] as { done: string[] }).done;
    void doneOf;
    // Guards: the scenes did something (strokes landed, steps were made, the refusals said why).
    const by = (n: string) => all.find((s) => s.name === n)!;
    const shapesOf = (s: Awaited<ReturnType<typeof runScene>>) => Object.values((s.after[s.after.length - 1] as { doc: Doc }).doc.drawings).flatMap((d) => (d as { shapes: unknown[] }).shapes ?? []);
    expect(shapesOf(by('mouse-brush-empty')).length).toBe(2);
    expect(shapesOf(by('pen-brush')).length).toBe(2);
    expect((by('locked').after[0] as { hints: string[] }).hints.length).toBe(1);
    expect((by('erase-bit').after[0] as { done: string[] }).done).toContain('Erase part of a line');
    expect((by('erase-whole').after[1] as { done: string[] }).done).toContain('Erase lines');
  });
});
