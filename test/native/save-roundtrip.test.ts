/**
 * The two halves of "a file saved by one app opens in the other, the same":
 *
 * 1. Electron saves, native opens. Every example drawing is saved by today's `saveFile` into native/target/saved-by-electron,
 *    with what today's loader reads back from it (`<id>.expected.json`). `cargo test -p fl-app opens_what_electron_saved` opens
 *    each file in Rust and holds it to that.
 * 2. Native saves, Electron opens. `cargo test -p fl-app saved_by_the_app` saves every example through the app's own Save
 *    (the copy, the worker, the atomic write) into native/target/saved-by-app; this reads them with today's `loadFile` and
 *    holds them to the same expected document (apart from the id, which a new drawing gets of its own).
 *
 * Run this, then the cargo tests, then this again: the second half is skipped until the Rust side has written its files.
 */
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { setUidSource } from '../../src/core/doc';
import { loadFile, saveFile } from '../../src/io/file';
import { TEMPLATES } from '../../src/templates';

const BY_ELECTRON = join(__dirname, '../../native/target/saved-by-electron');
const BY_APP = join(__dirname, '../../native/target/saved-by-app');

function fnv(bytes: ArrayLike<number>): string {
  let h = 0x811c9dc5;
  for (let i = 0; i < bytes.length; i++) {
    h ^= bytes[i];
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return h.toString(16).padStart(8, '0');
}

/** The document as plain JSON: pixels as their length and a checksum, tile cells as lists. */
const plain = (v: unknown): any =>
  JSON.parse(
    JSON.stringify(v, (_k, x) => {
      if (x instanceof Uint8Array || x instanceof Uint8ClampedArray) return { bytes: x.length, fnv: fnv(x) };
      if (x instanceof Uint32Array || x instanceof Float32Array || x instanceof Int32Array) return Array.from(x);
      return x;
    }),
  );

function steady() {
  let n = 0;
  setUidSource((prefix) => `${prefix}${(++n).toString(36).padStart(4, '0')}`);
}

const made = TEMPLATES.map((t) => {
  steady();
  try {
    return { id: t.id as string, doc: t.make() };
  } finally {
    setUidSource(null);
  }
});

describe('Electron saves, native opens', () => {
  it('writes every example drawing with what its own loader reads back', () => {
    mkdirSync(BY_ELECTRON, { recursive: true });
    for (const { id, doc } of made) {
      const bytes = saveFile(doc, 'roundtrip', new Date('2026-12-01T00:00:00Z'));
      writeFileSync(join(BY_ELECTRON, `${id}.frameling`), bytes);
      const loaded = loadFile(bytes);
      writeFileSync(join(BY_ELECTRON, `${id}.expected.json`), JSON.stringify(plain(loaded.doc)));
    }
    expect(readdirSync(BY_ELECTRON).filter((f) => f.endsWith('.frameling')).length).toBe(made.length);
  });
});

const savedByApp = existsSync(BY_APP) ? readdirSync(BY_APP).filter((f) => f.endsWith('.frameling')) : [];

describe.skipIf(!savedByApp.length)('native saves, Electron opens', () => {
  it.each(savedByApp)('%s opens in today\'s Frameling as the same drawing', (f) => {
    const loaded = loadFile(new Uint8Array(readFileSync(join(BY_APP, f))));
    const expected = JSON.parse(readFileSync(join(BY_ELECTRON, f.replace(/\.frameling$/, '.expected.json')), 'utf8'));
    const actual = plain(loaded.doc);
    // A new drawing gets an id of its own.
    delete actual.id;
    delete expected.id;
    expect(actual).toEqual(expected);
    expect(loaded.warnings).toEqual([]);
  });
});
