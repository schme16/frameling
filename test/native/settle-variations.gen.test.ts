/**
 * Reference runs for the native (Rust) variations settler and guard: scripts of edits (on the original, on an open
 * variation, switching artboards, colourways, Undo and Redo, and changes the guard refuses) run through today's Store
 * with the variations settler and guard registered, with what it holds after every action written beside them. The
 * Rust side (native/crates/fl-doc/tests/settle_variations.rs) runs the same scripts and must hold the same documents,
 * the same Undo and Redo steps and the same refusals.
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes gzipped files into native/goldens/settle-variations):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/settle-variations.gen.test.ts
 */
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, it, vi } from 'vitest';
import { newDoc, setUidSource } from '../../src/core/doc';
import type { AudioClip, CameraDrawing, Doc, Layer, PathShape, VectorDrawing } from '../../src/core/format';
import { Store, onBlocked, resetStore, store } from '../../src/core/store';
import { activeId, artboardsOf, switchArtboard } from '../../src/artboards/model';
import { aliasId, makeVariation } from '../../src/artboards/variations';

const OUT = join(__dirname, '../../native/goldens/settle-variations');
const run = process.env.NATIVE_GOLDENS === '1';

type Path = (string | number)[];
/** A change in data, so both sides can run it: set (or add) a value, delete a key, push onto a list, splice a list, open another artboard. */
export type Edit = { set: Path; value: unknown } | { del: Path } | { push: Path; value: unknown } | { splice: Path; at: number; remove: number; insert?: unknown[] } | { switch: string };
export type Action = { do: 'update'; label: string; edits: Edit[] } | { do: 'undo' } | { do: 'redo' } | { do: 'wait'; ms: number };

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
  } else if ('splice' in e) {
    walk(draft, e.splice)?.splice(e.at, e.remove, ...structuredClone(e.insert ?? []));
  } else {
    switchArtboard(draft as Doc, e.switch);
  }
}

// ---------------------------------------------------------------- the documents

const rect = (id: string, fill: string, x = 0): PathShape => ({ id, type: 'path', paths: [{ closed: true, points: [{ x, y: 0 }, { x: x + 10, y: 0 }, { x: x + 10, y: 10 }, { x, y: 10 }] }], fill, stroke: null, opacity: 1 });

const PALETTE = { name: 'Hero colours', colors: ['#ff0000', '#00ff00', '#ffffff', '#112233'], names: ['red', 'green', 'white', 'ink'] };

function baseDoc(): Doc {
  const d = newDoc({ name: 'Hero', width: 200, height: 100, length: 8, fps: 12 });
  const body: Layer = { id: 'L1', name: 'Body', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [{ id: 'c1', start: 0, length: 4, drawingId: 'd1' }, { id: 'c2', start: 4, length: 4, drawingId: 'd2' }] };
  const sky: Layer = { id: 'L2', name: 'Sky', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [{ id: 'c3', start: 0, length: 8, drawingId: 'd3' }] };
  const cam: Layer = { id: 'L3', name: 'Camera', kind: 'camera', visible: true, locked: false, opacity: 1, cels: [{ id: 'c4', start: 0, length: 8, drawingId: 'dc' }] };
  d.drawings = {
    d1: { id: 'd1', kind: 'vector', shapes: [rect('s1', '#ff0000'), rect('s2', '#00ff00', 20)] } as VectorDrawing,
    d2: { id: 'd2', kind: 'vector', shapes: [rect('s3', '#0000ff'), rect('s7', '#ff0000', 30)] } as VectorDrawing,
    d3: { id: 'd3', kind: 'vector', shapes: [rect('s4', '#cccccc')] } as VectorDrawing,
    dc: { id: 'dc', kind: 'camera', view: { x: 0, y: 0, zoom: 1, rotation: 0 } } as CameraDrawing,
  };
  d.layers = [sky, body, cam];
  const clip = (id: string, start: number): AudioClip => ({ id, name: `Sound ${id}`, start, data: new Uint8Array([1, 2, 3, id.length]), mime: 'audio/wav' });
  d.audio = [clip('a1', 0), clip('a2', 4)];
  d.palette = structuredClone(PALETTE);
  return d;
}

