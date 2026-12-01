import { describe, expect, it } from 'vitest';
import { newDoc, uid } from '../../src/core/doc';
import { changesNothing } from '../../src/core/samePatches';
import { Store } from '../../src/core/store';

describe('a change that changes nothing', () => {
  it('leaves Undo alone when every value put back is equal to what was there', () => {
    const s = new Store(newDoc());
    s.update('Rename', (d) => {
      d.name = 'Walk cycle';
    });
    expect(s.undoLabel()).toBe('Rename');
    // A new array holding the same layers in the same order, as "Move layer to front" does on the front layer.
    s.update('Move layer to front', (d) => {
      d.layers = d.layers.map((l) => ({ ...l }));
    });
    expect(s.undoLabel()).toBe('Rename');
    s.update('Rename again', (d) => {
      d.name = 'Walk cycle';
    });
    expect(s.undoLabel()).toBe('Rename');
  });

  it('still makes a step when anything really changes', () => {
    const s = new Store(newDoc());
    s.update('Move layer to front', (d) => {
      d.layers = [...d.layers].reverse().map((l) => ({ ...l }));
      d.name = 'Changed';
    });
    expect(s.undoLabel()).toBe('Move layer to front');
  });

  it('treats added and removed things as changes', () => {
    const before = { a: [1, 2], b: { c: 1 } };
    expect(changesNothing(before, [{ op: 'replace', path: ['a'], value: [1, 2] }])).toBe(true);
    expect(changesNothing(before, [{ op: 'replace', path: ['b'], value: { c: 1, d: 2 } }])).toBe(false);
    expect(changesNothing(before, [{ op: 'add', path: ['z'], value: 1 }])).toBe(false);
    expect(changesNothing(before, [{ op: 'remove', path: ['a', 1] }])).toBe(false);
    expect(changesNothing(before, [{ op: 'replace', path: ['missing'], value: undefined }])).toBe(false);
    expect(changesNothing({ id: uid() }, [])).toBe(true);
  });
});

describe('binary data', () => {
  it('counts a fresh pixel buffer as a change, even with the same bytes', () => {
    const px = new Uint8ClampedArray(16);
    expect(changesNothing({ px }, [{ op: 'replace', path: ['px'], value: px }])).toBe(true);
    expect(changesNothing({ px }, [{ op: 'replace', path: ['px'], value: new Uint8ClampedArray(16) }])).toBe(false);
  });
});
