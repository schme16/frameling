/**
 * Reference runs for the native (Rust) rig tools and edits: today's TypeScript, written to native/goldens/rig-ops/.
 *
 * - script-<name>.json.gz: { name, start, ui, choices, steps }. `start` is a document (pixel bytes written as { $fill: [length, seed] }),
 *   `ui` the playhead and active layer to begin with, `choices` the remembered answers set first, `steps` the actions, each with what the
 *   store and the rig's own state held after it. A step is one of
 *     { do: 'op', op, args }                        a function of src/rig/ops.ts, tools.ts or weightsTool.ts by name ("$undef" stands for undefined)
 *     { do: 'tool', tool, ev, x, y, alt?, shift?, mod?, zoom? }   one pointer event of a rig tool's own down / move / up / hover / cancel
 *     { do: 'cmd', cmd }                            addNextBone, deleteSelected, pickParent, pickChild
 *     { do: 'rigUi', selected?, grab? }, { do: 'brush', mode?, size?, strength? }, { do: 'choice', id, value }
 *     { do: 'undo' }, { do: 'redo' }, { do: 'wait', ms }, { do: 'setUi', frame?, activeLayerId? }
 *   `after`: { doc, ui: { frame, activeLayerId }, rig: { selected, grab }, hints, done, undone, dirty, ret? }.
 * - index.json.gz: what is in the folder.
 *
 * Ids made while running come from a counter, `${prefix}#${n}`, started again for every script. Date.now is a fake clock.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/rig-ops.gen.test.ts
 */
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, it, vi } from 'vitest';
import { FORMAT_VERSION } from '../../src/core/format';
import { newDoc, setUidSource } from '../../src/core/doc';
import { setGeometryDoc } from '../../src/canvas/geometry';
import { kitchenSinkDoc } from '../../src/export/kitchenSink';
import { TEMPLATES } from '../../src/templates';
import { seeded } from './geomShared';
import { docChain, docRigSymbol } from './rigCases';
import { fillShape, resetIds, vdraw, vlayer, cel } from './poseCases';

const OUT = join(__dirname, '../../native/goldens/rig-ops');
const run = process.env.NATIVE_GOLDENS === '1';

function fnv(bytes: ArrayLike<number>): string {
  let h = 0x811c9dc5;
  for (let i = 0; i < bytes.length; i++) {
    h ^= bytes[i];
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return h.toString(16).padStart(8, '0');
}

/** The data a script is written in, with its byte arrays made. */
function mat(v: any): any {
  if (Array.isArray(v)) return v.map(mat);
  if (v && typeof v === 'object') {
    if ('$fill' in v) {
      const [len, seed] = v.$fill as [number, number];
      const a = new Uint8ClampedArray(len);
      for (let i = 0; i < len; i++) a[i] = (i * 31 + seed) & 255;
      return a;
    }
    return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, mat(x)]));
  }
  return v;
}

function plain<T>(v: T): any {
  const text = JSON.stringify(v, (_k, x) => {
    if (x instanceof Uint8ClampedArray || x instanceof Uint8Array) return { bytes: x.length, fnv: fnv(x) };
    if (x instanceof Uint32Array) return Array.from(x);
    if (x instanceof Set) return [...x];
    if (typeof x === 'number' && !Number.isFinite(x)) return String(x);
    return x;
  });
  return text === undefined ? null : JSON.parse(text);
}

function fillify(v: any, seed = { n: 0 }): any {
  if (v instanceof Uint8ClampedArray || v instanceof Uint8Array) return { $fill: [v.length, (seed.n++ * 37 + 5) & 255] };
  if (v instanceof Uint32Array) return Array.from(v);
  if (Array.isArray(v)) return v.map((x) => fillify(x, seed));
  if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).filter(([, x]) => x !== undefined).map(([k, x]) => [k, fillify(x, seed)]));
  return v;
}

const clone = <T>(v: T): T => JSON.parse(JSON.stringify(v));

// ---------------------------------------------------------------- documents to start from

