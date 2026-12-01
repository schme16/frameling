// @vitest-environment jsdom
/**
 * Reference runs for the native (Rust) registries and choices: src/core/owners.ts, src/core/registry.ts and
 * src/core/choices.ts, ported to native/crates/fl-doc/src/{owners,registry,choices}.rs.
 *
 * - `catalogue.json.gz`: everything the whole app registers (commands, help topics, panels, tools, choices), each in its own
 *   all*() order, with the plain fields, and for functions only whether they are there. `help-bodies.json.gz` is the words.
 * - `registry-scripts.json.gz`: scripts of registrations, removals and owners (hand-written and seeded random), with the four
 *   lists after every step, so ordering, replacing, the order sort, `railless` and owner undo are held.
 * - `choices.json.gz`: scripts of choices (hand-written and seeded random): what the asker was shown, what the teller and the
 *   weary notice were told, what the change listeners heard, what was saved, and what every function received, after every
 *   step. Promises are settled between steps, so the order is the one the app would see.
 * - `choices-pure.json`: planAsk over every combination, isWeary and wearyAnswer.
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/registry):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/registry.gen.test.ts
 */
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { loadRealApp } from './realApp';
import { describe, it, vi } from 'vitest';

const OUT = join(__dirname, '../../native/goldens/registry');
const run = process.env.NATIVE_GOLDENS === '1';

