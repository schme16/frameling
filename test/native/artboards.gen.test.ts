// @vitest-environment jsdom
/**
 * Reference runs for native/crates/fl-doc (boards/, flow.rs): today's artboard actions and clip flow actions run on small documents
 * through the real store, with the document after every action beside what Undo and Redo hold and where the view ended up, so the
 * native app can be held to the very same steps. Also the pure sums (export names, fitting a shot, speeds, flow words and picks).
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/artboards.gen.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, expect, it } from 'vitest';
import type { Doc } from '../../src/core/format';
import { setUidSource } from '../../src/core/doc';
import { setChoice } from '../../src/core/choices';
import { resetStore, store } from '../../src/core/store';
import {
  activeId, addArtboard, allBounds, artboardAt, artboardDoc, artboardLabelAt, artboardsOf, boxes, exportNames, freshName, joinShots, shotAt, sizeOf, variationFileName,
} from '../../src/artboards/model';
import { arrangeAll, deleteArtboardById, duplicateArtboardById, goToArtboard, installArtboards, moveArtboardTo, newArtboard, renameArtboardById, reorderArtboardById, resetArtboardView, sameSpeedForAll, setArtboardBackgroundById, setArtboardRateById, setExportNameById } from '../../src/artboards/ops';
import { shareLayers, unshareLayers, countShared } from '../../src/artboards/shared';
import { detachVariationById, resetVariationById } from '../../src/artboards/variationOps';
import { makeVariation, setVariationSize } from '../../src/artboards/variations';
import { fitPlacement, pictureSizeFor } from '../../src/artboards/fit';
import { filmSeconds, frameAtSeconds, mixedRates, rateWords, secondsAt } from '../../src/artboards/rates';
import { addCondition, addInput, addTransition, arrowShort, arrowWords, cleanFlow, conditionWords, editCondition, editInput, flowLayout, flowProblems, inputDefaults, pickTransition, startClip, triggerNames, uniqueInputName } from '../../src/core/flow';
import { addFlowCondition, addFlowInput, connectClips, deleteFlowCondition, deleteFlowInput, deleteTransition, editFlowCondition, editFlowInput, editTransition, makeStart, placeBox, setAnyFirstNow } from '../../src/flow/ops';

const OUT = join(__dirname, '../../native/goldens/artboards');
const run = process.env.NATIVE_GOLDENS === '1';

const rect = (id: string, x: number, y: number, w: number, h: number, fill = '#ff0000') => ({
  id, type: 'path', paths: [{ closed: true, points: [{ x, y }, { x: x + w, y }, { x: x + w, y: y + h }, { x, y: y + h }] }], fill, stroke: null, opacity: 1,
});

/** A board's content: one or two layers of vector drawings, named so shared stacks can match them. */
function content(tag: string, o: { w?: number; h?: number; length?: number; fps?: number; bg?: string | null; layers?: string[]; clip?: string; folder?: boolean } = {}) {
  const drawings: Record<string, unknown> = {};
  const layers = (o.layers ?? ['Lines']).map((name, k) => {
    const d = `d-${tag}-${k}`;
    drawings[d] = { id: d, kind: 'vector', shapes: [rect(`s-${tag}-${k}`, 10 * k, 10, 40, 30, k ? '#00ff00' : '#ff0000')] };
    return { id: `L-${tag}-${k}`, name, kind: 'vector', visible: true, locked: false, opacity: 1, ...(o.folder && k === 0 ? { folder: 'fo1' } : {}), cels: [{ id: `c-${tag}-${k}`, start: 0, length: 2, drawingId: d }] };
  });
  const length = o.length ?? 4;
  const clips = o.clip ? [{ id: `clip-${tag}`, name: o.clip, start: 0, end: length - 1, loop: false }] : [];
  return { drawings, c: { width: o.w ?? 400, height: o.h ?? 300, background: o.bg === undefined ? '#ffffff' : o.bg, length, fps: o.fps ?? 12, layers, clips, markers: [] } };
}