/** A character cut into parts, on layers, with no bones yet: a head, a body, two arms and two legs, one of them a pixel layer. */
function docParts(): any {
  const doc = newDoc({ name: 'Parts', width: 240, height: 200, length: 12 });
  const part = (name: string, x: number, y: number, w: number, h: number, colour: string, extra: any = {}) => vlayer(name, [cel(0, 12, vdraw(doc, [fillShape(x, y, w, h, colour, {}, true)]).id)], extra);
  doc.layers = [
    part('Body', 90, 70, 40, 70, '#4488cc', { id: 'Body' }),
    part('Head', 95, 30, 30, 32, '#eecc99', { id: 'Head' }),
    part('Left arm', 50, 76, 40, 12, '#cc6677', { id: 'LArm' }),
    part('Right arm', 130, 76, 40, 12, '#cc6677', { id: 'RArm' }),
    part('Left leg', 92, 140, 14, 50, '#556677', { id: 'LLeg' }),
    part('Right leg', 114, 140, 14, 50, '#556677', { id: 'RLeg' }),
    part('Floor', 0, 190, 240, 10, '#99aa88', { id: 'Floor' }),
    vlayer('Empty', [], { id: 'Empty' }),
  ];
  return doc;
}

/** Parts that already have a skeleton: a spine, two arms, two legs, with left and right in the names. */
function docBiped(): any {
  const doc = docParts();
  const b = (id: string, name: string, a: [number, number], z: [number, number], parent: string | null) => ({ id, name, parent, x: a[0], y: a[1], angle: (Math.atan2(z[1] - a[1], z[0] - a[0]) * 180) / Math.PI, length: Math.hypot(z[0] - a[0], z[1] - a[1]) });
  const bones = [
    b('hip', 'Hips', [110, 140], [110, 100], null),
    b('spine', 'Spine', [110, 100], [110, 70], 'hip'),
    b('head', 'Head', [110, 70], [110, 30], 'spine'),
    b('armL', 'Left arm', [110, 80], [70, 82], 'spine'),
    b('handL', 'Left hand', [70, 82], [48, 82], 'armL'),
    b('armR', 'Right arm', [110, 80], [150, 82], 'spine'),
    b('handR', 'Right hand', [150, 82], [172, 82], 'armR'),
    b('legL', 'Left leg', [100, 140], [100, 168], 'hip'),
    b('footL', 'Left foot', [100, 168], [100, 192], 'legL'),
    b('legR', 'Right leg', [120, 140], [120, 168], 'hip'),
    b('footR', 'Right foot', [120, 168], [120, 192], 'legR'),
  ];
  const d = vdraw(doc, [], { pose: {} });
  doc.layers.push(vlayer('bones', [cel(0, 12, d.id)], { id: 'skel', rig: { bones, poses: [] }, onion: false }));
  return doc;
}

function base(name: string, d: any): any {
  return { ...d, name };
}

interface DocDef {
  name: string;
  start: any;
}
const DOCS: DocDef[] = [];

function buildDocs(): void {
  DOCS.length = 0;
  const when = vi.spyOn(Date, 'now').mockReturnValue(Date.UTC(2026, 11, 1));
  const rnd = vi.spyOn(Math, 'random').mockImplementation(seeded(99));
  const withCounter = (f: () => any): any => {
    let n = 0;
    setUidSource((p) => `${p}~${++n}`);
    resetIds();
    try {
      return fillify(f());
    } finally {
      setUidSource(null);
    }
  };
  const add = (name: string, make: () => any) => DOCS.push({ name, start: withCounter(make) });
  add('parts', docParts);
  add('biped', docBiped);
  add('chain', docChain);
  add('symbol', docRigSymbol);
  add('kitchen-sink', kitchenSinkDoc);
  add('puppet', () => TEMPLATES.find((t) => t.id === 'puppet')!.make());
  when.mockRestore();
  rnd.mockRestore();
}

const docOf = (name: string): any => DOCS.find((d) => d.name === name)!.start;

// ---------------------------------------------------------------- the same code the app runs, fresh, in the app's order

type Env = Awaited<ReturnType<typeof fresh>>;

async function fresh() {
  vi.resetModules();
  const store = await import('../../src/core/store');
  const docm = await import('../../src/core/doc');
  await import('../../src/artboards/variations');
  await import('../../src/timeline/pairs');
  await import('../../src/animation/settle');
  await import('../../src/text/onPathSettle');
  const choices = await import('../../src/core/choices');
  const ops = await import('../../src/rig/ops');
  const tools = await import('../../src/rig/tools');
  const wt = await import('../../src/rig/weightsTool');
  const state = await import('../../src/rig/state');
  const pose = await import('../../src/rig/pose');
  const math = await import('../../src/rig/math');
  const geometry = await import('../../src/canvas/geometry');
  choices.registerChoice(ops.newPoseChoice);
  choices.registerChoice(ops.removeBoneChoice);
  const ids = () => {
    let n = 0;
    docm.setUidSource((prefix) => `${prefix}#${++n}`);
  };
  return { store, docm, choices, ops, tools, wt, state, pose, math, geometry, ids };
}