/** The world a scenario starts from: built through the real store, so overrides and copies are the real thing. */
interface World {
  /** The document the script starts on. */
  start: Doc;
  /** The artboard ids: the original first, then its variations. */
  boards: string[];
}

const doc = () => store().get().doc;
const update = (label: string, fn: (d: Doc) => void) => store().update(label, (d) => fn(d as Doc));
const open = (id: string) => update('Go', (d) => void switchArtboard(d, id));
const root = () => artboardsOf(doc())[0].id;
function vary(): string {
  let id: string | null = null;
  update('Make a variation', (d) => void (id = makeVariation(d, activeId(d))));
  return id!;
}
const finish = (boards: string[]): World => ({ start: JSON.parse(JSON.stringify(doc())), boards });

/** A variation of the base, with some changes of its own, closed; the original open. */
function oneVariation(openIt = false): World {
  resetStore(baseDoc());
  const v = vary();
  open(v);
  update('Edit', (d) => {
    ((d.drawings[aliasId('d1', v)] as VectorDrawing).shapes[0] as PathShape).fill = '#ff00ff';
    (d.drawings[aliasId('d2', v)] as VectorDrawing).shapes.push(rect('s9', '#123456', 40));
    d.layers.find((l) => l.id === 'L1')!.opacity = 0.5;
    d.layers.find((l) => l.id === 'L2')!.cels[0].length = 6;
    d.background = '#203040';
    d.audio![0].volume = 0.3;
  });
  if (!openIt) open(root());
  return finish([root(), v]);
}

/** Two variations, the second with a layer and a key of its own, a colourway on the first. */
function twoVariations(openId: number | null = null): World {
  resetStore(baseDoc());
  const v = vary();
  open(v);
  update('Edit', (d) => {
    ((d.drawings[aliasId('d1', v)] as VectorDrawing).shapes[0] as PathShape).fill = '#ff00ff';
    d.layers.find((l) => l.id === 'L1')!.opacity = 0.5;
  });
  open(root());
  update('Colourway', (d) => void (artboardsOf(d).find((a) => a.id === v)!.overrides!.palette = { changes: [{ from: '#ff0000', to: '#0000ff' }] }));
  const w = vary();
  open(w);
  update('Add', (d) => {
    d.drawings.dw = { id: 'dw', kind: 'vector', shapes: [rect('s5', '#abcdef')] } as VectorDrawing;
    d.layers.push({ id: 'L4', name: 'Hat', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [{ id: 'c9', start: 0, length: 3, drawingId: 'dw' }] });
    d.drawings.dk = { id: 'dk', kind: 'vector', shapes: [rect('s6', '#fedcba')] } as VectorDrawing;
    const sky = d.layers.find((l) => l.id === 'L2')!;
    sky.cels[0].length = 4;
    sky.cels.push({ id: 'c8', start: 4, length: 4, drawingId: 'dk' });
    d.layers.find((l) => l.id === 'L3')!.cels[0].length = 5;
    d.length = 10;
  });
  const ids = [root(), v, w];
  if (openId === null) open(root());
  else open(ids[openId]);
  return finish(ids);
}

// ---------------------------------------------------------------- the scripts

const upd = (label: string, ...edits: Edit[]): Action => ({ do: 'update', label, edits });
const set = (path: Path, value: unknown): Edit => ({ set: path, value });
const shapes = (drawing: string): Path => ['drawings', drawing, 'shapes'];
const layer = (i: number): Path => ['layers', i];
const board = (i: number): Path => ['artboards', i];
const UNDO: Action = { do: 'undo' };
const REDO: Action = { do: 'redo' };
const undos = (n: number): Action[] => Array.from({ length: n }, () => UNDO);
const redos = (n: number): Action[] => Array.from({ length: n }, () => REDO);

