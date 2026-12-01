/**
 * Reference runs for the first-run hello's rules, ported to native/crates/fl-app/src/app/onboarding/flow.rs and held to what is written here, in
 * native/goldens/onboarding/flow.json: the cards, the steps and what each action does, what Quill says about the picks, what to suggest for every
 * combination of picks, which areas to put away, the silly names and Quill's favourite theme. Only runs with NATIVE_GOLDENS=1:
 *   NATIVE_GOLDENS=1 npx vitest run test/native/onboarding.gen.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { STREAM_FEATURES } from '../../src/features/streamIds';
import { featuresToTuck, INTERESTS, makeReaction, nameList, planFor, reduceFlow, sillyName, startFlow, strawberryFor, isStrawberry, STEPS, DOZE_MS, type FlowAction, type Interest, type TuckFeature } from '../../src/ui/onboarding/flow';

const run = process.env.NATIVE_GOLDENS === '1';
const OUT = join(__dirname, '../../native/goldens/onboarding');

const subsets = <T,>(list: T[]): T[][] => list.reduce<T[][]>((acc, x) => acc.concat(acc.map((s) => [...s, x])), [[]]);

/** A steady stream of numbers, so a silly name can be asked for the same way twice. */
function rng(seed: number): () => number {
  let s = seed >>> 0;
  return () => {
    s = (s * 1664525 + 1013904223) >>> 0;
    return s / 4294967296;
  };
}

describe.skipIf(!run)('the first-run hello', () => {
  it('writes its steps, cards, plans and the rest', () => {
    mkdirSync(OUT, { recursive: true });
    const ids = INTERESTS.map((i) => i.id);
    const actions: FlowAction[][] = [
      [{ type: 'next' }, { type: 'next' }, { type: 'back' }, { type: 'back' }, { type: 'back' }],
      [{ type: 'toggle', interest: 'sprites' }, { type: 'toggle', interest: 'cartoons' }, { type: 'toggle', interest: 'sprites' }, { type: 'toggle', interest: 'stream' }, { type: 'toggle', interest: 'nonsense' as Interest }],
      [{ type: 'goto', step: 'themes' }, { type: 'goto', step: 'nope' as never }, { type: 'name', name: 'x'.repeat(120) }, { type: 'tuck', on: false }],
      [{ type: 'next' }, { type: 'next' }, { type: 'next' }, { type: 'next' }, { type: 'next' }, { type: 'next' }, { type: 'toggle', interest: 'play' }],
      [{ type: 'skip' }, { type: 'next' }, { type: 'name', name: 'late' }],
    ];
    const reduced = actions.map((list) => {
      let s = startFlow('The Wobbly Pancake');
      const states = list.map((a) => (s = reduceFlow(s, a)));
      return { actions: list, states };
    });
    const reactions = [
      ...ids.map((id) => ({ interests: [id], lastPick: id })),
      { interests: [], lastPick: null },
      { interests: ['play'], lastPick: null },
      { interests: ['play', 'cartoons', 'sprites', 'motion'], lastPick: null },
      { interests: ['play', 'cartoons', 'sprites'], lastPick: null },
    ].map((s) => ({ ...s, said: makeReaction(s as never) }));
    const done: string[][] = [[], ['first-animation'], ['first-animation', 'pixel-pal', 'bouncing-ball', 'tiles'], ['pixel-pal'], ['first-animation', 'go-live']];
    const plans = subsets<Interest>(ids).flatMap((picks) => done.map((completed) => ({ picks, completed, plan: planFor(picks, completed) })));

    const make = (on: string[], requires: Record<string, string[]> = {}): TuckFeature[] => {
      const all = ['audio', 'text', 'camera', 'particles', 'flow', 'godot-export', 'tiles', 'rig', 'lipsync', 'something-else', ...STREAM_FEATURES];
      return all.map((id) => ({ id, on: on.includes(id), ...(requires[id] ? { requires: requires[id] } : {}) }));
    };
    const tables = [
      { name: 'all on', features: make(['audio', 'text', 'camera', 'particles', 'flow', 'godot-export', 'tiles', 'rig', 'lipsync', 'something-else', ...STREAM_FEATURES], { lipsync: ['audio'], 'stream-overlay': ['stream-door'], 'stream-twitch': ['stream-door'], 'stream-dares': ['stream-door'] }) },
      { name: 'some off', features: make(['audio', 'camera', 'rig', 'lipsync', 'something-else'], { lipsync: ['audio'] }) },
      { name: 'nothing on', features: make([]) },
    ];
    const tuck = tables.flatMap((t) => subsets<Interest>(ids).map((picks) => ({ table: t.name, picks, away: featuresToTuck(picks, t.features) })));

    const names = [nameList([]), nameList(['Rig']), nameList(['Rig', 'Lip sync']), nameList(['Rig', 'Lip sync', 'Clip flow']), nameList(['A', 'B', 'C', 'D'])];
    const silly = Array.from({ length: 12 }, (_, i) => {
      const r = rng(i + 1);
      const first = sillyName(r);
      return { seed: i + 1, first, notFirst: sillyName(rng(i + 1), first) };
    });
    const fallback = { constant0: sillyName(() => 0), notThat: sillyName(() => 0, sillyName(() => 0)), end: sillyName(() => 0.9999) };
    const themes = [
      { id: 'strawberry', name: 'Strawberry', mode: 'light' },
      { id: 'strawberry-night', name: 'Strawberry night', mode: 'dark' },
      { id: 'berry-dark', name: 'Strawberry Jam', mode: 'dark' },
      { id: 'plain', name: 'Plain', mode: 'light' },
      { id: 'sundae', name: 'My STRAWBERRY sundae', mode: 'light' },
    ] as const;
    const berry = (list: typeof themes[number][]) => (['dark', 'light'] as const).map((m) => strawberryFor(list as never, m)?.id ?? null);
    const loved = themes.map((t) => isStrawberry(t as never));
    writeFileSync(
      join(OUT, 'flow.json'),
      JSON.stringify({
        steps: STEPS,
        doze: DOZE_MS,
        interests: INTERESTS.map((i) => ({ id: i.id, title: i.title, blurb: i.blurb, icon: i.icon, reaction: i.reaction })),
        reduced,
        reactions,
        plans,
        tuck,
        names,
        silly,
        fallback,
        themes: { all: themes, favourites: berry([...themes]), onlyPlain: berry([themes[3]]), loved },
      }) + '\n',
    );
    expect(plans.length).toBe(subsets(ids).length * done.length);
  });
});
