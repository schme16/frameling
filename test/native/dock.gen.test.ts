// @vitest-environment jsdom
/**
 * Reference runs for the native (Rust) dock, ported to native/crates/fl-app/src/app/dock/. Written into native/goldens/dock:
 *
 * - `state.json.gz`: scripted runs of the dock's own calls (src/ui/dock.ts, the same ones the screen makes) from the three
 *   built-in workspaces: moves, splits, tab moves, floats, folds, workspaces, locks. After every call the whole dock state.
 *   This reaches nearly all of dockModel.ts through the calls that use it.
 * - `model.json.gz`: what the state runs don't reach: tidying saved layouts (`normaliseLayout`, `sanitizeWorkspace`), the
 *   questions about a layout (`locate`, `isFront`, `coveredBy`), `reconcile`, the built-in workspaces, window boxes, words.
 * - `fit.json`: `foldsFor` (dockFit.ts) and `fitTabs` (tabFit.ts).
 * - `lock.json`: dockLock.ts.
 * - `back.json.gz`: dockBack.ts on layouts taken from the runs.
 * - `drag.json.gz`: the drop-target maths of dockDrag.ts (what is under a point, the place in a tab bar, a group's edge bands,
 *   the chip's words, a window pulled by its edge).
 * - `info.json`: panelInfo.ts: what every panel is for, its rail group, the search, the right side's plan.
 * - `rail.json.gz`: the tool rail's own parts: how tools are grouped (toolArrange.ts), stacked (toolStacks.ts) and how wide the rail is
 *   (toolRailWidth.ts), with scripted runs of the calls that rearrange it.
 *
 * Window ids and workspace ids are made from the clock, so the files name them F1, F2... and U1, U2... in the order they
 * first show up; the Rust tests do the same renaming to what they make.
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/dock):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/dock.gen.test.ts
 */
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, expect, it, vi } from 'vitest';

const OUT = join(__dirname, '../../native/goldens/dock');
const run = process.env.NATIVE_GOLDENS === '1';

function write(name: string, data: unknown, gz = false): void {
  const text = JSON.stringify(data);
  if (gz) writeFileSync(join(OUT, `${name}.json.gz`), gzipSync(Buffer.from(text), { level: 9 }));
  else writeFileSync(join(OUT, `${name}.json`), text + '\n');
}

/** Seeded random numbers (mulberry32), so a script is the same every time. */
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

// ---------------------------------------------------------------- plain copies and canonical names

const plain = <T,>(x: T): T => JSON.parse(JSON.stringify(x === undefined ? null : x)) as T;
const FLOAT_ID = /^fl[0-9a-z]+$/;
const WS_ID = /^u-[0-9a-z]+$/;

/** Tracks the clock-made ids a run shows and gives them the same short names every time. */
class Names {
  float = new Map<string, string>();
  ws = new Map<string, string>();
  back = new Map<string, string>();
  /** Finds the ids in a value (window ids sit in `floats`, workspace ids in `user` and `workspaceId`). */
  scan(v: unknown): void {
    if (Array.isArray(v)) return v.forEach((x) => this.scan(x));
    if (!v || typeof v !== 'object') return;
    const o = v as Record<string, unknown>;
    if (Array.isArray(o.floats)) for (const f of o.floats as { id?: unknown }[]) if (typeof f?.id === 'string' && FLOAT_ID.test(f.id) && !this.float.has(f.id)) this.add(this.float, f.id, 'F');
    if (typeof o.id === 'string' && WS_ID.test(o.id) && !this.ws.has(o.id)) this.add(this.ws, o.id, 'U');
    if (typeof o.workspaceId === 'string' && WS_ID.test(o.workspaceId) && !this.ws.has(o.workspaceId)) this.add(this.ws, o.workspaceId, 'U');
    for (const x of Object.values(o)) this.scan(x);
  }
  private add(m: Map<string, string>, real: string, p: string): void {
    const n = `${p}${m.size + 1}`;
    m.set(real, n);
    this.back.set(n, real);
  }
  /** The value with every id it holds renamed. */
  canon<T>(v: T): T {
    this.scan(v);
    const walk = (x: unknown): unknown => {
      if (typeof x === 'string') return this.float.get(x) ?? this.ws.get(x) ?? x;
      if (Array.isArray(x)) return x.map(walk);
      if (x && typeof x === 'object') return Object.fromEntries(Object.entries(x).map(([k, y]) => [k, walk(y)]));
      return x;
    };
    return walk(plain(v)) as T;
  }
  /** A value the script wrote (short names) turned back into what the run really has. */
  real<T>(v: T): T {
    const walk = (x: unknown): unknown => {
      if (typeof x === 'string') return this.back.get(x) ?? x;
      if (Array.isArray(x)) return x.map(walk);
      if (x && typeof x === 'object') return Object.fromEntries(Object.entries(x).map(([k, y]) => [k, walk(y)]));
      return x;
    };
    return walk(v) as T;
  }
}

// ---------------------------------------------------------------- the real app's panels

async function load() {
  const { loadApp } = await import('../findability/app');
  await loadApp();
  const reg = await import('../../src/core/registry');
  const dk = await import('../../src/ui/dock');
  const info = await import('../../src/ui/panelInfo');
  const panels = reg.allPanels();
  return { reg, dk, info, panels };
}
type Loaded = Awaited<ReturnType<typeof load>>;

const panelData = (ps: { id: string; title: string; icon: string; zone: string; order?: number; startsAway?: boolean; help?: string }[]) => ps.map((p) => plain({ id: p.id, title: p.title, icon: p.icon, zone: p.zone, order: p.order, startsAway: p.startsAway, help: p.help }));

// ---------------------------------------------------------------- random scripts of the dock's own calls

const ZONES = ['left', 'right', 'bottom', 'top'] as const;
type Args = Record<string, unknown>;
interface Step {
  op: string;
  args: Args;
}

const WORDS = ['Sketch', 'Ink  pad', '  Cool ', 'Backgrounds', 'a'.repeat(60), 'Tabs\tand\nlines', '', '   ', 'Look here', 'Fix'];