function opTable(E: Env): Record<string, (...a: any[]) => unknown> {
  const t: Record<string, (...a: any[]) => unknown> = {};
  const take = (mod: any, names: string[]) => {
    for (const n of names) {
      if (typeof mod[n] !== 'function') throw new Error(`no op ${n}`);
      t[n] = mod[n];
    }
  };
  take(E.ops, ['ensureRig', 'addBone', 'moveJoint', 'deleteBone', 'renameBone', 'setPin', 'setPose', 'resetPose', 'mirrorCurrentPose', 'swapCurrentSides', 'savePose', 'applySavedPose', 'renameSavedPose', 'deleteSavedPose', 'attachLayer', 'bendLayer', 'autoAttach']);
  take(E.wt, ['normaliseActive', 'smoothActive']);
  take(E.tools, ['removeBone']);
  return t;
}

// ---------------------------------------------------------------- steps and scripts

type Step = Record<string, any> & { do: string };

interface ScriptSpec {
  name: string;
  doc: string;
  ui: { frame: number; activeLayerId: string | null };
  choices: Record<string, string>;
  steps?: Step[];
  walk?: { seed: number; count: number };
}

const U = '$undef';
const op = (name: string, ...args: unknown[]): Step => ({ do: 'op', op: name, args: trimArgs(args) });
const undo: Step = { do: 'undo' };
const redo: Step = { do: 'redo' };
const wait = (ms: number): Step => ({ do: 'wait', ms });
const at = (patch: { frame?: number; activeLayerId?: string | null }): Step => ({ do: 'setUi', ...patch });
const cmd = (c: string): Step => ({ do: 'cmd', cmd: c });
const rigUi = (p: { selected?: string | null; grab?: string }): Step => ({ do: 'rigUi', ...p });
const brush = (p: { mode?: string; size?: number; strength?: number }): Step => ({ do: 'brush', ...p });
const choice = (id: string, value: string | undefined): Step => ({ do: 'choice', id, value: value ?? U });
type Mods = { alt?: boolean; shift?: boolean; mod?: boolean; zoom?: number };
const ev = (tool: string, e: string, x: number, y: number, m: Mods = {}): Step => ({ do: 'tool', tool, ev: e, x, y, ...m });
/** A press, a few moves along a straight line and a lift. */
const drag = (tool: string, from: [number, number], to: [number, number], m: Mods = {}, moves = 3): Step[] => {
  const out: Step[] = [ev(tool, 'down', from[0], from[1], m)];
  for (let i = 1; i <= moves; i++) out.push(ev(tool, 'move', from[0] + ((to[0] - from[0]) * i) / moves, from[1] + ((to[1] - from[1]) * i) / moves, m));
  out.push(ev(tool, 'up', to[0], to[1], m));
  return out;
};
const click = (tool: string, p: [number, number], m: Mods = {}): Step[] => [ev(tool, 'down', p[0], p[1], m), ev(tool, 'up', p[0], p[1], m)];

function trimArgs(args: unknown[]): unknown[] {
  const out = [...args];
  while (out.length && (out[out.length - 1] === U || out[out.length - 1] === undefined)) out.pop();
  return out.map((a) => (a === undefined ? U : a));
}
const unArg = (a: unknown) => (a === U ? undefined : a);


interface Done {
  file: any;
  steps: number;
}

function pointer(s: Step) {
  return { x: s.x, y: s.y, pressure: 0.5, hasPressure: false, shift: !!s.shift, alt: !!s.alt, mod: !!s.mod, button: 0, pointerType: 'mouse', time: 0 };
}

/** `$rig`, `$layer:N`, `$pose:N` and `$bone:N` stand for the ids the run made: the bones layer now, the Nth layer, the Nth saved pose and the Nth bone of the bones layer. */
function resolve(E: Env, a: unknown): unknown {
  if (typeof a !== 'string' || !a.startsWith('$')) return a;
  const doc = E.store.store().get().doc;
  const rig = E.ops.currentRig();
  const m = a.match(/^\$(layer|pose|bone):(\d+)$/);
  if (a === '$rig') return rig?.id ?? 'nope';
  if (!m) return a;
  const n = Number(m[2]);
  if (m[1] === 'layer') return doc.layers[n]?.id ?? 'nope';
  if (m[1] === 'pose') return rig?.rig.poses?.[n]?.id ?? 'nope';
  return rig?.rig.bones[n]?.id ?? 'nope';
}

