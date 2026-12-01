// @vitest-environment jsdom
/**
 * Reference runs for the export commands of the native app (`wip/native-export-cmds`): the artboard atlas (src/artboards/pack.ts), the
 * timelapse's maths (src/timelapse/plan.ts) and the Firebot setup file (src/streamdoor/firebotSetup.ts). Written to
 * native/goldens/exportcmds so the Rust ports can be held to them:
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/exportcmds.gen.test.ts
 */
import { mkdirSync, writeFileSync, existsSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, expect, it } from 'vitest';
import type { RawImage } from '../../src/io/png';
import type { Clip } from '../../src/core/format';
import { packArtboardAtlas, type ArtboardFrames } from '../../src/artboards/pack';
import {
  DEFAULT_LENGTH, END_HOLD_SECONDS, LENGTHS, MAX_PICTURES, MAX_SIDE, MIN_SIDE, clock, exportSize, fitInBox, fpsFor, inOrder, latestSession, limitsFor, overBound, parsePictureId,
  pictureBox, pictureId, pixelHash, sessionName, speedUp, staleIds, thin, timing, whenToTake, words,
} from '../../src/timelapse/plan';
import { resetStore, store } from '../../src/core/store';
import { setUidSource } from '../../src/core/doc';
import { setChoice } from '../../src/core/choices';
import type { Doc } from '../../src/core/format';
import { goToArtboard, installArtboards, resetArtboardView } from '../../src/artboards/ops';
import { makeVariation, paletteScope, recolourOpenVariation } from '../../src/artboards/variations';
import { drawingColours } from '../../src/artboards/paletteOverride';
import { buildFirebotSetup, cleanAddress, firebotSetupText } from '../../src/streamdoor/firebotSetup';

const OUT = join(__dirname, '../../native/goldens/exportcmds');
const run = process.env.NATIVE_GOLDENS === '1';

function write(name: string, data: unknown): void {
  mkdirSync(OUT, { recursive: true });
  writeFileSync(join(OUT, `${name}.json.gz`), gzipSync(JSON.stringify(data)));
}

// A tiny deterministic picture: a coloured block inside see-through margins, so trimming has something to do.
function pic(w: number, h: number, seed: number, margin: number): RawImage {
  const pixels = new Uint8ClampedArray(w * h * 4);
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      if (x < margin || y < margin || x >= w - margin || y >= h - margin) continue;
      const i = (y * w + x) * 4;
      pixels[i] = (seed * 53 + x * 7) % 256;
      pixels[i + 1] = (seed * 29 + y * 11) % 256;
      pixels[i + 2] = (seed * 97 + x * y) % 256;
      pixels[i + 3] = 255;
    }
  }
  return { width: w, height: h, pixels };
}
const raw = (i: RawImage) => ({ width: i.width, height: i.height, pixels: Buffer.from(i.pixels).toString('base64') });
const clip = (name: string, start: number, end: number, loop = true, extra: Record<string, unknown> = {}): Clip => ({ id: `c-${name}`, name, start, end, loop, ...extra }) as Clip;

