/** Shared by the geom-*.gen.test.ts files: a seeded random, and a writer for native/goldens/geom/<area>/<name>.json. */
import { mkdirSync, writeFileSync } from 'node:fs';
import { gzipSync } from 'node:zlib';
import { join } from 'node:path';

export const GEOM_OUT = join(__dirname, '../../native/goldens/geom');
export const runGoldens = process.env.NATIVE_GOLDENS === '1';

/** A seeded stand-in for Math.random, so the files come out the same on every run and don't churn. */
export function seeded(seed: number): () => number {
  let s = seed >>> 0;
  return () => {
    s = (s + 0x6d2b79f5) >>> 0;
    let t = s;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** Writes `{ cases }` for one function into native/goldens/geom/<area>/<name>.json.gz, gzipped to keep the repo small (numbers that JSON cannot hold become strings). */
export function writeGolden(area: string, name: string, cases: unknown[]): void {
  const dir = join(GEOM_OUT, area);
  mkdirSync(dir, { recursive: true });
  const text = JSON.stringify({ cases }, (_k, x) => (typeof x === 'number' && !Number.isFinite(x) ? String(x) : x));
  writeFileSync(join(dir, `${name}.json.gz`), gzipSync(text + '\n', { level: 9 }));
}

/** A random subpath: `n` points in a 100 x 100 box, with curve controls on some of them (`curvy` is the chance). */
export function randomSubPath(rnd: () => number, n: number, closed: boolean, curvy = 0.5): { points: { x: number; y: number; c1?: { x: number; y: number }; c2?: { x: number; y: number } }[]; closed: boolean } {
  const points = Array.from({ length: n }, (_, i) => {
    const p: { x: number; y: number; c1?: { x: number; y: number }; c2?: { x: number; y: number } } = { x: rnd() * 100, y: rnd() * 100 };
    if (i > 0 && rnd() < curvy) {
      p.c1 = { x: rnd() * 100, y: rnd() * 100 };
      p.c2 = { x: rnd() * 100, y: rnd() * 100 };
    }
    if (closed && i === 0 && rnd() < curvy) {
      p.c1 = { x: rnd() * 100, y: rnd() * 100 };
      p.c2 = { x: rnd() * 100, y: rnd() * 100 };
    }
    return p;
  });
  return { points, closed };
}

/** A random 0/1 mask, `density` set, as a plain array. */
export function randomMask(rnd: () => number, w: number, h: number, density: number): number[] {
  return Array.from({ length: w * h }, () => (rnd() < density ? 1 : 0));
}

/** A mask of blobs (a few discs), more like a drawing than noise. */
export function blobMask(rnd: () => number, w: number, h: number, blobs: number): number[] {
  const m = new Array<number>(w * h).fill(0);
  for (let b = 0; b < blobs; b++) {
    const cx = rnd() * w;
    const cy = rnd() * h;
    const r = 1.5 + rnd() * Math.min(w, h) * 0.3;
    for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) if ((x - cx) ** 2 + (y - cy) ** 2 <= r * r) m[y * w + x] = 1;
  }
  return m;
}