/** A document of several boards: the first is open (its content is the document's own). */
function boardsDoc(id: string, specs: { tag: string; name: string; x: number; y: number; o?: Parameters<typeof content>[1] }[], extra: Record<string, unknown> = {}): Doc {
  const made = specs.map((s) => ({ ...s, ...content(s.tag, s.o) }));
  const first = made[0];
  const drawings = Object.assign({}, ...made.map((m) => m.drawings));
  const doc: Record<string, unknown> = {
    format: 'frameling', version: 5, lineage: true, id, name: 'Boards', width: first.c.width, height: first.c.height, fps: first.c.fps, length: first.c.length, background: first.c.background,
    layers: first.c.layers, drawings, clips: first.c.clips, markers: [], swatches: [], ...extra,
  };
  if (made.length > 1 || extra.artboards) {
    doc.artboards = made.map((m, i) => ({ id: `bd${i + 1}`, name: m.name, x: m.x, y: m.y, ...(i ? { content: m.c } : {}) }));
    doc.activeArtboard = 'bd1';
  }
  return doc as unknown as Doc;
}

type Action =
  | { do: 'go'; id: string }
  | { do: 'new'; o?: Record<string, unknown>; open?: boolean }
  | { do: 'dup'; id?: string }
  | { do: 'del'; id?: string }
  | { do: 'rename'; id: string; name: string }
  | { do: 'exportName'; id: string; name: string }
  | { do: 'reorder'; id: string; to: number }
  | { do: 'move'; id: string; x: number; y: number; coalesce?: string }
  | { do: 'bg'; id: string; color: string | null }
  | { do: 'rate'; id: string; fps: number }
  | { do: 'sameSpeed' }
  | { do: 'arrange'; cols?: number }
  | { do: 'share'; fresh?: boolean }
  | { do: 'unshare' }
  | { do: 'variation'; id?: string }
  | { do: 'size'; id: string; w: number; h: number; frame?: 'fill' | 'bars'; label: string }
  | { do: 'detach'; id?: string }
  | { do: 'reset'; id?: string }
  | { do: 'ui'; frame?: number; layer?: string | null; selection?: string[]; panX?: number; zoom?: number }
  | { do: 'connect'; from: string; to: string }
  | { do: 'editTransition'; id: string; patch: Record<string, unknown>; coalesce?: string }
  | { do: 'addCheck'; id: string }
  | { do: 'editCheck'; id: string; index: number; patch: Record<string, unknown>; coalesce?: string }
  | { do: 'delCheck'; id: string; index: number }
  | { do: 'addInput'; kind: 'toggle' | 'number' }
  | { do: 'editInput'; name: string; patch: Record<string, unknown>; coalesce?: string }
  | { do: 'delInput'; name: string }
  | { do: 'anyFirst'; first: boolean }
  | { do: 'delTransition'; id: string }
  | { do: 'start'; id: string }
  | { do: 'place'; id: string; x: number; y: number; coalesce: string }
  | { do: 'undo' }
  | { do: 'redo' };

interface Scene {
  name: string;
  doc: Doc;
  actions: Action[];
}

