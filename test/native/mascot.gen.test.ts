// @vitest-environment jsdom
/**
 * Reference files for native/crates/fl-app/src/app/mascot: Quill's sheet maths (which frame shows when), who holds him when several
 * places want him, his little performances, every line he has (with its words filled in), how a cheer is picked, the first-run
 * hello's choices of words, and the reactions' table. Today's TypeScript runs them; the native code is held to the same answers.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/mascot.gen.test.ts
 */
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { clipOr, frameAt, parseSheet, poseAt, resolveAnim, scaleFor, sheetProblems, toBeats, totalMs, wakeBeats, withWake, type Beat, type Script } from '../../src/ui/mascot/timing';
import { claimQuill, claimsNow, holder, resetClaims, SURFACES, type QuillSurface } from '../../src/ui/mascot/claims';
import { GOODBYE_WORDS, SAD_HOLD, WELCOME_BACK_WORDS, goodbyeScript, stepScript, talkFor, welcomeBackScript } from '../../src/ui/mascot/scripts';
import { LINES, fill, line, lineIds, lines, lineParts, placeholders } from '../../src/ui/mascot/lines';
import { didLineId, didWords } from '../../src/quests/did';
import { QUESTS } from '../../src/quests/library';
import { feedback, praise, clearPraise } from '../../src/quests/feedback';
import { INTERESTS, makeReaction, sillyName, strawberryFor, isStrawberry, type Interest } from '../../src/ui/onboarding/flow';
import { pickOf } from '../../src/quillreacts/react';

const OUT = join(__dirname, '../../native/goldens/mascot');
const run = process.env.NATIVE_GOLDENS === '1';

function write(name: string, v: unknown): void {
  mkdirSync(OUT, { recursive: true });
  writeFileSync(join(OUT, name), JSON.stringify(v) + '\n');
}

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

const sheetRaw = JSON.parse(readFileSync(join(__dirname, '../../public/mascot/mascot.json'), 'utf8'));
const sheet = parseSheet(sheetRaw)!;

const SCRIPTS: { name: string; beats: Beat[] }[] = [
  { name: 'idle', beats: toBeats('idle') },
  { name: 'wave', beats: toBeats('wave') },
  { name: 'wave then idle', beats: toBeats('wave', 'idle') },
  { name: 'wave held then idle', beats: [{ anim: 'wave', hold: 2480 }, { anim: 'idle' }] },
  { name: 'think held then idle', beats: [{ anim: 'think', hold: 2400 }, { anim: 'idle' }] },
  { name: 'cheer twice then idle', beats: welcomeBackScript() },
  { name: 'sad then a sad wave', beats: goodbyeScript(true) },
  { name: 'the long goodbye', beats: goodbyeScript(false) },
  { name: 'talk, point, idle', beats: stepScript('Draw a wobbly circle', { pointing: true }) },
  { name: 'a pet clip he has not drawn', beats: [{ anim: 'eat', hold: 2600 }] },
  { name: 'sleep', beats: toBeats('sleep') },
  { name: 'a clip that does not exist', beats: [{ anim: 'nonsense' as never }] },
  { name: 'no beats at all', beats: toBeats([]) },
];