function genStep(r: () => number, st: { layout: any; user: any[]; workspaceId: string }, ids: string[]): Step {
  const pick = <T,>(a: readonly T[]): T => a[Math.floor(r() * a.length)];
  const l = st.layout;
  const floats: string[] = l.floats.map((f: any) => f.id);
  const anyFloat = () => (floats.length && r() < 0.92 ? pick(floats) : 'F99');
  const zone = () => pick(ZONES);
  const panel = () => (r() < 0.04 ? 'nope' : pick(ids));
  const placed = () => {
    const all = [...ZONES.flatMap((z) => [l.zones[z].tabs, ...(l.zones[z].more ?? []).map((g: any) => g.tabs)].flat()), ...l.floats.flatMap((f: any) => f.tabs)];
    return all.length ? pick(all as string[]) : panel();
  };
  const target = (): Args => {
    const k = r();
    if (k < 0.5) {
      const t: Args = { zone: zone() };
      if (r() < 0.6) t.index = Math.floor(r() * 8) - 1;
      if (r() < 0.4) t.group = Math.floor(r() * 4);
      if (r() < 0.3) t.split = pick(['before', 'after']);
      return t;
    }
    if (k < 0.75) {
      const t: Args = { float: anyFloat() };
      if (r() < 0.5) t.index = Math.floor(r() * 6);
      return t;
    }
    const nf: Args = { x: Math.round(r() * 900 - 50), y: Math.round(r() * 700 - 30) };
    if (r() < 0.4) nf.w = Math.round(100 + r() * 500);
    if (r() < 0.4) nf.h = Math.round(80 + r() * 400);
    return { newFloat: nf };
  };
  const k = r();
  const take = (p: number, f: () => Step): Step | null => (k < p ? f() : null);
  return (
    take(0.2, () => ({ op: 'placePanel', args: { id: panel(), to: target() } })) ??
    take(0.26, () => ({ op: 'movePanel', args: { id: panel(), zone: zone(), ...(r() < 0.5 ? { index: Math.floor(r() * 6) } : {}) } })) ??
    take(0.32, () => ({ op: 'floatPanel', args: { id: panel(), ...(r() < 0.4 ? { at: { x: Math.round(r() * 800), y: Math.round(r() * 600) } } : {}) } })) ??
    take(0.35, () => ({ op: 'floatPlacement', args: { id: panel(), box: { x: Math.round(r() * 800), y: Math.round(r() * 600), w: Math.round(150 + r() * 400), h: Math.round(100 + r() * 400) } } })) ??
    take(0.39, () => ({ op: 'moveFloatTo', args: { floatId: anyFloat(), to: target() } })) ??
    take(0.42, () => ({ op: 'dockFloatBack', args: { floatId: anyFloat() } })) ??
    take(0.43, () => ({ op: 'dockEverythingBack', args: {} })) ??
    take(0.46, () => ({ op: 'closeFloatWindow', args: { floatId: anyFloat() } })) ??
    take(0.49, () => ({ op: 'raiseFloatWindow', args: { floatId: anyFloat() } })) ??
    take(0.53, () => ({ op: 'setFloatWindowBox', args: { floatId: anyFloat(), box: { x: Math.round(r() * 1200 - 100), y: Math.round(r() * 900 - 50), ...(r() < 0.6 ? { w: Math.round(100 + r() * 700), h: Math.round(80 + r() * 600) } : {}) }, persist: r() < 0.5 } })) ??
    take(0.56, () => ({ op: 'resizeFloatBy', args: { floatId: anyFloat(), dw: pick([-64, -16, 16, 64, 400, -900]), dh: pick([-48, 16, 48, 300, -700]) } })) ??
    take(0.58, () => ({ op: 'resetFloatSize', args: { floatId: anyFloat() } })) ??
    take(0.62, () => ({ op: 'setActive', args: { zone: zone(), id: placed() } })) ??
    take(0.64, () => ({ op: 'setFloatActive', args: { floatId: anyFloat(), id: placed() } })) ??
    take(0.68, () => ({ op: 'resizeZone', args: { zone: zone(), size: Math.round(r() * 800) } })) ??
    take(0.71, () => ({ op: 'toggleCollapsed', args: { zone: zone(), ...(r() < 0.4 ? { to: r() < 0.5 } : {}) } })) ??
    take(0.74, () => ({ op: 'setGroupSplit', args: { zone: zone(), boundary: Math.floor(r() * 3) - 0, first: r() * 1.2 - 0.1 } })) ??
    take(0.76, () => ({ op: 'nudgeGroupSplit', args: { zone: zone(), boundary: Math.floor(r() * 3), by: pick([-0.1, -0.02, 0.02, 0.1, 0.5]) } })) ??
    take(0.78, () => ({ op: 'evenGroupSplit', args: { zone: zone(), boundary: Math.floor(r() * 3) } })) ??
    take(0.8, () => ({ op: 'joinGroup', args: { zone: zone(), group: Math.floor(r() * 4) } })) ??
    take(0.82, () => ({ op: 'joinGroups', args: { zone: zone() } })) ??
    take(0.86, () => ({ op: 'stackPanelsIn', args: { top: panel(), bottom: panel(), ...(r() < 0.6 ? { zone: zone() } : {}), ...(r() < 0.4 ? { topShare: pick([0.2, 0.4, 0.7]) } : {}) } })) ??
    take(0.89, () => ({ op: 'hidePanel', args: { id: panel() } })) ??
    take(0.92, () => ({ op: 'showPanel', args: { id: panel() } })) ??
    take(0.94, () => ({ op: 'showPanelGently', args: { id: panel() } })) ??
    take(0.96, () => ({ op: 'togglePanel', args: { id: panel() } })) ??
    take(0.975, () => ({ op: 'renamePanel', args: { id: panel(), name: pick(WORDS) } })) ??
    take(0.985, () => ({ op: 'renameFloat', args: { floatId: anyFloat(), name: pick(WORDS) } })) ??
    take(0.99, () => ({ op: 'placeTools', args: { place: pick(['left', 'right', 'top', 'bottom', 'float']), ...(r() < 0.5 ? { at: { x: Math.round(r() * 500), y: Math.round(r() * 400) }, persist: r() < 0.5 } : {}) } })) ??
    take(0.994, () => ({ op: 'applyWorkspace', args: { id: pick(['draw', 'animate', 'pixel', ...st.user.map((u) => u.id), 'nope']) } })) ??
    take(0.996, () => ({ op: 'saveWorkspace', args: { name: pick(['Mine', 'Mine', 'Wide', 'Sketching', '', ' Mine ']) } })) ??
    take(0.998, () => ({ op: 'setLock', args: { kind: pick(['tools', 'panels']), on: r() < 0.5 } })) ??
    ({ op: 'resetLayout', args: {} })
  );
}

/** Runs a step against the real dock module. The answer a call gives back (a box, a name, a workspace) comes back as `ret`. */
function exec(L: Loaded, names: Names, step: Step): unknown {
  const d = L.dk as any;
  const a = names.real(step.args) as any;
  switch (step.op) {
    case 'placePanel': return d.placePanel(a.id, a.to);
    case 'movePanel': return d.movePanel(a.id, a.zone, a.index);
    case 'floatPanel': return d.floatPanel(a.id, a.at);
    case 'floatPlacement': return d.floatPlacement(a.id, a.box);
    case 'moveFloatTo': return d.moveFloatTo(a.floatId, a.to);
    case 'dockFloatBack': return d.dockFloatBack(a.floatId);
    case 'dockEverythingBack': return d.dockEverythingBack();
    case 'closeFloatWindow': return d.closeFloatWindow(a.floatId);
    case 'raiseFloatWindow': return d.raiseFloatWindow(a.floatId);
    case 'setFloatWindowBox': return d.setFloatWindowBox(a.floatId, a.box, a.persist);
    case 'resizeFloatBy': return d.resizeFloatBy(a.floatId, a.dw, a.dh);
    case 'resetFloatSize': return d.resetFloatSize(a.floatId);
    case 'setActive': return d.setActive(a.zone, a.id);
    case 'setFloatActive': return d.setFloatActive(a.floatId, a.id);
    case 'resizeZone': return d.resizeZone(a.zone, a.size);
    case 'toggleCollapsed': return d.toggleCollapsed(a.zone, a.to);
    case 'setGroupSplit': return d.setGroupSplit(a.zone, a.boundary, a.first);
    case 'nudgeGroupSplit': return d.nudgeGroupSplit(a.zone, a.boundary, a.by);
    case 'evenGroupSplit': return d.evenGroupSplit(a.zone, a.boundary);
    case 'joinGroup': return d.joinGroup(a.zone, a.group);
    case 'joinGroups': return d.joinGroups(a.zone);
    case 'stackPanelsIn': return d.stackPanelsIn(a.top, a.bottom, a.zone, a.topShare);
    case 'hidePanel': return d.hidePanel(a.id);
    case 'showPanel': return d.showPanel(a.id);
    case 'showPanelGently': return d.showPanelGently(a.id, L.info.isSection);
    case 'togglePanel': return d.togglePanel(a.id);
    case 'renamePanel': return d.renamePanel(a.id, a.name);
    case 'renameFloat': return d.renameFloat(a.floatId, a.name);
    case 'placeTools': return d.placeTools(a.place, a.at, a.persist);
    case 'applyWorkspace': return d.applyWorkspace(a.id);
    case 'saveWorkspace': return d.saveWorkspace(a.name);
    case 'deleteWorkspace': return d.deleteWorkspace(a.id);
    case 'renameWorkspace': return d.renameWorkspace(a.id, a.name);
    case 'moveWorkspace': return d.moveWorkspace(a.id, a.to);
    case 'setLock': return d.setLock(a.kind, a.on);
    case 'resetLayout': return d.resetLayout();
    case 'freshSync': {
      d.dock.set({ layout: d.emptyLayout(), workspaceId: a.workspaceId, user: [], fresh: true });
      return d.syncPanels();
    }
    case 'sync': return d.syncPanels();
    default: throw new Error(`no step ${step.op}`);
  }
}

