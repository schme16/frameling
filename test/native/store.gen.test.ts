/**
 * Reference runs for the native (Rust) store: scripts of edits, Undo, Redo, groups and joins run through today's
 * store, with what it holds after every action written beside them, so native/crates/fl-doc can be held to the very
 * same steps (labels, merges, what Undo takes back, what stays selected).
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/store):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/store.gen.test.ts
 */
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, it, vi } from 'vitest';
import type { Doc } from '../../src/core/format';
import { Store, setHistorySteps, type GroupMark } from '../../src/core/store';

const OUT = join(__dirname, '../../native/goldens/store');
const run = process.env.NATIVE_GOLDENS === '1';

type Path = (string | number)[];
/** A change in data, so both sides can run it: set (or add) a value, delete a key, push onto a list, splice a list. */
export type Edit = { set: Path; value: unknown } | { del: Path } | { push: Path; value: unknown } | { splice: Path; at: number; remove: number; insert?: unknown[] };
export type Action =
  | { do: 'update'; label: string; edits: Edit[]; coalesce?: string; view?: boolean }
  | { do: 'quiet'; edits: Edit[] }
  | { do: 'undo' }
  | { do: 'redo' }
  | { do: 'jump'; to: { done: number } | { undone: number } | 'start' }
  | { do: 'startGroup' }
  | { do: 'endGroup'; label: string }
  | { do: 'abortGroup' }
  | { do: 'joinNext'; undoUi?: { activeLayerId?: string | null; frame?: number } }
  | { do: 'endJoin' }
  | { do: 'setUi'; frame?: number; selection?: string[]; activeLayerId?: string | null }
  | { do: 'historySteps'; n: number }
  | { do: 'wait'; ms: number };

function walk(d: any, path: Path): any {
  for (const k of path) d = d?.[k];
  return d;
}

function applyEdit(draft: any, e: Edit): void {
  if ('set' in e) {
    const parent = walk(draft, e.set.slice(0, -1));
    if (parent) parent[e.set[e.set.length - 1]] = structuredClone(e.value);
  } else if ('del' in e) {
    const parent = walk(draft, e.del.slice(0, -1));
    if (parent) delete parent[e.del[e.del.length - 1]];
  } else if ('push' in e) {
    walk(draft, e.push)?.push(structuredClone(e.value));
  } else {
    walk(draft, e.splice)?.splice(e.at, e.remove, ...structuredClone(e.insert ?? []));
  }
}

const shape = (id: string, origin?: string, x = 0) => ({ id, type: 'stroke', points: [{ x, y: 0, p: 0.5 }, { x: x + 10, y: 5, p: 0.5 }], color: '#1d1b26', size: 4, ...(origin ? { origin } : {}) });

/** A small animated drawing: two layers, three keys, shapes with lineage, so the selection has something to follow. */
export function startDoc(lineage = true): Doc {
  return {
    format: 'frameling',
    version: 5,
    ...(lineage ? { lineage: true } : {}),
    id: 'd1',
    name: 'Store run',
    width: 320,
    height: 240,
    fps: 12,
    length: 12,
    background: '#ffffff',
    layers: [
      { id: 'L1', name: 'Layer 1', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [{ start: 0, length: 4, drawingId: 'v1' }, { start: 4, length: 4, drawingId: 'v2' }, { start: 8, length: 4, drawingId: 'v4' }] },
      { id: 'L2', name: 'Layer 2', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [{ start: 0, length: 12, drawingId: 'v3' }] },
    ],
    drawings: {
      v1: { id: 'v1', kind: 'vector', shapes: [shape('a'), shape('b', undefined, 20)] },
      v2: { id: 'v2', kind: 'vector', shapes: lineage ? [shape('a2', 'a'), shape('b2', 'b', 20)] : [shape('a2'), shape('b2', undefined, 20)] },
      v4: { id: 'v4', kind: 'vector', shapes: lineage ? [shape('b3', 'b', 20)] : [shape('a3'), shape('b3', undefined, 20)] },
      v3: { id: 'v3', kind: 'vector', shapes: [shape('c', undefined, 40)] },
    },
    clips: [],
    markers: [],
    swatches: [{ id: 's1', name: 'Ink', color: '#1d1b26' }],
  } as unknown as Doc;
}

