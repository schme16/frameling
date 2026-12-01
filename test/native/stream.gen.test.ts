// @vitest-environment jsdom
/**
 * Reference runs for the native (Rust) streaming logic, `native/crates/fl-stream`: the text cleaner, the gate, votes, the guessing
 * game, the prompt jar and the dares. Every case is run through today's functions and the result written beside its input, so
 * `native/crates/fl-stream/tests/stream.rs` can be held to them:
 *
 *   text.json.gz    cleanChatText, cleanDisplayName, cleanReviewText, cleanReviewerName, withoutLinksAndMentions
 *   gate.json.gz    whole sessions of the audience gate on a fake clock (submit, queue, kill, doors, strictness, lasting runs)
 *   votes.json.gz   cleanSetup, percents, outcomeOf, optionIndex, cleanVoter, and whole votes with a fixed salt
 *   guess.json.gz   normalise, matchGuess over many pairs, editDistance, sounds, warmth, whole rounds with a fixed salt
 *   jar.json.gz     the pace, same words, can-add, pick, paste, stored, turn-away, and whole jar sessions
 *   dares.json.gz   the lengths, the cleaners, the seeded random source, the shapes, the gift layer
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/stream):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/stream.gen.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, expect, it } from 'vitest';
import { cleanChatText, cleanDisplayName, cleanReviewText, cleanReviewerName, withoutLinksAndMentions } from '../../src/audience/cleanText';
import { createGate, limitsFor, refusal, type AudienceActionDef, type Gate, type Verdict } from '../../src/audience/gate';
import { setUidSource } from '../../src/core/doc';
import { cleanSetup as cleanVoteSetup, cleanVoter, createVote, optionIndex, outcomeOf, percents, type Ways } from '../../src/votes/tally';
import { editDistance, letterCounts, matchGuess, normalise, slack, sounds, warmthOf } from '../../src/guess/match';
import { cleanPlayer, cleanSetup as cleanRoundSetup, createRound, took } from '../../src/guess/round';
import { DRAW_WORDS, KNOWN_EXTRA, pickWord } from '../../src/guess/words';
import { canAdd, cleanPrompt, fromStored, paceLeft, paceMs, pickSlip, promptsFromText, sameWords } from '../../src/promptjar/logic';
import { turnAway } from '../../src/promptjar/actions';
import { addToJar, emptyJar, jar, noteFull, passOn, pullOne, pullSlip, putBack, wouldAdd, dropFromMemory } from '../../src/promptjar/jar';
import { cleanMessage } from '../../src/streamdoor/actions';
import { addGiftLayer, applyNudge, blobPath, dropShape, ellipsePath, giftProblem, googlyShapes, heartPath, nudgeStep, nudgeTarget, seeded, smoothClosed, splatShapes, starPath, trianglePath, wobblePoint, wobbleSetup, wobbleShapes, wobbleTarget, DROP_KINDS } from '../../src/dares/draw';
import { CHALLENGES, cleanChallenge, cleanCountdown, dareMs, viewDares, drawingDares } from '../../src/dares/catalogue';

const OUT = join(__dirname, '../../native/goldens/stream');
const run = process.env.NATIVE_GOLDENS === '1';
const write = (name: string, value: unknown) => {
  mkdirSync(OUT, { recursive: true });
  writeFileSync(join(OUT, name), gzipSync(Buffer.from(JSON.stringify(value)), { level: 9 }));
};

/** A small seeded random source, so the generated cases are the same every run. */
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

/** JSON has no undefined, no NaN, no -0: say so out loud rather than lose a value quietly. */
const clean = <T,>(v: T): T => JSON.parse(JSON.stringify(v, (_k, x) => (typeof x === 'number' && !Number.isFinite(x) ? `NONFINITE:${x}` : x)));

// ---------------------------------------------------------------------------------------------------------------------

const WORDS_IN = [
  'hello', 'Hello there!!', '  spaced   out   words  ', 'a cat', 'check https://example.com/x?y=1 out', 'www.thing.org is cool', 'go to twitch.tv/somebody', 'visit example.com now', 'nothing.xyz', 'foo.bar baz',
  '@someone hi', 'hi @a_b9 and @c', 'emoji 😀 and ☃ and ★ here', 'tabs\tand\nnewlines\r\nhere', 'aaaaaaaaa', 'wooooow cool!!!!!!', '....', '!!!', '', '   ', '12345', 'ÀÉÎ accents ñ', 'é combining', 'zero​width‏marks', 'rtl ‮evil‬ text',
  'a'.repeat(500), 'word '.repeat(120), 'quote "marks" and \'single\' and ’curly’', 'brackets [x] {y} <z> (ok)', 'math 1+1=2 & 5%', 'hash #tag $money *star* /slash~tilde', '日本語のテキスト', 'Привет мир', '🙂🙂🙂', 'x😀y😀z', 'a b　c', 'end with dot.com', 'HTTP://UPPER.COM/A', 'mailto:x@y.com', 'ftp://a.b', 'one.two.three.com/four', 'a.co', 'wwwx.test', 'www.', 'WWW.Example.COM',
  'ſ and K', 'tab\u000bvt\u000cff', 'nbsp   many',
];
const WORDS_OBJ = [{ text: 'from an object' }, { text: 5 }, { name: 'x' }, ['array'], null, undefined, 42, true, { text: 'spaced   obj ' }];
const NAMES_IN = ['Ann', 'ann_99', 'Jo-Anne', "O'Brien", 'Mr. Smith', '  .padded.  ', '__dunder__', 'Zoë', 'Åsa', 'ナナ', 'Привет', 'á̂̃̄̅b', 'x😀y', 'https://evil.com', '@someone', 'name@host', 'aaaaaaaa', 'a b  c', '...', '', 'n'.repeat(60), 'tab\tname', 'rtl‮name', '   ', 'Ünïcödé', 'a-b_c.d'];
const REVIEW_IN = ['see https://example.com ok', '👍 great', 'line1\r\nline2\rline3', 'many\n\n\n\n\n\nlines', 'x'.repeat(100), 'hidden\u0000\u0007chars​ here', 'rtl‮word', '', '   ', 'a'.repeat(30) + ' b', 'trim me   ', '\u0000\u0001', 'wide ' + 'y'.repeat(400)];

function textGolden() {
  const cases = {
    chat: [...WORDS_IN, ...WORDS_OBJ].flatMap((raw) => [10, 40, 80].map((max) => ({ raw, max, out: clean(cleanChatText(raw, max)) }))),
    names: [...NAMES_IN, ...WORDS_OBJ].flatMap((raw) => [{ raw, max: 25, out: clean(cleanDisplayName(raw)) }, { raw, max: 6, out: clean(cleanDisplayName(raw, 6)) }]),
    review: [...REVIEW_IN, ...WORDS_OBJ].flatMap((raw) => [{ raw, max: 20, out: clean(cleanReviewText(raw, 20)) }, { raw, max: 200, out: clean(cleanReviewText(raw, 200)) }]),
    reviewer: [...NAMES_IN, ...WORDS_OBJ].map((raw) => ({ raw, out: cleanReviewerName(raw) })),
    links: WORDS_IN.map((raw) => ({ raw, out: withoutLinksAndMentions(raw) })),
    message: [...WORDS_IN, ...WORDS_OBJ].map((raw) => ({ raw, out: clean(cleanMessage(raw)) })),
  };
  write('text.json.gz', cases);
}

// ---------------------------------------------------------------------------------------------------------------------
// The gate

type Spec = string;

interface GateOp {
  op: string;
  [k: string]: unknown;
}