async function stateRuns(L: Loaded) {
  const d = L.dk;
  const ids = L.panels.map((p) => p.id);
  const runs: unknown[] = [];
  const layouts: any[] = [];
  const starts = ['draw', 'animate', 'pixel'];
  const SCRIPTS = 36;
  for (let s = 0; s < SCRIPTS; s++) {
    const r = rng(1000 + s);
    const names = new Names();
    d.resetDock();
    d.applyWorkspace(starts[s % 3]);
    const out: unknown[] = [];
    const first = plain(d.dock.get());
    const startState = names.canon(first);
    const len = 34 + (s % 5) * 6;
    for (let n = 0; n < len; n++) {
      const cur = names.canon(plain(d.dock.get())) as any;
      // A few scripts exercise the saved workspaces: save one early, delete or rename later.
      let step: Step;
      if (s % 4 === 0 && n === 6) step = { op: 'saveWorkspace', args: { name: 'My layout' } };
      else if (s % 4 === 0 && n === 20 && cur.user.length) step = { op: 'applyWorkspace', args: { id: cur.user[0].id } };
      else if (s % 4 === 0 && n === 26 && cur.user.length) step = { op: 'renameWorkspace', args: { id: cur.user[0].id, name: 'Better  name' } };
      else if (s % 4 === 0 && n === 30 && cur.user.length) step = { op: 'deleteWorkspace', args: { id: cur.user[0].id } };
      else if (s === 3 && n === 0) step = { op: 'freshSync', args: { workspaceId: 'pixel' } };
      else if (s === 7 && n % 9 === 0) step = { op: 'sync', args: {} };
      else if (s % 6 === 1 && n === 4) step = { op: 'saveWorkspace', args: { name: 'One' } };
      else if (s % 6 === 1 && n === 5) step = { op: 'saveWorkspace', args: { name: 'Two' } };
      else if (s % 6 === 1 && n === 12 && cur.user.length > 1) step = { op: 'moveWorkspace', args: { id: cur.user[1].id, to: 0 } };
      else step = genStep(r, cur, ids);
      const ret = exec(L, names, step);
      const state = names.canon(plain(d.dock.get())) as any;
      layouts.push(state.layout);
      out.push({ op: step.op, args: step.args, state, ret: ret === undefined ? null : names.canon(plain(ret)) });
    }
    runs.push({ start: startState, steps: out });
  }
  // The most windows a layout can hold: float a lot of panels, one after another.
  {
    const names = new Names();
    d.resetDock();
    const out: unknown[] = [];
    const start = names.canon(plain(d.dock.get()));
    for (const [i, id] of ids.slice(0, 18).entries()) {
      const step: Step = { op: 'floatPanel', args: { id, at: { x: 10 + i * 20, y: 20 + i * 10 } } };
      const ret = exec(L, names, step);
      out.push({ op: step.op, args: step.args, state: names.canon(plain(d.dock.get())), ret: ret === undefined ? null : names.canon(plain(ret)) });
    }
    runs.push({ start, steps: out });
  }
  d.resetDock();
  return { runs, layouts };
}

// ---------------------------------------------------------------- pure questions about layouts

/** A layout mangled the way a hand-edited file or an older save would be. */
function mangle(r: () => number, l: any): any {
  const x = plain(l);
  const pick = <T,>(a: readonly T[]): T => a[Math.floor(r() * a.length)];
  const n = Math.floor(r() * 5);
  for (let i = 0; i < n; i++) {
    const k = Math.floor(r() * 16);
    const z = pick(ZONES);
    if (k > 1 && k < 8 && !x.zones?.[z]) continue;
    if (k === 2 && !x.zones?.[ZONES[0]]) continue;
    switch (k) {
      case 0: delete x.zones.top; break;
      case 1: delete x.floats; break;
      case 2: x.zones[z].tabs.push(x.zones[ZONES[0]]?.tabs?.[0] ?? 'dup'); break;
      case 3: x.zones[z].size = pick([-5, 0, 99999, 'wide', null, 250.6]); break;
      case 4: x.zones[z].active = 'nope'; break;
      case 5: x.zones[z].collapsed = pick([1, 'yes', true]); break;
      case 6: x.zones[z].more = [{ tabs: ['a1', 'a2', '../bad', 'a1'], active: 'zz' }, 5, { tabs: [] }, { tabs: ['b1'] }, { tabs: ['c1'] }, { tabs: ['d1'] }]; break;
      case 7: x.zones[z].shares = pick([[1, 2], [0.5, 0.5, 0.5], [-1, 2], 'x']); break;
      case 8: x.tools = pick([null, 7, { place: 'middle' }, { place: 'float', x: 1.6, y: 'a', home: 'top' }, { place: 'bottom', home: 'nope' }]); break;
      case 9: x.hidden = pick([['a', 'a', 'b'], 'nope', [1, 2], ['__proto__', 'ok']]); break;
      case 10: x.known = ['k1', 'k1', 5, 'k/2', 'bad id']; break;
      case 11: x.names = pick([{ a: ' A  b ', b: '', c: 5 }, [], { '..': 'x', ok: 'y'.repeat(70) }]); break;
      case 12: x.railAt = pick([{ library: 'more', bad: 'nope', layers: 'make' }, 4, []]); break;
      case 13: x.floats = [{ tabs: ['q'], x: 'a', y: 3.4, w: 10, h: 10 }, { id: 'same', tabs: ['r', 'q'], active: 'r', back: { r: { zone: 'left', group: 2, index: 3 }, q: { zone: 'zz' } } }, { id: 'same', tabs: ['s'] }, { tabs: [] }, 'x']; break;
      case 14: x.floats = Array.from({ length: 16 }, (_, j) => ({ id: j % 5 ? undefined : `w${j}`, tabs: [`p${j}`], x: j, y: j })); break;
      default: (x.floats ??= []).push({ id: 'w1', name: '  My   window ', tabs: ['one', 'two'], active: 'two', x: -50, y: 9000, w: 5000, h: 1, back: { one: { zone: 'right', index: 2 }, two: { zone: 'top', group: 9, index: -1 }, three: { zone: 'left' } } });
    }
  }
  return pick([x, x, x, r() < 0.5 ? null : r() < 0.5 ? 12 : 'text', {}, { zones: 5 }]);
}

