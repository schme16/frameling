/**
 * Reference outputs for the native (Rust) port of polygon-clipping (native/crates/fl-geom/src/clip): today's package run
 * over hand-made shapes, the calls Frameling's own geometry tests make, and seeded random polygons, with inputs and
 * outputs (or the error it threw) written into native/goldens/geom/clip/ for native/crates/fl-geom/tests/clip.rs.
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/geom/clip):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/geom-clip.gen.test.ts
 */
import { mkdirSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { gzipSync } from 'node:zlib';
import { join } from 'node:path';
import { afterAll, describe, it, vi } from 'vitest';
import polygonClipping from 'polygon-clipping';

const run = process.env.NATIVE_GOLDENS === '1';
const OUT = join(__dirname, '../../native/goldens/geom/clip');

type Pair = [number, number];
type Geom = Pair[][][];
type Op = 'union' | 'intersection' | 'xor' | 'difference';
interface Case {
  name: string;
  op: Op;
  args: Geom[];
  out?: Geom;
  error?: true;
}

const recorded: Case[] = [];

// Wraps the real package so that every call the repo's own geometry makes while its tests run is written down.
vi.mock('polygon-clipping', async (importOriginal) => {
  const orig: any = await importOriginal();
  const real = orig.default ?? orig;
  const wrap = (op: string) => (...args: any[]) => {
    const rec = (globalThis as any).__clipRecorder as ((op: string, args: any[], out: any, err: boolean) => void) | undefined;
    try {
      const out = real[op](...args);
      rec?.(op, args, out, false);
      return out;
    } catch (e) {
      rec?.(op, args, undefined, true);
      throw e;
    }
  };
  const wrapped = { union: wrap('union'), intersection: wrap('intersection'), xor: wrap('xor'), difference: wrap('difference') };
  return { default: wrapped, ...wrapped };
});

/** A polygon or multipolygon, as a multipolygon. */
function norm(g: any): Geom {
  if (Array.isArray(g) && g.length && Array.isArray(g[0]) && g[0].length && Array.isArray(g[0][0]) && typeof g[0][0][0] === 'number') return [g];
  return g;
}

const verts = (g: Geom) => g.reduce((n, p) => n + p.reduce((m, r) => m + r.length, 0), 0);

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

function call(op: Op, args: Geom[]): Case {
  const c: Case = { name: '', op, args };
  try {
    c.out = (polygonClipping as any)[op](...args);
  } catch {
    c.error = true;
  }
  return c;
}

const OPS: Op[] = ['union', 'intersection', 'xor', 'difference'];

function allOps(name: string, args: Geom[], into: Case[]) {
  for (const op of OPS) {
    const c = call(op, args);
    c.name = `${name}/${op}`;
    into.push(c);
  }
}

const rect = (x: number, y: number, w: number, h: number): Pair[] => [[x, y], [x + w, y], [x + w, y + h], [x, y + h], [x, y]];
const poly = (...rings: Pair[][]): Geom => [rings];

/** Hand-made shapes: the classic trouble spots for a sweep line. */
function handMade(): Case[] {
  const out: Case[] = [];
  const shapes: Record<string, Geom[]> = {
    overlap: [poly(rect(0, 0, 10, 10)), poly(rect(5, 5, 10, 10))],
    'shared-edge': [poly(rect(0, 0, 10, 10)), poly(rect(10, 0, 10, 10))],
    'shared-edge-partial': [poly(rect(0, 0, 10, 10)), poly(rect(10, 5, 10, 10))],
    'corner-touch': [poly(rect(0, 0, 10, 10)), poly(rect(10, 10, 10, 10))],
    identical: [poly(rect(0, 0, 10, 10)), poly(rect(0, 0, 10, 10))],
    nested: [poly(rect(0, 0, 10, 10)), poly(rect(2, 2, 4, 4))],
    'nested-touching': [poly(rect(0, 0, 10, 10)), poly(rect(0, 0, 4, 4))],
    disjoint: [poly(rect(0, 0, 10, 10)), poly(rect(20, 20, 5, 5))],
    'with-hole': [poly(rect(0, 0, 20, 20), rect(5, 5, 10, 10)), poly(rect(10, 10, 20, 20))],
    'hole-filled': [poly(rect(0, 0, 20, 20), rect(5, 5, 10, 10)), poly(rect(5, 5, 10, 10))],
    'two-holes': [poly(rect(0, 0, 30, 10), rect(2, 2, 4, 6), rect(10, 2, 4, 6)), poly(rect(4, 0, 8, 10))],
    'island-in-hole': [poly(rect(0, 0, 20, 20), rect(4, 4, 12, 12)), poly(rect(8, 8, 4, 4))],
    bowtie: [poly([[0, 0], [10, 10], [10, 0], [0, 10], [0, 0]]), poly(rect(2, 2, 6, 6))],
    'self-touch': [poly([[0, 0], [10, 0], [10, 10], [5, 0], [0, 10], [0, 0]]), poly(rect(0, 0, 10, 5))],
    'collinear-points': [poly([[0, 0], [5, 0], [10, 0], [10, 5], [10, 10], [5, 10], [0, 10], [0, 5], [0, 0]]), poly(rect(5, 5, 10, 10))],
    'repeated-points': [poly([[0, 0], [0, 0], [10, 0], [10, 0], [10, 10], [0, 10], [0, 0]]), poly(rect(5, 5, 10, 10))],
    unclosed: [poly([[0, 0], [10, 0], [10, 10], [0, 10]]), poly([[5, 5], [15, 5], [15, 15], [5, 15]])],
    triangle: [poly([[0, 0], [10, 0], [5, 10], [0, 0]]), poly([[0, 5], [10, 5], [5, -5], [0, 5]])],
    sliver: [poly([[0, 0], [100, 0], [100, 1e-9], [0, 0]]), poly(rect(50, -1, 10, 2))],
    'near-vertical': [poly([[0, 0], [1e-12, 10], [5, 10], [5, 0], [0, 0]]), poly(rect(-1, 3, 7, 3))],
    'float-noise': [poly(rect(0.1, 0.2, 0.3, 0.1 + 0.2)), poly(rect(0.4, 0.30000000000000004, 0.3, 0.3))],
    big: [poly(rect(1e9, 1e9, 1e6, 1e6)), poly(rect(1e9 + 5e5, 1e9 + 5e5, 1e6, 1e6))],
    tiny: [poly(rect(1e-9, 1e-9, 1e-9, 1e-9)), poly(rect(1.5e-9, 1.5e-9, 1e-9, 1e-9))],
    negative: [poly(rect(-10, -10, 15, 15)), poly(rect(-5, -5, 15, 15))],
    multi: [[rect(0, 0, 5, 5), rect(10, 0, 5, 5)].map((r) => [r]), poly(rect(3, -1, 10, 7))],
    'three-way': [poly(rect(0, 0, 10, 10)), poly(rect(5, 0, 10, 10)), poly(rect(2, 5, 10, 10))],
    'four-way': [poly(rect(0, 0, 10, 10)), poly(rect(5, 0, 10, 10)), poly(rect(2, 5, 10, 10)), poly(rect(-3, 3, 6, 6))],
    'empty-first': [[], poly(rect(0, 0, 4, 4))],
    'empty-second': [poly(rect(0, 0, 4, 4)), []],
    'cross-star': [poly([[0, 3], [10, 3], [10, 7], [0, 7], [0, 3]]), poly([[3, 0], [7, 0], [7, 10], [3, 10], [3, 0]])],
    'diamond-in-square': [poly(rect(0, 0, 10, 10)), poly([[5, 0], [10, 5], [5, 10], [0, 5], [5, 0]])],
    'ring-gap': [poly(rect(0, 0, 10, 10), rect(3, 3, 4, 4)), poly(rect(3, 3, 4, 4), rect(4, 4, 2, 2))],
  };
  for (const [name, args] of Object.entries(shapes)) allOps(`hand/${name}`, args, out);
  // error shapes
  const bad: Record<string, any[]> = {
    'empty-ring': [[[[]]]],
    'empty-poly': [[[]]],
    'one-point': [[[[[1, 1]]]]],
    'two-points': [[[[[0, 0], [5, 5]]]]],
  };
  for (const [name, args] of Object.entries(bad)) {
    for (const op of OPS) {
      const c = call(op, args as Geom[]);
      c.name = `hand/bad-${name}/${op}`;
      out.push(c);
    }
  }
  return out;
}

/** Shapes for the random cases. Each makes a ring of 3 or more points (not closed: the library closes it). */
function randomRing(rnd: () => number, kind: string): Pair[] {
  const cx = Math.floor(rnd() * 20);
  const cy = Math.floor(rnd() * 20);
  const grid = (v: number) => Math.round(v);
  switch (kind) {
    case 'convex': {
      const n = 3 + Math.floor(rnd() * 9);
      const r = 2 + rnd() * 10;
      const angles = Array.from({ length: n }, () => rnd() * Math.PI * 2).sort((a, b) => a - b);
      return angles.map((a) => [cx + Math.cos(a) * r, cy + Math.sin(a) * r] as Pair);
    }
    case 'star': {
      const n = 5 + Math.floor(rnd() * 12);
      return Array.from({ length: n }, (_, i) => {
        const a = (i / n) * Math.PI * 2;
        const r = 2 + rnd() * 9;
        return [cx + Math.cos(a) * r, cy + Math.sin(a) * r] as Pair;
      });
    }
    case 'scribble': {
      const n = 3 + Math.floor(rnd() * 8);
      return Array.from({ length: n }, () => [cx + (rnd() - 0.5) * 20, cy + (rnd() - 0.5) * 20] as Pair);
    }
    case 'gridrect': {
      const x = grid(rnd() * 8);
      const y = grid(rnd() * 8);
      const w = 1 + grid(rnd() * 6);
      const h = 1 + grid(rnd() * 6);
      return [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
    }
    case 'gridpoly': {
      const n = 3 + Math.floor(rnd() * 6);
      const pts = Array.from({ length: n }, () => [grid(rnd() * 8), grid(rnd() * 8)] as Pair);
      return pts;
    }
    case 'collinear': {
      const x = grid(rnd() * 8);
      const y = grid(rnd() * 8);
      const w = 2 + grid(rnd() * 6);
      const h = 2 + grid(rnd() * 6);
      const ring: Pair[] = [];
      for (let i = 0; i < w; i++) ring.push([x + i, y]);
      for (let i = 0; i < h; i++) ring.push([x + w, y + i]);
      for (let i = w; i > 0; i--) ring.push([x + i, y + h]);
      for (let i = h; i > 0; i--) ring.push([x, y + i]);
      return ring;
    }
    case 'sliver': {
      const x = rnd() * 10;
      const y = rnd() * 10;
      const len = 1 + rnd() * 20;
      const th = 10 ** -(3 + Math.floor(rnd() * 9));
      const a = rnd() * Math.PI;
      const dx = Math.cos(a) * len;
      const dy = Math.sin(a) * len;
      return [[x, y], [x + dx, y + dy], [x + dx + th, y + dy - th], [x + th, y - th]];
    }
    case 'circle': {
      const n = 8 + Math.floor(rnd() * 40);
      const r = 1 + rnd() * 8;
      const sx = 0.5 + rnd();
      return Array.from({ length: n }, (_, i) => {
        const a = (i / n) * Math.PI * 2;
        return [cx + Math.cos(a) * r * sx, cy + Math.sin(a) * r] as Pair;
      });
    }
    case 'quantised': {
      const n = 3 + Math.floor(rnd() * 8);
      const r = 2 + rnd() * 9;
      return Array.from({ length: n }, (_, i) => {
        const a = (i / n) * Math.PI * 2 + rnd() * 0.3;
        return [Math.round((cx + Math.cos(a) * r) * 8) / 8, Math.round((cy + Math.sin(a) * r) * 8) / 8] as Pair;
      });
    }
    default:
      throw new Error(kind);
  }
}

const KINDS = ['convex', 'star', 'scribble', 'gridrect', 'gridpoly', 'collinear', 'sliver', 'circle', 'quantised'];

function randomPoly(rnd: () => number, kind: string, holes: boolean): Geom[number] {
  const outer = randomRing(rnd, kind);
  const rings = [outer];
  if (holes && rnd() < 0.5) {
    // a hole: a smaller copy of the outer ring, shrunk about its centre and wound the other way
    let mx = 0;
    let my = 0;
    for (const [x, y] of outer) {
      mx += x;
      my += y;
    }
    mx /= outer.length;
    my /= outer.length;
    const k = 0.2 + rnd() * 0.4;
    rings.push(outer.map(([x, y]) => [mx + (x - mx) * k, my + (y - my) * k] as Pair).reverse());
  }
  return rings;
}

function randomCases(seed: number, count: number, into: Case[]) {
  const rnd = seeded(seed);
  for (let i = 0; i < count; i++) {
    const kind = KINDS[Math.floor(rnd() * KINDS.length)];
    const kind2 = rnd() < 0.5 ? kind : KINDS[Math.floor(rnd() * KINDS.length)];
    const nargs = rnd() < 0.8 ? 2 : 3 + Math.floor(rnd() * 2);
    const args: Geom[] = [];
    for (let k = 0; k < nargs; k++) {
      const polys = rnd() < 0.2 ? 2 : 1;
      const g: Geom = [];
      for (let p = 0; p < polys; p++) g.push(randomPoly(rnd, k === 0 ? kind : kind2, rnd() < 0.4));
      args.push(g);
    }
    allOps(`random-${seed}/${i}-${kind}-${kind2}`, args, into);
  }
}

if (run) {
  (globalThis as any).__clipRecorder = (op: string, args: any[], out: any, err: boolean) => {
    const a = args.map(norm);
    if (a.reduce((n, g) => n + verts(g), 0) > 800) return;
    const c: Case = { name: '', op: op as Op, args: a };
    if (err) c.error = true;
    else c.out = out;
    recorded.push(c);
  };
}


// Run the repo's own geometry tests inside this file, so the recorder above sees every polygon-clipping call they make.
if (run) {
  // The setup file has already loaded the geometry with the real package, so load everything again behind the wrapper.
  vi.resetModules();
  await import('../setup-kinds');
  for (const f of ['boolean', 'merge', 'offset', 'tipRibbon', 'tipShapes', 'regions', 'stroke-to-path', 'line-style', 'width-edit', 'erase-bits']) {
    await import(`../geometry/${f}.test.ts`);
  }
}


/** Heavy on coincident and crossing edges: tiny integer grids, rotated grids (float intersections), near tangents. */
function stressCases(seed: number, count: number, into: Case[]) {
  const rnd = seeded(seed);
  for (let i = 0; i < count; i++) {
    const mode = i % 4;
    const nargs = 2 + (rnd() < 0.3 ? 1 + Math.floor(rnd() * 2) : 0);
    const args: Geom[] = [];
    const ang = rnd() * Math.PI;
    const rot = (x: number, y: number): Pair => (mode === 1 ? [x * Math.cos(ang) - y * Math.sin(ang), x * Math.sin(ang) + y * Math.cos(ang)] : [x, y]);
    for (let k = 0; k < nargs; k++) {
      const g: Geom = [];
      const polys = 1 + Math.floor(rnd() * 2);
      for (let p = 0; p < polys; p++) {
        const n = 3 + Math.floor(rnd() * 6);
        let ring: Pair[];
        if (mode === 2) {
          // two near-tangent circles
          const m = 12 + Math.floor(rnd() * 20);
          const r = 3 + Math.floor(rnd() * 2);
          const off = k * (2 * r - 1e-9 * Math.floor(rnd() * 3)) * (rnd() < 0.5 ? 1 : -1);
          ring = Array.from({ length: m }, (_, j) => [off + Math.cos((j / m) * Math.PI * 2) * r, Math.sin((j / m) * Math.PI * 2) * r] as Pair);
        } else if (mode === 3) {
          // collinear boxes on a half-integer grid, with extra points along the edges
          const x = Math.floor(rnd() * 5) / 2;
          const y = Math.floor(rnd() * 5) / 2;
          const w = (1 + Math.floor(rnd() * 4)) / 2;
          const h = (1 + Math.floor(rnd() * 4)) / 2;
          ring = [[x, y], [x + w / 2, y], [x + w, y], [x + w, y + h / 2], [x + w, y + h], [x + w / 2, y + h], [x, y + h]];
        } else {
          ring = Array.from({ length: n }, () => rot(Math.floor(rnd() * 5), Math.floor(rnd() * 5)));
        }
        const rings = [ring];
        if (rnd() < 0.25) rings.push(ring.map(([x, y]) => [x * 0.5 + 0.7, y * 0.5 + 0.7] as Pair));
        g.push(rings);
      }
      args.push(g);
    }
    allOps(`stress-${seed}/${i}-m${mode}`, args, into);
  }
}

describe.skipIf(!run)('native geom-clip goldens', () => {
  afterAll(() => {
    delete (globalThis as any).__clipRecorder;
    mkdirSync(OUT, { recursive: true });
    for (const f of readdirSync(OUT)) if (/\.json(\.gz)?$/.test(f)) rmSync(join(OUT, f));
    // Gzipped: the cases are about 11 MB as text, a tenth of that packed.
    const write = (file: string, cases: Case[]) => writeFileSync(join(OUT, `${file}.gz`), gzipSync(JSON.stringify(cases), { level: 9, mtime: 0 } as never));
    const hand = handMade();
    write('hand.json', hand);
    const rand: Case[] = [];
    randomCases(1, 60, rand);
    randomCases(2, 60, rand);
    randomCases(3, 60, rand);
    stressCases(4, 250, rand);
    stressCases(5, 250, rand);
    write('random-a.json', rand.slice(0, Math.ceil(rand.length / 2)));
    write('random-b.json', rand.slice(Math.ceil(rand.length / 2)));
    // the repo's own geometry: dedupe identical calls, name them in call order
    const seen = new Set<string>();
    const repo: Case[] = [];
    for (const c of recorded) {
      const key = JSON.stringify([c.op, c.args]);
      if (seen.has(key)) continue;
      seen.add(key);
      c.name = `repo/${repo.length}/${c.op}`;
      repo.push(c);
    }
    const per = 500;
    for (let i = 0; i * per < repo.length; i++) write(`repo-${String(i).padStart(2, '0')}.json`, repo.slice(i * per, (i + 1) * per));
    process.stderr.write(`geom-clip goldens: ${hand.length} hand-made, ${rand.length} random, ${repo.length} from the repo's tests (${recorded.length} calls seen)\n`);
  });

  it('writes the files in afterAll', () => {});
});