const SPECS: Record<Spec, Omit<AudienceActionDef<unknown>, 'run'> & { lasting?: boolean; throws?: boolean; notReady?: boolean }> = {
  plain: { id: 'quill.cheer', label: 'Quill cheers', kind: 'quill', cooldown: 8000 },
  plain2: { id: 'quill.hop', label: 'Quill hops', kind: 'quill', cooldown: 8000 },
  other: { id: 'view.flip', label: 'Flip', kind: 'view', cooldown: 3000 },
  nocool: { id: 'door.message', label: 'Show a message', kind: 'door' },
  words: { id: 'jar.words', label: 'Add words', kind: 'jar', cooldown: 1000, parse: (raw: unknown) => (typeof raw === 'string' && raw.trim() ? raw.trim() : null) },
  bulk: { id: 'vote.cast', label: 'Cast a vote', kind: 'vote', cooldown: 0, bulk: true, parse: (raw: unknown) => (raw && typeof raw === 'object' ? (raw as object) : null) },
  bulkplain: { id: 'guess.send', label: 'Send a guess', kind: 'guess', cooldown: 0, bulk: true },
  draw: { id: 'dare.googly', label: 'Googly eyes', kind: 'dare-draw', cooldown: 25000, touchesDrawing: true },
  drawLasting: { id: 'dare.colour', label: 'Colour roulette', kind: 'dare-draw2', cooldown: 25000, touchesDrawing: true, lasting: true },
  lasting: { id: 'dare.flip', label: 'Flip the view', kind: 'dare-view', cooldown: 45000, lasting: true },
  refuser: { id: 'vote.refuse', label: 'Refuser', kind: 'refuse', cooldown: 0, parse: () => refusal('closed') },
  coolrefuser: { id: 'jar.refuse', label: 'Cool refuser', kind: 'refuse2', cooldown: 0, parse: () => refusal('channel-wait', { reason: 'cooldown', retryInMs: 1234.6 }) },
  badrefusal: { id: 'jar.badword', label: 'Bad word', kind: 'refuse3', cooldown: 0, parse: () => refusal('Not OK!') },
  throws: { id: 'x.throws', label: 'Throws', kind: 'broken', cooldown: 0, throws: true },
  notready: { id: 'vote.notready', label: 'Not ready', kind: 'notready', cooldown: 0, notReady: true },
  parsethrows: { id: 'x.parsethrows', label: 'Parse throws', kind: 'broken2', cooldown: 0, parse: () => { throw new Error('no'); } },
};

// Promises settle on a microtask, so the sessions run one after another with a flush between steps.
async function gateSessionAsync(ops: GateOp[]) {
  // The same as gateSession, but each step waits a tick so a settled promise has told the gate before the digest.
  let now = 1_000_000;
  const timers: { at: number; fn: () => void; dead: boolean }[] = [];
  let strict = 'balanced';
  let runN = 0;
  const log: unknown[] = [];
  const settlers = new Map<number, { resolve: () => void; reject: () => void }>();
  const gate: Gate = createGate({
    now: () => now,
    later: (fn, ms) => {
      const t = { at: now + ms, fn, dead: false };
      timers.push(t);
      return () => {
        t.dead = true;
      };
    },
    limits: () => limitsFor(strict),
    edit: () => undefined,
  });
  const offs = new Map<string, () => void>();
  const register = (spec: Spec) => {
    const s = SPECS[spec];
    const def: AudienceActionDef<unknown> = {
      ...s,
      ready: s.notReady ? () => false : undefined,
      run: (payload, ctx) => {
        const n = ++runN;
        log.push({ run: s.id, n, payload: payload === undefined ? null : payload, edit: typeof ctx.edit === 'function' });
        if (s.throws) throw new Error('boom');
        if (s.lasting) {
          ctx.signal.addEventListener('abort', () => log.push({ abort: n }), { once: true });
          return new Promise<void>((resolve, reject) => settlers.set(n, { resolve, reject }));
        }
      },
    };
    offs.set(s.id, gate.registerAction(def));
  };
  const advance = (to: number) => {
    for (;;) {
      const live = timers.filter((t) => !t.dead && t.at <= to).sort((a, b) => a.at - b.at);
      if (!live.length) break;
      const t = live[0];
      t.dead = true;
      now = Math.max(now, t.at);
      t.fn();
    }
    now = Math.max(now, to);
  };
  const digest = () => {
    const s = gate.snapshot();
    return {
      on: s.on,
      drawingAllowed: s.drawingAllowed,
      queue: s.queue,
      running: s.running,
      counts: s.counts,
      limits: s.limits,
      doors: s.doors,
      actions: s.actions.map((a) => ({ id: a.id, label: a.label, kind: a.kind, cooldown: a.cooldown, touchesDrawing: a.touchesDrawing, available: a.available, enabled: a.enabled, takesDetails: a.takesDetails, bulk: a.bulk, ready: a.ready })),
    };
  };
  const steps: unknown[] = [];
  for (const o of ops) {
    let verdict: Verdict | null = null;
    switch (o.op) {
      case 'register':
        register(o.spec as string);
        break;
      case 'unregister':
        offs.get(o.id as string)?.();
        break;
      case 'door': {
        const id = o.id as string;
        offs.set(`door:${id}`, gate.registerDoor({ id, label: `Door ${id}`, open: () => log.push({ door: id, open: true }), close: () => log.push({ door: id, open: false }) }));
        break;
      }
      case 'undoor':
        offs.get(`door:${o.id as string}`)?.();
        break;
      case 'on':
        gate.setOn(o.v as boolean);
        break;
      case 'drawing':
        gate.setDrawingAllowed(o.v as boolean);
        break;
      case 'enable':
        gate.setActionEnabled(o.id as string, o.v as boolean);
        break;
      case 'submit':
        verdict = gate.submit(o.id as string, o.raw);
        break;
      case 'kill':
        gate.kill();
        break;
      case 'clear':
        gate.clearQueue();
        break;
      case 'reset':
        gate.resetCounts();
        break;
      case 'limits':
        strict = o.name as string;
        // The app tells the gate to look again when the answer changes (`onChoiceChange` in audience/index.ts).
        gate.refresh();
        break;
      case 'advance':
        advance(now + (o.ms as number));
        break;
      case 'settle': {
        const s = settlers.get(o.n as number);
        if (s) (o.ok ? s.resolve : s.reject)();
        break;
      }
      default:
        throw new Error(`unknown op ${o.op}`);
    }
    await new Promise((r) => setTimeout(r, 0));
    steps.push({ op: o, verdict: clean(verdict), log: clean(log.splice(0)), digest: clean(digest()) });
  }
  return { ops, steps };
}