async function modelCases(L: Loaded, layouts: any[]) {
  const d = L.dk as any;
  const r = rng(77);
  const pick = <T,>(a: readonly T[]): T => a[Math.floor(r() * a.length)];
  let names = new Names();
  const out: any = {};
  // Tidying a saved layout.
  const inputs: unknown[] = [];
  for (let i = 0; i < 160; i++) inputs.push(i < 3 ? [null, {}, 7][i] : mangle(r, pick(layouts)));
  inputs.push(...layouts.filter((_, i) => i % 40 === 0));
  out.normalise = inputs.map((raw) => ({ raw: plain(raw), out: names.canon(d.normaliseLayout(raw)) }));
  // Saved workspaces.
  names = new Names();
  const wsRaw: unknown[] = [];
  for (const b of d.builtinWorkspaces()) wsRaw.push(b);
  for (let i = 0; i < 60; i++) {
    const layout = pick(layouts);
    const k = i % 6;
    wsRaw.push(
      k === 0 ? { id: 'ws-1', name: '  Wide  ', layout, about: ' Something   nice ', pixel: true }
      : k === 1 ? { id: 'bad id', name: 'x', layout }
      : k === 2 ? { id: 'ok', name: '', layout }
      : k === 3 ? { id: 'ok-2', name: 'T'.repeat(60), layout: mangle(r, layout), tools: { vector: ['pen', 'pen', 'a b', 'rect'], pixel: ['pencil'], nope: ['x'], camera: 'x' } }
      : k === 4 ? { id: 'o3', name: 'Locked', layout, locks: { tools: true, panels: false, other: true } }
      : { id: 'o4', name: 'Plain', layout, locks: 'x', about: 5 },
    );
  }
  wsRaw.push(5, null, 'x');
  out.sanitizeWorkspace = wsRaw.map((raw) => ({ raw: plain(raw), out: names.canon(d.sanitizeWorkspace(raw)) }));
  out.sanitizeWorkspaces = [
    { raw: plain([...wsRaw.slice(0, 12), wsRaw[0]]), out: names.canon(d.sanitizeWorkspaces([...wsRaw.slice(0, 12), wsRaw[0]])) },
    { raw: plain(Array.from({ length: 20 }, (_, i) => ({ id: `w${i}`, name: `W${i}`, layout: layouts[i] }))), out: names.canon(d.sanitizeWorkspaces(Array.from({ length: 20 }, (_, i) => ({ id: `w${i}`, name: `W${i}`, layout: layouts[i] })))) },
    { raw: 4, out: [] },
  ];
  // Built-in workspaces for the real panels and for some of them.
  names = new Names();
  out.builtin = [];
  for (let i = 0; i < 8; i++) {
    const subset = i === 0 ? L.panels : L.panels.filter(() => r() < 0.6);
    out.builtin.push({ panels: panelData(subset), out: names.canon(d.builtinWorkspaces(subset)) });
  }
  // Fitting a layout to the panels there are.
  names = new Names();
  out.reconcile = [];
  for (let i = 0; i < 90; i++) {
    const layout = i % 3 === 0 ? mangle(r, pick(layouts)) : pick(layouts);
    const subset = r() < 0.2 ? L.panels : L.panels.filter(() => r() < 0.75);
    const extra = r() < 0.3 ? [{ id: 'late', title: 'Late', icon: 'help', zone: pick(ZONES), order: 5, component: () => null }, { id: 'quiet', title: 'Quiet', icon: 'help', zone: 'right', startsAway: true, component: () => null }] : [];
    const ps = [...subset, ...extra];
    out.reconcile.push({ layout: plain(layout), panels: panelData(ps), out: names.canon(d.reconcile(plain(layout), ps)) });
  }
  // The questions.
  const isSect = (id: string) => L.info.isSection(id) || id === 'sect-x';
  out.queries = [];
  for (let i = 0; i < 90; i++) {
    const layout = pick(layouts);
    const all = [...L.panels.map((p) => p.id), 'nope'];
    const l = names.canon(plain(layout));
    out.queries.push({
      layout: l,
      placed: d.placedIds(layout),
      tools_home: d.toolsHome(layout),
      zone_tabs: ZONES.map((z) => d.zoneTabs(layout.zones[z])),
      shares: ZONES.map((z) => d.sharesOf(layout.zones[z])),
      counts: ZONES.map((z) => d.groupCount(layout.zones[z])),
      titles: layout.floats.map((f: any) => d.floatTitle(layout, f, (id: string) => `T:${id}`)),
      each: all.map((id) => {
        const at = d.locate(layout, id);
        return {
          id,
          locate: names.canon(at),
          isFront: d.isFront(layout, id),
          covered: d.coveredBy(layout, id, isSect),
          placed: d.isPlaced(layout, id),
          tabs: at ? d.groupTabs(layout, at) : null,
          name: d.nameOf(layout, id, `T:${id}`),
          active: at && 'zone' in at ? d.activeOfGroup(layout, at.zone, at.group) : null,
        };
      }),
    });
  }
  // Window boxes.
  out.boxes = [];
  for (let i = 0; i < 200; i++) {
    const b = { x: Math.round(r() * 2000 - 400), y: Math.round(r() * 1500 - 200), w: Math.round(r() * 1500), h: Math.round(r() * 1200) };
    const win = { w: Math.round(300 + r() * 1800), h: Math.round(200 + r() * 1000) };
    const at = { x: b.x + r() * 0.8, y: b.y + r() * 0.8, ...(r() < 0.5 ? { w: b.w + r(), h: b.h } : {}) };
    out.boxes.push({ b, win, clampBox: d.clampBox(b, win), newBox: d.newBox(at, win), newBoxNoWin: d.newBox(at), resize: d.resizeBox(b, Math.round(r() * 300 - 150), Math.round(r() * 300 - 150), r() < 0.7 ? win : undefined), at });
  }
  out.clampSize = ZONES.flatMap((z) => [-50, 0, 100, 150.5, 260, 560, 700, 99999].map((n) => ({ zone: z, n, out: d.clampSize(z, n) })));
  out.consts = { DEFAULT_SIZE: d.DEFAULT_SIZE, MIN_SIZE: d.MIN_SIZE, MAX_SIZE: d.MAX_SIZE, FLOAT_MIN: d.FLOAT_MIN, FLOAT_DEFAULT: d.FLOAT_DEFAULT, MAX_SAVED: d.MAX_SAVED, MAX_GROUPS: d.MAX_GROUPS, MIN_SHARE: d.MIN_SHARE, RAIL_GROUPS: d.RAIL_GROUPS, START_RAIL_AT: d.START_RAIL_AT, PIXEL_HIDDEN: d.PIXEL_HIDDEN, PIXEL_TOOLS: d.PIXEL_TOOLS };
  out.names = ['  a  b ', 'x'.repeat(50), 'tab\there', '', 5, null].map((v) => ({ v, out: d.cleanName(v) }));
  out.dropWords = [null, { newFloat: { x: 1, y: 2 } }, ...ZONES.map((z) => ({ zone: z })), { float: 'F1' }].map((t) => ({ t, out: d.dropWords(t as any, (z: string) => `Z:${z}`, (id: string) => `W:${id}`) }));
  out.rename = [];
  for (let i = 0; i < 30; i++) {
    const layout = pick(layouts);
    const id = pick(L.panels).id;
    const nm = pick(WORDS);
    const fid = layout.floats[0]?.id ?? 'x';
    out.rename.push({ layout: names.canon(plain(layout)), id, floatId: names.canon(fid), name: nm, panel: names.canon(d.renamePanelIn(layout, id, nm)), float: names.canon(d.renameFloatIn(layout, fid, nm)) });
  }
  return out;
}

// ---------------------------------------------------------------- put the panels back

async function backCases(L: Loaded, layouts: any[]) {
  const d = L.dk as any;
  const back = await import('../../src/ui/dockBack');
  const r = rng(99);
  const pick = <T,>(a: readonly T[]): T => a[Math.floor(r() * a.length)];
  const names = new Names();
  const out: any[] = [];
  for (let i = 0; i < 120; i++) {
    const current = pick(layouts);
    const target = r() < 0.6 ? plain(d.builtinWorkspaces()[Math.floor(r() * 3)].layout) : pick(layouts);
    const windows = pick(['dock', 'leave'] as const);
    out.push({
      current: names.canon(plain(current)),
      target: names.canon(plain(target)),
      windows,
      back: names.canon(back.panelsBackLayout(current, target, windows)),
      differ: back.panelsDiffer(current, target, windows),
      signature: back.panelsSignature(current),
      restored: names.canon(back.panelsRestored(current, target)),
      inWindows: [...back.inWindows(current)],
    });
  }
  return out;
}

// ---------------------------------------------------------------- the lock

async function lockCases() {
  const l = await import('../../src/ui/dockLock');
  const raws: unknown[] = [undefined, null, 3, [], {}, { tools: true }, { tools: false }, { panels: true, tools: false }, { tools: 'yes', panels: true }, { other: true, panels: false }, { tools: true, panels: true, extra: 1 }];
  const kinds = ['tools', 'panels'] as const;
  const doings = ['move', 'size', 'arrange', 'edit', 'reset'] as const;
  return {
    cleanLocks: raws.map((raw) => ({ raw: plain(raw), all: l.cleanLocks(raw) ?? null, onlyLocked: l.cleanLocks(raw, true) ?? null })),
    sanitizeLockMap: [
      { raw: { draw: { tools: true }, 'bad id': { tools: true }, __proto__x: { panels: true }, pixel: { panels: false, tools: 'x' }, empty: {} }, out: l.sanitizeLockMap({ draw: { tools: true }, 'bad id': { tools: true }, __proto__x: { panels: true }, pixel: { panels: false, tools: 'x' }, empty: {} }) },
      { raw: 5, out: l.sanitizeLockMap(5) },
      { raw: [], out: l.sanitizeLockMap([]) },
    ],
    savedLocks: raws.map((raw) => ({ raw: plain(raw), out: l.savedLocks(raw as any) ?? null })),
    // Locks that reach these two calls were tidied on the way in.
    merge: raws.map((x) => l.cleanLocks(x)).flatMap((a, i, all) => all.slice(i, i + 3).map((b) => ({ brought: plain(a), own: plain(b), out: l.mergeLocks(a as any, b as any), tools: l.isLockedIn(l.mergeLocks(a as any, b as any), 'tools'), panels: l.isLockedIn(l.mergeLocks(a as any, b as any), 'panels') }))),
    withLock: raws.map((x) => l.cleanLocks(x)).flatMap((a, _i, all) => all.slice(0, 6).flatMap((b) => kinds.flatMap((k) => [true, false].map((on) => ({ own: plain(a), brought: plain(b), kind: k, on, out: l.withLock(a as any, b as any, k, on) ?? null }))))),
    reasons: kinds.flatMap((k) => doings.map((dg) => ({ kind: k, doing: dg, out: l.lockedReason(k, dg) }))),
    why: kinds.map((k) => ({ kind: k, out: l.lockedWhy(k) })),
    accidental: [[0, 0], [100, 10], [399, 500], [400, 59], [400, 60], [1000, 300], [399.9, 60]].map(([ms, px]) => ({ ms, px, out: l.looksAccidental({ ms, px }) })),
  };
}

