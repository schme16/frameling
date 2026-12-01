import { describe, expect, it } from 'vitest';
import { newDoc, uid } from '../../src/core/doc';
import { changesNothing } from '../../src/core/samePatches';
import type { Doc } from '../../src/core/format';
import { resetStore, Store } from '../../src/core/store';
import * as ops from '../../src/timeline/ops';
import { deleteKeys } from '../../src/timeline/keys';
import { clearInOut, setIn, setOut } from '../../src/timeline/range';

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

describe('timeline edits that find nothing to do', () => {
  const doc = () =>
    ({ format: 'frameling', version: 5, id: 't', name: 't', width: 100, height: 100, fps: 12, length: 12, background: '#ffffff', layers: [{ id: 'L1', name: 'Layer 1', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [{ id: 'c1', start: 0, length: 4, drawingId: 'd1' }] }], drawings: { d1: { id: 'd1', kind: 'vector', shapes: [] } }, clips: [{ id: 'k1', name: 'Idle', start: 0, end: 3, loop: true }], markers: [{ id: 'm1', name: 'Hit', frame: 2 }] }) as unknown as Doc;

  it('leave Undo alone: removing a clip or marker that is not there, a delete that finds no key, a play range that is already so', () => {
    const s = resetStore(doc());
    ops.removeClip('nope');
    ops.removeMarker('nope');
    deleteKeys(['c:L1:nope']);
    clearInOut();
    setIn(0);
    setOut(11);
    expect(s.undoLabel()).toBeNull();
    ops.removeMarker('m1');
    expect(s.undoLabel()).toBe('Delete marker');
  });
});