function gateScenarios(): GateOp[][] {
  const regAll = (...s: string[]): GateOp[] => s.map((spec) => ({ op: 'register', spec }));
  const s1: GateOp[] = [
    ...regAll('plain', 'plain2', 'other', 'nocool', 'words', 'bulk', 'bulkplain', 'draw', 'lasting', 'refuser', 'coolrefuser', 'badrefusal', 'throws', 'notready', 'parsethrows', 'drawLasting'),
    { op: 'door', id: 'door.local' },
    { op: 'submit', id: 'quill.cheer' }, // off
    { op: 'on', v: true },
    { op: 'submit', id: 'quill.cheer' },
    { op: 'submit', id: 'quill.cheer' }, // cooldown
    { op: 'submit', id: 'quill.hop' }, // same kind: cooldown
    { op: 'submit', id: 'view.flip' }, // gap: queued
    { op: 'submit', id: 'nope.nothing' },
    { op: 'submit', id: 7 },
    { op: 'submit', id: 'dare.googly' }, // unavailable
    { op: 'advance', ms: 1000 },
    { op: 'advance', ms: 2500 },
    { op: 'submit', id: 'jar.words', raw: '  a thing  ' },
    { op: 'submit', id: 'jar.words', raw: '   ' },
    { op: 'submit', id: 'jar.words', raw: 5 },
    { op: 'advance', ms: 4000 },
    { op: 'submit', id: 'vote.cast', raw: { option: 1 } },
    { op: 'submit', id: 'vote.cast', raw: { option: 2 } },
    { op: 'submit', id: 'vote.cast', raw: 'x' },
    { op: 'submit', id: 'guess.send', raw: { guess: 'cat' } },
    { op: 'submit', id: 'vote.refuse' },
    { op: 'submit', id: 'jar.refuse' },
    { op: 'submit', id: 'jar.badword' },
    { op: 'submit', id: 'x.throws' },
    { op: 'submit', id: 'x.parsethrows' },
    { op: 'submit', id: 'vote.notready' },
    { op: 'drawing', v: true },
    { op: 'submit', id: 'dare.googly' },
    { op: 'submit', id: 'dare.colour' },
    { op: 'advance', ms: 3000 },
    { op: 'submit', id: 'dare.colour' },
    { op: 'submit', id: 'dare.flip' },
    { op: 'advance', ms: 20000 },
    { op: 'settle', n: 99, ok: true },
    { op: 'drawing', v: false },
    { op: 'submit', id: 'dare.googly' },
    { op: 'drawing', v: true },
    { op: 'enable', id: 'dare.googly', v: false },
    { op: 'submit', id: 'dare.googly' },
    { op: 'enable', id: 'dare.googly', v: true },
    { op: 'advance', ms: 60000 },
    { op: 'submit', id: 'dare.flip' },
    { op: 'settle', n: 99, ok: false },
    { op: 'kill' },
    { op: 'submit', id: 'quill.cheer' },
    { op: 'on', v: true },
    { op: 'submit', id: 'quill.cheer' },
    { op: 'unregister', id: 'quill.cheer' },
    { op: 'submit', id: 'quill.cheer' },
    { op: 'undoor', id: 'door.local' },
    { op: 'reset' },
  ];
  // A queue that fills, expires and is cleared, with the three strictnesses.
  const queueFlow = (name: string): GateOp[] => [
    ...regAll('plain', 'plain2', 'other', 'nocool', 'words'),
    { op: 'limits', name },
    { op: 'on', v: true },
    ...Array.from({ length: 14 }, (_, i): GateOp => ({ op: 'submit', id: ['quill.cheer', 'view.flip', 'door.message', 'jar.words', 'quill.hop'][i % 5], raw: 'w' + i })),
    { op: 'advance', ms: 5000 },
    ...Array.from({ length: 14 }, (_, i): GateOp => ({ op: 'submit', id: ['door.message', 'door.message', 'view.flip', 'jar.words'][i % 4], raw: 'v' + i })),
    { op: 'advance', ms: 20000 },
    { op: 'clear' },
    { op: 'advance', ms: 70000 },
    ...Array.from({ length: 8 }, (): GateOp => ({ op: 'submit', id: 'door.message' })),
    { op: 'enable', id: 'door.message', v: false },
    { op: 'advance', ms: 70000 },
    { op: 'on', v: false },
    { op: 'advance', ms: 70000 },
  ];
  // Lasting runs that settle, fail, are aborted by the switch and by the drawing switch.
  const lasting: GateOp[] = [
    ...regAll('lasting', 'drawLasting', 'draw', 'plain'),
    { op: 'on', v: true },
    { op: 'drawing', v: true },
    { op: 'submit', id: 'dare.flip' },
    { op: 'advance', ms: 4000 },
    { op: 'submit', id: 'dare.colour' },
    { op: 'settle', n: 1, ok: true },
    { op: 'advance', ms: 4000 },
    { op: 'submit', id: 'dare.googly' },
    { op: 'drawing', v: false },
    { op: 'drawing', v: true },
    { op: 'advance', ms: 50000 },
    { op: 'submit', id: 'dare.flip' },
    { op: 'settle', n: 4, ok: false },
    { op: 'advance', ms: 5000 },
    { op: 'submit', id: 'dare.colour' },
    { op: 'on', v: false },
    { op: 'settle', n: 5, ok: true },
    { op: 'on', v: true },
  ];
  // A flood of bulk requests in one second, and then the next second.
  const flood: GateOp[] = [...regAll('bulk', 'bulkplain'), { op: 'on', v: true }, ...Array.from({ length: 130 }, (): GateOp => ({ op: 'submit', id: 'vote.cast', raw: { option: 1 } })), { op: 'advance', ms: 400 }, ...Array.from({ length: 5 }, (): GateOp => ({ op: 'submit', id: 'vote.cast', raw: { option: 2 } })), { op: 'advance', ms: 700 }, { op: 'submit', id: 'vote.cast', raw: { option: 2 } }, { op: 'submit', id: 'guess.send' }];
  // A seeded fuzz over everything.
  const r = rng(77);
  const fuzz: GateOp[] = [...regAll('plain', 'plain2', 'other', 'nocool', 'words', 'bulk', 'draw', 'lasting', 'drawLasting', 'throws', 'refuser')];
  const ids = ['quill.cheer', 'quill.hop', 'view.flip', 'door.message', 'jar.words', 'vote.cast', 'dare.googly', 'dare.flip', 'dare.colour', 'x.throws', 'vote.refuse', 'nope.no'];
  let live = 0;
  for (let i = 0; i < 420; i++) {
    const x = r();
    if (x < 0.5) fuzz.push({ op: 'submit', id: ids[Math.floor(r() * ids.length)], raw: r() < 0.5 ? 'w' : { option: 1 } });
    else if (x < 0.75) fuzz.push({ op: 'advance', ms: Math.floor(r() * 9000) });
    else if (x < 0.8) fuzz.push({ op: 'on', v: r() < 0.7 });
    else if (x < 0.84) fuzz.push({ op: 'drawing', v: r() < 0.5 });
    else if (x < 0.88) fuzz.push({ op: 'enable', id: ids[Math.floor(r() * ids.length)], v: r() < 0.5 });
    else if (x < 0.9) fuzz.push({ op: 'kill' });
    else if (x < 0.92) fuzz.push({ op: 'clear' });
    else if (x < 0.95) fuzz.push({ op: 'limits', name: ['relaxed', 'balanced', 'strict', 'weird'][Math.floor(r() * 4)] });
    else {
      live++;
      fuzz.push({ op: 'settle', n: 1 + Math.floor(r() * 12), ok: r() < 0.6 });
    }
  }
  void live;
  const bad: GateOp[] = [{ op: 'register', spec: 'plain' }, { op: 'on', v: true }, { op: 'submit', id: 'quill.cheer' }, { op: 'advance', ms: 100 }];
  return [s1, queueFlow('relaxed'), queueFlow('balanced'), queueFlow('strict'), queueFlow('weird'), lasting, flood, fuzz, bad];
}

async function gateGolden() {
  const sessions = [];
  for (const ops of gateScenarios()) sessions.push(await gateSessionAsync(ops));
  // The pure helpers over a grid.
  const limits = ['relaxed', 'balanced', 'strict', 'other', undefined].map((n) => ({ name: n ?? null, limits: limitsFor(n) }));
  const refusals = [
    refusal('closed'),
    refusal('no-option'),
    refusal('Bad Word!'),
    refusal('x'.repeat(30)),
    refusal('ok', { reason: 'cooldown', retryInMs: 1500.4 }),
    refusal('ok', { reason: 'cooldown', retryInMs: -5 }),
    refusal('ok', { reason: 'cooldown' }),
    refusal('ok', { reason: 'invalid', retryInMs: 400 }),
    refusal('', {}),
  ].map((r) => clean(r));
  write('gate.json.gz', { sessions, limits, refusals });
}