// ---------------------------------------------------------------- fitting

async function fitCases() {
  const f = await import('../../src/ui/dockFit');
  const t = await import('../../src/ui/tabFit');
  const r = rng(5);
  const folds: unknown[] = [];
  for (let i = 0; i < 1500; i++) {
    const zone = () => ({ present: r() < 0.8, min: Math.round(100 + r() * 200), folded: Math.round(20 + r() * 40) });
    const room = Math.round(300 + r() * 1700);
    const other = Math.round(r() * 120);
    const least = r() < 0.5 ? f.CANVAS_LEAST.x : f.CANVAS_LEAST.y;
    const start = zone();
    const end = zone();
    const was = r() < 0.3 ? undefined : { start: r() < 0.5, end: r() < 0.5 };
    folds.push({ room, other, least, start, end, was: was ?? null, out: f.foldsFor(room, other, least, start, end, was) });
  }
  const tabs: unknown[] = [];
  for (let i = 0; i < 1500; i++) {
    const n = 1 + Math.floor(r() * 9);
    const full = Array.from({ length: n }, () => Math.round(60 + r() * 90));
    const icon = Array.from({ length: n }, () => Math.round(26 + r() * 10));
    const active = Math.floor(r() * n);
    const sum = full.reduce((a, b) => a + b, 0);
    const input = { avail: Math.round(r() * (sum + 40)), gap: r() < 0.5 ? 2 : 4, full, icon, active, more: Math.round(30 + r() * 20), ...(r() < 0.5 ? { pinned: Array.from({ length: Math.floor(r() * 3) }, () => Math.floor(r() * (n + 1)) - 1) } : {}) };
    tabs.push({ input, out: t.fitTabs(input) });
  }
  return { CANVAS_LEAST: f.CANVAS_LEAST, NAMED_PANELS: [...t.NAMED_PANELS], folds, tabs };
}

// ---------------------------------------------------------------- dragging

async function dragCases(L: Loaded, layouts: any[]) {
  const dr = await import('../../src/ui/dockDrag');
  const d = L.dk as any;
  const r = rng(321);
  const pick = <T,>(a: readonly T[]): T => a[Math.floor(r() * a.length)];
  const names = new Names();
  const rect = (x: number, y: number, w: number, h: number) => ({ left: x, top: y, right: x + w, bottom: y + h });
  const zone = () => pick(ZONES);
  const at = () => (r() < 0.8 ? { zone: zone(), ...(r() < 0.5 ? { group: 1 + Math.floor(r() * 3) } : {}) } : { float: 'F1' });
  const tabsOf = () => {
    const n = Math.floor(r() * 7);
    return Array.from({ length: n }, (_, i) => `t${i}`);
  };
  const strip = () => {
    const tabs = tabsOf();
    const vertical = r() < 0.3;
    // Tabs that don't fit aren't drawn: some are left out.
    const drawn = tabs.filter(() => r() < 0.8);
    let p = 10;
    return { at: at(), tabs, vertical, drawn: drawn.map((id) => { const w = 40 + Math.round(r() * 60); const rc = vertical ? rect(0, p, 30, w) : rect(p, 0, w, 30); p += w + 2; return { id, rect: rc }; }) };
  };
  const area = () => {
    const a = at();
    const grouped = 'zone' in a && r() < 0.85;
    const x = Math.round(r() * 400);
    const y = Math.round(r() * 300);
    const w = Math.round(80 + r() * 500);
    const h = Math.round(60 + r() * 500);
    return { at: a, ...(grouped ? { group: Math.floor(r() * 4), groups: 1 + Math.floor(r() * 4) } : {}), across: r() < 0.4, rect: rect(x, y, w, h), ...(r() < 0.5 ? { stripRect: rect(x, y, w, 20 + Math.round(r() * 20)) } : {}) };
  };
  const els = () => Array.from({ length: Math.floor(r() * 5) }, () => ({ ...(r() < 0.15 ? { inFloat: pick(['F1', 'F2']) } : {}), ...(r() < 0.12 ? { edge: zone() } : {}), ...(r() < 0.35 ? { strip: strip() } : {}), ...(r() < 0.5 ? { area: area() } : {}) }));
  const target: any[] = [];
  for (let i = 0; i < 1500; i++) {
    const list = els();
    const hit = r() < 0.4 ? undefined : { edges: r() < 0.7, strips: r() < 0.7, areas: r() < 0.7, ...(r() < 0.3 ? { exclude: 'F1' } : {}) };
    const x = Math.round(r() * 700);
    const y = Math.round(r() * 600);
    target.push({ els: list, x, y, hit: hit ?? null, out: dr.targetAtEls(list as any, x, y, hit) });
  }
  const drops = ['zone', 'float', 'newFloat'];
  const dropIdx: any[] = [];
  for (let i = 0; i < 400; i++) {
    const t = r() < 0.15 ? null : pick(drops) === 'zone' ? { zone: zone(), ...(r() < 0.5 ? { index: Math.floor(r() * 5) } : {}), ...(r() < 0.4 ? { group: Math.floor(r() * 3) } : {}), ...(r() < 0.3 ? { split: pick(['before', 'after']) } : {}) } : r() < 0.5 ? { float: pick(['F1', 'F2']), ...(r() < 0.5 ? { index: 2 } : {}) } : { newFloat: { x: 1, y: 2 } };
    const state = r() < 0.1 ? null : { kind: 'panel', panels: ['x'], label: 'X', x: 1, y: 2, target: t };
    const place: any = r() < 0.7 ? { zone: zone(), ...(r() < 0.4 ? { group: Math.floor(r() * 3) } : {}) } : { float: pick(['F1', 'F2']) };
    const len = Math.floor(r() * 6);
    dropIdx.push({ target: t, none: state === null, at: place, len, index: dr.dropIndexFor(state as any, place, len), split: 'zone' in place ? dr.splitFor(state as any, place) : null });
  }
  // dropNote reads the layout (a window's name): put a layout in first.
  const notes: any[] = [];
  for (let i = 0; i < 60; i++) {
    const layout = pick(layouts);
    d.setPanelLayout(() => plain(layout));
    const fl = layout.floats.map((f: any) => f.id);
    const real = names.canon(plain(layout));
    const t = pick(['zone', 'split', 'float', 'newFloat', 'none']);
    const target = t === 'zone' ? { zone: zone() } : t === 'split' ? { zone: zone(), split: pick(['before', 'after']) } : t === 'float' ? { float: fl.length && r() < 0.8 ? pick(fl) : 'gone' } : t === 'newFloat' ? { newFloat: { x: 1, y: 2 } } : null;
    const kind = pick(['panel', 'group', 'panel']);
    const st = { kind, panels: ['x'], label: 'X', x: 1, y: 2, target };
    notes.push({ layout: real, state: names.canon(st), out: names.canon(dr.dropNote(st as any)) });
  }
  d.resetDock();
  const clamp: any[] = [];
  for (let i = 0; i < 200; i++) {
    const x = r() * 2000 - 300;
    const y = r() * 1200 - 200;
    const w = Math.round(r() * 800);
    const win = { w: Math.round(400 + r() * 1600), h: Math.round(300 + r() * 900) };
    clamp.push({ x, y, w, win, out: dr.clampPosIn(x, y, w, win) });
  }
  const resize: any[] = [];
  for (let i = 0; i < 400; i++) {
    const f = { x: Math.round(r() * 900), y: Math.round(r() * 600), w: Math.round(220 + r() * 500), h: Math.round(140 + r() * 400) };
    const edge = pick(['n', 's', 'e', 'w', 'ne', 'nw', 'se', 'sw']);
    const win = { w: Math.round(500 + r() * 1500), h: Math.round(400 + r() * 800) };
    const dx = Math.round(r() * 800 - 400);
    const dy = Math.round(r() * 800 - 400);
    resize.push({ f, edge, dx, dy, win, out: dr.resizedBox(f, edge, dx, dy, win) });
  }
  return {
    ZONE_WORDS: dr.ZONE_WORDS,
    ZONE_NAMES: dr.ZONE_NAMES,
    SPLIT_WORDS: dr.SPLIT_WORDS,
    target,
    dropIdx,
    notes,
    clamp,
    resize,
    strips: Array.from({ length: 300 }, () => { const s = strip(); const x = Math.round(r() * 500); const y = Math.round(r() * 500); return { strip: s, x, y, out: dr.indexInStrip(s as any, x, y) }; }),
    splits: Array.from({ length: 600 }, () => { const a = area(); const x = Math.round(r() * 700); const y = Math.round(r() * 600); const t = 'zone' in a.at ? { zone: a.at.zone, ...(a.at.group ? { group: a.at.group } : {}) } : { zone: 'left' as const }; return { area: a, t, x, y, out: dr.splitHit(a as any, t as any, x, y) }; }),
  };
}