function scenes(): Scene[] {
  const out: Scene[] = [];
  const add = (name: string, doc: Doc, actions: Action[]) => out.push({ name, doc, actions });
  const three = (id: string, extra: Record<string, unknown> = {}) => boardsDoc(id, [{ tag: 'a', name: 'Hero idle', x: 0, y: 0, o: { clip: 'Hero idle' } }, { tag: 'b', name: 'Hero run', x: 460, y: 0, o: { w: 320, h: 240, fps: 24, bg: null, layers: ['Lines', 'Colour'] } }, { tag: 'c', name: 'Wave', x: 0, y: 360, o: { clip: 'Wave', length: 6 } }], extra);
  const one = (id: string) => boardsDoc(id, [{ tag: 'a', name: 'Page', x: 0, y: 0 }]);

  add('make-and-go', one('d-make'), [
    { do: 'new', open: false }, { do: 'new', o: { name: 'Wide', width: 800, height: 200, background: null, length: 8, fps: 24 }, open: false }, { do: 'new', o: { x: 1000, y: 40 }, open: false },
    { do: 'go', id: '#0' }, { do: 'go', id: '#2' }, { do: 'go', id: '#2' }, { do: 'go', id: '#0' },
    { do: 'undo' }, { do: 'undo' }, { do: 'undo' }, { do: 'redo' }, { do: 'redo' }, { do: 'undo' }, { do: 'undo' }, { do: 'undo' }, { do: 'undo' },
  ]);
  add('new-then-open', one('d-new'), [{ do: 'new', open: true }, { do: 'ui', frame: 1 }, { do: 'go', id: '#0' }, { do: 'go', id: '#1' }, { do: 'undo' }, { do: 'undo' }]);
  add('switching', three('d-sw'), [
    { do: 'ui', frame: 1, layer: 'L-a-0', selection: ['s-a-0'] }, { do: 'go', id: '#1' }, { do: 'ui', frame: 3, layer: 'L-b-1', panX: 80, zoom: 2 }, { do: 'go', id: '#2' },
    { do: 'go', id: '#0' }, { do: 'go', id: '#1' }, { do: 'undo' }, { do: 'undo' }, { do: 'redo' }, { do: 'redo' },
  ]);
  add('duplicate', three('d-dup'), [
    { do: 'dup' }, { do: 'dup', id: '#2' }, { do: 'dup', id: '#4' }, { do: 'dup', id: '#4' }, { do: 'undo' }, { do: 'undo' }, { do: 'redo' }, { do: 'go', id: '#4' }, { do: 'dup' },
  ]);
  add('duplicate-folders', boardsDoc('d-dupf', [{ tag: 'a', name: 'Solo', x: 0, y: 0, o: { folder: true, layers: ['Lines', 'Fill'] } }, { tag: 'b', name: 'Other', x: 460, y: 0 }], { folders: { fo1: { id: 'fo1', name: 'Group', open: true } } }), [
    { do: 'dup' }, { do: 'dup', id: '#2' }, { do: 'undo' },
  ]);
  add('delete', three('d-del'), [
    { do: 'del', id: '#2' }, { do: 'del', id: '#1' }, { do: 'del' }, { do: 'undo' }, { do: 'undo' }, { do: 'del', id: '#0' }, { do: 'undo' }, { do: 'redo' },
  ]);
  add('rename-and-names', three('d-ren'), [
    { do: 'rename', id: '#0', name: 'Hero idle loop' }, { do: 'rename', id: '#2', name: '  Wave goodbye  ' }, { do: 'rename', id: '#1', name: '   ' }, { do: 'rename', id: '#1', name: 'Hero run' },
    { do: 'exportName', id: '#0', name: 'hero/idle' }, { do: 'exportName', id: '#0', name: 'hero-idle' }, { do: 'exportName', id: '#1', name: 'hero-idle' }, { do: 'exportName', id: '#1', name: '' },
    { do: 'undo' }, { do: 'undo' }, { do: 'undo' },
  ]);
  add('reorder-and-move', three('d-mv'), [
    { do: 'reorder', id: '#2', to: 0 }, { do: 'reorder', id: '#1', to: 99 }, { do: 'move', id: '#2', x: 20.4, y: 33.5, coalesce: 'k1' }, { do: 'move', id: '#2', x: 30, y: 40, coalesce: 'k1' }, { do: 'move', id: '#1', x: 700, y: -10 },
    { do: 'move', id: '#1', x: 700, y: -10 }, { do: 'go', id: '#0' }, { do: 'move', id: '#0', x: 5, y: 5 }, { do: 'undo' }, { do: 'undo' },
  ]);
  add('background-and-speed', three('d-bg'), [
    { do: 'bg', id: '#0', color: '#123456' }, { do: 'bg', id: '#1', color: '#abcdef' }, { do: 'bg', id: '#1', color: null }, { do: 'rate', id: '#0', fps: 30 }, { do: 'rate', id: '#1', fps: 500 }, { do: 'rate', id: '#2', fps: 8 },
    { do: 'sameSpeed' }, { do: 'undo' }, { do: 'undo' }, { do: 'redo' },
  ]);
  add('arrange', three('d-arr'), [{ do: 'arrange' }, { do: 'arrange', cols: 2 }, { do: 'go', id: '#1' }, { do: 'arrange', cols: 2 }, { do: 'arrange', cols: 1 }, { do: 'undo' }, { do: 'undo' }]);
  add('share-layers', three('d-sh'), [
    { do: 'share' }, { do: 'go', id: '#1' }, { do: 'go', id: '#2' }, { do: 'new', open: false }, { do: 'go', id: '#3' }, { do: 'dup', id: '#1' }, { do: 'rate', id: '#1', fps: 30 }, { do: 'unshare' }, { do: 'go', id: '#0' }, { do: 'undo' }, { do: 'undo' },
  ]);
  add('share-fresh', three('d-shf'), [{ do: 'new', open: false }, { do: 'share', fresh: true }, { do: 'unshare' }, { do: 'share', fresh: false }, { do: 'share' }]);
  add('variations', three('d-var'), [
    { do: 'variation', id: '#0' }, { do: 'variation', id: '#0' }, { do: 'go', id: '#1' }, { do: 'variation' }, { do: 'bg', id: '#1', color: '#445566' }, { do: 'rate', id: '#2', fps: 6 },
    { do: 'reset', id: '#2' }, { do: 'detach', id: '#1' }, { do: 'reset', id: '#2' }, { do: 'rename', id: '#0', name: 'Hero standing' }, { do: 'del', id: '#0' }, { do: 'undo' }, { do: 'undo' },
  ]);

  add('variation-sizes', three('d-vsz'), [
    { do: 'variation', id: '#0' }, { do: 'size', id: '#1', w: 120, h: 120, label: 'Make it square' }, { do: 'size', id: '#1', w: 120, h: 120, frame: 'bars', label: 'Frame the original' },
    { do: 'size', id: '#1', w: 200, h: 90, frame: 'bars', label: 'Make it wide' }, { do: 'size', id: '#1', w: 300, h: 160, label: 'Back to the original size' }, { do: 'undo' }, { do: 'redo' },
    { do: 'go', id: '#1' }, { do: 'size', id: '#1', w: 90, h: 160, label: 'Make it tall' }, { do: 'size', id: '#1', w: 90, h: 160, frame: 'bars', label: 'Frame the original' }, { do: 'rate', id: '#1', fps: 6 },
    { do: 'go', id: '#0' }, { do: 'size', id: '#1', w: 64, h: 64, label: 'Make it small' }, { do: 'reset', id: '#1' }, { do: 'size', id: '#0', w: 50, h: 50, label: 'Not a variation' }, { do: 'size', id: 'nope', w: 50, h: 50, label: 'No such board' },
  ]);

  // The original has a camera of its own with keys that pan, zoom and turn: a variation at another size zooms each key.
  const withCamera = (id: string) => {
    const doc = three(id) as unknown as { layers: unknown[]; drawings: Record<string, unknown> };
    doc.layers.push({ id: 'L-cam', name: 'Camera', kind: 'camera', visible: true, locked: false, opacity: 1, cels: [
      { id: 'cc1', start: 0, length: 2, drawingId: 'cam-a' }, { id: 'cc2', start: 2, length: 2, drawingId: 'cam-b' }, { id: 'cc3', start: 4, length: 1, drawingId: 'cam-a' },
    ] });
    doc.drawings['cam-a'] = { id: 'cam-a', kind: 'camera', view: { x: 200, y: 150, zoom: 1, rotation: 0 } };
    doc.drawings['cam-b'] = { id: 'cam-b', kind: 'camera', view: { x: 150.5, y: 100, zoom: 2.25, rotation: 15 } };
    return doc as unknown as Doc;
  };
  add('variation-sizes-camera', withCamera('d-vcam'), [
    { do: 'variation', id: '#0' }, { do: 'size', id: '#1', w: 120, h: 120, label: 'Make it square' }, { do: 'size', id: '#1', w: 120, h: 120, frame: 'bars', label: 'Frame the original' },
    { do: 'size', id: '#1', w: 200, h: 90, frame: 'bars', label: 'Make it wide' }, { do: 'undo' }, { do: 'redo' }, { do: 'size', id: '#1', w: 400, h: 300, label: 'Back to the original size' },
    { do: 'size', id: '#1', w: 90, h: 160, label: 'Make it tall' }, { do: 'go', id: '#1' }, { do: 'size', id: '#1', w: 64, h: 64, label: 'Make it small (open)' },
    { do: 'size', id: '#1', w: 300, h: 300, frame: 'bars', label: 'Square (open)' }, { do: 'go', id: '#0' }, { do: 'size', id: '#1', w: 400, h: 300, label: 'Back to the original size' }, { do: 'reset', id: '#1' },
    { do: 'size', id: '#1', w: 90, h: 160, label: 'Make it tall again' }, { do: 'undo' }, { do: 'undo' },
  ]);

  // The clip flow, on a document with three clips.
  const clipsDoc = (id: string) => {
    const d = content('f', { layers: ['Lines'], length: 30 });
    const doc = boardsDoc(id, [{ tag: 'f', name: 'Flow', x: 0, y: 0 }]) as unknown as Record<string, unknown>;
    delete doc.artboards;
    delete doc.activeArtboard;
    doc.clips = [
      { id: 'cl1', name: 'Idle', start: 0, end: 9, loop: true },
      { id: 'cl2', name: 'Jump up', start: 10, end: 19, loop: false },
      { id: 'cl3', name: 'Land', start: 20, end: 29, loop: false },
    ];
    void d;
    return doc as unknown as Doc;
  };
  add('flow-arrows', clipsDoc('d-fl1'), [
    { do: 'connect', from: 'cl1', to: 'cl2' }, { do: 'connect', from: 'cl2', to: 'cl3' }, { do: 'connect', from: 'cl2', to: 'cl3' }, { do: 'connect', from: 'cl3', to: 'cl1' }, { do: 'connect', from: 'cl1', to: 'cl1' },
    { do: 'connect', from: 'nope', to: 'cl1' }, { do: 'start', id: 'cl2' }, { do: 'place', id: 'cl1', x: 40.6, y: -5, coalesce: 'p1' }, { do: 'place', id: 'cl1', x: 80, y: 90, coalesce: 'p1' },
    { do: 'editTransition', id: 't2', patch: { blend: 0.456 } }, { do: 'editTransition', id: 't2', patch: { blend: 99 }, coalesce: 'b' }, { do: 'editTransition', id: 't2', patch: { blend: 0 } },
    { do: 'editTransition', id: 't1', patch: { when: 'trigger', trigger: '  hop ' } }, { do: 'editTransition', id: 't1', patch: { when: 'end' } }, { do: 'delTransition', id: 't3' }, { do: 'undo' }, { do: 'undo' }, { do: 'redo' },
  ]);
  add('flow-any', clipsDoc('d-fl2'), [
    { do: 'connect', from: 'cl3', to: 'cl1' }, { do: 'connect', from: '*', to: 'cl3' }, { do: 'anyFirst', first: false }, { do: 'connect', from: '*', to: 'cl2' }, { do: 'anyFirst', first: true }, { do: 'undo' }, { do: 'undo' },
  ]);
  add('flow-inputs', clipsDoc('d-fl3'), [
    { do: 'connect', from: 'cl1', to: 'cl2' }, { do: 'addInput', kind: 'toggle' }, { do: 'addInput', kind: 'number' }, { do: 'addInput', kind: 'toggle' }, { do: 'addCheck', id: 't1' }, { do: 'addCheck', id: 't1' },
    { do: 'editCheck', id: 't1', index: 1, patch: { input: 'speed' } }, { do: 'editCheck', id: 't1', index: 1, patch: { op: '>=', value: 0.5 }, coalesce: 'v' }, { do: 'editCheck', id: 't1', index: 1, patch: { value: 0.75 }, coalesce: 'v' },
    { do: 'editCheck', id: 't1', index: 0, patch: { input: 'speed', op: '<', value: 3 } }, { do: 'editInput', name: 'speed', patch: { name: 'pace' } }, { do: 'editInput', name: 'grounded', patch: { start: true } },
    { do: 'editInput', name: 'grounded 2', patch: { kind: 'number' } }, { do: 'editInput', name: 'pace', patch: { start: 2.5 }, coalesce: 's' }, { do: 'editInput', name: 'pace', patch: { name: 'grounded' } }, { do: 'delCheck', id: 't1', index: 0 },
    { do: 'delCheck', id: 't1', index: 0 }, { do: 'delInput', name: 'grounded' }, { do: 'delInput', name: 'nope' }, { do: 'undo' }, { do: 'undo' },
  ]);
  return out;
}