// ---------------------------------------------------------------------------------------------------------------------
// Votes

const salt = (seed: number): number[] => {
  const r = rng(seed);
  return Array.from({ length: 16 }, () => Math.floor(r() * 256));
};

function votesGolden() {
  const setups: unknown[] = [
    { question: 'Which colour next?', options: ['Red', 'Blue'], seconds: 60 },
    { question: '  Spaced   question  ', options: [' a ', 'b', 'A', 'c'], seconds: 4 },
    { question: 'q', options: ['one'] },
    { question: '', options: ['a', 'b'] },
    { question: 'q', options: ['a', 'b', 'c', 'd', 'e', 'f', 'g'] },
    { question: 'q', options: ['a', 'b', 'c', 'd', 'e', 'f'], seconds: 5000 },
    { question: 'x'.repeat(200), options: ['y'.repeat(90), 'z'.repeat(90)], seconds: 5 },
    { question: 'q', options: ['a\u0000b', 'c‍d'], seconds: 'ten' },
    { question: 'q', options: ['a', 3, null, 'b'], seconds: 4.9 },
    { question: 'q', options: 'nope' },
    { question: 5, options: ['a', 'b'] },
    null,
    'string',
    { question: 'q', options: ['a', 'b'], seconds: 5.5 },
    { question: 'q', options: ['😀 happy', 'sad 😢'], seconds: 3600.4 },
  ];
  const optionCases: [unknown, string[]][] = [
    [1, ['Red', 'Blue']], [2, ['Red', 'Blue']], [3, ['Red', 'Blue']], [0, ['Red', 'Blue']], [1.5, ['Red', 'Blue']], ['1', ['Red', 'Blue']], ['02', ['Red', 'Blue']], ['red', ['Red', 'Blue']], [' BLUE ', ['Red', 'Blue']], ['green', ['Red', 'Blue']], ['', ['Red', 'Blue']], [null, ['Red']], [{ x: 1 }, ['Red']], ['10', ['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i', 'j']], ['11', ['a']], ['1', ['1', 'b']], ['red\u0000', ['Red', 'b']],
  ];
  const voterCases: unknown[] = [12345678, '12345678', ' 42 ', '', '   ', 'a'.repeat(64), 'a'.repeat(65), 'bad\u0000id', 'zero​width', 9007199254740991, 9007199254740992, 1.5, -7, true, null, { id: 1 }, '😀'.repeat(32), '😀'.repeat(33), 'ok id', 'line\nbreak'];
  const countsCases = [[], [0, 0], [3, 3], [5, 2, 1], [2, 2, 1], [1, 1, 1], [7, 7, 7, 7], [0, 4, 0], [1, 2, 3, 4, 5, 6], [33, 33, 34], [1, 0, 0, 0, 0, 0], [10, 1, 1], [2, 1]];
  const sessions: unknown[] = [];
  const mk = (seed: number, setup: unknown, ops: { op: string; [k: string]: unknown }[]) => {
    const cleaned = cleanVoteSetup(setup);
    if (!cleaned.ok) return;
    let now = 5000;
    const vote = createVote(cleaned.setup, { now: () => now, salt: () => Uint8Array.from(salt(seed)) });
    const preps = new Map<number, ReturnType<typeof vote.prepare>>();
    const steps: unknown[] = [];
    for (const o of ops) {
      let result: unknown = null;
      if (o.op === 'prepare') {
        const p = vote.prepare(o.option, o.voter, o.ways as Ways);
        preps.set(o.slot as number, p);
        result = p;
      } else if (o.op === 'cast') {
        const p = preps.get(o.slot as number);
        result = p === undefined || typeof p === 'string' ? 'skipped' : vote.cast(p, o.ways as Ways);
      } else if (o.op === 'end') {
        now = o.at as number;
        vote.end(now);
      } else if (o.op === 'tick') {
        now = o.at as number;
      }
      const held = vote._held();
      steps.push({ op: o, result: clean(result), view: clean(vote.view()), held: { salt: held.salt ? Array.from(held.salt) : null, marks: [...held.marks].sort() } });
    }
    sessions.push({ seed, salt: salt(seed), setup: cleaned.setup, now: 5000, steps });
  };
  const first: Ways = { again: 'first', noId: 'refuse' };
  const latest: Ways = { again: 'latest', noId: 'count' };
  const lots = (n: number, base: number) => Array.from({ length: n }, (_, i) => ({ op: 'prepare', slot: i, option: ((i * 7) % 3) + 1, voter: base + i, ways: first }));
  mk(1, { question: 'Which colour next?', options: ['Red', 'Blue', 'Green'], seconds: 60 }, [
    { op: 'prepare', slot: 0, option: 1, voter: 111, ways: first },
    { op: 'cast', slot: 0, ways: first },
    { op: 'prepare', slot: 1, option: 'blue', voter: 222, ways: first },
    { op: 'cast', slot: 1, ways: first },
    { op: 'prepare', slot: 2, option: 2, voter: 111, ways: first },
    { op: 'prepare', slot: 3, option: 9, voter: 333, ways: first },
    { op: 'prepare', slot: 4, option: 1, voter: null, ways: first },
    { op: 'prepare', slot: 5, option: 1, voter: null, ways: latest },
    { op: 'cast', slot: 5, ways: latest },
    { op: 'cast', slot: 5, ways: first },
    { op: 'prepare', slot: 6, option: 3, voter: 111, ways: latest },
    { op: 'cast', slot: 6, ways: latest },
    { op: 'prepare', slot: 7, option: 3, voter: 111, ways: latest },
    { op: 'prepare', slot: 8, option: 3, voter: 'x'.repeat(70), ways: latest },
    { op: 'cast', slot: 0, ways: first },
    { op: 'end', at: 9000 },
    { op: 'prepare', slot: 9, option: 1, voter: 444, ways: first },
    { op: 'cast', slot: 9, ways: first },
    { op: 'end', at: 9500 },
  ]);
  mk(2, { question: 'Tie?', options: ['a', 'b'] }, [
    { op: 'prepare', slot: 0, option: 1, voter: 'a', ways: first }, { op: 'cast', slot: 0, ways: first },
    { op: 'prepare', slot: 1, option: 2, voter: 'b', ways: first }, { op: 'cast', slot: 1, ways: first },
    { op: 'end', at: 8000 },
  ]);
  mk(3, { question: 'None?', options: ['a', 'b'], seconds: 30 }, [{ op: 'end', at: 6000 }]);
  // Many voters, to cross the cap in one go is too slow; 300 is enough to see the counts and the marks.
  mk(4, { question: 'Busy', options: ['a', 'b', 'c'] }, [...lots(300, 5000), ...lots(300, 5000).map((o) => ({ ...o, op: 'cast' })), { op: 'end', at: 9000 }]);
  mk(5, { question: 'Changing minds', options: ['a', 'b', 'c'] }, [
    ...[1, 2, 3, 1, 1, 2].flatMap((opt, i) => [{ op: 'prepare', slot: i, option: opt, voter: 'same', ways: latest }, { op: 'cast', slot: i, ways: latest }]),
    { op: 'end', at: 7000 },
  ]);
  // The cap: past MAX_VOTERS new voters are turned away.
  {
    const ops: { op: string; [k: string]: unknown }[] = [];
    for (let i = 0; i < 5002; i++) {
      ops.push({ op: 'prepare', slot: i, option: 1, voter: `v${i}`, ways: first });
      ops.push({ op: 'cast', slot: i, ways: first });
    }
    // Only the end of the long session is kept, to keep the file small.
    const cleaned = cleanVoteSetup({ question: 'Huge', options: ['a', 'b'] });
    if (cleaned.ok) {
      const vote = createVote(cleaned.setup, { now: () => 1, salt: () => Uint8Array.from(salt(6)) });
      const results: unknown[] = [];
      for (let i = 0; i < 5003; i++) {
        const p = vote.prepare(1, `v${i}`, first);
        results.push(typeof p === 'string' ? p : 'ok');
        if (typeof p !== 'string') vote.cast(p, first);
      }
      sessions.push({ cap: true, salt: salt(6), setup: cleaned.setup, tail: results.slice(4995), view: clean(vote.view()), heldMarks: vote._held().marks.length });
    }
  }
  write('votes.json.gz', {
    setups: setups.map((raw) => ({ raw, out: clean(cleanVoteSetup(raw)) })),
    options: optionCases.map(([raw, options]) => ({ raw, options, out: optionIndex(raw, options) })),
    voters: voterCases.map((raw) => ({ raw, out: clean(cleanVoter(raw)) })),
    outcomes: countsCases.map((counts) => ({ counts, out: clean(outcomeOf(counts)), percents: percents(counts) })),
    sessions,
  });
}

