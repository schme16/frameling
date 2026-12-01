// @vitest-environment jsdom
/**
 * Reference runs for the native placing commands (native/crates/fl-app, app/edit): today's Align, Space out, Position and size
 * boxes and Repeat commands run on small documents, with the document after every action beside what Undo holds, so the native
 * app can be held to the very same steps.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/editops-scenes.gen.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, expect, it } from 'vitest';
import type { Doc } from '../../src/core/format';
import { setUidSource } from '../../src/core/doc';
import { setChoice } from '../../src/core/choices';
import { resetStore, store } from '../../src/core/store';
import { clearToasts, toasts } from '../../src/ui/toast';
import { setCut } from '../../src/tools/merge-mode';
import { clearParts } from '../../src/select/scope';
import { alignSelection, spreadSelection } from '../../src/select/align-ops';
import { moveBoxTo, sizeBoxTo, slantBoxBy, turnBoxBy } from '../../src/select/numbers';
import { changeShapes } from '../../src/select/numbers-ops';
import { changeRepeat, repeatAsGrid, repeatAsMirror, repeatAsRing, takeRepeatOff, turnIntoShapes } from '../../src/repeat/ops';
import { startingRepeat } from '../../src/repeat/ops';
import { dragRepeat } from '../../src/geometry/repeat';
import { applyEdge } from '../../src/select/edge';

const OUT = join(__dirname, '../../native/goldens/edit2');
const run = process.env.NATIVE_GOLDENS === '1';

const box = (id: string, x: number, y: number, w: number, h: number, extra: Record<string, unknown> = {}) => ({
  id,
  type: 'path',
  paths: [{ closed: true, points: [{ x, y }, { x: x + w, y }, { x: x + w, y: y + h }, { x, y: y + h }] }],
  fill: '#ff0000',
  stroke: null,
  opacity: 1,
  ...extra,
});

function mkDoc(id: string, shapes: unknown[], extra: Record<string, unknown> = {}): Doc {
  return {
    format: 'frameling', version: 5, lineage: true, id, name: 'Placing', width: 400, height: 300, fps: 12, length: 24, background: '#ffffff',
    layers: [{ id: 'L1', name: 'Layer 1', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [{ id: 'c1', start: 0, length: 24, drawingId: 'fx1' }], ...extra }],
    drawings: { fx1: { id: 'fx1', kind: 'vector', shapes } },
    clips: [], markers: [], swatches: [],
  } as unknown as Doc;
}

type Action =
  | { do: 'select'; ids: string[] }
  | { do: 'align'; kind: string; to: 'selection' | 'page' }
  | { do: 'spread'; axis: 'across' | 'down'; gap: number | null }
  | { do: 'number'; what: 'move' | 'size' | 'turn' | 'slant'; x?: number | null; y?: number | null; w?: number | null; h?: number | null; keep?: boolean; deg?: number }
  | { do: 'repeat'; kind: 'grid' | 'ring' | 'mirror'; upright?: boolean }
  | { do: 'repeatEdit'; edit: string; value?: number; x?: number; y?: number }
  | { do: 'repeatOff' }
  | { do: 'expand' }
  | { do: 'edge'; way: 'grow' | 'shrink' | 'feather'; px: number }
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
  const three = () => [box('a', 10, 20, 40, 30), box('b', 120, 80, 25, 60), box('c', 300, 10, 50, 20)];
  const all: Action = { do: 'select', ids: ['a', 'b', 'c'] };
  for (const kind of ['left', 'centre', 'right', 'top', 'middle', 'bottom']) {
    add(`align-${kind}`, mkDoc(`d-al-${kind}`, three()), [all, { do: 'align', kind, to: 'selection' }, { do: 'align', kind, to: 'selection' }, { do: 'undo' }, { do: 'align', kind, to: 'page' }, { do: 'undo' }, { do: 'redo' }]);
  }
  add('align-one-to-page', mkDoc('d-al-one', three()), [{ do: 'select', ids: ['b'] }, { do: 'align', kind: 'centre', to: 'selection' }, { do: 'align', kind: 'bottom', to: 'selection' }]);
  add('align-nothing', mkDoc('d-al-none', three()), [{ do: 'select', ids: [] }, { do: 'align', kind: 'left', to: 'page' }]);
  add('spread-across', mkDoc('d-sp-a', [...three(), box('d', 200, 150, 30, 30)]), [{ do: 'select', ids: ['a', 'b', 'c', 'd'] }, { do: 'spread', axis: 'across', gap: null }, { do: 'spread', axis: 'across', gap: null }, { do: 'undo' }, { do: 'spread', axis: 'across', gap: 10 }]);
  add('spread-down', mkDoc('d-sp-d', three()), [all, { do: 'spread', axis: 'down', gap: null }, { do: 'spread', axis: 'down', gap: -4 }]);
  add('spread-two', mkDoc('d-sp-2', three()), [{ do: 'select', ids: ['a', 'b'] }, { do: 'spread', axis: 'across', gap: null }]);
  add('numbers', mkDoc('d-num', three()), [
    all,
    { do: 'number', what: 'move', x: 50, y: null },
    { do: 'number', what: 'move', x: null, y: 40 },
    { do: 'number', what: 'size', w: 200, h: null, keep: true },
    { do: 'number', what: 'size', w: null, h: 90, keep: false },
    { do: 'number', what: 'turn', deg: 30 },
    { do: 'number', what: 'slant', deg: 15 },
    { do: 'number', what: 'move', x: 50, y: null },
    { do: 'undo' },
    { do: 'undo' },
  ]);
  add('numbers-one', mkDoc('d-num1', three()), [{ do: 'select', ids: ['b'] }, { do: 'number', what: 'size', w: 50, h: null, keep: true }, { do: 'number', what: 'turn', deg: 360 }, { do: 'number', what: 'size', w: 50, h: null, keep: true }]);
  add('repeat-grid', mkDoc('d-rg', three()), [{ do: 'select', ids: ['a'] }, { do: 'repeat', kind: 'grid' }, { do: 'repeatEdit', edit: 'cols', value: 4 }, { do: 'repeatEdit', edit: 'rows', value: 2 }, { do: 'repeatEdit', edit: 'dx', value: 70 }, { do: 'repeatEdit', edit: 'edge' }, { do: 'undo' }, { do: 'repeatOff' }, { do: 'undo' }]);
  add('repeat-grid-several', mkDoc('d-rgs', three()), [{ do: 'select', ids: ['a', 'b'] }, { do: 'repeat', kind: 'grid' }, { do: 'expand' }]);
  add('repeat-ring', mkDoc('d-rr', three()), [{ do: 'select', ids: ['c'] }, { do: 'repeat', kind: 'ring', upright: false }, { do: 'repeatEdit', edit: 'count', value: 6 }, { do: 'repeatEdit', edit: 'sweep', value: 180 }, { do: 'repeatEdit', edit: 'turn', value: 0 }, { do: 'repeatEdit', edit: 'centre', x: 10, y: 20 }, { do: 'repeatEdit', edit: 'sweep', value: 360 }, { do: 'expand' }]);
  add('repeat-ring-upright', mkDoc('d-rru', three()), [{ do: 'select', ids: ['c'] }, { do: 'repeat', kind: 'ring', upright: true }]);
  add('repeat-mirror', mkDoc('d-rm', three()), [{ do: 'select', ids: ['b'] }, { do: 'repeat', kind: 'mirror' }, { do: 'repeatEdit', edit: 'angle', value: 45 }, { do: 'repeatEdit', edit: 'point', value: 1 }, { do: 'repeatEdit', edit: 'point', value: 0 }, { do: 'repeatEdit', edit: 'angle', value: 180 }, { do: 'repeatEdit', edit: 'switch-grid' }, { do: 'repeatEdit', edit: 'switch-ring' }]);
  add('edge-grow-shrink', mkDoc('d-edge', three()), [{ do: 'select', ids: ['a', 'b'] }, { do: 'edge', way: 'grow', px: 6 }, { do: 'edge', way: 'shrink', px: 3 }, { do: 'undo' }, { do: 'edge', way: 'shrink', px: 90 }, { do: 'edge', way: 'grow', px: 0.2 }]);
  add('edge-feather', mkDoc('d-edgef', three()), [{ do: 'select', ids: ['c'] }, { do: 'edge', way: 'feather', px: 5 }, { do: 'edge', way: 'feather', px: 80 }, { do: 'undo' }, { do: 'select', ids: [] }, { do: 'edge', way: 'grow', px: 4 }]);
  add('repeat-none', mkDoc('d-rn', three()), [{ do: 'select', ids: [] }, { do: 'repeat', kind: 'grid' }, { do: 'repeatOff' }, { do: 'expand' }]);
  return out;
}

function snapshot() {
  const s = store();
  const { done, undone } = s.historyList();
  const st = s.get();
  return { doc: JSON.parse(JSON.stringify(st.doc)), done: done.map((e) => e.label), undone: undone.map((e) => e.label), selection: st.ui.selection, says: toasts.get().map((t) => t.message) };
}

function runScene(sc: Scene) {
  let n = 0;
  setUidSource((p) => `${p}${++n}`);
  setCut(null);
  clearParts();
  setChoice('repeat.ringTurn', undefined);
  const s = resetStore(structuredClone(sc.doc));
  s.setUi({ activeLayerId: 'L1' });
  const after: unknown[] = [];
  try {
    for (const a of sc.actions) {
      clearToasts();
      switch (a.do) {
        case 'select':
          s.setUi({ selection: a.ids });
          break;
        case 'align':
          alignSelection(a.kind as never, a.to);
          break;
        case 'spread':
          spreadSelection(a.axis, a.gap);
          break;
        case 'number':
          if (a.what === 'move') changeShapes('Move', a.x != null ? 'x' : 'y', (b) => moveBoxTo(b, a.x ?? null, a.y ?? null));
          else if (a.what === 'size') changeShapes('Resize', a.w != null ? 'w' : 'h', (b) => sizeBoxTo(b, a.w ?? null, a.h ?? null, !!a.keep));
          else if (a.what === 'turn') changeShapes('Turn', 'turn', (b) => turnBoxBy(b, a.deg!));
          else changeShapes('Slant', 'slant', (b) => slantBoxBy(b, a.deg!));
          break;
        case 'repeat':
          if (a.kind === 'grid') repeatAsGrid();
          else if (a.kind === 'mirror') repeatAsMirror();
          else {
            setChoice('repeat.ringTurn', a.upright ? 'upright' : 'follow');
            repeatAsRing();
          }
          break;
        case 'repeatEdit': {
          const e = a.edit;
          if (e === 'cols') changeRepeat('Repeat: across', (r) => ({ ...r, cols: Math.round(a.value!) }) as never, 'repeat-cols');
          else if (e === 'rows') changeRepeat('Repeat: down', (r) => ({ ...r, rows: Math.round(a.value!) }) as never, 'repeat-rows');
          else if (e === 'dx') changeRepeat('Repeat: step across', (r) => ({ ...r, dx: a.value! }) as never, 'repeat-dx');
          else if (e === 'edge') changeRepeat('Repeat: edge to edge', (g) => (g.kind === 'grid' ? { ...g, dx: Math.round(40), dy: Math.round(30) } : g));
          else if (e === 'count') changeRepeat('Repeat: how many', (r) => ({ ...r, count: Math.round(a.value!) }) as never, 'repeat-count');
          else if (e === 'sweep') changeRepeat('Repeat: how far round', (r) => { const { sweep: _o, ...rest } = r as never as Record<string, unknown>; return (a.value === 360 ? rest : { ...rest, sweep: a.value }) as never; }, 'repeat-sweep');
          else if (e === 'turn') changeRepeat('Repeat: turn with the ring', (r) => { const { turn: _o, ...rest } = r as never as Record<string, unknown>; return (a.value ? rest : { ...rest, turn: false }) as never; }, 'repeat-turn');
          else if (e === 'centre') changeRepeat('Repeat: centre', (g) => (g.kind === 'ring' ? { ...g, cx: a.x!, cy: a.y! } : g));
          else if (e === 'angle') changeRepeat('Repeat: mirror angle', (r) => { const ang = ((a.value! % 180) + 180) % 180; const { angle: _o, ...rest } = r as never as Record<string, unknown>; return (ang === 90 ? rest : { ...rest, angle: ang }) as never; }, 'repeat-mirror-angle');
          else if (e === 'point') changeRepeat('Repeat: line or point', (r) => { const { point: _p, ...rest } = r as never as Record<string, unknown>; return (a.value ? { ...rest, point: true } : rest) as never; }, 'repeat-mirror');
          else if (e.startsWith('switch-')) {
            const kind = e.slice(7) as 'grid' | 'ring';
            changeRepeat('Repeat: change how', (r) => (r.kind === kind ? r : startingRepeat(kind, { x: 120, y: 80, w: 25, h: 60 }, 'follow')));
          }
          break;
        }
        case 'repeatOff':
          takeRepeatOff();
          break;
        case 'expand':
          turnIntoShapes();
          break;
        case 'edge':
          applyEdge(a.way, a.px);
          break;
        case 'undo':
          s.undo();
          break;
        case 'redo':
          s.redo();
          break;
      }
      after.push(snapshot());
    }
  } finally {
    setUidSource(null);
    setChoice('repeat.ringTurn', undefined);
  }
  return { name: sc.name, doc: sc.doc, actions: sc.actions, after };
}

describe('native placing goldens', () => {
  it.skipIf(!run)('writes the placing reference runs', () => {
    void dragRepeat;
    mkdirSync(OUT, { recursive: true });
    const all = scenes().map(runScene);
    writeFileSync(join(OUT, 'scenes.json.gz'), gzipSync(Buffer.from(JSON.stringify({ scenes: all })), { level: 9 }));
    const by = (n: string) => all.find((s) => s.name === n)!;
    const last = (n: string) => by(n).after[by(n).after.length - 1] as { doc: Doc; done: string[] };
    expect(last('align-left').done.length).toBeGreaterThan(0);
    const shapes = (n: string) => ((last(n).doc.drawings as Record<string, { shapes: unknown[] }>).fx1.shapes);
    expect(shapes('repeat-ring').length).toBeGreaterThan(3);
  });
});