function timingCases() {
  const times = [-50, 0, 1, 40, 80, 120, 200, 333, 500, 777, 1000, 1100, 1400, 2000, 2400, 2481, 3000, 4200, 4300, 6000, 9000, 13000, 60000];
  const poses = [];
  for (const sc of SCRIPTS)
    for (const sleepy of [false, true])
      for (const still of [false, true])
        for (const t of times) {
          const p = poseAt(sheet, sc.beats, t, { sleepy, still });
          poses.push({ beats: sc.beats, t, sleepy, still, out: { anim: p.anim, x: p.frame.x, y: p.frame.y, ms: p.frame.ms, next: p.next === Infinity ? null : p.next, beat: p.beat, done: p.done } });
        }
  const frames = [];
  for (const [name, anim] of Object.entries(sheet.anims))
    for (const t of [-5, 0, 10, 99, 250, 600, 1500, 5000, 100000])
      for (const hold of [undefined, 300, 1200]) {
        const f = frameAt(anim, t, hold);
        frames.push({ anim: name, t, hold: hold ?? null, out: { index: f.index, next: f.next === Infinity ? null : f.next, done: f.done } });
      }
  const wake = [];
  for (const prev of SCRIPTS)
    for (const next of SCRIPTS)
      for (const still of [false, true]) wake.push({ prev: prev.beats, next: next.beats, still, out: withWake(sheet, prev.beats, next.beats, still) });
  const resolved = [];
  for (const name of ['idle', 'wave', 'eat', 'nuzzle', 'hop', 'deep-sleep', 'holding', 'nonsense'])
    for (const sleepy of [false, true]) resolved.push({ name, sleepy, out: resolveAnim(sheet, name, sleepy) });
  return {
    sheet: sheetRaw,
    totals: Object.fromEntries(Object.entries(sheet.anims).map(([k, a]) => [k, totalMs(a)])),
    problems: sheetProblems(sheet),
    poses,
    frames,
    wake,
    wakeBeats: [wakeBeats(sheet, false), wakeBeats(sheet, true)],
    resolved,
    clips: ['idle', 'wave', 'eat', 'nuzzle', 'hop', 'deep-sleep', 'holding', 'nonsense'].map((n) => ({ name: n, out: clipOr(sheet, n as never) })),
    scale: [4, 16, 24, 32, 47, 48, 49, 56, 64, 80, 95, 96, 97, 112, 144, 200].map((size) => ({ frameW: 48, size, out: scaleFor(48, size) })),
    scaleOtherFrame: [{ frameW: 32, size: 100, out: scaleFor(32, 100) }, { frameW: 64, size: 40, out: scaleFor(64, 40) }],
    toBeats: [
      { script: 'idle', then: null, out: toBeats('idle') },
      { script: 'cheer', then: 'idle', out: toBeats('cheer', 'idle') },
      { script: [], then: 'idle', out: toBeats([], 'idle') },
      { script: [{ anim: 'wave', hold: 5 }], then: null, out: toBeats([{ anim: 'wave', hold: 5 }]) },
    ],
    parse: [
      { raw: null, ok: false },
      { raw: { frameW: 0, frameH: 4, anims: {} }, ok: false },
      { raw: { frameW: 4, frameH: 4, anims: { a: { frames: [{ x: 0, y: 0, ms: 0 }] } } }, ok: false },
      { raw: { frameW: 4, frameH: 4, anims: { a: { frames: [{ x: 0, y: 0, ms: 5 }], loop: true } } }, ok: true },
      { raw: { frameW: 4, frameH: 4, anims: { a: { frames: [{ x: 0, y: 0, ms: 5 }, { x: 4, y: 0 }] }, b: { frames: [{ x: 0, y: 4, ms: 9 }] } } }, ok: true },
    ].map((c) => ({ ...c, out: parseSheet(c.raw) })),
  };
}

function claimsCases() {
  const r = seeded(5);
  const pick = <T,>(xs: readonly T[]) => xs[Math.floor(r() * xs.length)];
  const runs = [];
  for (let n = 0; n < 60; n++) {
    resetClaims();
    const held: { release: () => void; surface: QuillSurface; id: string }[] = [];
    const ops: unknown[] = [];
    const log: unknown[] = [];
    for (let i = 0; i < 14; i++) {
      if (held.length && r() < 0.4) {
        const k = Math.floor(r() * held.length);
        held[k].release();
        ops.push({ op: 'release', k });
        held.splice(k, 1);
      } else {
        const surface = pick(SURFACES);
        const id = r() < 0.3 ? pick(['a', 'b', 'c']) : '';
        held.push({ release: claimQuill(surface, id), surface, id });
        ops.push({ op: 'claim', surface, id });
      }
      log.push({ holder: holder.get(), now: claimsNow() });
    }
    // Letting go twice does nothing the second time.
    if (held.length) {
      held[0].release();
      held[0].release();
      ops.push({ op: 'release', k: 0, keep: true }, { op: 'release', k: 0, keep: true });
      log.push({ holder: holder.get(), now: claimsNow() }, { holder: holder.get(), now: claimsNow() });
    }
    runs.push({ ops, log });
  }
  resetClaims();
  return { surfaces: SURFACES, runs };
}

function scriptsCases() {
  const words = ['', 'Hi', 'Draw something', 'A fairly long instruction that takes a while to read out loud, really, it does go on and on and on.', 'x'.repeat(200)];
  const options = [{}, { cheer: true }, { pointing: true }, { cheer: true, pointing: true }, { hint: true }, { hint: true, pointing: true }, { hint: true, cheer: true }];
  return {
    talk: words.map((w) => ({ text: w, out: talkFor(w) })),
    steps: words.flatMap((say) => options.map((o) => ({ say, o, out: stepScript(say, o) }))),
    sad: SAD_HOLD,
    goodbye: { long: GOODBYE_WORDS.long, short: GOODBYE_WORDS.short, scriptShort: goodbyeScript(true), scriptLong: goodbyeScript(false) },
    welcomeBack: { words: WELCOME_BACK_WORDS, script: welcomeBackScript() },
  };
}

