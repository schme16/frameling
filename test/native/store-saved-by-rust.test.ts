/**
 * The other half of the native store's proof: files the Rust store saved with its undo steps
 * (native/target/store-saved-by-rust, written by `cargo test -p fl-doc`) open in today's Frameling, and undoing
 * through them step by step lands on the same documents the Rust store had at each step.
 * Skipped when the Rust tests haven't been run on this machine.
 */
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import type { Doc } from '../../src/core/format';
import { Store } from '../../src/core/store';
import { loadFile } from '../../src/io/file';

const SAVED = join(__dirname, '../../native/target/store-saved-by-rust');

const plain = (d: Doc) => JSON.parse(JSON.stringify(d));

const files = existsSync(SAVED) ? readdirSync(SAVED).filter((f) => f.endsWith('.frameling')) : [];

describe.skipIf(!files.length)('files the native store saved', () => {
  it.each(files)('%s opens with its steps, and undoes the same', (f) => {
    const loaded = loadFile(new Uint8Array(readFileSync(join(SAVED, f))));
    const states: Doc[] = JSON.parse(readFileSync(join(SAVED, f.replace(/\.frameling$/, '.states.json')), 'utf8'));
    expect(loaded.warnings).toEqual([]);
    const s = new Store();
    s.load(loaded.doc, null, loaded.history);
    expect(plain(s.get().doc)).toEqual(plain(states[0]));
    for (let i = 1; i < states.length; i++) {
      expect(s.canUndo()).toBe(true);
      s.undo();
      expect(plain(s.get().doc), `after undo ${i}`).toEqual(plain(states[i]));
    }
    expect(s.canUndo()).toBe(false);
  });
});