/** Runs a script on a fresh store, and writes down what the store held after every step. */
async function runSpec(spec: ScriptSpec): Promise<Done> {
  const E = await fresh();
  E.ids();
  let now = 1_000_000;
  const spyNow = vi.spyOn(Date, 'now').mockImplementation(() => now);
  const spyRnd = vi.spyOn(Math, 'random').mockImplementation(() => 0.5);
  E.store.setHistorySteps(300);
  const ops = opTable(E);
  const toolOf: Record<string, any> = { bone: E.tools.boneTool, 'bone-edit': E.tools.boneEditTool, 'bone-remove': E.tools.boneRemoveTool, pose: E.tools.poseTool, weights: E.wt.weightsTool };
  const start = clone(docOf(spec.doc));
  const steps: any[] = [];
  let hints: string[] = [];
  const ctxFor = (zoom: number) => ({ zoom, requestOverlay() {}, hint: (m: string) => void hints.push(m) });
  try {
    for (const [id, v] of Object.entries(spec.choices)) E.choices.setChoice(id, v);
    E.store.resetStore(mat(clone(start)));
    E.geometry.setGeometryDoc(() => E.store.store().get().doc);
    E.store.store().setUi({ frame: spec.ui.frame, activeLayerId: spec.ui.activeLayerId });
    const g = spec.walk ? new Walker(E, spec.walk.seed) : null;
    const hand = spec.steps ?? [];
    for (let i = 0; g ? i < spec.walk!.count : i < hand.length; i++) {
      const step: Step | null = g ? g.next() : hand[i];
      if (!step) continue;
      hints = [];
      let ret: unknown;
      let hasRet = false;
      try {
        switch (step.do) {
          case 'op':
            ret = ops[step.op]?.(...step.args.map((a: unknown) => resolve(E, unArg(a))));
            if (!ops[step.op]) throw new Error(`no op ${step.op}`);
            hasRet = true;
            break;
          case 'tool': {
            const t = toolOf[step.tool];
            const ctx = ctxFor(step.zoom ?? 1);
            if (step.ev === 'down') t.down(pointer(step), ctx);
            else if (step.ev === 'move') t.move(pointer(step), ctx);
            else if (step.ev === 'up') t.up(pointer(step), ctx);
            else if (step.ev === 'hover') t.hover?.(pointer(step), ctx);
            else if (step.ev === 'cancel') t.cancel?.(ctx);
            break;
          }
          case 'cmd':
            if (step.cmd === 'addNextBone') ret = E.tools.addNextBone();
            else if (step.cmd === 'deleteSelected') ret = E.tools.deleteSelectedBone();
            else if (step.cmd === 'pickParent' || step.cmd === 'pickChild') {
              const rig = E.ops.currentRig();
              const id = E.state.rigUi().selected;
              const next = rig && id ? E.math.stepBone(rig.rig, id, step.cmd === 'pickParent' ? 'parent' : 'child') : undefined;
              if (next) E.state.setRigUi({ selected: next });
            } else throw new Error(`no cmd ${step.cmd}`);
            hasRet = ret !== undefined;
            break;
          case 'rigUi': {
            const { do: _d, ...p } = step;
            E.state.setRigUi(p);
            break;
          }
          case 'brush': {
            const { do: _d, ...p } = step;
            E.wt.setWeightBrush(p);
            break;
          }
          case 'choice':
            E.choices.setChoice(step.id, unArg(step.value) as any);
            break;
          case 'undo':
            E.store.store().undo();
            break;
          case 'redo':
            E.store.store().redo();
            break;
          case 'wait':
            now += step.ms;
            break;
          case 'setUi': {
            const { do: _d, ...patch } = step;
            E.store.store().setUi(patch);
            break;
          }
          default:
            throw new Error(`no step ${step.do}`);
        }
      } catch (e) {
        if (!g) throw new Error(`script ${spec.name} step ${i} (${JSON.stringify(step)}): ${(e as Error).stack}`);
        throw e;
      }
      now += 10;
      const s = E.store.store();
      const st = s.get();
      const { done, undone } = s.historyList();
      steps.push({
        ...step,
        after: {
          doc: plain(st.doc),
          ui: { frame: st.ui.frame, activeLayerId: st.ui.activeLayerId },
          rig: { selected: E.state.rigUi().selected, grab: E.state.rigUi().grab },
          hints: [...hints],
          done: done.map((e) => e.label),
          undone: undone.map((e) => e.label),
          dirty: st.ui.dirty,
          ...(hasRet ? { ret: ret === undefined ? null : plain(ret) } : {}),
        },
      });
      if (g) g.after();
    }
  } finally {
    spyNow.mockRestore();
    spyRnd.mockRestore();
    E.docm.setUidSource(null);
    E.geometry.setGeometryDoc(null);
  }
  return { file: { name: spec.name, start, ui: spec.ui, choices: spec.choices, steps }, steps: steps.length };
}