type Script = { world: () => World; actions: (w: World) => Action[] };

const SCRIPTS: Record<string, Script> = {
  // The original is open and the variation is closed: edits to the original flow into it, except where it changed them.
  'original-edits-closed': {
    world: () => oneVariation(),
    actions: () => [
      upd('Recolour a shape', set([...shapes('d1'), 1, 'fill'], '#00aaaa')),
      upd('Recolour what the variation changed', set([...shapes('d1'), 0, 'fill'], '#aa0000')),
      upd('Add a shape', { push: shapes('d2'), value: rect('s20', '#445566', 50) }),
      upd('Add a shape the variation also added to', { push: shapes('d2'), value: rect('s21', '#778899', 60) }),
      upd('Fade', set([...layer(1), 'opacity'], 0.8)),
      upd('Move a layer by name', set([...layer(0), 'name'], 'Clouds')),
      upd('Stretch a key', set([...layer(0), 'cels', 0, 'length'], 5)),
      upd('Add a key', { push: [...layer(0), 'cels'], value: { id: 'c20', start: 5, length: 3, drawingId: 'd1' } }),
      upd('Background', set(['background'], '#101010')),
      upd('Longer', set(['length'], 12), set(['fps'], 24)),
      upd('Volume', set(['audio', 0, 'volume'], 0.9), set(['audio', 1, 'muted'], true)),
      upd('Remove a sound', { splice: ['audio'], at: 1, remove: 1 }),
      upd('New layer', set(['drawings', 'dn'], { id: 'dn', kind: 'vector', shapes: [rect('s30', '#999999')] }), { push: ['layers'], value: { id: 'L9', name: 'New', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [{ id: 'c30', start: 0, length: 8, drawingId: 'dn' }] } }),
      upd('Reorder layers', { splice: ['layers'], at: 0, remove: 1 }, { push: ['layers'], value: { id: 'L2', name: 'Sky', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [{ id: 'c3', start: 0, length: 8, drawingId: 'd3' }] } }),
      upd('Remove a layer', { splice: ['layers'], at: 0, remove: 1 }),
      upd('Delete a shape the variation redrew', { splice: shapes('d1'), at: 0, remove: 1 }),
      upd('Camera', set(['drawings', 'dc', 'view', 'zoom'], 2)),
      ...undos(8),
      ...redos(4),
      upd('After undo', set(['background'], '#222222')),
      ...undos(20),
      ...redos(20),
    ],
  },

  // The variation is open and the original is set aside: the original's own drawings can still change, and its content.
  'original-edits-while-open': {
    world: () => oneVariation(true),
    actions: (w) => [
      upd('Recolour the original (its drawing)', set([...shapes('d1'), 1, 'fill'], '#00aaaa')),
      upd('Add a shape to the original', { push: shapes('d2'), value: rect('s20', '#445566', 50) }),
      upd('Original layer fade', set([...board(0), 'content', 'layers', 1, 'opacity'], 0.7)),
      upd('Original background', set([...board(0), 'content', 'background'], '#111111')),
      upd('Original longer', set([...board(0), 'content', 'length'], 16)),
      upd('Original key', set([...board(0), 'content', 'layers', 0, 'cels', 0, 'length'], 3)),
      upd('Original new key', { push: [...board(0), 'content', 'layers', 1, 'cels'], value: { id: 'c40', start: 8, length: 2, drawingId: 'd3' } }),
      upd('Original loses a layer', { splice: [...board(0), 'content', 'layers'], at: 0, remove: 1 }),
      upd('Our shape', set([...shapes(aliasId('d2', w.boards[1])), 0, 'fill'], '#00ffff')),
      ...undos(10),
      ...redos(10),
    ],
  },

  // Editing the open variation: cels, drawings, shapes, layers, sounds, the stage.
  'open-variation-edits': {
    world: () => oneVariation(true),
    actions: (w) => {
      const v = w.boards[1];
      const a = (d: string) => aliasId(d, v);
      return [
        upd('Recolour', set([...shapes(a('d1')), 1, 'fill'], '#00aaaa')),
        upd('Put it back', set([...shapes(a('d1')), 1, 'fill'], '#00ff00')),
        upd('Add a shape', { push: shapes(a('d3')), value: rect('s20', '#445566', 50) }),
        upd('Remove a shape', { splice: shapes(a('d2')), at: 0, remove: 1 }),
        upd('Move a point', set([...shapes(a('d1')), 0, 'paths', 0, 'points', 0, 'x'], 3)),
        upd('Fade a layer', set([...layer(1), 'opacity'], 0.2)),
        upd('Rename a layer', set([...layer(0), 'name'], 'Clouds')),
        upd('Hide a layer', set([...layer(1), 'visible'], false)),
        upd('Longer key', set([...layer(0), 'cels', 0, 'length'], 7)),
        upd('New key on a drawing of the original', set(['drawings', 'dz'], { id: 'dz', kind: 'vector', shapes: [rect('s40', '#bbbbbb')] }), { push: [...layer(1), 'cels'], value: { id: 'c50', start: 8, length: 2, drawingId: 'dz' } }),
        upd('Edit that new key', set([...shapes(a('dz')), 0, 'fill'], '#101010')),
        upd('New drawing and layer', set(['drawings', 'dn'], { id: 'dn', kind: 'vector', shapes: [rect('s30', '#999999')] }), { push: ['layers'], value: { id: 'L9', name: 'New', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [{ id: 'c30', start: 0, length: 8, drawingId: 'dn' }] } }),
        upd('Shape on the new drawing', { push: shapes('dn'), value: rect('s31', '#abcabc') }),
        upd('Reorder', { splice: ['layers'], at: 0, remove: 1 }, { push: ['layers'], value: { id: 'L2', name: 'Sky', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [{ id: 'c3', start: 0, length: 8, drawingId: aliasId('d3', v) }] } }),
        upd('Remove a layer', { splice: ['layers'], at: 1, remove: 1 }),
        upd('Size', set(['width'], 300), set(['height'], 150)),
        upd('Length and rate', set(['length'], 10), set(['fps'], 24)),
        upd('Background', set(['background'], '#445566')),
        upd('Volume', set(['audio', 1, 'volume'], 0.2), set(['audio', 0, 'muted'], true)),
        upd('Drop a sound', { splice: ['audio'], at: 0, remove: 1 }),
        upd('Camera', set(['drawings', a('dc'), 'view', 'x'], 12)),
        upd('Back to the original look', set(['background'], '#ffffff')),
        ...undos(24),
        ...redos(24),
        upd('After undo', set(['length'], 9)),
      ];
    },
  },

  // Opening artboards, editing, going back, with two variations.
  'switching-boards': {
    world: () => twoVariations(null),
    actions: (w) => {
      const [o, v, x] = w.boards;
      return [
        upd('Open v1', { switch: v }),
        upd('Edit v1', set([...shapes(aliasId('d1', v)), 0, 'fill'], '#010203')),
        upd('Open v2', { switch: x }),
        upd('Edit v2', set(['background'], '#a0b0c0')),
        upd('Add a key', { push: [...layer(1), 'cels'], value: { id: 'c60', start: 8, length: 2, drawingId: 'd2' } }),
        upd('Open original', { switch: o }),
        upd('Edit original', set([...shapes('d1'), 1, 'fill'], '#0a0a0a')),
        upd('Open v1 again', { switch: v }),
        upd('Edit v1 again', set([...layer(1), 'opacity'], 0.1)),
        upd('Open v2 again', { switch: x }),
        upd('Open original again', { switch: o }),
        ...undos(14),
        ...redos(14),
      ];
    },
  },

  // Colourways: written straight onto the overrides, and the original recolouring the same colour.
  colourways: {
    world: () => twoVariations(null),
    actions: (w) => {
      const [, v, x] = w.boards;
      const iv = 1;
      const ix = 2;
      return [
        upd('Colourway on v2', set([...board(ix), 'overrides', 'palette'], { changes: [{ from: '#00ff00', to: '#0000aa' }] })),
        upd('Colourway changed on v1', set([...board(iv), 'overrides', 'palette'], { changes: [{ from: '#ff0000', to: '#0000ff' }, { from: '#ffffff', to: '#000000' }] })),
        upd('Colourway gone on v2', { del: [...board(ix), 'overrides', 'palette'] }),
        upd('Original recolours red', set(['palette', 'colors', 0], '#aa0000'), set([...shapes('d1'), 0, 'fill'], '#aa0000'), set([...shapes('d2'), 1, 'fill'], '#aa0000')),
        upd('Original recolours white', set(['palette', 'colors', 2], '#fafafa')),
        upd('Original adds a colour', { push: ['palette', 'colors'], value: '#ababab' }, { push: ['palette', 'names'], value: 'grey' }),
        upd('Original moves colours', set(['palette', 'colors'], ['#00ff00', '#aa0000', '#fafafa', '#112233', '#ababab'])),
        upd('Original swaps two colours back', set(['palette', 'colors'], ['#aa0000', '#00ff00', '#fafafa', '#112233', '#ababab'])),
        upd('Open v1', { switch: v }),
        upd('Colourway on the open v1', set([...board(iv), 'overrides', 'palette'], { changes: [{ from: '#ff0000', to: '#123456' }] })),
        upd('Paint on the open v1', set([...shapes(aliasId('d1', v)), 1, 'fill'], '#9a9a9a')),
        upd('Open original', { switch: w.boards[0] }),
        upd('Original recolours green', set(['palette', 'colors', 1], '#00cc00'), set([...shapes('d1'), 1, 'fill'], '#00cc00')),
        upd('Open v2', { switch: x }),
        upd('Colourway on the open v2', set([...board(ix), 'overrides', 'palette'], { changes: [{ from: '#aa0000', to: '#778899' }] })),
        upd('Drop it', { del: [...board(ix), 'overrides', 'palette'] }),
        ...undos(20),
        ...redos(20),
      ];
    },
  },

  // What the guard refuses: what a variation shares is not written from it, or the change is refused whole.
  guard: {
    world: () => twoVariations(1),
    actions: (w) => {
      const v = w.boards[1];
      return [
        upd('Palette from a variation', set(['palette', 'colors', 0], '#010101')),
        upd('Palette name', set(['palette', 'name'], 'Other')),
        upd('Swatch rename', set(['swatches', 0, 'name'], 'Renamed')),
        upd('Swatch recolour', set(['swatches', 1, 'color'], '#111111')),
        upd('Add a swatch', { push: ['swatches'], value: { id: 'sw1', name: 'New', color: '#222222' } }),
        upd('Add two swatches', { push: ['swatches'], value: { id: 'sw2', name: 'New 2', color: '#333333' } }, { push: ['swatches'], value: { id: 'sw3', name: 'New 3', color: '#444444' } }),
        upd('Remove a swatch', { splice: ['swatches'], at: 0, remove: 1 }),
        upd('Reorder swatches', { splice: ['swatches'], at: 0, remove: 2, insert: [{ id: 'sw1', name: 'New', color: '#222222' }] }),
        upd('Symbols', set(['symbols'], { sy1: { id: 'sy1', name: 'Sym' } })),
        upd('Folders', set(['folders'], [{ id: 'f1', name: 'Folder' }])),
        upd('Tiles', set(['tileset'], { id: 'ts1' })),
        upd('A layer and a palette colour together', set([...layer(0), 'name'], 'Not saved'), set(['palette', 'colors', 1], '#020202')),
        upd('A fine edit', set([...layer(0), 'name'], 'Saved')),
        upd('Open the original', { switch: w.boards[0] }),
        upd('Palette from the original', set(['palette', 'colors', 3], '#334455')),
        upd('Swatch rename on the original', set(['swatches', 0, 'name'], 'Renamed')),
        upd('Symbols on the original', set(['symbols'], { sy1: { id: 'sy1', name: 'Sym' } })),
        upd('Open v1', { switch: v }),
        upd('Tiles again', set(['tileset'], { id: 'ts2' })),
        ...undos(12),
        ...redos(12),
      ];
    },
  },

  // The original goes: its variations keep what they show and become plain artboards.
  'original-gone': {
    world: () => twoVariations(1),
    actions: (w) => [
      upd('Edit v1', set([...layer(1), 'opacity'], 0.3)),
      upd('Remove the original', { splice: ['artboards'], at: 0, remove: 1 }),
      upd('Edit after', set([...layer(1), 'opacity'], 0.4)),
      ...undos(4),
      ...redos(4),
    ],
  },

  // Edits that change nothing the variations follow cost nothing and change nothing.
  'no-change': {
    world: () => oneVariation(),
    actions: () => [
      upd('Same', set(['fps'], 12)),
      upd('Name', set(['name'], 'Renamed')),
      upd('Swatch', set(['swatches', 0, 'name'], 'Renamed')),
      upd('Artboard name', set([...board(1), 'name'], 'Mine')),
      upd('Artboard place', set([...board(0), 'x'], 400)),
      UNDO,
      REDO,
    ],
  },
};