// ---------------------------------------------------------------------------------------------------------------------
// Guess

function guessGolden() {
  const normCases = ['Cat', '  The  Cat  ', "Don't", 'Café', 'naïve façade', 'Straße', 'Rock & Roll', 'ice-cream', 'ICE_CREAM', '...', '', 'Ünï', 'ǅ', 'hello,world', "it's", '日本', 'á', '123 456', 'x’y`z', 'İstanbul', 'ΑΣ', 'ǈ'];
  const answers = DRAW_WORDS.slice(0, 200);
  const r = rng(5);
  const letters = 'abcdefghijklmnopqrstuvwxyz';
  const mutate = (w: string): string[] => {
    const out: string[] = [w, w.toUpperCase(), ` ${w} `, `a ${w}`, `the ${w}`, `is it a ${w}`, `${w} lol`, `i think it's the ${w} pls`, `${w}s`, `${w}es`, `${w}!!!`, w.replace(/ /g, ''), w.replace(/ /g, '-'), w + w.slice(-1), w.slice(0, -1), w.slice(1)];
    const i = Math.floor(r() * w.length);
    out.push(w.slice(0, i) + letters[Math.floor(r() * 26)] + w.slice(i + 1)); // wrong letter
    out.push(w.slice(0, i) + letters[Math.floor(r() * 26)] + w.slice(i)); // extra letter
    if (w.length > 2) out.push(w.slice(0, i) + w.slice(i + 1)); // missing
    if (w.length > 3) out.push(w.slice(0, 1) + w[2] + w[1] + w.slice(3)); // swapped
    out.push(w.replace(/ph/g, 'f').replace(/c(?=[aou])/g, 'k').replace(/f/g, 'ph'));
    out.push(w.replace(/(.)/g, (m, c) => (r() < 0.2 ? c + c : m)));
    out.push(w.replace('k', 'ck').replace('f', 'ph'));
    out.push('y' + w);
    return out;
  };
  const pairs: { guess: string; answer: string }[] = [];
  for (const a of answers) for (const g of mutate(a)) pairs.push({ guess: g, answer: a });
  // Different real words that only look close, and unrelated ones.
  const near: [string, string][] = [['house', 'horse'], ['horse', 'house'], ['bear', 'pear'], ['pear', 'beer'], ['plane', 'plant'], ['elegant', 'elephant'], ['elefant', 'elephant'], ['dolfin', 'dolphin'], ['kat', 'cat'], ['caaaat', 'cat'], ['kitten', 'cat'], ['mouse', 'mice'], ['mice', 'mouse'], ['wolves', 'wolf'], ['bunnies', 'bunny'], ['boxes', 'box'], ['bus', 'buses'], ['grass', 'gras'], ['tennis', 'tennis'], ['ice cream', 'icecream'], ['icecream', 'ice cream'], ['an ice cream', 'ice cream'], ['hot air baloon', 'hot air balloon'], ['hot air balon', 'hot air balloon'], ['christmas tre', 'christmas tree'], ['santa clause', 'santa claus'], ['', 'cat'], ['cat', ''], ['日本', '日本'], ['日本語', '日本'], ['cafe', 'café'], ['CAFÉ', 'cafe'], ['rock and roll', 'rock & roll'], ["the knight's", 'knight'], ['a', 'a'], ['the', 'the'], ['it', 'it'], ['is it', 'is it'], ['lol', 'lol'], ['teeth', 'tooth'], ['tooths', 'tooth'], ['leaves', 'leaf'], ['leafs', 'leaf'], ['children', 'child'], ['person', 'people']];
  for (const [g, a] of near) pairs.push({ guess: g, answer: a });
  const match = pairs.map(({ guess, answer }) => ({ guess, answer, out: clean(matchGuess(guess, answer)) }));
  const dist: { a: string; b: string; max: number | null; out: number }[] = [];
  for (let i = 0; i < 400; i++) {
    const a = answers[Math.floor(r() * answers.length)];
    const b = mutate(answers[Math.floor(r() * answers.length)])[Math.floor(r() * 12)];
    const max = [Infinity, 0, 1, 2, 5][Math.floor(r() * 5)];
    dist.push({ a, b, max: Number.isFinite(max) ? max : null, out: editDistance(a, b, max) });
  }
  const soundCases = ['phone', 'ckick', 'cat', 'city', 'cycle', 'accept', 'aaa', 'cc', 'c', 'cy', 'pphhone', 'check', 'succeed', 'ice cream', ''];
  const sessions: unknown[] = [];
  const mk = (seed: number, setup: unknown, ops: { op: string; [k: string]: unknown }[]) => {
    const cleaned = cleanRoundSetup(setup);
    if (!cleaned.ok) return;
    let now = 10_000;
    const round = createRound(cleaned.setup, { now: () => now, salt: () => Uint8Array.from(salt(seed)) });
    const preps = new Map<number, unknown>();
    const steps: unknown[] = [];
    for (const o of ops) {
      let result: unknown = null;
      if (o.op === 'prepare') {
        const p = round.prepare(o.guess, o.player, o.name, { names: o.names as boolean });
        preps.set(o.slot as number, p);
        result = p;
      } else if (o.op === 'cast') {
        now = (o.at as number) ?? now;
        const p = preps.get(o.slot as number);
        result = p === undefined || typeof p === 'string' ? 'skipped' : round.cast(p as never);
      } else if (o.op === 'hint') {
        result = round.hint(() => o.rand as number);
      } else if (o.op === 'end') {
        now = o.at as number;
        round.end(o.reason as never, now);
      } else if (o.op === 'forget') {
        now = o.at as number;
        round.forget();
      } else if (o.op === 'secret') {
        result = round.secret();
      }
      const held = round._held();
      steps.push({ op: o, result: clean(result), view: clean(round.view()), recent: clean(round.recent()), held: { salt: held.salt ? Array.from(held.salt) : null, marks: held.marks.length, word: held.word, name: held.name, recent: held.recent } });
    }
    sessions.push({ seed, salt: salt(seed), setup: cleaned.setup, now: 10_000, steps });
  };
  mk(1, { word: 'ice cream', seconds: 90, ending: 'first' }, [
    { op: 'prepare', slot: 0, guess: 'ice-cream', player: 1, name: 'Ann', names: true },
    { op: 'prepare', slot: 1, guess: 'a dog', player: 2, name: 'Bo', names: true },
    { op: 'cast', slot: 1 },
    { op: 'prepare', slot: 2, guess: 'ice crean', player: 3, name: 'Cy', names: true },
    { op: 'cast', slot: 2 },
    { op: 'prepare', slot: 3, guess: '', player: 4, name: 'D', names: true },
    { op: 'prepare', slot: 4, guess: 'cat', player: null, name: 'D', names: true },
    { op: 'hint', rand: 0.1 }, { op: 'hint', rand: 0.5 }, { op: 'hint', rand: 0.99 }, { op: 'hint', rand: 0.3 }, { op: 'hint', rand: 0.3 },
    { op: 'cast', slot: 0, at: 22_345 },
    { op: 'prepare', slot: 5, guess: 'icecream', player: 1, name: 'Ann', names: true },
    { op: 'prepare', slot: 6, guess: 'ice cream', player: 7, name: 'Gus <b>', names: false },
    { op: 'cast', slot: 6, at: 23_000 },
    { op: 'secret' },
    { op: 'end', reason: 'solved', at: 24_000 },
    { op: 'prepare', slot: 7, guess: 'cat', player: 8, name: 'x', names: true },
    { op: 'hint', rand: 0.2 },
    { op: 'secret' },
    { op: 'forget', at: 25_000 },
    { op: 'secret' },
  ]);
  mk(2, { word: 'Hot Air Balloon', seconds: 5 }, [{ op: 'hint', rand: 0 }, { op: 'hint', rand: 0.5 }, { op: 'hint', rand: 0.9 }, { op: 'hint', rand: 0.9 }, { op: 'hint', rand: 0.9 }, { op: 'hint', rand: 0.9 }, { op: 'end', reason: 'timeup', at: 12_000 }, { op: 'end', reason: 'revealed', at: 13_000 }]);
  mk(3, { word: 'cat', seconds: 30, ending: 'timer' }, [
    ...Array.from({ length: 30 }, (_, i) => ({ op: 'prepare', slot: i, guess: `wrong ${i}`, player: 'same', name: null, names: false })).flatMap((p, i) => [p, { op: 'cast', slot: i }]),
    { op: 'prepare', slot: 40, guess: 'cat', player: 'other', name: 'Z', names: true },
    { op: 'cast', slot: 40, at: 11_000 },
    { op: 'prepare', slot: 41, guess: 'cat', player: 'third', name: 'Y', names: true },
    { op: 'cast', slot: 41, at: 12_000 },
    { op: 'prepare', slot: 42, guess: 'cat again', player: 'other', name: 'Z', names: true },
    { op: 'end', reason: 'timeup', at: 40_000 },
  ]);
  mk(4, { word: 'tree' }, [
    { op: 'prepare', slot: 0, guess: 'house', player: 1, name: null, names: false }, { op: 'cast', slot: 0 },
    { op: 'prepare', slot: 1, guess: 'tre', player: 2, name: null, names: false }, { op: 'cast', slot: 1 },
    { op: 'prepare', slot: 2, guess: 'tree', player: 2, name: null, names: false }, { op: 'cast', slot: 2, at: 10_500 },
    { op: 'forget', at: 11_000 },
  ]);
  mk(5, { word: '12' }, [{ op: 'hint', rand: 0.4 }, { op: 'hint', rand: 0.4 }]);
  const setups: unknown[] = [{ word: 'cat' }, { word: '   ' }, { word: '!!!' }, { word: 'a  b', seconds: 9 }, { word: 'a  b', seconds: 10 }, { word: 'a', seconds: 5000.5, ending: 'timer' }, { word: 'x'.repeat(60), ending: 'other' }, null, { word: 5 }, { word: 'hot air balloon', seconds: 61.5 }];
  const players: unknown[] = [1, '2', ' a ', '', 'x'.repeat(65), 'a\u0000', null, 1.5, 9007199254740993];
  write('guess.json.gz', {
    words: { drawWords: [...DRAW_WORDS], knownExtra: [...KNOWN_EXTRA] },
    normalise: normCases.map((raw) => ({ raw, out: normalise(raw) })),
    match,
    dist,
    sounds: soundCases.map((raw) => ({ raw, out: sounds(raw) })),
    slack: [0, 1, 3, 4, 5, 9, 10, 11, 30].map((n) => ({ n, out: slack(n) })),
    warmth: [0, 0.2, 0.34, 0.35, 0.5, 0.549, 0.55, 0.74, 0.75, 0.99, 1].map((a) => ({ a, out: warmthOf(a) })),
    letters: ['ice cream', ' a  b ', '!!', 'x-y z', 'Café', '', '日本 語'].map((w) => ({ w, out: letterCounts(w) })),
    setups: setups.map((raw) => ({ raw, out: clean(cleanRoundSetup(raw)) })),
    players: players.map((raw) => ({ raw, out: clean(cleanPlayer(raw)) })),
    took: [0, 400, 500, 1000, 1499, 1500, 23_000, 59_400, 60_000, 65_000, 119_999, 3_600_000, 125_000].map((ms) => ({ ms, out: took(ms) })),
    pick: [0, 0.3, 0.999, 1].flatMap((x) => [[], ['cat', 'dog'], ['CAT']].map((not) => ({ rand: x, not, out: pickWord(() => x, not) }))),
    sessions,
  });
}