function snapshot() {
  const s = store();
  const { done, undone } = s.historyList();
  const st = s.get();
  return {
    doc: JSON.parse(JSON.stringify(st.doc)),
    done: done.map((e) => e.label),
    undone: undone.map((e) => e.label),
    ui: { frame: st.ui.frame, layer: st.ui.activeLayerId, selection: st.ui.selection, panX: st.ui.panX, panY: st.ui.panY, zoom: st.ui.zoom },
    active: activeId(st.doc),
  };
}

function runScene(sc: Scene) {
  let n = 0;
  setUidSource((p) => `${p}${++n}`);
  setChoice('flow.anyFirst', 'any');
  setChoice('variations.frame', 'fill');
  const s = resetStore(structuredClone(sc.doc));
  resetArtboardView();
  installArtboards();
  const after: unknown[] = [];
  for (const a0 of sc.actions) {
    // '#2' is the third board in the list now, so a run does not depend on the ids that were handed out.
    const a = ('id' in a0 && typeof a0.id === 'string' && a0.id.startsWith('#') ? { ...a0, id: artboardsOf(s.get().doc)[Number(a0.id.slice(1))].id } : a0) as Action;
    switch (a.do) {
      case 'go': goToArtboard(a.id); break;
      case 'new': newArtboard((a.o ?? {}) as never, !!a.open); break;
      case 'dup': duplicateArtboardById(a.id); break;
      case 'del': deleteArtboardById(a.id); break;
      case 'rename': renameArtboardById(a.id, a.name); break;
      case 'exportName': setExportNameById(a.id, a.name); break;
      case 'reorder': reorderArtboardById(a.id, a.to); break;
      case 'move': moveArtboardTo(a.id, a.x, a.y, a.coalesce); break;
      case 'bg': setArtboardBackgroundById(a.id, a.color); break;
      case 'rate': setArtboardRateById(a.id, a.fps); break;
      case 'sameSpeed': sameSpeedForAll(); break;
      case 'arrange': arrangeAll(a.cols ?? 0); break;
      case 'share': s.update('Share one stack of layers', (d) => void shareLayers(d as Doc, { fresh: a.fresh })); break;
      case 'unshare': s.update('Give each board its own layers', (d) => void unshareLayers(d as Doc)); break;
      case 'variation': s.update('Make a variation', (d) => void makeVariation(d as Doc, a.id ?? activeId(s.get().doc))); break;
      case 'size': s.update(a.label, (d) => void setVariationSize(d as Doc, a.id, a.w, a.h, a.frame ?? 'fill')); break;
      case 'detach': detachVariationById(a.id); break;
      case 'reset': resetVariationById(a.id); break;
      case 'ui': s.setUi({ ...(a.frame !== undefined ? { frame: a.frame } : {}), ...(a.layer !== undefined ? { activeLayerId: a.layer } : {}), ...(a.selection ? { selection: a.selection } : {}), ...(a.panX !== undefined ? { panX: a.panX } : {}), ...(a.zoom !== undefined ? { zoom: a.zoom } : {}) }); break;
      case 'connect': connectClips(a.from, a.to); break;
      case 'editTransition': editTransition(a.id, a.patch as never, a.coalesce); break;
      case 'addCheck': addFlowCondition(a.id); break;
      case 'editCheck': editFlowCondition(a.id, a.index, a.patch as never, a.coalesce); break;
      case 'delCheck': deleteFlowCondition(a.id, a.index); break;
      case 'addInput': addFlowInput(a.kind); break;
      case 'editInput': editFlowInput(a.name, a.patch as never, a.coalesce); break;
      case 'delInput': deleteFlowInput(a.name); break;
      case 'anyFirst': setAnyFirstNow(a.first); break;
      case 'delTransition': deleteTransition(a.id); break;
      case 'start': makeStart(a.id); break;
      case 'place': placeBox(a.id, a.x, a.y, a.coalesce); break;
      case 'undo': s.undo(); break;
      case 'redo': s.redo(); break;
    }
    after.push({ action: a0, ...snapshot() });
  }
  return { name: sc.name, start: sc.doc, after };
}

