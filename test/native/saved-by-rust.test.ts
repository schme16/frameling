/**
 * The other half of the native writer's proof: today's loader opens every file the Rust writer saved
 * (native/target/saved-by-rust, written by `cargo test -p fl-format`) and reads the same document as from the original,
 * with the same undo and redo steps.
 * Skipped when the Rust tests haven't been run on this machine.
 */
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { loadFile } from '../../src/io/file';

const SAVED = join(__dirname, '../../native/target/saved-by-rust');
const GOLDENS = join(__dirname, '../../native/goldens/file');

function fnv(bytes: ArrayLike<number>): string {
  let h = 0x811c9dc5;
  for (let i = 0; i < bytes.length; i++) {
    h ^= bytes[i];
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return h.toString(16).padStart(8, '0');
}

const plain = (v: unknown): unknown =>
  JSON.parse(
    JSON.stringify(v, (_k, x) => {
      if (x instanceof Uint8Array || x instanceof Uint8ClampedArray) return { bytes: x.length, fnv: fnv(x) };
      if (x instanceof Float32Array || x instanceof Int32Array || x instanceof Uint32Array) return Array.from(x);
      return x;
    }),
  );

const files = existsSync(SAVED) ? readdirSync(SAVED).filter((f) => f.endsWith('.frameling')) : [];

describe.skipIf(!files.length)('files the native writer saved', () => {
  it.each(files)('%s opens in today\'s Frameling as the same document', (f) => {
    const loaded = loadFile(new Uint8Array(readFileSync(join(SAVED, f))));
    const golden = JSON.parse(readFileSync(join(GOLDENS, f.replace(/\.frameling$/, '.loaded.json')), 'utf8'));
    expect(plain(loaded.doc)).toEqual(golden.doc);
    expect(loaded.warnings).toEqual([]);
    // Undo steps the Rust writer kept come back as the same steps.
    const steps = join(GOLDENS, f.replace(/\.frameling$/, '.history.json'));
    if (existsSync(steps)) expect(plain(loaded.history)).toEqual(JSON.parse(readFileSync(steps, 'utf8')));
    else expect(loaded.history).toBeUndefined();
  });
});

// Files saved the second time, from what the first save kept (pictures already made, pieces of doc.json already squeezed):
// written by `cargo test -p fl-format --test reuse`, each next to what the Rust reader made of it.
const REUSED = join(__dirname, '../../native/target/saved-by-rust-reuse');
const reused = existsSync(REUSED) ? readdirSync(REUSED).filter((f) => f.endsWith('.frameling')) : [];

describe.skipIf(!reused.length)('files the native writer saved from what the last save kept', () => {
  it.each(reused)('%s opens in today\'s Frameling as the same document', (f) => {
    const loaded = loadFile(new Uint8Array(readFileSync(join(REUSED, f))));
    const rust = JSON.parse(readFileSync(join(REUSED, f.replace(/\.frameling$/, '.loaded.json')), 'utf8'));
    expect(plain(loaded.doc)).toEqual(rust.doc);
    expect(loaded.warnings).toEqual([]);
  });
});