// ---------------------------------------------------------------- random walks

class Walker {
  rnd: () => number;
  E: Env;
  queue: Step[] = [];
  constructor(E: Env, seed: number) {
    this.E = E;
    this.rnd = seeded(seed);
  }
  int(a: number, b: number) {
    return a + Math.floor(this.rnd() * (b - a + 1));
  }
  chance(p: number) {
    return this.rnd() < p;
  }
  pick<T>(list: readonly T[]): T {
    return list[Math.floor(this.rnd() * list.length)];
  }
  get doc(): any {
    return this.E.store.store().get().doc;
  }
  get ui(): any {
    return this.E.store.store().get().ui;
  }
  after() {}

  /** A point to press at: on a bone's joint, tip or body most of the time. */
  spot(): [number, number] {
    const rig = this.E.ops.currentRig();
    if (rig && rig.rig.bones.length && this.chance(0.8)) {
      const st = this.E.math.rigState(rig.rig, this.E.pose.rigPoseAt(this.doc, rig, this.ui.frame));
      const s: any = this.pick([...st.values()]);
      const t = this.pick([0, 0.5, 1, 1, 0]);
      const j = () => (this.chance(0.7) ? 0 : (this.rnd() - 0.5) * 12);
      return [s.base.x + (s.tip.x - s.base.x) * t + j(), s.base.y + (s.tip.y - s.base.y) * t + j()];
    }
    return [this.rnd() * this.doc.width, this.rnd() * this.doc.height];
  }

  next(): Step | null {
    if (this.queue.length) return this.queue.shift()!;
    const doc = this.doc;
    const r = this.rnd();
    const layer = () => this.pick(doc.layers as any[]);
    const rigs = doc.layers.filter((l: any) => l.rig);
    const rigId = () => (rigs.length ? this.pick(rigs as any[]).id : 'nope');
    const rigOf = () => this.E.ops.currentRig();
    const boneId = () => {
      const rg = rigs.length ? this.pick(rigs as any[]) : undefined;
      return rg && rg.rig.bones.length && !this.chance(0.06) ? this.pick(rg.rig.bones as any[]).id : 'nope';
    };
    if (r < 0.34) {
      const tool = this.pick(['bone', 'bone', 'bone-edit', 'bone-remove', 'pose', 'pose', 'pose', 'weights', 'weights']);
      const m: Mods = { alt: this.chance(0.12), shift: this.chance(0.12), mod: this.chance(0.1), zoom: this.pick([0.5, 1, 1, 2]) };
      const a = this.spot();
      if (this.chance(0.18)) return ev(tool, this.pick(['hover', 'cancel']), a[0], a[1], m);
      const moves = this.int(0, 5);
      const b: [number, number] = this.chance(0.15) ? a : [a[0] + (this.rnd() - 0.5) * 80, a[1] + (this.rnd() - 0.5) * 80];
      const evs = drag(tool, a, b, m, moves);
      this.queue.push(...evs.slice(1));
      return evs[0];
    }
    if (r < 0.43) return this.pick([undo, undo, redo]);
    if (r < 0.48) return wait(this.pick([50, 800, 2000]));
    if (r < 0.54) return at({ frame: this.int(0, Math.max(0, doc.length - 1)) });
    if (r < 0.6) return at({ activeLayerId: this.chance(0.1) ? null : layer().id });
    if (r < 0.63) return rigUi({ grab: this.pick(['turn', 'stretch', 'pin']) });
    if (r < 0.65) return rigUi({ selected: boneId() === 'nope' ? null : boneId() });
    if (r < 0.67) return choice(this.pick(['rig.newPose', 'rig.removeBone']), this.pick(['glide', 'hold', 'keep', 'branch', U])) as Step;
    if (r < 0.69) return brush({ mode: this.pick(['more', 'less', 'smooth']), size: this.pick([8, 30, 60, 150]), strength: this.pick([0.1, 0.35, 1]) });
    const pose = rigOf();
    const poseIds: string[] = (pose?.rig.poses ?? []).map((p: any) => p.id);
    const poseId = () => (poseIds.length && !this.chance(0.1) ? this.pick(poseIds) : 'nope');
    const ops: Step[] = [
      op('resetPose'),
      op('mirrorCurrentPose'),
      op('swapCurrentSides'),
      op('savePose'),
      op('savePose', this.pick(['Wave', 'Wave', ' ', 'Jump'])),
      op('applySavedPose', poseId(), this.chance(0.4)),
      op('renameSavedPose', poseId(), this.pick(['Cheer', '  ', 'Sit'])),
      // (Deleting a pose that is not there still makes a step today, as a new empty array replaces the list; not a thing a person does.)
      ...(poseIds.length ? [op('deleteSavedPose', this.pick(poseIds))] : [op('savePose')]),
      op('attachLayer', layer().id, rigId(), this.chance(0.2) ? null : boneId()),
      op('bendLayer', this.ui.activeLayerId ?? layer().id, rigId()),
      op('autoAttach'),
      op('autoAttach', rigId()),
      op('normaliseActive'),
      op('smoothActive'),
      op('renameBone', rigId(), boneId(), this.pick(['Tail', ' ', 'Left tail'])),
      op('setPin', rigId(), boneId(), this.chance(0.5)),
      op('deleteBone', rigId(), boneId(), this.chance(0.4)),
      op('moveJoint', rigId(), boneId(), this.chance(0.5) ? 'tip' : 'base', { x: this.rnd() * 200, y: this.rnd() * 160 }),
      op('addBone', rigId(), { x: this.rnd() * 200, y: this.rnd() * 160 }, { x: this.rnd() * 200, y: this.rnd() * 160 }, this.chance(0.5) ? null : boneId()),
      op('ensureRig'),
      cmd('addNextBone'),
      cmd('deleteSelected'),
      cmd('pickParent'),
      cmd('pickChild'),
    ];
    return this.pick(ops);
  }
}

