/**
 * Reference files for the native (Rust) rewrite: today's loader run over a set of `.frameling` files, with what it
 * read written beside each one, so native/crates/fl-format can be held to exactly the same result.
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/file):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/goldens.gen.test.ts
 */
import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { strFromU8, strToU8, unzipSync, zipSync } from 'fflate';
import { describe, it, vi } from 'vitest';
import { kitchenSinkDoc } from '../../src/export/kitchenSink';
import { loadFile, saveFile } from '../../src/io/file';
import { TEMPLATES } from '../../src/templates';
import { resetStore } from '../../src/core/store';
import { historyCases } from './historyCases';
import { variationCases } from './variationCases';

const OUT = join(__dirname, '../../native/goldens/file');
const run = process.env.NATIVE_GOLDENS === '1';

/** FNV-1a, 32 bits, as hex: a short stand-in for a pixel array that the Rust side computes the same way. */
function fnv(bytes: ArrayLike<number>): string {
  let h = 0x811c9dc5;
  for (let i = 0; i < bytes.length; i++) {
    h ^= bytes[i];
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return h.toString(16).padStart(8, '0');
}

/** The loaded result as plain JSON: byte arrays become { bytes, fnv }. */
function plain(v: unknown): unknown {
  return JSON.parse(
    JSON.stringify(v, (_k, x) => {
      if (x instanceof Uint8Array || x instanceof Uint8ClampedArray) return { bytes: x.length, fnv: fnv(x) };
      if (x instanceof Float32Array || x instanceof Int32Array || x instanceof Uint32Array) return Array.from(x);
      return x;
    }),
  );
}

/** A seeded stand-in for Math.random, so ids come out the same on every run and the files don't churn. */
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

/** Rewrites doc.json (and optionally the manifest) inside a saved file. */
function edit(bytes: Uint8Array, fix: (doc: any, manifest: any) => void): Uint8Array {
  const files = unzipSync(bytes);
  const doc = JSON.parse(strFromU8(files['doc.json']));
  const manifest = JSON.parse(strFromU8(files['manifest.json']));
  fix(doc, manifest);
  files['doc.json'] = strToU8(JSON.stringify(doc));
  files['manifest.json'] = strToU8(JSON.stringify(manifest, null, 2));
  return zipSync(files, { level: 6, mtime: Date.UTC(2026, 10, 29) });
}

const firstVector = (doc: any) => Object.values(doc.drawings).find((d: any) => d.kind === 'vector' && d.shapes?.length) as any;

describe.skipIf(!run)('native goldens', () => {
  it('writes the file goldens', () => {
    rmSync(OUT, { recursive: true, force: true });
    mkdirSync(OUT, { recursive: true });
    const when = new Date(Date.UTC(2026, 10, 29));
    const cases: { name: string; bytes: Uint8Array }[] = [];
    const add = (name: string, bytes: Uint8Array) => cases.push({ name, bytes });

    let seed = 1;
    const make = (fn: () => any) => {
      vi.spyOn(Math, 'random').mockImplementation(seeded(seed++));
      // Ids carry the time too: pinned, so the files only change when the code does.
      vi.spyOn(Date, 'now').mockReturnValue(when.getTime());
      try {
        return fn();
      } finally {
        vi.restoreAllMocks();
      }
    };

    for (const t of TEMPLATES) add(`template-${t.id}`, saveFile(make(() => t.make()), 'goldens', when));
    const sink = saveFile(make(kitchenSinkDoc), 'goldens', when);
    add('kitchen-sink', sink);
    add('fixture-pan-fill-gap', new Uint8Array(readFileSync(join(__dirname, '../fixtures/pan-fill-gap.frameling'))));

    // Damaged and old files, to hold the repairs to the same outcome.
    const base = saveFile(make(() => TEMPLATES.find((t) => t.id === 'bouncing-ball')!.make()), 'goldens', when);
    add('damaged-orphan-cel', edit(base, (d) => d.layers[0].cels.push({ start: 999, drawing: 'no-such-drawing' })));
    add('damaged-unsorted-cels', edit(base, (d) => d.layers[0].cels.reverse()));
    add('damaged-unknown-shape', edit(base, (d) => firstVector(d).shapes.splice(1, 0, { type: 'hologram', id: 'h1', glow: 3 })));
    add('damaged-missing-fields', edit(base, (d) => { delete d.fps; delete d.markers; delete d.swatches; d.width = 'wide'; }));
    add('damaged-extra-keys', edit(base, (d) => { d.futureThing = { a: [1, 2.5] }; d.layers[0].future = true; firstVector(d).shapes[0].future = 'x'; }));
    add('damaged-ext', edit(base, (d) => { d.ext = { 'my.plugin': { deep: { er: [1, { x: 'y' }] } } }; d.layers[0].ext = { 'bad name!': 1, ok: 2 }; }));
    add('old-v1-pingpong', edit(base, (d, m) => { m.version = 1; d.version = 1; d.clips = [{ id: 'c1', name: 'bounce', start: 0, end: 4, direction: 'pingpong', repeat: 3 }, { id: 'c2', name: 'once', start: 0, end: 4, direction: 'pingpong' }]; }));
    add('object-points', edit(base, (d) => {
      for (const dr of Object.values(d.drawings) as any[])
        for (const s of dr.shapes ?? [])
          if (s.type === 'stroke' && Array.isArray(s.points) && typeof s.points[0] === 'number') {
            const o = [];
            for (let i = 0; i + 2 < s.points.length; i += 3) o.push({ x: s.points[i], y: s.points[i + 1], p: s.points[i + 2] });
            s.points = o;
          }
    }));

    // Artboard variations: only the changes are stored, and worked out again on opening.
    for (const c of variationCases(make)) add(c.name, c.bytes);
    // Undo and redo steps kept in the file.
    for (const c of historyCases(make)) add(c.name, c.bytes);

    const index: string[] = [];
    for (const c of cases) {
      writeFileSync(join(OUT, `${c.name}.frameling`), c.bytes);
      let result: unknown;
      try {
        const loaded = loadFile(c.bytes);
        result = plain({ doc: loaded.doc, manifest: loaded.manifest, warnings: loaded.warnings, history: loaded.history ? true : undefined });
        // The steps as they came back: what they do and how to take them back.
        if (loaded.history) writeFileSync(join(OUT, `${c.name}.history.json`), JSON.stringify(plain(loaded.history), null, 1));
      } catch (e) {
        result = { error: String((e as Error).message) };
      }
      writeFileSync(join(OUT, `${c.name}.loaded.json`), JSON.stringify(result, null, 1));
      index.push(c.name);
      // What today's Frameling writes when it saves that document again: doc.json as text, the manifest, and the entries.
      try {
        // A file with steps is saved again with them, the way the app does once they are back in the store.
        const loaded = loadFile(c.bytes);
        let history;
        if (loaded.history) {
          const s = resetStore();
          s.load(loaded.doc, null, loaded.history);
          history = s.historyForSave() ?? undefined;
        }
        const again = unzipSync(saveFile(loaded.doc, 'goldens', when, history ? { history } : {}));
        const steps = again['history/steps.json'];
        const data = again['history/data.bin'];
        const saved = { docJson: strFromU8(again['doc.json']), manifest: JSON.parse(strFromU8(again['manifest.json'])), entries: Object.keys(again), ...(steps ? { historySteps: strFromU8(steps) } : {}), ...(data ? { historyData: { bytes: data.length, fnv: fnv(data) } } : {}) };
        writeFileSync(join(OUT, `${c.name}.saved.json`), JSON.stringify(saved, null, 1));
      } catch {
        // A file that doesn't open has nothing to save again.
      }
    }
    // Refusals: not a zip, no doc.json, a version from the future.
    const refuse = (name: string, bytes: Uint8Array) => {
      writeFileSync(join(OUT, `${name}.frameling`), bytes);
      let result: unknown;
      try {
        loadFile(bytes);
        result = { error: null };
      } catch (e) {
        result = { error: String((e as Error).message) };
      }
      writeFileSync(join(OUT, `${name}.loaded.json`), JSON.stringify(result, null, 1));
      index.push(name);
    };
    refuse('refuse-not-a-zip', strToU8('hello, this is not a zip'));
    refuse('refuse-no-doc', zipSync({ 'manifest.json': strToU8(JSON.stringify({ format: 'frameling', version: 3 })) }, { mtime: Date.UTC(2026, 10, 29) }));
    refuse('refuse-future-version', edit(base, (d, m) => { m.version = 99; d.version = 99; }));
    refuse('refuse-unknown-layer-kind', edit(base, (d) => { d.layers[0].kind = 'hologram'; }));
    writeFileSync(join(OUT, 'index.json'), JSON.stringify(index, null, 1));
  });
});