// ---------------------------------------------------------------- what each panel is

async function infoCases(L: Loaded) {
  const i = L.info as any;
  const ids = [...L.panels.map((p) => p.id), 'plugin-thing', 'nope'];
  const fake = (id: string) => L.panels.find((p) => p.id === id) ?? { id, title: id === 'plugin-thing' ? 'A thing' : 'Nope' };
  const table: Record<string, unknown> = {};
  for (const [id, v] of Object.entries(i.PANEL_INFO as Record<string, any>)) {
    table[id] = plain({
      short: v.short, blurb: v.blurb, group: v.group, section: v.section, idle: v.idle, keywords: v.keywords,
      selection: typeof v.selection === 'function' ? 'fn' : v.selection, hasRelevant: !!v.relevant, hasDetail: !!v.detail,
    });
  }
  const queries = ['', 'colour', 'color', 'pen size', 'time', 'help', 'brush', 'selection', 'x', 'shows up', 'make', 'animate learn', 'pixel', 'zzzz', '  Layers  ', 'lay', 'pivot 9-patch', 'properties'];
  const groups = ['properties', 'make', 'animate', 'learn', 'more'];
  const r = rng(8);
  const pick = <T,>(a: readonly T[]): T => a[Math.floor(r() * a.length)];
  const planIn: any[] = [];
  for (let n = 0; n < 60; n++) {
    const gs = Array.from({ length: 1 + Math.floor(r() * 3) }, () => {
      const tabs = [...new Set(Array.from({ length: Math.floor(r() * 9) }, () => pick(ids)))];
      return { tabs, active: r() < 0.7 ? (tabs[0] ?? null) : r() < 0.5 ? 'nope' : null };
    });
    const merge = r() < 0.6;
    const railAt = r() < 0.4 ? { library: 'more', layers: 'learn', help: 'properties' } : undefined;
    planIn.push({ groups: gs, merge, railAt: railAt ?? null, out: i.planRight(gs, merge, railAt) });
  }
  return {
    GROUP_NAMES: i.GROUP_NAMES,
    table,
    panels: ids.map((id) => ({ id, info: plain(i.infoFor(fake(id))), short: i.shortName(fake(id)), isSection: i.isSection(id), when: i.whenShown(fake(id)) ?? null })),
    match: queries.flatMap((q) => ids.map((id) => ({ q, id, out: i.matchPanel(fake(id), q) }))),
    splitZone: [true, false].flatMap((merge) => [ids.slice(0, 10), ids.slice(8, 25), []].map((tabs) => ({ tabs, merge, out: i.splitZone(tabs, merge) }))),
    railGroups: [ids.slice(0, 12), ids.slice(5), [], ['plugin-thing', 'nope']].map((tabs) => ({ tabs, out: i.railGroups(tabs) })),
    groupWord: [[0, 1], [0, 2], [1, 2], [0, 3], [1, 3], [2, 3], [0, 4], [1, 4], [2, 4], [3, 4], [0, 0]].map(([a, b]) => ({ index: a, count: b, out: i.groupWord(a, b) })),
    plan: planIn,
    groups,
  };
}


// ---------------------------------------------------------------- the tool rail