// ---------------------------------------------------------------------------------------------------------------------
// The jar

function jarGolden() {
  const prompts: unknown[] = ['a frog', '  A  Frog  ', 'a frog in a teacup wearing a tiny crown on a very very very very very long day', 'https://x.com cat', '@bob dragon', '😀', '', 5, { text: 'obj prompt' }, 'ok'];
  const pace = [undefined, '', '1', '3', '8', '15', '30', '2', '0', 'abc', ' 8 ', '8.0', '8.5', '-3', '1e1'];
  const lefts = [[1000, null, 3000], [1000, 500, 3000], [1000, 0, 3000], [10_000, 9000, 3000], [1000, 5000, 3000], [1000, -50_000, 3000], [0, 0, 0], [5000, 4000, 8000]];
  const sameCases = [['A frog', 'a   frog'], ['a frog', 'a toad'], ['İ', 'i'], ['STRASSE', 'strasse'], ['x', 'X '], ['a\tb', 'a b']];
  const addCases = [[[], 'a', 0, 50], [['a'], 'A', 1, 50], [['a', 'b'], 'c', 50, 50], [['a'], 'c', 49, 50], [['a', 'b'], 'c', 2, 2], [['a'], 'a', 99, 50]];
  const picks = [[0, 0.5], [3, 0], [3, 0.5], [3, 0.999], [3, 1], [3, -1], [1, 0.7]];
  const pasted = ['one\ntwo\r\nthree', 'a frog\n\n\n  \nhttps://x.com\nreal one', '', '\n\n', 'x\r\ny\rz'];
  const stored: unknown[] = [['a', 'b'], ['a', 'A', 'b'], 'nope', null, [1, 2, 'ok', 'https://x.com'], Array.from({ length: 60 }, (_, i) => `prompt ${i}`), ['a  b', 'a b']];
  const turn = [
    ['full', 10_000, null, 3000],
    ['added', 10_000, null, 3000],
    ['added', 10_000, 9000, 3000],
    ['added', 10_000, 9900, 3000],
    ['duplicate', 10_000, 9900, 3000],
    ['full', 10_000, 9900, 3000],
    ['added', 10_000, 7000, 3000],
  ] as const;
  // A whole session of the jar itself. Slips are named by their place in the list, because their ids count up for ever.
  const ops: { op: string; [k: string]: unknown }[] = [
    { op: 'add', text: 'a frog' }, { op: 'add', text: 'A  FROG' }, { op: 'add', text: 'a cat' }, { op: 'add', text: 'a dog' },
    { op: 'pullSlip', index: 1 }, { op: 'add', text: 'a cat' }, { op: 'add', text: 'a dog' }, { op: 'putBack' }, { op: 'pull', rand: 0.5 }, { op: 'pass' }, { op: 'pull', rand: 0 },
    { op: 'pull', rand: 0.999 }, { op: 'would', text: 'a frog' }, { op: 'noteFull' }, { op: 'add', text: 'a fish' },
    ...Array.from({ length: 52 }, (_, i): { op: string; [k: string]: unknown } => ({ op: 'add', text: `prompt ${i}` })),
    { op: 'would', text: 'one more' }, { op: 'pull', rand: 0.2 }, { op: 'add', text: 'room now' }, { op: 'add', text: 'and again' }, { op: 'empty' }, { op: 'pull', rand: 0.3 }, { op: 'putBack' }, { op: 'pass' }, { op: 'pullSlip', index: 5 },
  ];
  const steps: unknown[] = [];
  dropFromMemory();
  for (const o of ops) {
    let result: unknown = null;
    const s = jar.get();
    switch (o.op) {
      case 'add':
        result = addToJar(o.text as string);
        break;
      case 'would':
        result = wouldAdd(o.text as string);
        break;
      case 'noteFull':
        noteFull();
        break;
      case 'pull':
        result = pullOne(() => o.rand as number)?.text ?? null;
        break;
      case 'pullSlip': {
        const target = s.slips[o.index as number];
        result = target ? (pullSlip(target.id)?.text ?? null) : 'no-slip';
        break;
      }
      case 'putBack':
        putBack();
        break;
      case 'pass':
        passOn();
        break;
      case 'empty':
        result = emptyJar();
        break;
    }
    const now = jar.get();
    steps.push({ op: o, result, slips: now.slips.map((x) => x.text), hand: now.hand?.text ?? null, saidFull: now.saidFull });
  }
  write('jar.json.gz', {
    prompts: prompts.map((raw) => ({ raw, out: clean(cleanPrompt(raw)) })),
    pace: pace.map((a) => ({ a: a ?? null, out: paceMs(a) })),
    left: lefts.map(([now, last, wait]) => ({ now, last, wait, out: paceLeft(now as number, last as number | null, wait as number) })),
    same: sameCases.map(([a, b]) => ({ a, b, out: sameWords(a, b) })),
    add: addCases.map(([held, text, inJar, max]) => ({ held, text, inJar, max, out: canAdd((held as string[]).map((t, id) => ({ id, text: t })), text as string, inJar as number, max as number) })),
    pick: picks.map(([len, rand]) => ({ len, rand, out: pickSlip(Array.from({ length: len }, (_, id) => ({ id, text: String(id) })), rand)?.id ?? null })),
    pasted: pasted.map((raw) => ({ raw, out: promptsFromText(raw) })),
    stored: stored.map((raw) => ({ raw, out: fromStored(raw) })),
    turn: turn.map(([says, now, last, wait]) => ({ says, now, last, wait, out: clean(turnAway('x', now, last, wait, () => says)) })),
    steps,
  });
}