function linesCases() {
  const ids = lineIds();
  const entries = ids.map((id) => {
    const e = LINES[id];
    const vars = Object.fromEntries(placeholders(e.text).map((k, i) => [k, `<${k}${i}>`]));
    return {
      id,
      text: e.text,
      where: e.where,
      vars: e.vars ?? [],
      placeholders: placeholders(e.text),
      line: line(id),
      lines: lines(id),
      filled: line(id, vars),
      filledList: lines(id, vars),
      parts: lineParts(id, Object.fromEntries(Object.keys(vars).map((k) => [k, `[${k}]`]))),
    };
  });
  const fills = ([
    { text: 'A fresh {kind} is ready.', vars: { kind: 'doodle' } },
    { text: 'A fresh {kind} is ready.', vars: {} },
    { text: '{a}{b}{a}', vars: { a: 1, b: 'two' } },
    { text: 'no gaps', vars: { a: 'x' } },
    { text: '{ a } {1x} {x_y}', vars: { x_y: 'ok' } },
  ] as { text: string; vars: Record<string, string | number> }[]).map((c) => ({ ...c, out: fill(c.text, c.vars) }));
  const dids = QUESTS.flatMap((q) => q.steps.map((s) => ({ id: didLineId(q.id, s.id), out: didWords(q.id, s.id) ?? null })));
  return { entries, fills, dids };
}

function praiseCases() {
  const out: { pixel: boolean; key: number; text: string }[] = [];
  clearPraise();
  // The cheers cycle by how many have been given: the first praise is key 1.
  for (const pixel of [false, true]) {
    for (let i = 0; i < 12; i++) {
      praise(pixel);
      const p = feedback.get().praise!;
      out.push({ pixel, key: p.key, text: p.text });
    }
  }
  clearPraise();
  return { out, plain: lines('quests.praise'), pixel: lines('pixel.quest.praise') };
}

function choiceCases() {
  const interests = INTERESTS.map((i) => i.id);
  const react = [];
  const picks: (Interest | null)[] = [null, ...interests];
  for (const lastPick of picks)
    for (const n of [0, 1, 3, 4, 6]) react.push({ lastPick, count: n, out: makeReaction({ interests: interests.slice(0, n), lastPick }) });
  const silly = [];
  for (const seed of [1, 2, 3, 4, 5, 6, 7, 8]) {
    const rand = seeded(seed);
    const name = sillyName(rand);
    silly.push({ seed, not: null, out: name });
    silly.push({ seed, not: name, out: sillyName(seeded(seed), name) });
  }
  // A source that always lands on one name: it falls back.
  const constant = (v: number) => () => v;
  const first = sillyName(constant(0));
  silly.push({ constant: 0, not: null, out: first }, { constant: 0, not: first, out: sillyName(constant(0), first) });
  const fb = lines('sillyNames.fallback');
  silly.push({ constant: 0, not: fb[0], out: sillyName(constant(0), fb[0]) }, { constant: 0.999, not: fb[0], out: sillyName(constant(0.999), fb[0]) });
  const themes = [
    { id: 'strawberry', name: 'Strawberry', mode: 'light' as const },
    { id: 'strawberry-night', name: 'Strawberry night', mode: 'dark' as const },
    { id: 'mint', name: 'Mint', mode: 'light' as const },
    { id: 'dusk', name: 'Dusk', mode: 'dark' as const },
    { id: 'wild-strawberry', name: 'Wild', mode: 'light' as const },
    { id: 'jam', name: 'Strawberry jam', mode: 'dark' as const },
  ];
  const straw = [
    { themes: [], mode: 'light' },
    { themes, mode: 'light' },
    { themes, mode: 'dark' },
    { themes: themes.filter((t) => t.id !== 'strawberry'), mode: 'light' },
    { themes: themes.filter((t) => t.id !== 'strawberry-night'), mode: 'dark' },
    { themes: themes.filter((t) => !/strawberry/i.test(t.id)), mode: 'dark' },
    { themes: themes.filter((t) => /mint/.test(t.id)), mode: 'light' },
  ].map((c) => ({ ...c, out: strawberryFor(c.themes, c.mode as 'light' | 'dark')?.id ?? null }));
  const is = [...themes, { id: 'x', name: 'Plain', mode: 'light' as const }].map((t) => ({ id: t.id, name: t.name, out: isStrawberry(t) })).concat([{ id: '', name: '', out: false }]);
  const pick = [0, 0.1, 0.25, 0.5, 0.74, 0.999, 1, 1.5, -1].map((rand) => ({ rand, n: 5, out: pickOf([0, 1, 2, 3, 4], rand) }));
  return {
    interests: INTERESTS.map((i) => ({ id: i.id, reaction: i.reaction })),
    react,
    silly,
    straw,
    is,
    pick,
    reactions: Object.fromEntries(['cheer', 'hop', 'snack', 'nuzzle', 'wave'].map((k) => [k, lines(`stream.${k}` as never)])),
  };
}

describe.skipIf(!run)('mascot goldens', () => {
  it('the sheet maths', () => {
    expect(sheetProblems(sheet)).toEqual([]);
    write('timing.json', timingCases());
  });
  it('who holds him', () => {
    write('claims.json', claimsCases());
  });
  it('his performances, lines and choices', () => {
    write('scripts.json', scriptsCases());
    write('lines.json', linesCases());
    write('praise.json', praiseCases());
    write('choices.json', choiceCases());
  });
});

// Script type is only used by the native side's tests of the same names.
export type { Script };