async function railCases(L: Loaded) {
  const ta = (await import('../../src/ui/toolArrange')) as any;
  const ts = (await import('../../src/ui/toolStacks')) as any;
  const tw = (await import('../../src/ui/toolRailWidth')) as any;
  const ao = (await import('../../src/core/animationOnly')) as any;
  const tools = L.reg.allTools() as any[];
  const railTools = tools.map((t) => plain({ id: t.id, label: t.label, layers: t.layers, group: t.group, groupAt: t.groupAt, slot: t.slot, stack: t.stack }));
  const refs = railTools.map((t: any) => plain({ id: t.id, group: t.group, groupAt: t.groupAt, slot: t.slot, stack: t.stack }));
  const mates = ta.slotMates(refs);
  const r = rng(11);
  const pick = <T,>(a: readonly T[]): T => a[Math.floor(r() * a.length)];
  const ids: string[] = refs.map((t: any) => t.id);

  // Saved arrangements that are not what they should be.
  const junk: unknown[] = [
    undefined, null, 5, 'x', {}, [], [null, 3, 'a', []],
    [{ id: 'a', tools: ['pencil', 'brush', 'pencil'] }],
    [{ id: 'a', tools: [] }, { id: 'b', tools: ['pencil'] }],
    [{ id: 'a', tools: ['pencil'] }, { id: 'a', tools: ['brush'] }],
    [{ id: '__proto__', tools: ['x'] }, { id: 'constructor', tools: ['y'] }, { id: 'ok', tools: ['__proto__', 'a..b', 'fine', 'with space', 'tab\t', ''] }],
    [{ id: 'g1', name: '  Hello \t\n  world  ', tools: ['a', 'b', 'c'], hidden: ['b', 'zzz', 'b', 5], fold: true, stacks: [{ id: 's', tools: ['a', 'b'] }, { id: 's', tools: ['b', 'c'] }, { id: 'u', tools: ['a', 'c'] }, { id: 'v', tools: ['c'] }] }],
    [{ id: 'g1', name: 'x'.repeat(80), tools: ['a'], fold: 'yes', hidden: 'a', stacks: 'no' }],
    [{ id: 'g1', name: '   Spaced out　', tools: ['a', 'b'], stacks: [{ id: 'p', tools: ['b', 'a'] }, { id: 'q', tools: ['a', 'b', 'x'] }] }],
    [{ id: 'g1', name: '\u0001ctl\u007fchars', tools: ['a'] }],
    Array.from({ length: 30 }, (_, i) => ({ id: `g${i}`, tools: [`t${i}`] })),
    [{ id: 'big', tools: Array.from({ length: 150 }, (_, i) => `t${i}`) }],
    [{ id: 'g1', tools: ['a', 'b', 'c', 'd'], stacks: [{ id: 'm', tools: ['a', 'b'] }, { id: 'n', tools: ['c', 'd'] }, { id: 'o', tools: ['b', 'c'] }] }],
    ...Object.values(ta.BUILTIN_RAILS),
  ];
  const sanitize = junk.flatMap((raw) => [false, true].map((anchors) => ({ raw: plain(raw), anchors, out: plain(ta.sanitizeGroups(raw, anchors) ?? null) })));
  const names = ['', '   ', 'Draw', '  two   words ', 'a\tb\nc', ' x ', 'y'.repeat(41), 'z'.repeat(39) + ' q', '\u0001\u0002', 'Tidy up﻿now', 'Café é', 'ok'];
  const cleanName = names.map((n) => ({ in: n, out: ta.cleanGroupName(n) }));

  // Resolving an arrangement against the tools there are.
  const savedSets: any[] = [undefined, [], ...Object.values(ta.BUILTIN_RAILS).map((g) => plain(g))];
  savedSets.push([{ id: 'draw', name: 'Mine', tools: ['brush', 'pencil', 'nope'], hidden: ['pencil'] }, { id: 'g2', tools: ['select', 'lasso'] }]);
  savedSets.push([{ id: 'view', tools: ['hand'] }, { id: 'draw', tools: ['brush'], stacks: [{ id: 'x', tools: ['brush', 'eraser'] }] }, { id: 'select', tools: [] }]);
  savedSets.push([{ id: 'pen', name: 'Old pen', tools: ['pen', 'node'] }, { id: 'rig', tools: [] }]);
  const toolSets: any[][] = [refs, refs.filter((_: any, i: number) => i % 3 !== 0), refs.slice(0, 12), [...refs, { id: 'plug-a', group: 'nope' }, { id: 'plug-b', group: 'draw', groupAt: 0.5 }, { id: 'plug-c', slot: 'twin' }, { id: 'plug-d', slot: 'twin', stack: 'zz' }, { id: 'plug-e', stack: 'zz', group: 'shapes', groupAt: 99 }], []];
  const resolve: any[] = [];
  for (const saved of savedSets) for (let i = 0; i < toolSets.length; i++) resolve.push({ saved: plain(saved ?? null), set: i, out: plain(ta.resolveGroups(saved, toolSets[i])) });

  // Which tools show on a kind of layer.
  const only = [undefined, ['pencil', 'eraser', 'brush', 'hand', 'pixel-select', 'select'], ['nope']];
  const railFor: any[] = [];
  for (const kind of [null, 'vector', 'pixel', 'tilemap', 'camera']) for (const o of only) for (const grey of [true, false]) {
    railFor.push({ kind, only: o ?? null, grey, out: ta.railFor(railTools, kind, o, grey) });
  }
  const away = [[], ['text', 'gradient', 'shade']];
  const waiting = [null, 'vector', 'pixel', 'tilemap'].flatMap((kind) => away.map((a) => ({ kind, away: a, out: ta.waitingFor(railTools, kind, new Set(a)) })));
  const waitingWords = [[], ...waiting.map((w) => w.out)].map((l) => ({ list: l, out: ta.waitingWords(l) }));
  const twins = railTools.flatMap((t: any) => [null, 'vector', 'pixel'].map((kind) => ({ id: t.id, kind, out: ta.twinFor(railTools, t.id, kind) })));
  const why = railTools.slice(0, 40).flatMap((t: any) => [null, 'vector', 'pixel', 'tilemap', 'camera'].map((kind) => ({ id: t.id, kind, out: ta.whyOff(t, kind) })));

  // Scripts of the rail's own calls.
  const runs: any[] = [];
  const starts = [ta.resolveGroups(undefined, refs), ta.resolveGroups(ta.BUILTIN_RAILS.pixel, refs), ta.resolveGroups(ta.BUILTIN_RAILS.animate, refs), ta.resolveGroups(undefined, toolSets[1])];
  for (let n = 0; n < 24; n++) {
    let cur = plain(starts[n % starts.length]) as any[];
    const steps: any[] = [];
    for (let k = 0; k < 40; k++) {
      const flat = cur.flatMap((g: any) => g.tools as string[]);
      const gids = cur.map((g: any) => g.id);
      const tool = pick(flat);
      const before = r() < 0.3 ? null : pick(flat);
      const visSet = new Set(flat.filter(() => r() < 0.85));
      const kinds = ['move', 'moveNew', 'shift', 'hide', 'show', 'showAll', 'fold', 'unfold', 'divide', 'join', 'joinInto', 'rename', 'visible', 'moveNoMates'];
      const op = pick(kinds);
      let args: any = { tool };
      let out: any;
      if (op === 'move' || op === 'moveNoMates') {
        args = { tool, to: { group: pick(gids), ...(before ? { before } : r() < 0.5 ? { before: null } : {}) } };
        out = ta.moveTool(cur, tool, args.to, op === 'move' ? mates : undefined);
      } else if (op === 'moveNew') {
        args = { tool, to: { newGroupAt: Math.floor(r() * (cur.length + 3)) - 1 } };
        out = ta.moveTool(cur, tool, args.to, mates);
      } else if (op === 'shift') {
        const by = pick([-3, -2, -1, 1, 2, 3, 0]);
        args = { tool, by, visible: [...visSet] };
        out = ta.shiftTool(cur, tool, by, (id: string) => visSet.has(id), mates);
      } else if (op === 'hide') out = ta.hideTool(cur, tool, mates);
      else if (op === 'show') out = ta.showTool(cur, pick([...hiddenOf(cur), tool]), mates);
      else if (op === 'showAll') out = ta.showAllTools(cur);
      else if (op === 'fold' || op === 'unfold') {
        args = { group: pick(gids), fold: op === 'fold' };
        out = ta.foldGroup(cur, args.group, args.fold);
      } else if (op === 'divide') out = ta.startGroupAt(cur, tool, mates);
      else if (op === 'join' || op === 'joinInto') {
        args = { group: pick(gids), ...(op === 'joinInto' ? { into: pick(gids) } : {}) };
        out = ta.joinGroupAbove(cur, args.group, args.into);
      } else if (op === 'rename') {
        args = { group: pick(gids), name: pick(['', 'Mine', '  Tidy  up ', 'x'.repeat(50), 'Draw', 'Group 2']) };
        out = ta.renameGroup(cur, args.group, args.name);
      } else {
        args = { visible: [...visSet] };
        out = ta.visibleGroups(cur, (id: string) => visSet.has(id));
      }
      const same = out === cur;
      steps.push({
        op, args, out: plain(out), same,
        words: cur.map((g: any) => ({ id: g.id, name: ta.groupName(g, cur), own: ta.hasOwnName(g, cur), heading: ta.headingOf(g, cur) ?? null, join: ta.canJoinAbove(cur, g.id) })),
        place: ta.placeWords(cur, tool, (id: string) => visSet.has(id)),
        away: ta.awayPlaces(cur, mates),
        hidden: ta.hiddenTools(cur),
        builder: ta.hasBuilderChanges(cur),
        newId: ta.newGroupId(cur),
      });
      if (op !== 'visible') cur = plain(out) as any[];
    }
    runs.push({ start: plain(starts[n % starts.length]), steps });
  }
  function hiddenOf(g: any[]): string[] {
    return ta.hiddenTools(g);
  }

  // Stacks.
  const stackIn: any[] = [];
  for (let n = 0; n < 80; n++) {
    const tl = Array.from({ length: 1 + Math.floor(r() * 8) }, (_, i) => `t${i}`);
    const stacks = Array.from({ length: Math.floor(r() * 4) }, (_, i) => ({ id: pick(['a', 'b', 'a', `s${i}`]), tools: [...new Set(Array.from({ length: Math.floor(r() * 5) }, () => pick([...tl, 'zz'])))] }));
    const share = r() < 0.7;
    const vis = new Set(tl.filter(() => r() < 0.8));
    const unitsIn = ts.cleanStacks(tl, stacks);
    stackIn.push({
      tools: tl, stacks,
      clean: ts.cleanStacks(tl, stacks),
      none: ts.cleanStacks(tl, undefined),
      defaults: ts.defaultStacks(tl, (id: string) => ({ t0: 'a', t1: 'a', t2: 'b', t3: 'b', t4: 'b', t5: 'a' } as any)[id]),
      units: ts.railUnits(tl, stacks, share), share,
      unitsClean: ts.railUnits(tl, unitsIn, true),
      visible: [...vis],
      visibleStacks: stacks.map((s: any) => ts.visibleStack(s, (id: string) => vis.has(id))),
      front: unitsIn.map((u: any) => {
        const off = new Set(tl.filter(() => r() < 0.3));
        const current = pick([...tl, 'none']);
        const remembered = r() < 0.5 ? pick(tl) : undefined;
        const click = pick(['last', 'first', undefined]);
        return { tools: u.tools, current, remembered: remembered ?? null, off: [...off], click: click ?? null, out: ts.frontOfUnit(u, { current, remembered, off, click }) };
      }),
      greyed: ts.greyedInStacks(stacks, vis, new Set(tl.filter(() => r() < 0.9))),
      without: ts.withoutStack(stacks, 'a'),
    });
  }
  stackIn.forEach((c) => { c.pool = null; });

  // Width.
  const widthIn: any[] = [];
  for (const look of ['cosy', 'crisp']) for (const size of ['small', 'medium', 'large']) for (const style of ['two', 'stacked']) for (const nm of [false, true]) {
    const s = tw.railSizes(look, size);
    widthIn.push({
      look, size, style, names: nm, sizes: s,
      natural: tw.naturalRailWidth(s, style, nm), buttons: tw.buttonsRailWidth(s, style), min: tw.minRailWidth(s), step: tw.columnStep(s),
      clamps: [-5, 0, 10, 50, 94.5, 150.4, 279.5, 300, NaN, Infinity].map((w) => ({ w: Number.isNaN(w) ? 'nan' : w === Infinity ? 'inf' : w, out: tw.clampRailWidth(w, s) })),
      now: [undefined, 30, 120, 400].map((w) => ({ w: w ?? null, out: tw.railWidthNow(w, s, style, nm), differs: tw.widthDiffersFromStyle(w, s, style, nm), chosen: tw.chosenRailWidth(w ?? 0, s, style, nm) ?? null })),
      across: [20, 60, 94, 110, 130, 200, 280].map((w) => ({ w, out: tw.buttonsAcross(w, s), style: tw.acrossFor(w, s, style) })),
      fit: [0, 80, 100, 140.2, 300].map((w) => ({ w, out: tw.fitRailWidth(w, s, style, nm) })),
    });
  }
  // Where a tip goes for a thing.
  const tp = (await import('../../src/ui/tipPlace')) as any;
  const tips: any[] = [];
  for (let n = 0; n < 300; n++) {
    const view = { width: 600 + Math.floor(r() * 1000), height: 400 + Math.floor(r() * 600) };
    const w = 10 + Math.floor(r() * 120), h = 6 + Math.floor(r() * 80);
    const left = Math.floor(r() * view.width) - 10, top = Math.floor(r() * view.height) - 10;
    const thing = { left, top, right: left + w, bottom: top + h };
    const tip = { width: 60 + Math.floor(r() * 220), height: 24 + Math.floor(r() * 90) };
    tips.push({ thing, tip, view, out: tp.placeTip(thing, tip, view), rail: tp.isRailThing(thing), arrow: [-30, 0, 5, 14, 60, 140, 250].map((t) => ({ t, start: 40, len: 120, out: tp.arrowOffset(t, 40, 120) })) });
  }
  // Where the carried rail lands.
  const rd = (await import('../../src/ui/railDrop')) as any;
  const drops: any[] = [];
  for (let n = 0; n < 60; n++) {
    const w = 800 + Math.floor(r() * 800), h = 500 + Math.floor(r() * 500);
    const l = Math.floor(r() * 300), rr = Math.floor(r() * 300);
    const body = { left: 0, top: 46, right: w, bottom: h };
    const center = { left: l, top: 46 + Math.floor(r() * 60), right: w - rr, bottom: h - Math.floor(r() * 60) };
    const canvas = { left: center.left + 4, top: center.top + 4, right: center.right - 4, bottom: center.bottom - 4 };
    const g = { body, center, canvas };
    const pts = Array.from({ length: 12 }, () => ({ x: Math.floor(r() * (w + 40)) - 20, y: Math.floor(r() * (h + 40)) - 20 }));
    const homes = ['left', 'right', 'top', 'bottom', null];
    drops.push({
      g, bands: rd.railBands(g),
      at: pts.map((p) => ({ p, out: rd.railDropAt(p.x, p.y, g) })),
      note: [null, { dock: 'left' }, { dock: 'top' }, { float: true }].flatMap((d) => homes.map((home) => ({ d, home, out: rd.railDropNote(d, home) }))),
      corner: pts.map((p) => ({ p, win: { w, h }, grab: { x: 20, y: 8 }, out: rd.railCorner(p.x, p.y, { x: 20, y: 8 }, { w, h }) })),
      settle: [true, false].flatMap((ok) => [null, { dock: 'right' }, { float: true }].flatMap((d) => ['left', 'float'].map((place) => ({ ok, d, was: { place, x: 30, y: 40 }, at: { x: 100, y: 120 }, out: rd.settleRail(ok, d, { place, x: 30, y: 40 }, { x: 100, y: 120 }) })))),
      edge: ['left', 'right', 'top', 'float'].flatMap((side) => [95, 100, 400, 499, 500].map((x) => ({ side, x, out: rd.inRailEdge(x, { left: 400, right: 500 }, side) }))),
    });
  }
  const nameCases = ['Select', 'Draw', 'Rig and motion', 'Pixel tools', 'Colour and pixel extras', 'WWW', 'a1b2', 'x-y/z & (q)', 'Café', '', 'One', 'Two  words here  '];
  const gjs = JSON.parse(JSON.stringify(Object.values(ta.BUILTIN_RAILS)));
  return {
    tools: railTools, animationOnly: [...ao.animationOnlyTools()], mates: refs.map((t: any) => ({ id: t.id, out: mates(t.id) })),
    junk: gjs.length, sanitize, cleanName, resolve, railFor, waiting, waitingWords, twins, why, runs, stacks: stackIn,
    width: widthIn, drops, tips,
    nameWidths: nameCases.map((n) => ({ name: n, text: tw.nameTextWidth(n), room: tw.nameRoom(n), two: tw.nameRoomTwoLines(n) })),
    builtinNames: tw.builtinGroupNames(), startingNamesRoom: tw.startingNamesRoom(), switchRoom: { cosy: tw.switchRoom('cosy'), crisp: tw.switchRoom('crisp') },
    switchWord: ['Pixels', 'Vectors', 'Odd'].flatMap((w) => ['cosy', 'crisp'].map((look) => ({ w, look, out: tw.switchWordWidth(w, look) }))),
    cleanWidth: [undefined, null, 'x', 10, 19.6, 20, 20.5, 99.4, 280, 281, 9999, NaN, -3].map((v) => ({ v: v === undefined ? 'undef' : Number.isNaN(v as number) ? 'nan' : v, out: tw.cleanRailWidth(v) ?? null })),
  };
}