/** What the store holds, as plain JSON. Step ids are numbered in the order they first show up, as the absolute ones differ by run. */
function snapshot(s: Store, ids: Map<number, number>) {
  const rel = (id: number | null) => {
    if (id === null) return null;
    if (!ids.has(id)) ids.set(id, ids.size + 1);
    return ids.get(id)!;
  };
  const { done, undone } = s.historyList();
  const st = s.get();
  return {
    doc: JSON.parse(JSON.stringify(st.doc)),
    done: done.map((e) => ({ id: rel(e.id), label: e.label, at: e.at })),
    undone: undone.map((e) => ({ id: rel(e.id), label: e.label, at: e.at })),
    canUndo: s.canUndo(),
    canRedo: s.canRedo(),
    undoLabel: s.undoLabel(),
    redoLabel: s.redoLabel(),
    dirty: st.ui.dirty,
    frame: st.ui.frame,
    activeLayerId: st.ui.activeLayerId,
    selection: st.ui.selection,
  };
}

/** Runs a script on a fresh store and records the state after each action. */
export function runScript(start: Doc, actions: Action[], steps = 300) {
  let now = 1_000_000;
  const spy = vi.spyOn(Date, 'now').mockImplementation(() => now);
  setHistorySteps(steps);
  const s = new Store(structuredClone(start));
  const ids = new Map<number, number>();
  const marks: GroupMark[] = [];
  const after: unknown[] = [];
  let last = JSON.stringify(start);
  try {
    for (const a of actions) {
      let result: unknown = null;
      switch (a.do) {
        case 'update':
          s.update(a.label, (d) => a.edits.forEach((e) => applyEdit(d, e)), { coalesce: a.coalesce, view: a.view });
          break;
        case 'quiet':
          result = s.updateQuiet((d) => a.edits.forEach((e) => applyEdit(d, e)));
          break;
        case 'undo':
          s.undo();
          break;
        case 'redo':
          s.redo();
          break;
        case 'jump': {
          const { done, undone } = s.historyList();
          const id = a.to === 'start' ? null : 'done' in a.to ? (done[a.to.done]?.id ?? -1) : (undone[a.to.undone]?.id ?? -1);
          result = s.jumpToStep(id);
          break;
        }
        case 'startGroup':
          marks.push(s.startGroup());
          break;
        case 'endGroup':
          result = s.endGroup(marks.pop()!, a.label);
          break;
        case 'abortGroup':
          result = s.abortGroup(marks.pop()!);
          break;
        case 'joinNext':
          s.joinNext(a.undoUi);
          break;
        case 'endJoin':
          result = s.endJoin();
          break;
        case 'setUi': {
          const p: Record<string, unknown> = {};
          if (a.frame !== undefined) p.frame = a.frame;
          if (a.selection !== undefined) p.selection = a.selection;
          if (a.activeLayerId !== undefined) p.activeLayerId = a.activeLayerId;
          s.setUi(p);
          break;
        }
        case 'historySteps':
          // setHistorySteps trims the app's store; this one is its own.
          setHistorySteps(a.n);
          s.trimHistory();
          break;
        case 'wait':
          now += a.ms;
          break;
      }
      now += 10;
      // The document only when it changed, to keep the files small (null: as after the action before).
      const snap = snapshot(s, ids);
      const text = JSON.stringify(snap.doc);
      after.push({ result, ...snap, doc: text === last ? null : snap.doc });
      last = text;
    }
  } finally {
    spy.mockRestore();
    setHistorySteps(300);
  }
  return after;
}