// ---------------------------------------------------------------- the written scripts

const P = { frame: 0, activeLayerId: null as string | null };
const CH = { 'rig.newPose': 'glide', 'rig.removeBone': 'keep' };

/** Draws a skeleton over the parts: a spine up from the hips, arms branching off, a click to pick, an edit, a removal, then attaches the parts. */
function scriptDraw(): Step[] {
  return [
    ...drag('bone', [110, 150], [110, 100]),
    ...drag('bone', [110, 100], [110, 68]),
    ...drag('bone', [110, 68], [110, 32]),
    // From the middle of the spine: an arm branches off it.
    ...drag('bone', [110, 85], [70, 84]),
    ...drag('bone', [70, 84], [46, 84]),
    // From the hips' joint: legs hang from the root.
    ...drag('bone', [110, 150], [100, 190]),
    ...click('bone', [110, 85]),
    cmd('addNextBone'),
    cmd('addNextBone'),
    cmd('pickParent'),
    cmd('pickChild'),
    // Edit: move a joint, then a tip with a child hanging from it.
    ...drag('bone-edit', [110, 100], [112, 104]),
    ...drag('bone-edit', [70, 84], [66, 90]),
    // Alt on the Add tool edits for a moment; Alt on Edit draws.
    ...drag('bone', [46, 84], [40, 80], { alt: true }),
    ...drag('bone-edit', [10, 10], [40, 40], { alt: true }),
    undo,
    undo,
    redo,
    op('renameBone', '$rig', '$bone:2', 'Left arm'),
    op('setPin', '$rig', '$bone:2', true),
    op('setPin', '$rig', '$bone:2', false),
    ...click('bone-remove', [100, 150]),
    wait(2000),
    ...click('bone-remove', [10, 190]),
    choice('rig.removeBone', 'branch'),
    ...click('bone-remove', [70, 84]),
    undo,
    redo,
    op('autoAttach'),
    undo,
  ];
}