// ---------------------------------------------------------------- run

describe.skipIf(!run)('dock goldens', () => {
  it('writes them', async () => {
    vi.useFakeTimers();
    vi.setSystemTime(0);
    rmSync(OUT, { recursive: true, force: true });
    mkdirSync(OUT, { recursive: true });
    const L = await load();
    expect(L.panels.length).toBeGreaterThan(20);
    const s = await stateRuns(L);
    write('state', { panels: panelData(L.panels), win: { w: window.innerWidth, h: window.innerHeight }, runs: s.runs }, true);
    // Layouts to ask questions of: every state the runs went through, and the three that come with the app.
    const layouts = [...L.dk.builtinWorkspaces().map((w) => plain(w.layout)), ...s.layouts];
    write('model', await modelCases(L, layouts), true);
    write('back', await backCases(L, layouts), true);
    write('lock', await lockCases());
    write('fit', await fitCases(), true);
    write('drag', await dragCases(L, layouts), true);
    write('info', await infoCases(L), true);
    write('rail', await railCases(L), true);
    // What the three built-in workspaces say about the tool rail (the rail's own arrangement is not the dock's: it is carried as it is).
    write('panel-info', (await infoCases(L)).table);
    write('rails', plain((await import('../../src/ui/toolArrange')).BUILTIN_RAILS));
    vi.useRealTimers();
  }, 900_000);
});