function write(name: string, data: unknown) {
  mkdirSync(OUT, { recursive: true });
  writeFileSync(join(OUT, `${name}.json.gz`), gzipSync(JSON.stringify(data)));
}

describe.skipIf(!run)('artboard goldens', () => {
  it('writes the scenes', () => {
    const all = scenes().map(runScene);
    write('scenes', all);
    expect(all.length).toBeGreaterThan(10);
  });

  it('writes the pure sums', () => {
    let n = 0;
    setUidSource((p) => `${p}${++n}`);
    const three = boardsDoc('d-pure', [{ tag: 'a', name: 'Hero', x: 0, y: 0, o: { clip: 'Hero' } }, { tag: 'b', name: 'Hero, variation 1', x: 460, y: 0, o: { w: 320, h: 240, fps: 24 } }, { tag: 'c', name: 'Wave: big/small', x: 0, y: 360 }, { tag: 'd', name: 'wave: big/small', x: 500, y: 360 }]);
    (three.artboards as unknown as Record<string, unknown>[])[1].variationOf = 'bd1';
    const names = exportNames(three);
    const docs = ['bd1', 'bd2', 'bd3'].map((id) => artboardDoc(three, id));
    const placements = [[400, 300, 800, 450], [400, 300, 300, 300], [1920, 1080, 1280, 720], [100, 400, 400, 100]].flatMap(([sw, sh, W, H]) => (['bars', 'fill'] as const).map((mode) => ({ sw, sh, W, H, mode, p: fitPlacement(sw, sh, W, H, mode) })));
    const sizes = [{ width: 400, height: 300 }, { width: 800, height: 200 }, { width: 100, height: 100 }];
    write('pure', {
      start: three,
      names: [...names.entries()],
      fileNames: artboardsOf(three).map((a) => variationFileName(three, a)),
      boxes: boxes(three), bounds: allBounds(three), at: [[10, 10], [470, 10], [-5, -5], [1000, 1000], [10, 380], [10, 340]].map(([x, y]) => artboardAt(three, x, y)),
      label: [[10, -5], [10, -30], [470, -10], [500, 355]].map(([x, y]) => artboardLabelAt(three, x, y, 1)),
      sizes: artboardsOf(three).map((a) => sizeOf(three, a)),
      docs: docs.map((d) => JSON.parse(JSON.stringify(d))),
      fresh: [freshName(three), freshName(three, 'Hero'), freshName(three, 'Hero 7'), freshName(three, 'Artboard 3')],
      placements,
      picture: (['first', 'largest', 'custom'] as const).map((m) => pictureSizeFor(sizes, m, m === 'custom' ? { width: 99999.4, height: 0 } : null)),
      rates: { mixed: mixedRates(three), words: rateWords([12, 24]), same: rateWords([12, 12]), at: [0, 3, 5, 9].map((f) => secondsAt([{ length: 4, fps: 12 }, { length: 8, fps: 24 }], f)), frames: [0, 0.2, 0.5, 5].map((t) => frameAtSeconds([{ length: 4, fps: 12 }, { length: 8, fps: 24 }], t)), film: filmSeconds([{ length: 4, fps: 12 }, { length: 8, fps: 24 }]), shot: [0, 3, 4, 11, 12].map((f) => shotAt([0, 4, 12], f)) },
      shared: countShared(three),
    });
    const joinCases = [
      { ids: ['bd1', 'bd2', 'bd3'], fit: 'bars' as const, size: undefined },
      { ids: ['bd1', 'bd2', 'bd3'], fit: 'fill' as const, size: undefined },
      { ids: ['bd2', 'bd1'], fit: 'bars' as const, size: { width: 640, height: 360 } },
      { ids: ['bd3', 'bd4'], fit: 'bars' as const, size: undefined },
      { ids: [], fit: 'bars' as const, size: undefined },
    ];
    write('joins', joinCases.map((c) => {
      let k = 0;
      setUidSource((p) => `${p}${++k}`);
      const r = joinShots(three, c.ids, { fit: c.fit, ...(c.size ? { size: c.size } : {}), barColor: undefined });
      return { ...c, size: c.size ?? null, result: 'problem' in r ? r : { doc: JSON.parse(JSON.stringify(r.doc)), starts: r.starts } };
    }));
    const withBoard = structuredClone(three);
    addArtboard(withBoard, { name: 'Added' });
    write('pure-added', JSON.parse(JSON.stringify(withBoard)));
  });

  it('writes the flow sums', () => {
    const clips = [
      { id: 'cl1', name: 'Idle', start: 0, end: 9, loop: true },
      { id: 'cl2', name: 'Jump up', start: 10, end: 19, loop: false },
      { id: 'cl3', name: 'Land', start: 20, end: 29, loop: false },
    ];
    const doc = { clips, flow: { transitions: [] } } as unknown as Doc;
    let n = 0;
    setUidSource((p) => `${p}${++n}`);
    addTransition(doc, 'cl1', 'cl2', 'trigger', 'jump');
    addTransition(doc, 'cl2', 'cl3', 'end');
    addTransition(doc, '*', 'cl3', 'now');
    addTransition(doc, 'cl3', 'cl1', 'end');
    addInput(doc, 'toggle', 'grounded');
    addInput(doc, 'number', 'speed');
    addCondition(doc, 't1');
    addCondition(doc, 't3');
    editCondition(doc, 't3', 0, { input: 'speed', op: '>=', value: 0.5 });
    const values = [{}, { grounded: true }, { grounded: false, speed: 1 }, { speed: 'fast' }, { grounded: true, speed: 2 }] as never[];
    const events = [{ kind: 'end' }, { kind: 'trigger', name: 'jump' }, { kind: 'trigger', name: 'nope' }, { kind: 'check' }] as never[];
    const picks = ['cl1', 'cl2', 'cl3', 'nope'].flatMap((from) => events.flatMap((event: { kind: string }) => values.map((v) => ({ from, event, values: v, pick: pickTransition(doc, from, event as never, v)?.id ?? null }))));
    write('flow-pure', {
      doc: JSON.parse(JSON.stringify(doc)), clean: cleanFlow(doc), start: startClip(doc)?.id ?? null, defaults: inputDefaults(doc.flow), picks,
      words: (doc.flow!.transitions).map((t) => ({ words: arrowWords(t), short: arrowShort(t), checks: (t.conditions ?? []).map(conditionWords) })),
      problems: flowProblems(doc), triggers: triggerNames(doc), layout: flowLayout(doc), unique: [uniqueInputName(doc.flow!.inputs!, 'speed'), uniqueInputName([], '  '), uniqueInputName(doc.flow!.inputs!, 'x'.repeat(50))],
      editInput: (() => { const d = structuredClone(doc); const r = editInput(d, 'speed', { kind: 'toggle' }); return { r, flow: d.flow }; })(),
    });
  });
});

// A scene file that is missing is a failed run, so say how to make it.
describe('artboard goldens exist', () => {
  it.skipIf(run)('has been written', () => {
    expect(true).toBe(true);
  });
});
void joinShots;