/** The skeleton already there: bind parts, pose by IK, pins, stretch, keys on other frames with glide or hold, the pose library. */
function scriptPose(): Step[] {
  return [
    op('autoAttach'),
    // Turn: drag a body. IK: drag a tip. Move everything: drag the root's joint.
    ...drag('pose', [130, 110], [150, 120], {}, 4),
    wait(2000),
    ...drag('pose', [48, 82], [60, 40], {}, 6),
    wait(2000),
    ...drag('pose', [100, 192], [80, 170], {}, 5),
    wait(2000),
    ...drag('pose', [110, 140], [130, 150], {}, 3),
    // Pin a foot, then drag the other leg and the hips.
    ...click('pose', [120, 192], { alt: true }),
    ...drag('pose', [110, 140], [112, 120], {}, 4),
    ...drag('pose', [150, 82], [170, 60], { shift: true }, 4),
    rigUi({ grab: 'stretch' }),
    ...drag('pose', [172, 82], [200, 90], {}, 3),
    rigUi({ grab: 'pin' }),
    ...click('pose', [100, 192]),
    ...click('pose', [100, 192]),
    rigUi({ grab: 'turn' }),
    wait(2000),
    at({ frame: 6 }),
    ...drag('pose', [48, 82], [60, 120], {}, 3),
    choice('rig.newPose', 'hold'),
    at({ frame: 9 }),
    ...drag('pose', [172, 82], [180, 40], {}, 3),
    at({ frame: 3 }),
    ...drag('pose', [110, 50], [140, 50], {}, 3),
    op('savePose', 'Wave'),
    op('savePose', 'Wave'),
    op('mirrorCurrentPose'),
    at({ frame: 1 }),
    op('applySavedPose', '$pose:0'),
    op('applySavedPose', '$pose:0', true),
    op('swapCurrentSides'),
    op('renameSavedPose', '$pose:0', 'Hello'),
    op('deleteSavedPose', '$pose:1'),
    op('resetPose'),
    undo,
    undo,
    redo,
    op('applySavedPose', 'nope'),
    ...click('pose', [10, 10]),
  ];
}

/** Bends parts with the bones, paints the weights, smooths and evens them out. */
function scriptWeights(): Step[] {
  return [
    op('bendLayer', 'LArm', 'skel'),
    at({ activeLayerId: 'LArm' }),
    ...drag('weights', [60, 82], [100, 82], {}, 6),
    wait(2000),
    brush({ mode: 'less', size: 20, strength: 0.6 }),
    ...drag('weights', [100, 82], [60, 80], {}, 4),
    brush({ mode: 'smooth', size: 40 }),
    ...drag('weights', [50, 70], [90, 90], {}, 4),
    brush({ mode: 'more', size: 25 }),
    ...drag('weights', [70, 80], [80, 84], { alt: true }, 2),
    // Ctrl+click picks the bone to paint.
    ...click('weights', [48, 82], { mod: true }),
    ...drag('weights', [48, 82], [60, 82], {}, 3),
    ...click('weights', [500, 500], { mod: true }),
    op('smoothActive'),
    op('normaliseActive'),
    ...ev3('weights', [80, 82]),
    // Pose it and paint where it bends.
    at({ activeLayerId: 'skel' }),
    ...drag('pose', [48, 82], [60, 150], {}, 4),
    at({ activeLayerId: 'LArm' }),
    ...drag('weights', [75, 100], [85, 120], {}, 4),
    undo,
    undo,
    redo,
    op('deleteBone', 'skel', 'handL', false),
    op('normaliseActive'),
    op('deleteBone', 'skel', 'armL', true),
    undo,
    at({ activeLayerId: 'Body' }),
    ...click('weights', [10, 10]),
    op('smoothActive'),
  ];
}

const ev3 = (tool: string, p: [number, number]): Step[] => [ev(tool, 'hover', p[0], p[1]), ev(tool, 'cancel', 0, 0)];