describe.skipIf(!run)('export command goldens', () => {
  it('writes the artboard atlas', () => {
    const sets = (n: number): ArtboardFrames[] => [
      { name: 'Hero idle', frames: [pic(12, 10, 1, 2), pic(12, 10, 1, 2), pic(12, 10, 2, 3), pic(12, 10, 3, 1)], clips: [clip('Blink', 1, 2, false), clip('Back', 0, 3, true, { direction: 'reverse' })], fps: 12 },
      { name: 'Hero run', frames: [pic(16, 8, 4, 1), pic(16, 8, 5, 2)], clips: [], fps: 24 },
      { name: 'Wave', frames: [pic(9, 9, 6, 0)], clips: [clip('Whole', 0, 0)] },
    ].slice(0, n) as ArtboardFrames[];
    const cases: unknown[] = [];
    const add = (label: string, s: ArtboardFrames[], o: { fps: number; scale: number; trim?: boolean; padding?: number; pot?: boolean; maxSide: number }) => {
      const r = packArtboardAtlas(s, { ...o, image: 'game-atlas.png' });
      const input = { sets: s.map((x) => ({ name: x.name, frames: x.frames.map(raw), clips: x.clips, fps: x.fps ?? null })), options: { ...o, trim: o.trim ?? null, padding: o.padding ?? null, pot: o.pot ?? null, image: 'game-atlas.png' } };
      cases.push('problem' in r ? { label, input, problem: r.problem } : { label, input, image: raw(r.image), json: r.json, names: r.names });
    };
    add('three, trimmed', sets(3), { fps: 12, scale: 1, maxSide: 4096 });
    add('three, trimmed, pot, padding 2', sets(3), { fps: 12, scale: 2, maxSide: 4096, pot: true, padding: 2 });
    add('three, not trimmed', sets(3), { fps: 12, scale: 1, trim: false, maxSide: 4096 });
    add('two', sets(2), { fps: 8, scale: 1, maxSide: 4096, padding: 0 });
    add('one', sets(1), { fps: 12, scale: 1, maxSide: 4096 });
    add('too big', sets(3), { fps: 12, scale: 1, maxSide: 12 });
    add('none', [], { fps: 12, scale: 1, maxSide: 4096 });
    write('atlas', cases);
    expect(cases.length).toBe(7);
  });

  it('writes the timelapse maths', () => {
    const boxes = [[100, 80], [1, 1], [16, 16], [639, 400], [640, 640], [1280, 720], [1281, 721], [4000, 3000], [64, 4000], [33, 17]].map(([w, h]) => ({ w, h, box: pictureBox(w, h) }));
    const fits = [[400, 300, 640, 480], [300, 400, 640, 480], [640, 480, 640, 480], [10, 10, 100, 40], [0, 0, 100, 100]].map(([a, b, c, d]) => ({ in: [a, b, c, d], out: fitInBox(a, b, c, d) }));
    const whens: unknown[] = [];
    for (const changed of [true, false]) for (const lastAt of [null, 1000, 4500]) for (const busy of [true, false]) for (const paused of [true, false]) {
      const facts = { changed, lastAt, now: 5000, gapMs: 4000, busy, paused };
      whens.push({ facts, out: whenToTake(facts) });
    }
    const timings = [];
    for (const n of [0, 1, 2, 3, 10, 50, 1200]) for (const s of [null, 10, 20, 30, 60]) for (const fps of [15, 30]) timings.push({ n, s, fps, out: timing(n, s, fps) });
    const kept = (n: number, bytes = 1000) => Array.from({ length: n }, (_, i) => ({ id: pictureId('0abc12345', i), at: 1000 + i * 10, bytes }));
    const thins = [
      { list: kept(10), limits: { pictures: 20, bytes: 1e9 }, gap: 4000 },
      { list: kept(10), limits: { pictures: 6, bytes: 1e9 }, gap: 4000 },
      { list: kept(33), limits: { pictures: 5, bytes: 1e9 }, gap: 4000 },
      { list: kept(40, 500), limits: { pictures: 100, bytes: 5000 }, gap: 100000 },
      { list: kept(2), limits: { pictures: 1, bytes: 1 }, gap: 4000 },
      { list: [...kept(8)].reverse(), limits: { pictures: 4, bytes: 1e9 }, gap: 4000 },
    ].map((c) => ({ ...c, over: overBound(c.list, c.limits), out: thin(c.list, c.limits, c.gap), sorted: inOrder(c.list).map((k) => k.id) }));
    const entries = [
      { id: pictureId('0aaaaaaaa', 0), size: 10, modified: 5 }, { id: pictureId('0aaaaaaaa', 1), size: 11, modified: 6 },
      { id: pictureId('0bbbbbbbb', 1), size: 12, modified: 9 }, { id: pictureId('0bbbbbbbb', 0), size: 13, modified: 8 },
      { id: 'something-else', size: 1, modified: 1 },
    ];
    const data = {
      constants: { MAX_SIDE, MIN_SIDE, MAX_PICTURES, END_HOLD_SECONDS, DEFAULT_LENGTH, lengths: LENGTHS, limitsDisk: limitsFor(true), limitsMemory: limitsFor(false) },
      boxes, fits, whens, timings, thins,
      hashes: [[0, 0, 0, 0], [1, 2, 3, 4], [255, 255, 255, 255, 1, 2, 3, 4], [9, 8, 7, 6, 5, 4, 3, 2]].map((p) => ({ pixels: p, hash: pixelHash(new Uint8ClampedArray(p)) })),
      sessions: [0, 1000, 1700000000000, 1893456000123].map((t) => ({ t, name: sessionName(t) })),
      ids: [['0abc12345', 0], ['0abc12345', 35], ['0abc12345', 36], ['0abc12345', 46655]].map(([s, n]) => ({ s, n, id: pictureId(s as string, n as number), parsed: parsePictureId(pictureId(s as string, n as number)) })),
      badIds: ['tl-x', 'tl-0abc12345-0000', 'tl-0abc12345-000001', 'x'].map((id) => ({ id, parsed: parsePictureId(id) })),
      latest: { entries, out: latestSession(entries), none: latestSession([]) },
      stale: staleIds([{ id: entries[0].id, modified: 0 }, { id: entries[1].id, modified: 20 * 86400000 }, { id: 'nope', modified: 0 }], 21 * 86400000),
      speed: [[100, 10], [10, 100], [0, 5], [100, 0], [3600, 30]].map(([a, b]) => ({ a, b, out: speedUp(a, b) })),
      words: [0, 1, 2, 59, 60, 89, 90, 3599, 3600, 3700, 7200, 9000, 86400].map((s) => ({ s, out: words(s) })),
      clocks: [0, 5, 59.9, 60, 65, 3599, 3600, 3723, -4].map((s) => ({ s, out: clock(s) })),
      sizes: [[640, 480, 'mp4'], [640, 480, 'gif'], [1280, 720, 'gif'], [1281, 721, 'webm'], [100, 100, 'gif'], [3, 3, 'mp4']].map(([w, h, f]) => ({ w, h, f, out: exportSize(w as number, h as number, f as 'mp4' | 'gif' | 'webm') })),
      fps: { mp4: fpsFor('mp4'), webm: fpsFor('webm'), gif: fpsFor('gif') },
    };
    write('timelapse', data);
    expect(timings.length).toBe(70);
  });

  it('writes the Firebot setup file', () => {
    const addresses = ['http://127.0.0.1:47212', 'http://127.0.0.1:47212/', '  http://localhost:9000///  ', '', '   ', 'http://192.168.1.20:5000'];
    write('firebot', { cases: addresses.map((address) => ({ address, clean: cleanAddress(address), text: firebotSetupText(address), value: buildFirebotSetup(address) })) });
    expect(addresses.length).toBe(6);
  });
});