// ---------------------------------------------------------------- running

interface Run {
  start: Doc;
  actions: Action[];
  after: unknown[];
}

/** Runs a script on a fresh store with the variations settler and guard (registered by importing them), recording the state after each action. */
function runScript(start: Doc, source: Action[] | ((s: Store, i: number) => Action | null)): Run {
  let now = 1_000_000;
  const spy = vi.spyOn(Date, 'now').mockImplementation(() => now);
  const s = new Store(structuredClone(start));
  let blocked: string | null = null;
  onBlocked((m) => void (blocked = m));
  const ids = new Map<number, number>();
  const rel = (id: number) => {
    if (!ids.has(id)) ids.set(id, ids.size + 1);
    return ids.get(id)!;
  };
  const after: unknown[] = [];
  const actions: Action[] = [];
  let last = JSON.stringify(start);
  try {
    for (let i = 0; ; i++) {
      const a = Array.isArray(source) ? source[i] : source(s, i);
      if (!a) break;
      actions.push(a);
      blocked = null;
      if (a.do === 'update') s.update(a.label, (d) => a.edits.forEach((e) => applyEdit(d, e)));
      else if (a.do === 'undo') s.undo();
      else if (a.do === 'redo') s.redo();
      else now += a.ms;
      now += 10;
      const { done, undone } = s.historyList();
      const d = JSON.parse(JSON.stringify(s.get().doc));
      const text = JSON.stringify(d);
      after.push({
        doc: text === last ? null : d,
        done: done.map((e) => ({ id: rel(e.id), label: e.label, at: e.at })),
        undone: undone.map((e) => ({ id: rel(e.id), label: e.label, at: e.at })),
        canUndo: s.canUndo(),
        canRedo: s.canRedo(),
        blocked,
      });
      last = text;
    }
  } finally {
    spy.mockRestore();
    onBlocked(() => {});
  }
  return { start, actions, after };
}