function write(name: string, data: unknown, gz = true): void {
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

/** Lets every pending promise run, so what a step set off has all happened before the next step. */
const flush = () => new Promise<void>((r) => setImmediate(r));

// ---------------------------------------------------------------- the catalogue

async function catalogue() {
  await loadRealApp();
  const reg = await import('../../src/core/registry');
  const choices = await import('../../src/core/choices');
  const { loadApp } = await import('../findability/app');
  await loadApp();
  const commands = reg.allCommands().map((c) => ({
    id: c.id, label: c.label, category: c.category, keys: c.keys, description: c.description, help: c.help, keywords: c.keywords,
    global: c.global, hidden: c.hidden, layers: c.layers,
    hasEnabled: !!c.enabled, hasReason: !!c.reason, hasChecked: !!c.checked,
  }));
  const help = reg.allHelp().map((t) => ({ id: t.id, title: t.title, summary: t.summary, body: t.body, section: t.section, keywords: t.keywords, media: t.media, order: t.order }));
  const panels = reg.allPanels().map((p) => ({ id: p.id, title: p.title, commandLabel: p.commandLabel, icon: p.icon, zone: p.zone, order: p.order, startsAway: p.startsAway, help: p.help }));
  const tools = reg.allTools().map((t) => ({
    id: t.id, label: t.label, commandLabel: t.commandLabel, icon: t.icon, key: t.key, layers: t.layers, order: t.order, group: t.group, groupAt: t.groupAt,
    stack: t.stack, slot: t.slot, help: t.help, railless: t.railless, cursor: t.cursor, hoverDrag: t.hoverDrag,
    hasOptions: !!t.options, hasDown: !!t.down, hasMove: !!t.move, hasUp: !!t.up, hasHover: !!t.hover, hasCancel: !!t.cancel, hasOverlay: !!t.overlay, hasOnKey: !!t.onKey, hasLeave: !!t.leave,
  }));
  const defs = choices.allChoices();
  const bodies: Record<string, string> = {};
  for (const t of reg.allHelp()) bodies[t.id] = reg.helpBody(t);
  // JSON drops what is undefined, which is how the Rust side reads a missing field.
  const plain = (x: unknown) => JSON.parse(JSON.stringify(x));
  return { cat: plain({ commands, help, panels, tools, choices: defs }), bodies };
}

// ---------------------------------------------------------------- registry scripts

type RegOp =
  | { op: 'cmd' | 'help'; id: string }
  | { op: 'panel' | 'tool'; id: string; order?: number; railless?: boolean }
  | { op: 'unreg'; kind: 'command' | 'panel' | 'tool'; id: string }
  | { op: 'owner'; name: string; steps: RegOp[] }
  | { op: 'remove'; name: string }
  | { op: 'undoer'; tag: string; throws?: boolean }
  | { op: 'who' }
  | { op: 'count'; name: string };

async function runRegistry(script: { name: string; steps: RegOp[] }) {
  vi.resetModules();
  const reg = await import('../../src/core/registry');
  const owners = await import('../../src/core/owners');
  let events: unknown[] = [];
  let version = 0;
  const seenTools: string[] = [];
  const exec = (o: RegOp): void => {
    version++;
    const v = `v${version}`;
    if (o.op === 'cmd') reg.registerCommand({ id: o.id, label: v, category: 'x', run: () => {} });
    else if (o.op === 'help') reg.registerHelp({ id: o.id, title: v, summary: 's', section: 'x' });
    else if (o.op === 'panel') reg.registerPanel({ id: o.id, title: v, icon: 'i', component: (() => null) as never, zone: 'left', order: o.order });
    else if (o.op === 'tool') {
      if (!seenTools.includes(o.id)) seenTools.push(o.id);
      reg.registerTool({ id: o.id, label: v, icon: 'i', layers: ['vector'], order: o.order, railless: o.railless });
    } else if (o.op === 'unreg') {
      if (o.kind === 'command') reg.unregisterCommand(o.id);
      else if (o.kind === 'panel') reg.unregisterPanel(o.id);
      else reg.unregisterTool(o.id);
    } else if (o.op === 'owner') owners.withOwner(o.name, () => o.steps.forEach(exec));
    else if (o.op === 'remove') events.push(['removed', o.name, owners.removeOwned(o.name)]);
    else if (o.op === 'undoer') {
      owners.ownedUndo(() => {
        events.push(['undo', o.tag]);
        if (o.throws) throw new Error('nope');
      });
    } else if (o.op === 'who') events.push(['who', owners.currentOwner()]);
    else if (o.op === 'count') events.push(['count', o.name, owners.ownedCount(o.name)]);
  };
  const log = [];
  for (const o of script.steps) {
    events = [];
    exec(o);
    log.push({
      events,
      commands: reg.allCommands().map((c) => `${c.id}:${c.label}`),
      help: reg.allHelp().map((c) => `${c.id}:${c.title}`),
      panels: reg.allPanels().map((c) => `${c.id}:${c.title}`),
      tools: reg.allTools().map((c) => `${c.id}:${c.label}`),
      toolGets: seenTools.map((id) => { const t = reg.getTool(id); return t ? `${id}:${t.label}` : null; }),
      current: owners.currentOwner(),
    });
  }
  return { ...script, log };
}

function registryScripts(): { name: string; steps: RegOp[] }[] {
  const s = (name: string, steps: RegOp[]) => ({ name, steps });
  const out = [
    s('commands keep their place when replaced', [{ op: 'cmd', id: 'a' }, { op: 'cmd', id: 'b' }, { op: 'cmd', id: 'a' }, { op: 'unreg', kind: 'command', id: 'a' }, { op: 'cmd', id: 'a' }]),
    s('panels sort by order, ties in registration order', [
      { op: 'panel', id: 'p1', order: 10 }, { op: 'panel', id: 'p2' }, { op: 'panel', id: 'p3', order: 50 }, { op: 'panel', id: 'p4', order: 5 }, { op: 'panel', id: 'p5', order: 50 },
      { op: 'panel', id: 'p2', order: 1 }, { op: 'panel', id: 'p3' }, { op: 'unreg', kind: 'panel', id: 'p4' }, { op: 'panel', id: 'p4', order: 5 },
    ]),
    s('tools leave out the railless and sort by order', [
      { op: 'tool', id: 't1', order: 3 }, { op: 'tool', id: 't2', railless: true }, { op: 'tool', id: 't3', order: 3 }, { op: 'tool', id: 't4', order: 2.5 }, { op: 'tool', id: 't5', railless: false, order: -1 },
      { op: 'tool', id: 't1', railless: true }, { op: 'tool', id: 't2' }, { op: 'unreg', kind: 'tool', id: 't3' }, { op: 'tool', id: 't3', order: 3 },
    ]),
    s('help topics', [{ op: 'help', id: 'h1' }, { op: 'help', id: 'h2' }, { op: 'help', id: 'h1' }]),
    s('an owner takes away what it added, newest first', [
      { op: 'cmd', id: 'keep' },
      { op: 'owner', name: 'f', steps: [{ op: 'cmd', id: 'c1' }, { op: 'panel', id: 'p1', order: 2 }, { op: 'tool', id: 't1' }, { op: 'help', id: 'h1' }, { op: 'undoer', tag: 'one' }, { op: 'undoer', tag: 'two' }] },
      { op: 'count', name: 'f' }, { op: 'remove', name: 'f' }, { op: 'count', name: 'f' }, { op: 'remove', name: 'f' },
    ]),
    s('no owner, no undo', [{ op: 'who' }, { op: 'undoer', tag: 'lost' }, { op: 'cmd', id: 'x' }, { op: 'count', name: 'f' }, { op: 'remove', name: 'f' }]),
    s('replaced by someone else, so the owner leaves it alone', [
      { op: 'owner', name: 'f', steps: [{ op: 'cmd', id: 'c' }, { op: 'panel', id: 'p' }, { op: 'tool', id: 't' }] },
      { op: 'cmd', id: 'c' }, { op: 'panel', id: 'p' }, { op: 'tool', id: 't' },
      { op: 'remove', name: 'f' },
    ]),
    s('owners nest and the outer comes back', [
      { op: 'owner', name: 'outer', steps: [{ op: 'who' }, { op: 'cmd', id: 'a' }, { op: 'owner', name: 'inner', steps: [{ op: 'who' }, { op: 'cmd', id: 'b' }] }, { op: 'who' }, { op: 'cmd', id: 'c' }] },
      { op: 'count', name: 'outer' }, { op: 'count', name: 'inner' }, { op: 'remove', name: 'inner' }, { op: 'remove', name: 'outer' },
    ]),
    s('one failing undo does not stop the rest', [
      { op: 'owner', name: 'f', steps: [{ op: 'cmd', id: 'a' }, { op: 'undoer', tag: 'bad', throws: true }, { op: 'cmd', id: 'b' }] },
      { op: 'remove', name: 'f' },
    ]),
    s('turned on again puts it all back', [
      { op: 'owner', name: 'f', steps: [{ op: 'cmd', id: 'a' }, { op: 'panel', id: 'p', order: 1 }] }, { op: 'remove', name: 'f' },
      { op: 'cmd', id: 'z' }, { op: 'owner', name: 'f', steps: [{ op: 'cmd', id: 'a' }, { op: 'panel', id: 'p', order: 1 }] },
    ]),
    s('an owner with no name owns nothing', [{ op: 'owner', name: '', steps: [{ op: 'who' }, { op: 'cmd', id: 'a' }, { op: 'undoer', tag: 'lost' }] }, { op: 'count', name: '' }, { op: 'remove', name: '' }]),
  ];
  // Seeded random ones.
  for (let seed = 1; seed <= 40; seed++) {
    const r = rng(seed * 7919);
    const pick = <T,>(xs: T[]): T => xs[Math.floor(r() * xs.length)];
    const ids = ['a', 'b', 'c', 'd', 'e', 'f'];
    const orders = [undefined, undefined, 0, 10, 50, 50, 100, -5, 2.5, 49.5];
    const owners = ['f1', 'f2', 'f3'];
    const one = (depth: number): RegOp => {
      const x = r();
      if (x < 0.2) return { op: 'cmd', id: pick(ids) };
      if (x < 0.4) return { op: 'panel', id: pick(ids), order: pick(orders) };
      if (x < 0.6) return { op: 'tool', id: pick(ids), order: pick(orders), railless: pick([undefined, undefined, true, false]) };
      if (x < 0.67) return { op: 'help', id: pick(ids) };
      if (x < 0.75) return { op: 'unreg', kind: pick(['command', 'panel', 'tool'] as const), id: pick(ids) };
      if (x < 0.88 && depth < 2) return { op: 'owner', name: pick(owners), steps: Array.from({ length: 1 + Math.floor(r() * 4) }, () => one(depth + 1)) };
      if (x < 0.96) return { op: 'remove', name: pick(owners) };
      return { op: 'count', name: pick(owners) };
    };
    out.push(s(`random ${seed}`, Array.from({ length: 30 }, () => one(0))));
  }
  return out;
}

// ---------------------------------------------------------------- choices scripts

type Step = { op: string; [k: string]: any };
type ChoiceScript = { name: string; saved: string | null; defs: any[]; watch?: string[]; steps: Step[] };

const option = (value: string, extra: object = {}) => ({ value, label: value.toUpperCase(), ...extra });
function def(id: string, extra: object = {}) {
  return { id, title: `Title ${id}`, question: `Question ${id}?`, options: [option('a'), option('b', { detail: 'the other' }), option('later', { once: true })], default: 'a', category: 'Test', ...extra };
}

async function runChoices(script: ChoiceScript) {
  vi.resetModules();
  let stored: string | null = script.saved;
  let events: unknown[] = [];
  const ev = (...e: unknown[]) => void events.push(e);
  vi.stubGlobal('localStorage', {
    getItem: (k: string) => {
      if (k !== 'frameling.choices.v1') throw new Error(`wrong key ${k}`);
      return stored;
    },
    setItem: (k: string, v: string) => {
      if (k !== 'frameling.choices.v1') throw new Error(`wrong key ${k}`);
      stored = v;
      ev('save', v);
    },
  });
  const ch = await import('../../src/core/choices');
  const ow = await import('../../src/core/owners');
  for (const d of script.defs) ch.registerChoice(JSON.parse(JSON.stringify(d)));

  const asks: { res: (r: { value: string; remember: boolean } | null) => void; done: boolean }[] = [];
  const asker = (d: any) => new Promise<{ value: string; remember: boolean } | null>((res) => {
    ev('ask', asks.length, d.id, d.highlight ?? null, d.options.map((o: any) => [o.value, !!o.once]));
    asks.push({ res, done: false });
  });
  const tells: { run: (v: string) => void }[] = [];
  const teller = (d: any, value: string, runIt: (v: string) => void, undo: (() => void) | undefined, notRemembered?: boolean) => {
    ev('tell', tells.length, d.id, value, !!undo, !!notRemembered);
    tells.push({ run: runIt });
  };
  const listeners = new Map<string, () => void>();
  let fired = new Set<string>();
  const picks: Record<string, (a: (string | undefined)[]) => string | undefined> = {
    first: (a) => a.find((x) => x !== undefined),
    last: (a) => [...a].reverse().find((x) => x !== undefined),
    none: () => undefined,
    join: (a) => a.filter((x) => x !== undefined).join('+'),
    fixed: () => 'a',
  };
  const askIndex = (k: number | string): number => {
    if (typeof k === 'number') return k;
    const open = asks.map((a, i) => (a.done ? -1 : i)).filter((i) => i >= 0);
    return k === 'first' ? (open[0] ?? -1) : (open[open.length - 1] ?? -1);
  };
  const watched = () => {
    const ids = [...ch.allChoices().map((d) => d.id), ...(script.watch ?? [])];
    return [...new Set(ids)].map((id) => [id, ch.rememberedChoice(id) ?? null, ch.currentChoice(id) ?? null]);
  };

  const log = [];
  for (let n = 0; n < script.steps.length; n++) {
    const st = script.steps[n];
    events = [];
    fired = new Set();
    try {
      switch (st.op) {
        case 'asker': ch.setChoiceAsker(st.on ? asker : null); break;
        case 'teller': ch.setGentleTeller(st.on ? teller : null); break;
        case 'notice': ch.setWearyNotice(st.on ? (d, v) => ev('notice', d.id, v) : null); break;
        case 'deferral':
          ch.setChoiceDeferral(st.ids === null ? null : (id) => { ev('defer', id); return st.ids === '*' || st.ids.includes(id); });
          break;
        case 'register': {
          const d = JSON.parse(JSON.stringify(st.def));
          if (st.owner !== undefined) ow.withOwner(st.owner, () => ch.registerChoice(d));
          else ch.registerChoice(d);
          break;
        }
        case 'removeOwned': ev('removed', st.owner, ow.removeOwned(st.owner)); break;
        case 'with': {
          const opts: any = {};
          if (st.matters !== undefined) opts.matters = st.matters;
          if (st.gently !== undefined) opts.gently = st.gently && typeof st.gently === 'object' ? (st.gently.undo ? { undo: () => ev('undo', n) } : {}) : st.gently;
          // The Rust port does not call it for a choice nobody defined (TypeScript passes undefined), so that call is left out of the log.
          ch.withChoice(st.id, (v) => { if (v !== undefined) ev('fn', n, v); }, opts);
          break;
        }
        case 'choose': void ch.choose(st.id).then((v) => ev('choose', n, v)); break;
        case 'askAgain':
          void ch.askAgain(st.id, st.startOn, st.without ? { without: st.without } : undefined).then((r) => ev('again', n, r ? [r.value, r.remember] : null));
          break;
        case 'answer': {
          const k = askIndex(st.ask);
          if (k < 0 || k >= asks.length || asks[k].done) ev('noask', st.ask);
          else {
            asks[k].done = true;
            asks[k].res(st.value === null ? null : { value: st.value, remember: !!st.remember });
          }
          break;
        }
        case 'tellerRun': tells[st.call]?.run(st.value); break;
        case 'set': ch.setChoice(st.id, st.value ?? undefined); break;
        case 'migrate':
          ch.migrateChoices(st.id, st.olds, (a) => { ev('pick', n, a.map((x) => x ?? null)); return picks[st.pick](a); });
          break;
        case 'reset': ch.resetChoices(); break;
        case 'usual': ev('usual', ch.setUsualAnswers()); break;
        case 'usualIds': ev('usualIds', ch.usualAnswerIds()); break;
        case 'forget': ch.forgetAnswers(st.ids); break;
        case 'askMeAgain': ch.askMeAgain(st.id); break;
        case 'canAsk': ev('canAsk', st.id, ch.canAsk(st.id)); break;
        case 'listen': {
          const stop = ch.onChoiceChange((id, value) => {
            ev('change', st.name, id, value ?? null);
            (st.reacts ?? []).forEach((r: any, j: number) => {
              const key = `${st.name}:${j}`;
              if (fired.has(key) || r.id !== id || (r.value !== undefined && r.value !== (value ?? null))) return;
              fired.add(key);
              ch.setChoice(r.set, r.to ?? undefined);
            });
          });
          listeners.set(st.name, stop);
          break;
        }
        case 'unlisten': listeners.get(st.name)?.(); break;
        case 'nothing': break;
        default: throw new Error(`unknown op ${st.op}`);
      }
    } catch (e) {
      ev('threw', n, (e as Error).message);
    }
    await flush();
    log.push({ events, state: watched() });
  }
  vi.unstubAllGlobals();
  return { ...script, log };
}

function choiceScripts(): ChoiceScript[] {
  const S = (name: string, defs: any[], steps: Step[], saved: string | null = null, watch?: string[]): ChoiceScript => ({ name, saved, defs, steps, watch });
  const on = (...ops: string[]) => ops.map((op) => ({ op, on: true }));
  const withA = (id = 'x', extra: object = {}) => ({ op: 'with', id, ...extra });
  const ans = (value: string | null, remember = false, ask: number | string = 'last') => ({ op: 'answer', ask, value, remember });
  const x = def('x');
  const y = def('y', { default: 'b', dismiss: 'a' });
  const out: ChoiceScript[] = [
    S('no asker: the default, never remembered', [x], [withA(), { op: 'choose', id: 'x' }, { op: 'canAsk', id: 'x' }, withA('x', { gently: true })]),
    S('asked, remembered, then instant', [x], [...on('asker'), withA(), ans('b', true), withA(), { op: 'choose', id: 'x' }, { op: 'canAsk', id: 'x' }]),
    S('asked, not remembered, asked again next time', [x], [...on('asker'), withA(), ans('b', false), withA(), ans('a', true), withA()]),
    S('a once answer is never remembered', [x], [...on('asker'), withA(), ans('later', true), withA(), ans('b', true)]),
    S('an answer that is not an option is remembered all the same', [x], [...on('asker'), withA(), ans('zzz', true), withA()]),
    S('closed without an answer uses the default', [x], [...on('asker'), withA(), ans(null), { op: 'choose', id: 'x' }, ans(null)]),
    S('closed without an answer uses dismiss', [y], [...on('asker'), withA('y'), ans(null), { op: 'choose', id: 'y' }, ans(null)]),
    S('weary after two closes, no teller: the answer is used without a sheet', [y], [...on('asker'), withA('y'), ans(null), withA('y'), ans(null), withA('y'), { op: 'choose', id: 'y' }, withA('y', { gently: true })]),
    S('weary with a notice, then a choose', [y], [...on('asker', 'notice'), withA('y'), ans(null), withA('y'), ans(null), { op: 'choose', id: 'y' }, withA('y'), { op: 'askMeAgain', id: 'y' }, withA('y')]),
    S('weary with a teller says it was not remembered', [y], [...on('asker', 'teller', 'notice'), withA('y'), ans(null), withA('y'), ans(null), withA('y', { gently: { undo: true } }), { op: 'tellerRun', call: 0, value: 'b' }, withA('y', { gently: true })]),
    S('an answer between closes starts the count again', [x], [...on('asker'), withA(), ans(null), withA(), ans('a', false), withA(), ans(null), withA(), ans(null), withA()]),
    S('mustAsk is never weary', [def('m', { mustAsk: true })], [...on('asker', 'teller', 'notice'), withA('m'), ans(null), withA('m'), ans(null), withA('m'), ans(null), withA('m', { gently: true }), { op: 'choose', id: 'm' }]),
    S('silent: default, no question', [def('s', { silent: true })], [...on('asker'), withA('s'), { op: 'choose', id: 's' }, { op: 'canAsk', id: 's' }, { op: 'set', id: 's', value: 'b' }, withA('s')]),
    S('deferral holds questions without remembering', [x, def('y2')], [
      ...on('asker'), { op: 'deferral', ids: ['x'] }, withA('x'), { op: 'choose', id: 'x' }, { op: 'canAsk', id: 'x' }, withA('y2'), ans('b', true),
      { op: 'deferral', ids: '*' }, withA('x'), { op: 'canAsk', id: 'y2' }, { op: 'deferral', ids: null }, withA('x'), ans('b', true),
    ]),
    S('deferral is asked about only when it can matter', [def('s', { silent: true }), x], [{ op: 'deferral', ids: '*' }, withA('s'), withA('x'), ...on('asker'), withA('s'), { op: 'set', id: 'x', value: 'a' }, withA('x'), { op: 'canAsk', id: 's' }, { op: 'choose', id: 'x' }]),
    S('does not matter: usual, nothing asked', [x], [...on('asker'), withA('x', { matters: false }), withA('x', { matters: true }), ans('a', true), withA('x', { matters: false })]),
    S('gently with a teller: toast and remembered', [x], [...on('asker', 'teller'), withA('x', { gently: true }), withA('x', { gently: true }), { op: 'tellerRun', call: 0, value: 'b' }, { op: 'tellerRun', call: 5, value: 'b' }]),
    S('gently with an undo', [x], [...on('asker', 'teller'), withA('x', { gently: { undo: true } }), withA('y', { gently: { undo: false } }), { op: 'tellerRun', call: 0, value: 'b' }]),
    S('gently without a teller: a sheet', [x], [...on('asker'), withA('x', { gently: true }), ans('b', true), withA('x', { gently: { undo: true } })]),
    S('gently and mustAsk: still a sheet', [def('m', { mustAsk: true })], [...on('asker', 'teller'), withA('m', { gently: true }), ans('b', true)]),
    S('gently with matters false: usual, no toast', [x], [...on('asker', 'teller'), withA('x', { gently: true, matters: false }), withA('x', { gently: false })]),
    S('gently without an asker: usual', [x], [...on('teller'), withA('x', { gently: true }), withA('x', { gently: true })]),
    S('gently, a remembered answer wins', [x], [...on('asker', 'teller'), { op: 'set', id: 'x', value: 'b' }, withA('x', { gently: true })]),
    S('pending: a second ask waits on the same answer', [x], [...on('asker'), withA(), { op: 'choose', id: 'x' }, withA(), { op: 'answer', ask: 'last', value: 'b', remember: true }, withA()]),
    S('pending: closed for everyone', [y], [...on('asker'), withA('y'), { op: 'choose', id: 'y' }, withA('y'), ans(null), withA('y')]),
    S('pending: two different choices at once, answered the other way round', [x, y], [...on('asker'), withA('x'), withA('y'), ans('b', true, 1), ans('a', true, 0)]),
    S('pending: answered by set before the person answers', [x], [...on('asker'), withA('x'), { op: 'set', id: 'x', value: 'b' }, { op: 'choose', id: 'x' }, ans('a', true), withA('x')]),
    S('pending: answering twice does nothing', [x], [...on('asker'), withA('x'), ans('a', true), ans('b', true), ans('b', true, 0)]),
    S('pending: the asker taken away while one is open', [x], [...on('asker'), withA('x'), { op: 'asker', on: false }, withA('x'), { op: 'choose', id: 'x' }, ans('b', true)]),
    S('choose for a choice nobody made', [x], [{ op: 'choose', id: 'nope' }, ...on('asker'), withA('nope'), withA('x')]),
    S('migrate: folds old answers into a new choice', [def('new')], [
      { op: 'migrate', id: 'new', olds: ['o1', 'o2'], pick: 'first' },
      { op: 'set', id: 'o2', value: 'b' }, { op: 'set', id: 'keep', value: 'a' }, { op: 'migrate', id: 'new', olds: ['o1', 'o2', 'o3'], pick: 'join' },
      { op: 'set', id: 'o1', value: 'a' }, { op: 'migrate', id: 'new', olds: ['o1'], pick: 'first' },
      { op: 'set', id: 'o1', value: 'b' }, { op: 'set', id: 'new', value: undefined }, { op: 'migrate', id: 'new', olds: ['o1'], pick: 'none' },
    ], null, ['new', 'o1', 'o2']),
    S('migrate: the new answer stays when there is one, and the old ones go', [def('new')], [
      { op: 'set', id: 'new', value: 'a' }, { op: 'set', id: 'o1', value: 'b' }, { op: 'set', id: 'o2', value: 'b' }, { op: 'migrate', id: 'new', olds: ['o1', 'o2'], pick: 'fixed' },
    ], null, ['new', 'o1', 'o2']),
    S('migrate: last, and told about it', [def('new')], [
      { op: 'listen', name: 'L' }, { op: 'set', id: 'o1', value: 'a' }, { op: 'set', id: 'o2', value: 'b' }, { op: 'migrate', id: 'new', olds: ['o1', 'o2'], pick: 'last' },
    ], '{"p":"q","o3":"c"}', ['new', 'o1', 'o2', 'o3', 'p']),
    S('usual answers, then forget them', [x, y, def('m', { mustAsk: true }), def('s', { silent: true }), def('z')], [
      { op: 'set', id: 'z', value: 'b' }, { op: 'usualIds' }, { op: 'usual' }, { op: 'usualIds' }, { op: 'forget', ids: ['x', 'm'] }, { op: 'usualIds' }, { op: 'forget', ids: [] },
    ]),
    S('usual answers tell the listeners', [x, y], [{ op: 'listen', name: 'L' }, { op: 'usual' }, { op: 'forget', ids: ['x'] }, { op: 'reset' }]),
    S('askAgain: nothing to ask with', [x], [{ op: 'askAgain', id: 'x' }, ...on('asker'), { op: 'askAgain', id: 'nope' }]),
    S('askAgain: the whole sheet, remembered answer or not', [x], [...on('asker'), { op: 'set', id: 'x', value: 'b' }, { op: 'askAgain', id: 'x' }, ans('a', true)]),
    S('askAgain: start on, and without', [x], [...on('asker'), { op: 'askAgain', id: 'x', startOn: 'b' }, ans('b', false), { op: 'askAgain', id: 'x', without: ['b'] }, ans('a', true), { op: 'askAgain', id: 'x', without: ['a', 'b', 'later'], startOn: 'a' }, ans(null), { op: 'askAgain', id: 'x', startOn: '' }]),
    S('askAgain with a highlighted choice', [def('h', { highlight: 'b' })], [...on('asker'), { op: 'askAgain', id: 'h' }, { op: 'askAgain', id: 'h', startOn: 'a' }, withA('h')]),
    S('askAgain forgets the closes only when answered', [y], [...on('asker'), withA('y'), ans(null), withA('y'), ans(null), { op: 'askAgain', id: 'y' }, ans(null), withA('y'), { op: 'askAgain', id: 'y' }, ans('b', false), withA('y'), ans(null)]),
    S('askMeAgain', [y], [...on('asker', 'notice'), withA('y'), ans(null), withA('y'), ans(null), withA('y'), { op: 'askMeAgain', id: 'y' }, withA('y'), ans('b', true)]),
    S('reset forgets answers and closes', [y], [...on('asker'), withA('y'), ans(null), withA('y'), ans(null), { op: 'set', id: 'y', value: 'b' }, { op: 'reset' }, withA('y'), ans('b', true)]),
    S('owner removal brings back the earlier choice', [], [
      { op: 'register', def: def('c', { title: 'first' }) }, { op: 'register', def: def('c', { title: 'second', default: 'b' }), owner: 'f' }, { op: 'listen', name: 'L' },
      { op: 'canAsk', id: 'c' }, { op: 'removeOwned', owner: 'f' }, { op: 'removeOwned', owner: 'f' },
    ], null, ['c']),
    S('owner removal takes the choice away when nothing was before', [], [
      { op: 'register', def: def('c', { default: 'b' }), owner: 'f' }, withA('c'), { op: 'removeOwned', owner: 'f' }, withA('c'), { op: 'choose', id: 'c' },
    ], null, ['c']),
    S('owner removal leaves a choice someone else replaced', [], [
      { op: 'register', def: def('c', { title: 'one' }) }, { op: 'register', def: def('c', { title: 'two' }), owner: 'f' }, { op: 'register', def: def('c', { title: 'three' }), owner: 'g' },
      { op: 'removeOwned', owner: 'f' }, { op: 'removeOwned', owner: 'g' }, { op: 'askAgain', id: 'c' },
    ], null, ['c']),
    S('owners unwind newest first, each putting back what it replaced', [], [
      { op: 'register', def: def('c', { title: 'base', default: 'a' }) }, { op: 'register', def: def('c', { title: 'f', default: 'b' }), owner: 'f' }, { op: 'register', def: def('d'), owner: 'f' },
      { op: 'listen', name: 'L' }, { op: 'removeOwned', owner: 'f' },
    ], null, ['c', 'd']),
    S('a registered choice with its own answer saved', [], [{ op: 'register', def: def('c', { default: 'b' }), owner: 'f' }, withA('c'), { op: 'removeOwned', owner: 'f' }, withA('c')], '{"c":"a"}', ['c']),
    S('listener: told of every change, only what changed', [x, y], [
      { op: 'listen', name: 'A' }, { op: 'set', id: 'x', value: 'a' }, { op: 'set', id: 'x', value: 'a' }, { op: 'set', id: 'x', value: 'b' }, { op: 'set', id: 'x', value: null }, { op: 'set', id: 'x', value: null },
      { op: 'set', id: 'y', value: 'a' }, { op: 'reset' }, { op: 'reset' },
    ]),
    S('listener: two listeners, one stops', [x], [{ op: 'listen', name: 'A' }, { op: 'listen', name: 'B' }, { op: 'set', id: 'x', value: 'a' }, { op: 'unlisten', name: 'A' }, { op: 'set', id: 'x', value: 'b' }, { op: 'unlisten', name: 'B' }, { op: 'set', id: 'x', value: 'a' }]),
    S('listener: a change made by a listener is heard once, not repeated', [x, y], [
      { op: 'listen', name: 'A', reacts: [{ id: 'x', value: 'b', set: 'y', to: 'a' }] }, { op: 'listen', name: 'B', reacts: [{ id: 'y', set: 'x', to: 'a' }] },
      { op: 'set', id: 'x', value: 'b' }, { op: 'set', id: 'x', value: 'b' }, { op: 'set', id: 'x', value: null },
    ]),
    S('listener: a listener that changes the very choice it heard (nested check)', [x], [
      { op: 'listen', name: 'A', reacts: [{ id: 'x', value: 'b', set: 'x', to: 'a' }] }, { op: 'listen', name: 'B' }, { op: 'set', id: 'x', value: 'b' },
    ]),
    S('listener: a listener added by registering later hears only what comes after', [x], [{ op: 'set', id: 'x', value: 'a' }, { op: 'listen', name: 'A' }, { op: 'set', id: 'x', value: 'b' }, { op: 'reset' }]),
    S('listener: answers from the sheet and the toast are heard', [x], [...on('asker', 'teller'), { op: 'listen', name: 'A' }, withA('x'), ans('b', true), { op: 'set', id: 'x', value: null }, withA('x', { gently: true })]),
    S('saved answers carry over, including ones nobody defined', [x], [withA(), withA('keep'), { op: 'set', id: 'x', value: 'b' }], '{"x":"a","keep":"zz","other":"o"}', ['keep', 'other']),
    S('saved with junk: not JSON', [x], [withA(), { op: 'set', id: 'x', value: 'b' }], '{not json', []),
    S('saved with an empty string', [x], [withA(), { op: 'set', id: 'x', value: 'b' }], '', []),
    S('saved with nothing', [x], [withA(), { op: 'set', id: 'x', value: 'b' }, { op: 'set', id: 'x', value: null }], null, []),
    S('save writes keys in the order answers came', [x, y, def('z')], [{ op: 'set', id: 'z', value: 'a' }, { op: 'set', id: 'x', value: 'a' }, { op: 'set', id: 'z', value: 'b' }, { op: 'set', id: 'y', value: 'b' }, { op: 'set', id: 'x', value: null }, { op: 'set', id: 'x', value: 'b' }], '{"y":"a","q":"w"}', ['q']),
    S('save escapes what JSON escapes', [x], [{ op: 'set', id: 'we"ird\\id', value: 'a "q" \n \t \u0001 é \u{1f600}' }, { op: 'set', id: 'x', value: '</script>' }], null, ['we"ird\\id']),
    S('weary tells the teller with the undo, and a teller run changes nothing remembered', [y], [
      ...on('asker', 'teller'), withA('y'), ans(null), withA('y'), ans(null), withA('y', { gently: { undo: true } }), { op: 'tellerRun', call: 0, value: 'b' }, withA('y', { gently: { undo: false } }),
    ]),
    S('a def with a highlight and weary uses dismiss', [def('h', { highlight: 'b', dismiss: 'later' })], [...on('asker', 'notice'), withA('h'), ans(null), withA('h'), ans(null), withA('h'), { op: 'choose', id: 'h' }]),
    S('weary only counts the sheet for that choice', [x, y], [...on('asker'), withA('x'), ans(null), withA('y'), ans(null), withA('x'), ans(null), withA('x'), withA('y')]),
  ];
  // Seeded random ones.
  const pool = [def('c1'), def('c2', { default: 'b', dismiss: 'a' }), def('c3', { mustAsk: true }), def('c4', { silent: true }), def('c5', { highlight: 'b' }), def('c6', { default: 'later', dismiss: 'b' })];
  for (let seed = 1; seed <= 60; seed++) {
    const r = rng(seed * 104729);
    const pick = <T,>(xs: T[]): T => xs[Math.floor(r() * xs.length)];
    const all = pool.map((d) => d.id).concat(['nope', 'late']);
    // Mostly a few choices, so the same one is asked, closed and asked again.
    const hot = ['c1', 'c2', 'c1', 'c2', 'c3', 'c5'];
    const pickId = () => (r() < 0.8 ? pick(hot) : pick(all));
    const vals = ['a', 'b', 'later', 'zz'];
    const steps: Step[] = [];
    if (r() < 0.85) steps.push({ op: 'asker', on: true });
    if (r() < 0.5) steps.push({ op: 'teller', on: true });
    if (r() < 0.5) steps.push({ op: 'notice', on: true });
    if (r() < 0.3) steps.push({ op: 'listen', name: 'L1', reacts: r() < 0.5 ? [{ id: pickId(), value: pick(vals), set: pickId(), to: pick([...vals, null]) }] : [] });
    for (let i = 0; i < 28; i++) {
      const x = r();
      if (x < 0.22) steps.push({ op: 'with', id: pickId(), ...(r() < 0.2 ? { matters: false } : {}), ...(r() < 0.35 ? { gently: pick([true, { undo: true }, { undo: false }, false]) } : {}) });
      else if (x < 0.30) steps.push({ op: 'choose', id: pickId() });
      else if (x < 0.52) steps.push({ op: 'answer', ask: pick(['last', 'first', 'last', 'last', 'first', 'last', 0, 1]), value: pick([null, null, null, 'a', 'b', 'later', 'zz']), remember: r() < 0.6 });
      else if (x < 0.58) steps.push({ op: 'askAgain', id: pickId(), ...(r() < 0.4 ? { startOn: pick(vals) } : {}), ...(r() < 0.3 ? { without: [pick(vals)] } : {}) });
      else if (x < 0.64) steps.push({ op: 'set', id: pickId(), value: pick([...vals, null]) });
      else if (x < 0.67) steps.push({ op: 'asker', on: r() < 0.7 });
      else if (x < 0.70) steps.push({ op: 'teller', on: r() < 0.6 });
      else if (x < 0.72) steps.push({ op: 'notice', on: r() < 0.6 });
      else if (x < 0.75) steps.push({ op: 'deferral', ids: pick([null, '*', [pickId()], [pickId(), pickId()]]) });
      else if (x < 0.78) steps.push({ op: 'askMeAgain', id: pickId() });
      else if (x < 0.80) steps.push({ op: 'tellerRun', call: pick([0, 1, 2]), value: pick(vals) });
      else if (x < 0.82) steps.push({ op: 'usual' });
      else if (x < 0.84) steps.push({ op: 'forget', ids: [pickId(), pickId()] });
      else if (x < 0.86) steps.push({ op: 'reset' });
      else if (x < 0.88) steps.push({ op: 'migrate', id: pickId(), olds: [pickId(), pickId()], pick: pick(['first', 'last', 'none', 'join', 'fixed']) });
      else if (x < 0.91) steps.push({ op: 'register', def: { ...pick(pool), title: `r${i}`, default: pick(vals) }, ...(r() < 0.6 ? { owner: pick(['f', 'g']) } : {}) });
      else if (x < 0.93) steps.push({ op: 'register', def: def('late', { default: pick(vals) }), ...(r() < 0.6 ? { owner: pick(['f', 'g']) } : {}) });
      else if (x < 0.96) steps.push({ op: 'removeOwned', owner: pick(['f', 'g']) });
      else if (x < 0.98) steps.push({ op: 'listen', name: `L${i}`, reacts: r() < 0.6 ? [{ id: pickId(), set: pickId(), to: pick([...vals, null]) }] : [] });
      else steps.push({ op: 'unlisten', name: pick(['L1', `L${i - 3}`, `L${i - 6}`]) });
    }
    const saved = r() < 0.3 ? JSON.stringify(Object.fromEntries([[pickId(), pick(vals)], [pickId(), pick(vals)]])) : null;
    out.push(S(`random ${seed}`, pool.filter(() => r() < 0.85), steps, saved, ['late', 'nope']));
  }
  return out;
}

function pureChoices() {
  return import('../../src/core/choices').then((ch) => {
    const plans = [];
    for (let m = 0; m < 128; m++) {
      for (const weary of [false, true, undefined]) {
        const f = { remembered: !!(m & 1), canAsk: !!(m & 2), silent: !!(m & 4), matters: !!(m & 8), gently: !!(m & 16), mustAsk: !!(m & 32), canTell: !!(m & 64), ...(weary === undefined ? {} : { weary }) };
        plans.push({ facts: { ...f, weary: weary ?? false }, plan: ch.planAsk(f) });
      }
    }
    const defs: (object | undefined)[] = [undefined, {}, { mustAsk: true }, { silent: true }, { mustAsk: true, silent: true }, { mustAsk: false, silent: false }];
    const weary: object[] = [];
    for (const closed of [0, 1, 2, 3, 10]) defs.forEach((d, i) => weary.push({ closed, def: i, weary: ch.isWeary(closed, d as never) }));
    const answers = [{}, { default: 'a' }, { dismiss: 'b', default: 'a' }, { dismiss: '', default: 'a' }].map((d) => ({ def: d, answer: ch.wearyAnswer(d as never) }));
    return { plans, weary, answers, wearyAfter: ch.WEARY_AFTER };
  });
}

// ---------------------------------------------------------------- run

describe.skipIf(!run)('registry goldens', () => {
  it('writes them', async () => {
    rmSync(OUT, { recursive: true, force: true });
    mkdirSync(OUT, { recursive: true });

    const { cat, bodies } = await catalogue();
    write('catalogue', cat);
    write('help-bodies', bodies);

    const rs = [];
    for (const s of registryScripts()) rs.push(await runRegistry(s));
    write('registry-scripts', rs);

    const cs = [];
    for (const s of choiceScripts()) cs.push(await runChoices(s));
    write('choices', cs);

    write('choices-pure', await pureChoices(), false);
  }, 600_000);
});