function written(): ScriptSpec[] {
  const out: ScriptSpec[] = [];
  const add = (name: string, doc: string, steps: Step[], choices: Record<string, string> = CH, ui = P) => out.push({ name, doc, ui, choices, steps });
  add('draw-parts', 'parts', scriptDraw(), CH, { frame: 0, activeLayerId: 'Body' });
  add('draw-parts-branch', 'parts', scriptDraw(), { 'rig.newPose': 'hold', 'rig.removeBone': 'branch' });
  add('draw-no-choices', 'parts', scriptDraw(), {}, { frame: 4, activeLayerId: null });
  add('pose-biped', 'biped', scriptPose(), CH, { frame: 0, activeLayerId: 'skel' });
  add('pose-biped-hold', 'biped', scriptPose(), { 'rig.newPose': 'hold', 'rig.removeBone': 'keep' }, { frame: 2, activeLayerId: null });
  add('pose-biped-unasked', 'biped', scriptPose(), {}, { frame: 0, activeLayerId: 'skel' });
  add('weights-biped', 'biped', scriptWeights(), CH, { frame: 0, activeLayerId: 'skel' });
  add('chain-tools', 'chain', [
    ...drag('pose', [115, 100], [130, 60], {}, 5),
    ...drag('pose', [60, 25], [90, 30], {}, 3),
    at({ frame: 8, activeLayerId: 'body' }),
    ...drag('weights', [50, 60], [70, 90], {}, 4),
    op('bendLayer', 'hand', 'rigA'),
    op('bendLayer', 'nope', 'rigA'),
    op('bendLayer', 'body', 'nope'),
    op('attachLayer', 'body', 'rigA', 'b3'),
    op('attachLayer', 'body', 'rigA', null),
    op('autoAttach'),
    op('autoAttach', 'plain1'),
    op('deleteBone', 'rigA', 'b2', false),
    undo,
    op('deleteBone', 'rigA', 'b2', true),
    op('deleteBone', 'rigA', 'b1', false),
    op('deleteBone', 'rigA', 'b3', false),
  ], CH, { frame: 6, activeLayerId: 'rigA' });
  add('kitchen-sink-tools', 'kitchen-sink', [
    ...drag('pose', [150, 90], [170, 70], {}, 4),
    op('mirrorCurrentPose'),
    op('savePose'),
    op('autoAttach'),
    op('bendLayer', '$layer:2', '$rig'),
    ...drag('bone', [10, 10], [60, 60], {}, 3),
    undo,
  ], CH, { frame: 0, activeLayerId: null });
  add('symbol-tools', 'symbol', [...drag('pose', [60, 60], [90, 30], {}, 3), op('resetPose'), op('mirrorCurrentPose'), op('autoAttach')], CH, { frame: 4, activeLayerId: null });
  add('puppet-tools', 'puppet', [...drag('pose', [100, 100], [130, 70], {}, 4), op('swapCurrentSides'), op('resetPose'), ...drag('bone', [10, 10], [60, 60], {}, 3)], CH, { frame: 3, activeLayerId: null });
  add('empty-ops', 'parts', [
    op('resetPose'),
    op('mirrorCurrentPose'),
    op('swapCurrentSides'),
    op('savePose'),
    op('autoAttach'),
    op('normaliseActive'),
    op('smoothActive'),
    op('bendLayer', 'Body', 'nope'),
    ...click('pose', [50, 50]),
    ...click('weights', [50, 50]),
    ...click('bone-remove', [50, 50]),
    cmd('addNextBone'),
    cmd('deleteSelected'),
    op('ensureRig'),
    op('ensureRig'),
    op('bendLayer', 'Body', 'l#9'),
    undo,
    undo,
  ], CH, { frame: 0, activeLayerId: 'Body' });
  return out;
}

const WALKS: { doc: string; seeds: number[]; count: number; ui: UiStart; choices: Record<string, string> }[] = [
  { doc: 'biped', seeds: [1, 2, 3, 4, 5, 6], count: 160, ui: { frame: 0, activeLayerId: 'skel' }, choices: CH },
  { doc: 'parts', seeds: [11, 12, 13], count: 160, ui: { frame: 0, activeLayerId: 'Body' }, choices: CH },
  { doc: 'chain', seeds: [21, 22], count: 140, ui: { frame: 3, activeLayerId: 'rigA' }, choices: { 'rig.newPose': 'hold', 'rig.removeBone': 'branch' } },
  { doc: 'biped', seeds: [31, 32], count: 140, ui: { frame: 2, activeLayerId: null }, choices: {} },
  { doc: 'puppet', seeds: [41], count: 100, ui: { frame: 0, activeLayerId: null }, choices: CH },
  { doc: 'symbol', seeds: [51], count: 80, ui: { frame: 2, activeLayerId: null }, choices: CH },
];
interface UiStart {
  frame: number;
  activeLayerId: string | null;
}

describe.skipIf(!run)('native rig ops goldens', () => {
  it('writes them', async () => {
    rmSync(OUT, { recursive: true, force: true });
    mkdirSync(OUT, { recursive: true });
    buildDocs();
    const specs = written();
    for (const w of WALKS) for (const seed of w.seeds) specs.push({ name: `walk-${w.doc}-${seed}`, doc: w.doc, ui: w.ui, choices: w.choices, walk: { seed, count: w.count } });
    const index: any[] = [];
    let total = 0;
    for (const spec of specs) {
      const { file, steps } = await runSpec(spec);
      writeFileSync(join(OUT, `script-${spec.name}.json.gz`), gzipSync(JSON.stringify(file) + '\n', { level: 9 }));
      index.push({ name: spec.name, steps });
      total += steps;
    }
    writeFileSync(join(OUT, 'index.json.gz'), gzipSync(JSON.stringify(index) + '\n', { level: 9 }));
    console.log(`rig ops goldens: ${specs.length} scripts, ${total} steps`);
  });
});

void FORMAT_VERSION;
void base;
