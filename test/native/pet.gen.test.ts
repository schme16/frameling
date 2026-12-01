/**
 * Reference files for native/crates/fl-app/src/app/more6/pet: today's potter (the moves he makes from a seeded random number), the crayon
 * hand (the copy of a drawing a seed makes), what he got up to while you were away, and when he decides to make a present, so the native
 * pet can be held to exactly what the Electron one does.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/pet.gen.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, it } from 'vitest';
import { crayonShapes, crayonDoc, rng, scaleFor, wander } from '../../src/quillpet/crayon';
import { pickNext, seeded, startPotter, stepPotter, type PotterCtx, type Spot } from '../../src/quillpet/potter';
import { comeBack, howMany, readLately, whatHeDid, whenGiven } from '../../src/quillpet/whileAway';
import { presentDue, FRESH_PET, type PetState } from '../../src/quillpet/model';
import type { Shape } from '../../src/core/format';

const OUT = join(__dirname, '../../native/goldens/pet');
const run = process.env.NATIVE_GOLDENS === '1';

const stroke = (): Shape =>
  ({
    id: 's1',
    type: 'stroke',
    points: Array.from({ length: 14 }, (_, i) => ({ x: 20 + i * 11, y: 60 + (i % 4) * 7, p: 0.55 })),
    brush: { size: 6, thinning: 0.1, smoothing: 0.3, streamline: 0.5, taperStart: 0, taperEnd: 0, capStart: true, capEnd: true },
    color: '#204060',
    opacity: 1,
  }) as unknown as Shape;
const fill = (): Shape =>
  ({
    id: 'f1',
    type: 'fill',
    paths: [{ points: [{ x: 10, y: 10 }, { x: 90, y: 10, c1: { x: 30, y: 0 }, c2: { x: 70, y: 0 } }, { x: 90, y: 60 }], closed: true }],
    color: '#c0d080',
    opacity: 1,
  }) as unknown as Shape;
const path = (): Shape =>
  ({
    id: 'p1',
    type: 'path',
    paths: [{ points: [{ x: 5, y: 5 }, { x: 50, y: 40, c1: { x: 20, y: 5 }, c2: { x: 40, y: 30 } }], closed: false }],
    fill: null,
    stroke: { color: '#aa3300', width: 4, join: 'miter', cap: 'butt' },
    opacity: 1,
  }) as unknown as Shape;

describe.skipIf(!run)('native pet goldens', () => {
  it('writes them', () => {
    mkdirSync(OUT, { recursive: true });

    // The two random number generators and the smooth wander.
    const r1 = seeded(1);
    const r2 = rng(12345);
    const w = wander(9);
    writeFileSync(
      join(OUT, 'random.json'),
      JSON.stringify({ seeded1: [r1(), r1(), r1(), r1()], rng12345: [r2(), r2(), r2()], wander9: [0, 0.4, 1, 2.5, 7.9].map((t) => w(t)) }, null, 1),
    );

    // The crayon copy, for a few seeds, of each kind of shape.
    const shapes = [stroke(), fill(), path(), { id: 't', type: 'text', text: 'hi' } as unknown as Shape];
    const crayon = [1, 7, 4242].map((seed) => ({ seed, scale: 1, out: crayonShapes(shapes, seed, 1) }));
    const src = { width: 320, height: 200, background: null, shapes };
    const doc = crayonDoc(src, 'Sunset in crayon', 99);
    const drawing = Object.values(doc.drawings)[0] as { shapes: unknown };
    writeFileSync(join(OUT, 'crayon.json'), JSON.stringify({ crayon, scales: [[480, 480], [48, 48], [9000, 9000], [320, 200]].map(([width, height]) => ({ width, height, scale: scaleFor({ width, height }) })), docShapes: drawing.shapes }, null, 1));

    // His pottering: the first moves he makes, from where he starts.
    const ctx: PotterCtx = { hasColours: true, sinceInput: 12000, hasToy: true };
    const moves: unknown[] = [];
    let p = startPotter();
    const rng3 = seeded(3);
    for (let i = 0; i < 40; i++) {
      p = stepPotter(p, p.left, ctx, rng3);
      moves.push({ doing: p.move.doing, spot: p.move.spot, ms: p.move.ms, words: p.move.words, beats: p.move.beats });
    }
    const picks = (['bed', 'window', 'middle', 'desk', 'bowl'] as Spot[]).map((from) => ({ from, move: pickNext(['wander'], from, { hasColours: false, sinceInput: 40000 }, seeded(21)) }));
    writeFileSync(join(OUT, 'potter.json'), JSON.stringify({ moves, picks }, null, 1));

    // What he got up to.
    const thing = (i: number) => ({ id: `t${i}`, name: `Thing ${i}`, picture: 'data:,', givenAt: 1700000000000 + i * 1000 });
    const pets: PetState[] = [FRESH_PET, { ...FRESH_PET, colours: ['#112233', '#445566', '#778899'], things: [thing(0), thing(1)] }];
    const did = pets.flatMap((pet, pi) => [1, 2, 5, 12, 30].map((gap) => ({ pet: pi, gap, did: whatHeDid(pet, gap, seeded(gap * 7 + pi)) })));
    const back = comeBack(pets[1], 4, '2026-12-02', seeded(5));
    // Midday on both, so any time zone puts them on the same dates.
    const noon = new Date(2026, 11, 2, 12).getTime();
    const when = [0, 1, 3, 30, 100, 400].map((daysAgo) => ({ givenAt: noon - daysAgo * 86400000, now: noon, text: whenGiven(noon - daysAgo * 86400000, noon) }));
    writeFileSync(
      join(OUT, 'away.json'),
      JSON.stringify(
        { howMany: [0, 0.5, 1, 2, 3, 9, 10, 20, 21, 400].map((g) => ({ gap: g, n: howMany(g) })), did, back: back.lately, readBack: readLately(back.lately), when },
        null,
        1,
      ),
    );

    // When he decides to make a present.
    const AT = new Date(2026, 10, 13, 12, 0, 0).getTime();
    const DAY = 86400000;
    const src0 = { width: 480, height: 480, background: '#ffffff', shapes: [] };
    const th = (id: string, givenAt: number, withSource = true) => ({ id, name: id, picture: 'data:,', givenAt, ...(withSource ? { source: src0 } : {}) });
    const base: PetState = { ...FRESH_PET, metAt: AT - 30 * DAY };
    const cases: Array<[string, PetState]> = [
      ['none-without-a-drawing', { ...base, things: [th('a', AT, false)] }],
      ['a-new-step', { ...base, closeness: 40, things: [th('a', AT - DAY)] }],
      ['step-marked', { ...base, closeness: 40, things: [th('a', AT - DAY)], seen: ['gift.friends'] }],
      ['thank-you', { ...base, things: [th('a', AT - DAY), th('b', AT - DAY), th('c', AT - DAY)], lastPresentAt: AT - 2 * DAY, seen: ['gift.met'] }],
      ['too-soon', { ...base, things: [th('a', AT - DAY), th('b', AT - DAY), th('c', AT - DAY)], lastPresentAt: AT - 1000 }],
      ['too-few', { ...base, things: [th('a', AT - DAY)], lastPresentAt: AT - 9 * DAY }],
      ['same-day', { ...base, closeness: 400, things: [th('a', AT - DAY)], lastPresentAt: AT - 60000 }],
    ];
    writeFileSync(join(OUT, 'present-due.json'), JSON.stringify({ at: AT, cases: cases.map(([name, pet]) => ({ name, pet, due: presentDue(pet, AT) })) }, null, 1));
  });
});