const L = (i: number) => ['layers', i];
const sh = (v: string) => ['drawings', v, 'shapes'];
const rename = (i: number, name: string): Action => ({ do: 'update', label: 'Rename layer', edits: [{ set: [...L(i), 'name'], value: name }] });
const nudge = (v: string, i: number, x: number): Action => ({ do: 'update', label: 'Move', coalesce: `nudge:${v}`, edits: [{ set: [...sh(v), i, 'points', 0, 'x'], value: x }] });

/** Hand-made scripts, one per behaviour. */
export const SCRIPTS: Record<string, { actions: Action[]; lineage?: boolean; steps?: number }> = {
  'edit-undo-redo': { actions: [rename(0, 'Ink'), rename(1, 'Colour'), { do: 'undo' }, { do: 'undo' }, { do: 'undo' }, { do: 'redo' }, rename(0, 'Again'), { do: 'redo' }] },
  'nothing-changed': { actions: [rename(0, 'Layer 1'), { do: 'update', label: 'Same', edits: [{ set: ['fps'], value: 12 }] }] },
  'coalesce-window': { actions: [nudge('v1', 0, 1), nudge('v1', 0, 2), { do: 'wait', ms: 1100 }, nudge('v1', 0, 3), { do: 'wait', ms: 1300 }, nudge('v1', 0, 4), nudge('v2', 0, 5), nudge('v1', 0, 6), { do: 'undo' }, { do: 'undo' }, { do: 'redo' }, nudge('v1', 0, 7)] },
  'coalesce-after-redo': { actions: [nudge('v1', 1, 1), { do: 'undo' }, { do: 'redo' }, nudge('v1', 1, 2), { do: 'undo' }] },
  'view-steps': {
    actions: [
      rename(0, 'A'),
      { do: 'update', label: 'Look at board', view: true, edits: [{ set: ['name'], value: 'Looking' }] },
      { do: 'update', label: 'Look again', view: true, edits: [{ set: ['name'], value: 'Looking 2' }] },
      { do: 'undo' },
      { do: 'redo' },
      { do: 'update', label: 'Look back', view: true, edits: [{ set: ['name'], value: 'Back' }] },
      rename(1, 'B'),
      { do: 'undo' },
      { do: 'undo' },
      { do: 'undo' },
    ],
  },
  'view-only': { actions: [{ do: 'update', label: 'Look', view: true, edits: [{ set: ['name'], value: 'X' }] }, { do: 'undo' }] },
  'groups-fold': {
    actions: [
      nudge('v1', 0, 9),
      { do: 'startGroup' },
      nudge('v1', 0, 10),
      rename(0, 'In group'),
      { do: 'update', label: 'Add shape', edits: [{ push: sh('v1'), value: shape('n1', undefined, 60) }] },
      { do: 'endGroup', label: 'Run script' },
      { do: 'undo' },
      { do: 'redo' },
      { do: 'startGroup' },
      { do: 'endGroup', label: 'Empty' },
    ],
  },
  'groups-abort': {
    actions: [rename(0, 'One'), rename(1, 'Two'), { do: 'undo' }, { do: 'startGroup' }, rename(0, 'Three'), { do: 'update', label: 'Add shape', edits: [{ push: sh('v3'), value: shape('n2') }] }, { do: 'abortGroup' }, { do: 'redo' }],
  },
  'groups-abort-empty': { actions: [rename(0, 'One'), { do: 'undo' }, { do: 'startGroup' }, { do: 'abortGroup' }, { do: 'redo' }] },
  'join-stroke': {
    actions: [
      { do: 'update', label: 'New layer', edits: [{ push: ['layers'], value: { id: 'L3', name: 'Layer 3', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [] } }] },
      { do: 'setUi', activeLayerId: 'L3' },
      { do: 'joinNext', undoUi: { activeLayerId: 'L1' } },
      { do: 'update', label: 'Draw stroke', edits: [{ push: ['layers', 2, 'cels'], value: { start: 0, length: 12, drawingId: 'v1' } }] },
      { do: 'endJoin' },
      { do: 'undo' },
      { do: 'redo' },
    ],
  },
  'join-nothing-drawn': {
    actions: [
      rename(0, 'Before'),
      { do: 'update', label: 'New layer', edits: [{ push: ['layers'], value: { id: 'L3', name: 'Layer 3', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [] } }] },
      { do: 'setUi', activeLayerId: 'L3' },
      { do: 'joinNext', undoUi: { activeLayerId: 'L2' } },
      { do: 'endJoin' },
      { do: 'undo' },
    ],
  },
  'join-late': {
    actions: [
      { do: 'update', label: 'New layer', edits: [{ set: ['layers', 0, 'opacity'], value: 0.5 }] },
      { do: 'joinNext' },
      { do: 'wait', ms: 121_000 },
      { do: 'update', label: 'Draw stroke', edits: [{ set: ['layers', 0, 'opacity'], value: 0.25 }] },
      { do: 'undo' },
    ],
  },
  'jump': {
    actions: [rename(0, 'a'), rename(0, 'b'), rename(0, 'c'), rename(0, 'd'), { do: 'jump', to: { done: 1 } }, { do: 'jump', to: { undone: 1 } }, { do: 'jump', to: 'start' }, { do: 'jump', to: { undone: 3 } }, { do: 'jump', to: { done: 3 } }, { do: 'jump', to: { undone: 9 } }],
  },
  'trim-steps': { steps: 20, actions: [...Array.from({ length: 26 }, (_, i) => rename(i % 2, `n${i}`)), { do: 'historySteps', n: 5 }, { do: 'undo' }, { do: 'historySteps', n: 40 }, ...Array.from({ length: 4 }, (_, i) => rename(0, `m${i}`))] },
  'quiet-change': { actions: [rename(0, 'Mine'), { do: 'quiet', edits: [{ set: ['notes'], value: [{ id: 'n1', text: 'hi' }] }] }, { do: 'undo' }, { do: 'redo' }] },
  'selection-follows': {
    actions: [
      { do: 'setUi', activeLayerId: 'L1', selection: ['a', 'b'] },
      { do: 'setUi', frame: 5 },
      { do: 'setUi', frame: 9 },
      { do: 'setUi', frame: 2 },
      { do: 'setUi', frame: 6, selection: ['b2'] },
      { do: 'setUi', frame: 1 },
      { do: 'setUi', frame: 3 },
    ],
  },
  'selection-legacy': {
    lineage: false,
    actions: [{ do: 'setUi', activeLayerId: 'L1', selection: ['b'] }, { do: 'setUi', frame: 5 }, { do: 'setUi', frame: 9 }, { do: 'setUi', frame: 0, selection: ['a', 'b'] }, { do: 'setUi', frame: 10 }],
  },
  'selection-after-undo': {
    actions: [
      { do: 'update', label: 'Add shape', edits: [{ push: sh('v1'), value: shape('n3', undefined, 80) }] },
      { do: 'setUi', activeLayerId: 'L1', selection: ['a', 'n3', 'c'] },
      { do: 'undo' },
      { do: 'redo' },
      { do: 'update', label: 'Delete', edits: [{ splice: sh('v1'), at: 0, remove: 1 }] },
      { do: 'undo' },
    ],
  },
  'lists-and-keys': {
    actions: [
      { do: 'update', label: 'Reorder', edits: [{ splice: ['layers'], at: 0, remove: 1 }, { push: ['layers'], value: { id: 'L9', name: 'Moved', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [] } }] },
      { do: 'update', label: 'Tidy', edits: [{ del: ['markers'] }, { set: ['dpi'], value: 300 }, { splice: sh('v1'), at: 1, remove: 0, insert: [shape('n4'), shape('n5')] }] },
      { do: 'update', label: 'Points', edits: [{ set: [...sh('v1'), 0, 'points'], value: [{ x: 1, y: 2, p: 0.3 }, { x: 4, y: 5, p: 0.6 }, { x: 7, y: 8, p: 0.9 }] }] },
      { do: 'update', label: 'New drawing', edits: [{ set: ['drawings', 'v9'], value: { id: 'v9', kind: 'vector', shapes: [] } }] },
      { do: 'undo' },
      { do: 'undo' },
      { do: 'undo' },
      { do: 'undo' },
      { do: 'redo' },
      { do: 'redo' },
      { do: 'redo' },
      { do: 'redo' },
    ],
  },
};