// ---------------------------------------------------------------------------------------------------------------------
// Dares

function daresGolden() {
  const lengths = [undefined, 'short', 'normal', 'long', 'weird'];
  const factors = [1, 0.5, 0.66, 0.1, 2, 0.01];
  const challenges: unknown[] = [undefined, null, {}, { text: 'Draw a face' }, 'a string', { text: '' }, { text: 5 }, 5, true, [], ['x'], { text: 'x'.repeat(200) }, { text: 'one\u0000two' }, '   '];
  const countdowns: unknown[] = [undefined, null, {}, 'Draw fast', { seconds: 30 }, { seconds: 3 }, { seconds: 500 }, { seconds: 30.5 }, { seconds: '30' }, { seconds: NaN }, { text: 'Draw a face', seconds: 45 }, { text: '' }, { text: 5 }, 7, false, { text: 'x\n y', seconds: 5 }, { seconds: 4.5 }, { seconds: 119.5 }];
  // The seeded random source: the first numbers of a few seeds.
  const seeds = [0, 1, 42, 12345, 4294967295, 77].map((seed) => {
    const r = seeded(seed);
    return { seed, out: Array.from({ length: 12 }, () => r()) };
  });
  const shapes: unknown[] = [];
  const withIds = <T,>(f: () => T): T => {
    let n = 0;
    setUidSource((p) => `${p}${++n}`);
    try {
      return f();
    } finally {
      setUidSource(null);
    }
  };
  for (const [w, h] of [[800, 600], [1920, 1080], [64, 64], [300, 1000]]) {
    for (let seed = 1; seed <= 6; seed++) {
      shapes.push({ kind: 'googly', w, h, seed, out: withIds(() => clean(googlyShapes(w, h, seeded(seed)))) });
      shapes.push({ kind: 'splat', w, h, seed, out: withIds(() => clean(splatShapes(w, h, seeded(seed)))) });
      shapes.push({ kind: 'drop', w, h, seed, out: withIds(() => clean(dropShape(w, h, seeded(seed)))) });
    }
    for (const k of DROP_KINDS) shapes.push({ kind: `drop:${k}`, w, h, seed: 9, out: withIds(() => clean(dropShape(w, h, seeded(9), k))) });
  }
  const paths = {
    ellipse: clean(ellipsePath(10, 20, 30, 15)),
    smooth: clean(smoothClosed([{ x: 0, y: 0 }, { x: 10, y: 0 }, { x: 10, y: 10 }, { x: 0, y: 10 }])),
    blob: clean(blobPath(50, 50, 20, seeded(3), 8, 0.28)),
    star: clean(starPath(50, 50, 20, 5, 0.45, -Math.PI / 2)),
    heart: clean(heartPath(50, 50, 20)),
    triangle: clean(trianglePath(50, 50, 20, 1)),
  };
  const docs = [
    { layers: [], length: 24 },
    { layers: [], editing: [], length: 24 },
    { layers: [], editing: ['sym'], length: 24 },
    { layers: [], sharedLayers: true, length: 24 },
    { layers: [], sharedLayers: false, length: 24 },
    { layers: Array.from({ length: 5 }, () => ({ ext: { 'stream-dares': { gift: true } } })), length: 24 },
    { layers: Array.from({ length: 6 }, () => ({ ext: { 'stream-dares': { gift: true } } })), length: 24 },
    { layers: [{ ext: {} }, { ext: { other: 1 } }, {}], length: 24 },
  ];
  const gifts = docs.map((doc) => ({ doc, problem: giftProblem(doc as never) }));
  const gift = withIds(() => {
    const doc = { width: 800, height: 600, length: 0, layers: [{ id: 'old' }], drawings: {}, editing: [], sharedLayers: undefined };
    const id = addGiftLayer(doc as never, 'Googly eyes', googlyShapes(800, 600, seeded(2)));
    return clean({ id, doc });
  });

  // Budge and Jelly wobble: the maths, what each may move, and the one change each makes.
  const sizes = [[800, 600], [1920, 1080], [64, 64], [300, 1000]];
  const wobbleSetups = sizes.flatMap(([w, h]) => [1, 2, 3, 7].map((seed) => ({ w, h, seed, out: clean(wobbleSetup(w, h, seeded(seed))) })));
  const aSetup = wobbleSetup(800, 600, seeded(3));
  const wobblePoints = [[0, 0], [10, 20], [400, 300], [799.5, 12.25], [-5, 640], [123.456, 789.012]].map(([x, y]) => ({ x, y, out: clean(wobblePoint({ x, y }, aSetup)) }));
  const shapeSets: unknown[][] = [
    [{ id: 's1', type: 'stroke', points: [{ x: 10, y: 20, p: 0.5 }, { x: 40, y: 80, p: 1 }, { x: 90, y: 30 }], color: '#000', size: 4 }],
    [{ id: 's2', type: 'path', paths: [{ closed: true, points: [{ x: 10, y: 10, c1: { x: 5, y: 10 }, c2: { x: 15, y: 10 } }, { x: 60, y: 10 }, { x: 60, y: 70, c1: { x: 60, y: 50 } }] }], fill: '#f00' }],
    [{ id: 's3', type: 'fill', paths: [{ closed: true, points: [{ x: 100, y: 100 }, { x: 200, y: 100 }, { x: 200, y: 200, c2: { x: 210, y: 190 } }] }], color: '#0f0' }],
    [{ id: 's4', type: 'text', x: 10, y: 10, text: 'hi' }, { id: 's5', type: 'instance', symbolId: 'x' }, { id: 's6', type: 'stroke', points: [{ x: 1, y: 2 }] }],
    [],
  ];
  const wobbled = [1, 2, 5].flatMap((seed) =>
    shapeSets.map((shapes, i) => {
      const input = clean(shapes);
      const work = clean(shapes) as never[];
      const moved = wobbleShapes(work, wobbleSetup(800, 600, seeded(seed)));
      return { seed, set: i, shapes: input, moved, out: clean(work) };
    }),
  );
  const cel = (id: string, start: number, length: number, drawingId: string, extra: object = {}) => ({ id, start, length, drawingId, ...extra });
  const budgeDoc = () => ({
    width: 800,
    height: 600,
    layers: [
      { id: 'v1', kind: 'vector', visible: true, locked: false, cels: [cel('c1', 0, 4, 'd1')] },
      { id: 'v2', kind: 'vector', visible: true, locked: true, cels: [cel('c2', 0, 4, 'd1')] },
      { id: 'v3', kind: 'vector', visible: false, locked: false, cels: [cel('c3', 0, 4, 'd1')] },
      { id: 'v4', kind: 'vector', visible: true, locked: false, rig: {}, cels: [cel('c4', 0, 4, 'd1')] },
      { id: 'p1', kind: 'pixel', pixelSize: 8, visible: true, locked: false, cels: [cel('c5', 0, 2, 'd5', { offset: { x: 8, y: 0 } }), cel('c6', 2, 2, 'd5')] },
      { id: 'cam', kind: 'camera', visible: true, locked: false, cels: [cel('c7', 0, 4, 'd8')] },
      { id: 'v8', kind: 'vector', visible: true, locked: false, cels: [] },
      { id: 'v9', kind: 'vector', visible: true, locked: false, cels: [cel('c9', 0, 4, 'd9')] },
      { id: 'v10', kind: 'vector', visible: true, locked: false, cels: [cel('c10', 0, 4, 'd1', { offset: { x: 5, y: -5 } })] },
      { id: 'v11', kind: 'vector', visible: true, locked: false, cels: [cel('c11', 0, 4, 'd10')] },
    ],
    drawings: {
      d1: { id: 'd1', kind: 'vector', shapes: [{ id: 's1', type: 'stroke', points: [{ x: 10, y: 20 }, { x: 40, y: 80 }] }] },
      d5: { id: 'd5', kind: 'pixel', pixels: 'x' },
      d8: { id: 'd8', kind: 'camera', view: { x: 0, y: 0, zoom: 1, rotation: 0 } },
      d9: { id: 'd9', kind: 'vector', shapes: [{ id: 't1', type: 'text', x: 1, y: 1, text: 'a' }] },
      d10: { id: 'd10', kind: 'vector', shapes: [] },
    },
  });
  const targets = ['v1', 'v2', 'v3', 'v4', 'p1', 'cam', 'v8', 'v9', 'v10', 'v11', 'nope', null].flatMap((layer) =>
    [0, 1, 2, 3, 4, 9].map((frame) => ({ layer, frame, wobble: clean(wobbleTarget(budgeDoc() as never, layer, frame)), nudge: clean(nudgeTarget(budgeDoc() as never, layer, frame)) })),
  );
  const steps = sizes.flatMap(([w, h]) => [1, 2, 3, 4, 5, 6].map((seed) => ({ w, h, seed, out: clean(nudgeStep(w, h, seeded(seed))) })));
  const nudges = [
    ['v1', 'c1', 0, { x: 12, y: -7 }],
    ['v10', 'c10', 0, { x: -5, y: 5 }],
    ['v10', 'c10', 0, { x: 3, y: 4 }],
    ['p1', 'c5', 0, { x: 12, y: -7 }],
    ['p1', 'c6', 0, { x: 3, y: 3 }],
    ['p1', 'c6', 0, { x: 4, y: 4 }],
    ['cam', 'c7', 0, { x: 5, y: 5 }],
    ['v4', 'c4', 0, { x: 5, y: 5 }],
    ['v1', 'nope', 0, { x: 5, y: 5 }],
    ['nope', 'c1', 0, { x: 5, y: 5 }],
    ['v1', 'c1', 0, { x: 0, y: 0 }],
  ].map(([layerId, celId, , step]) => {
    const doc = budgeDoc();
    const ok = applyNudge(doc as never, { layerId: layerId as string, celId: celId as string }, step as { x: number; y: number });
    return { layerId, celId, step, ok, layers: clean(doc.layers) };
  });
  const budge = { doc: budgeDoc(), setup: clean(aSetup), setups: wobbleSetups, points: wobblePoints, wobbled, targets, steps, nudges };
  write('dares.json.gz', {
    budge,
    lengths: lengths.flatMap((l) => factors.map((f) => ({ length: l ?? null, factor: f, out: dareMs(f, l) }))),
    challenges: challenges.map((raw) => ({ raw: raw === undefined ? '$undefined' : raw, out: clean(cleanChallenge(raw)) })),
    countdowns: countdowns.map((raw) => ({ raw: raw === undefined ? '$undefined' : Number.isNaN(raw) ? 'NaN' : raw, out: clean(cleanCountdown(raw)) })),
    challengeList: [...CHALLENGES],
    seeds,
    shapes,
    paths,
    gifts,
    gift,
    catalogue: [...viewDares, ...drawingDares].map((d) => ({ id: d.id, label: d.label, family: d.family, about: d.about, kind: d.kind, cooldown: d.cooldown, keywords: d.keywords })),
  });
}

describe.skipIf(!run)('native streaming goldens', () => {
  it('text', () => {
    textGolden();
    expect(true).toBe(true);
  });
  it('gate', async () => {
    await gateGolden();
    expect(true).toBe(true);
  });
  it('votes', () => {
    votesGolden();
    expect(true).toBe(true);
  });
  it('guess', () => {
    guessGolden();
    expect(true).toBe(true);
  });
  it('jar', () => {
    jarGolden();
    expect(true).toBe(true);
  });
  it('dares', () => {
    daresGolden();
    expect(true).toBe(true);
  });
});