// A document of two artboards, the first drawn in three colours (one of them a gradient), for the variation to follow.
function twoBoards(): Doc {
  const rect = (id: string, x: number, fill: string, extra: Record<string, unknown> = {}) => ({ id, type: 'path', paths: [{ closed: true, points: [{ x, y: 0 }, { x: x + 20, y: 0 }, { x: x + 20, y: 20 }, { x, y: 20 }] }], fill, stroke: { color: '#112233', width: 2 }, opacity: 1, ...extra });
  const grad = { type: 'linear', stops: [{ offset: 0, color: '#ff00ff' }, { offset: 1, color: '#00ffff' }] };
  const drawings: Record<string, unknown> = {
    d1: { id: 'd1', kind: 'vector', shapes: [rect('s1', 0, '#ff0000'), rect('s2', 30, '#00ff00')] },
    d2: { id: 'd2', kind: 'vector', shapes: [rect('s3', 0, '#336699', { fillGradient: grad }), rect('s4', 30, '#FF0000')] },
    d3: { id: 'd3', kind: 'vector', shapes: [rect('s5', 0, '#abcdef')] },
  };
  const layer = (id: string, name: string, cels: { id: string; start: number; length: number; drawingId: string }[]) => ({ id, name, kind: 'vector', visible: true, locked: false, opacity: 1, cels });
  return {
    format: 'frameling', version: 5, lineage: true, id: 'd-recol', name: 'Boards', width: 100, height: 60, fps: 12, length: 4, background: '#ffffff',
    layers: [layer('L1', 'Lines', [{ id: 'c1', start: 0, length: 2, drawingId: 'd1' }, { id: 'c2', start: 2, length: 2, drawingId: 'd2' }])],
    drawings, clips: [], markers: [], swatches: [],
    artboards: [{ id: 'bd1', name: 'Hero', x: 0, y: 0 }, { id: 'bd2', name: 'Other', x: 160, y: 0, content: { width: 100, height: 60, background: '#ffffff', length: 2, fps: 12, layers: [layer('L9', 'Back', [{ id: 'c9', start: 0, length: 2, drawingId: 'd3' }])], clips: [], markers: [] } }],
    activeArtboard: 'bd1',
  } as unknown as Doc;
}