// ---------------------------------------------------------------- random scripts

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

const COLOURS = ['#ff0000', '#00ff00', '#0000ff', '#ffffff', '#112233', '#aa0000', '#00aaaa', '#ff00ff'];

/** Picks the next edit from what the document holds now, so the script only ever touches things that are there. */
function randomAction(r: () => number, doc: Doc, n: { k: number }): Action {
  const pick = <T,>(xs: T[]): T => xs[Math.floor(r() * xs.length)];
  const k = r();
  const layers = doc.layers;
  const li = Math.floor(r() * layers.length);
  const drawings = Object.keys(doc.drawings);
  const vectors = drawings.filter((id) => doc.drawings[id].kind === 'vector');
  const boards = artboardsOf(doc);
  if (k < 0.2 && vectors.length) {
    const id = pick(vectors);
    const sh = (doc.drawings[id] as VectorDrawing).shapes;
    if (sh.length) return upd('Recolour', set([...shapes(id), Math.floor(r() * sh.length), 'fill'], pick(COLOURS)));
    return upd('Add a shape', { push: shapes(id), value: rect(`n${n.k++}`, pick(COLOURS), n.k) });
  }
  if (k < 0.27 && vectors.length) return upd('Add a shape', { push: shapes(pick(vectors)), value: rect(`n${n.k++}`, pick(COLOURS), n.k) });
  if (k < 0.31 && vectors.length) {
    const id = pick(vectors);
    const sh = (doc.drawings[id] as VectorDrawing).shapes;
    if (sh.length) return upd('Remove a shape', { splice: shapes(id), at: Math.floor(r() * sh.length), remove: 1 });
  }
  if (k < 0.38 && layers.length) return upd('Fade', set([...layer(li), 'opacity'], pick([0, 0.25, 0.5, 1])));
  if (k < 0.41 && layers.length) return upd('Rename', set([...layer(li), 'name'], `Layer ${n.k++}`));
  if (k < 0.47 && layers.length && layers[li].cels.length) return upd('Stretch', set([...layer(li), 'cels', Math.floor(r() * layers[li].cels.length), 'length'], 1 + Math.floor(r() * 8)));
  // A key on the original's own drawing while a variation has already redrawn its copy of it throws in today's settler (see the report), so a script never does that.
  const onOpenVariation = !!boards.find((b) => b.id === activeId(doc))?.variationOf;
  const keyable = drawings.filter((id) => !onOpenVariation || !drawings.some((k) => k.startsWith(`${id}~`)));
  if (k < 0.52 && layers.length && keyable.length) return upd('New key', { push: [...layer(li), 'cels'], value: { id: `ck${n.k++}`, start: Math.floor(r() * 10), length: 1 + Math.floor(r() * 4), drawingId: pick(keyable) } });
  if (k < 0.55 && layers.length && layers[li].cels.length) return upd('Remove a key', { splice: [...layer(li), 'cels'], at: Math.floor(r() * layers[li].cels.length), remove: 1 });
  if (k < 0.58) {
    const id = `dr${n.k++}`;
    return upd('New layer', set(['drawings', id], { id, kind: 'vector', shapes: [rect(`n${n.k++}`, pick(COLOURS))] }), { push: ['layers'], value: { id: `Lr${n.k++}`, name: 'New', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [{ id: `ck${n.k++}`, start: 0, length: 4, drawingId: id }] } });
  }
  if (k < 0.61 && layers.length > 1) return upd('Remove a layer', { splice: ['layers'], at: li, remove: 1 });
  // Moving the first layer to the front would put an equal object where one was: a change to today's store, none to the native one.
  if (k < 0.64 && layers.length > 1 && li > 0) {
    const moved = layers[li];
    return upd('Move a layer', { splice: ['layers'], at: li, remove: 1 }, { splice: ['layers'], at: 0, remove: 0, insert: [moved] });
  }
  if (k < 0.67) return upd('Background', set(['background'], pick(COLOURS)));
  if (k < 0.7) return upd('Length', set(['length'], 4 + Math.floor(r() * 10)));
  if (k < 0.72) return upd('Rate', set(['fps'], pick([12, 24, 8])));
  if (k < 0.74) return upd('Size', set(['width'], pick([200, 300, 128])), set(['height'], pick([100, 150])));
  if (k < 0.77 && doc.audio?.length) return upd('Volume', set(['audio', Math.floor(r() * doc.audio.length), 'volume'], pick([0, 0.5, 1])));
  if (k < 0.78 && doc.audio?.length) return upd('Mute', set(['audio', Math.floor(r() * doc.audio.length), 'muted'], r() < 0.5));
  if (k < 0.8 && doc.audio?.length) return upd('Drop a sound', { splice: ['audio'], at: Math.floor(r() * doc.audio.length), remove: 1 });
  if (k < 0.85) return upd('Open', { switch: pick(boards).id });
  if (k < 0.9) return pick([UNDO, UNDO, REDO]);
  if (k < 0.92 && boards.length > 1) {
    const i = Math.floor(r() * boards.length);
    if (boards[i].variationOf) return upd('Colourway', set([...board(i), 'overrides', 'palette'], { changes: [{ from: pick(COLOURS), to: pick(COLOURS) }, { from: pick(COLOURS), to: pick(COLOURS) }] }));
  }
  if (k < 0.93 && boards.length > 1) {
    const i = Math.floor(r() * boards.length);
    if (boards[i].variationOf && boards[i].overrides?.palette) return upd('No colourway', { del: [...board(i), 'overrides', 'palette'] });
  }
  if (k < 0.95 && doc.palette) {
    const i = Math.floor(r() * doc.palette.colors.length);
    const to = pick(COLOURS);
    const was = doc.palette.colors[i];
    const edits: Edit[] = [set(['palette', 'colors', i], to)];
    for (const id of vectors) (doc.drawings[id] as VectorDrawing).shapes.forEach((s, j) => (s as PathShape).fill === was && edits.push(set([...shapes(id), j, 'fill'], to)));
    return upd('Recolour the palette', ...edits);
  }
  if (k < 0.97) return upd('Swatch', { push: ['swatches'], value: { id: `sw${n.k++}`, name: 'S', color: pick(COLOURS) } });
  if (k < 0.98 && doc.swatches?.length) return upd('Swatch rename', set(['swatches', 0, 'name'], `Swatch ${n.k++}`));
  const b = boards.find((x) => x.content);
  if (b && b.content!.layers.length) return upd('Set-aside fade', set([...board(boards.indexOf(b)), 'content', 'layers', 0, 'opacity'], pick([0.5, 1])));
  return upd('Name', set(['name'], `Name ${n.k++}`));
}