/** A seeded stand-in for Math.random. */
function seeded(seed: number): () => number {
  let s = seed >>> 0;
  return () => {
    s = (s + 0x6d2b79f5) >>> 0;
    let t = s;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** Random scripts: edits of every kind mixed with Undo, Redo, waits around the merge window, groups and joins. */
function randomScript(seed: number): Action[] {
  const r = seeded(seed);
  const pick = <T,>(xs: T[]): T => xs[Math.floor(r() * xs.length)];
  const out: Action[] = [];
  let groups = 0;
  let n = 0;
  for (let i = 0; i < 40; i++) {
    const k = r();
    const v = pick(['v1', 'v2', 'v3']);
    if (k < 0.25) out.push(nudge(v, 0, Math.round(r() * 100)));
    else if (k < 0.35) out.push(rename(Math.floor(r() * 2), `r${i}`));
    else if (k < 0.45) out.push({ do: 'update', label: 'Add shape', edits: [{ push: sh(v), value: shape(`x${n++}`, undefined, i) }] });
    else if (k < 0.5) out.push({ do: 'update', label: 'Delete', edits: [{ splice: sh(v), at: 0, remove: 1 }] });
    else if (k < 0.55) out.push({ do: 'update', label: 'Look', view: true, edits: [{ set: ['name'], value: `look${i}` }] });
    else if (k < 0.68) out.push({ do: 'undo' });
    else if (k < 0.76) out.push({ do: 'redo' });
    else if (k < 0.84) out.push({ do: 'wait', ms: pick([200, 1150, 1250, 3000]) });
    else if (k < 0.88 && groups < 2) {
      out.push({ do: 'startGroup' });
      groups++;
    } else if (k < 0.92 && groups > 0) {
      out.push(r() < 0.6 ? { do: 'endGroup', label: `Group ${i}` } : { do: 'abortGroup' });
      groups--;
    } else if (k < 0.95) out.push({ do: 'setUi', frame: Math.floor(r() * 12), activeLayerId: 'L1' });
    else if (k < 0.97) out.push({ do: 'jump', to: r() < 0.5 ? { done: Math.floor(r() * 5) } : { undone: Math.floor(r() * 3) } });
    else out.push({ do: 'joinNext' });
  }
  while (groups-- > 0) out.push({ do: 'endGroup', label: 'Last group' });
  return out;
}

describe.skipIf(!run)('native store goldens', () => {
  it('writes the store runs', () => {
    rmSync(OUT, { recursive: true, force: true });
    mkdirSync(OUT, { recursive: true });
    const all: Record<string, { actions: Action[]; lineage?: boolean; steps?: number }> = { ...SCRIPTS };
    for (let seed = 1; seed <= 40; seed++) all[`random-${String(seed).padStart(2, '0')}`] = { actions: randomScript(seed) };
    for (const [name, sc] of Object.entries(all)) {
      const start = startDoc(sc.lineage ?? true);
      const steps = sc.steps ?? 300;
      const after = runScript(start, sc.actions, steps);
      writeFileSync(join(OUT, `${name}.json`), JSON.stringify({ start, steps, actions: sc.actions, after }) + '\n');
    }
  });
});