describe.skipIf(!run)('recolour a variation goldens', () => {
  it('writes the steps', () => {
    let n = 0;
    setUidSource((p) => `${p}${++n}`);
    setChoice('variations.frame', 'fill');
    const s = resetStore(structuredClone(twoBoards()));
    resetArtboardView();
    installArtboards();
    const notOne = (() => {
      const d = structuredClone(s.get().doc);
      return { returned: recolourOpenVariation(d, [{ from: '#ff0000', to: '#0000ff' }]), same: JSON.stringify(d) === JSON.stringify(s.get().doc) };
    })();
    let made: string | null = null;
    s.update('Make a variation', (d) => void (made = makeVariation(d as Doc, 'bd1')));
    goToArtboard(made!);
    const view = () => {
      const d = s.get().doc;
      const seen = new Map<number, string>();
      const scope = paletteScope(d);
      for (const [id, dr] of Object.entries(d.drawings)) if (scope(id)) drawingColours(dr, seen);
      return { artboards: JSON.parse(JSON.stringify(d.artboards)), drawings: JSON.parse(JSON.stringify(d.drawings)), colours: [...seen.values()].slice(0, 40) };
    };
    const start = JSON.parse(JSON.stringify(s.get().doc));
    const steps: unknown[] = [];
    const step = (swaps: { from: string; to: string }[]) => {
      let returned: boolean | null = null;
      s.update('Recolour this variation', (d) => void (returned = recolourOpenVariation(d as Doc, swaps)));
      steps.push({ swaps, returned, ...view() });
    };
    step([{ from: '#ff0000', to: '#0000ff' }]);
    step([{ from: '#0000ff', to: '#ffff00' }, { from: '#00ff00', to: '#00FF00' }]);
    step([{ from: '#ff00ff', to: '#101010' }, { from: 'nope', to: '#222222' }, { from: '#abcdef', to: 'bad' }]);
    step([{ from: '#ffff00', to: '#ff0000' }]);
    step([]);
    step([{ from: '#101010', to: '#ff00ff' }, { from: '#00ff00', to: '#00ff00' }]);
    write('recolour-variation', { notOne, start, startColours: view().colours, steps });
    expect(steps.length).toBe(6);
  });
});

describe('export command goldens exist', () => {
  it.skipIf(run)('has been written', () => {
    for (const n of ['atlas', 'timelapse', 'firebot', 'recolour-variation']) expect(existsSync(join(OUT, `${n}.json.gz`)), `run NATIVE_GOLDENS=1 npx vitest run test/native/exportcmds.gen.test.ts to write ${n}`).toBe(true);
  });
});