function randomRun(seed: number): Run {
  const r = seeded(seed);
  const w = SEEDS[seed % SEEDS.length]();
  const n = { k: 0 };
  return runScript(w.start, (s, i) => (i < 36 ? randomAction(r, s.get().doc, n) : null));
}

const SEEDS: (() => World)[] = [() => oneVariation(), () => oneVariation(true), () => twoVariations(null), () => twoVariations(1), () => twoVariations(2)];

describe.skipIf(!run)('native variations settler goldens', () => {
  it('writes the runs', () => {
    rmSync(OUT, { recursive: true, force: true });
    mkdirSync(OUT, { recursive: true });
    // Steady ids and times, so a new run makes the same files.
    let c = 0;
    setUidSource((p) => `${p}${++c}`);
    const write = (name: string, r: Run) => writeFileSync(join(OUT, `${name}.json.gz`), gzipSync(JSON.stringify({ start: r.start, actions: r.actions, after: r.after }) + '\n'));
    try {
      for (const [name, sc] of Object.entries(SCRIPTS)) {
        c = 0;
        const w = sc.world();
        write(name, runScript(w.start, sc.actions(w)));
      }
      for (let seed = 1; seed <= 40; seed++) {
        c = 0;
        write(`random-${String(seed).padStart(2, '0')}`, randomRun(seed));
      }
    } finally {
      setUidSource(null);
    }
  });
});
