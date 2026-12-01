// The variations settler runs last and sees what the earlier settlers did, so a closed variation's worked-out copy
// follows a pair's follower fixed in the same change (bug-variation-before-pairs).
import { beforeEach, describe, expect, it } from 'vitest';
import { newDoc, newVectorLayer } from '../../src/core/doc';
import type { Doc } from '../../src/core/format';
import { resetStore, store } from '../../src/core/store';
import { activeId, findArtboard } from '../../src/artboards/model';
import { makeVariation } from '../../src/artboards/variations';
import { makeHalf } from '../../src/timeline/pairs';

const doc = () => store().get().doc;
const update = (label: string, fn: (d: Doc) => void) => store().update(label, (d) => fn(d as Doc));

beforeEach(() => {
  const d0 = newDoc({ name: 'Pairs', width: 100, height: 100, length: 8 });
  const layer = { ...newVectorLayer('Line'), id: 'L' };
  for (let f = 0; f < 2; f++) {
    d0.drawings[`k${f}`] = { id: `k${f}`, kind: 'vector', shapes: [] };
    layer.cels.push({ id: `c${f}`, start: f * 4, length: 4, drawingId: `k${f}` });
  }
  d0.layers = [layer];
  resetStore(d0);
  update('Pair', (d) => void makeHalf(d as never, 'L', 'pixel', 4));
});

describe('a closed variation and a pair on the original', () => {
  it('sees the follower the pairs settler fixed in the same change', () => {
    update('Make', (d) => void makeVariation(d, activeId(d)));
    const v = doc().artboards!.find((a) => a.variationOf)!.id;
    // Edit the leader: the follower follows, and the closed variation's copy must follow it in the very same step.
    update('Shorten', (d) => void (d.layers.find((l) => l.id === 'L')!.cels[0].length = 2));
    const follower = doc().layers.find((l) => l.kind === 'pixel')!;
    expect(follower.cels[0].length).toBe(2);
    const copy = findArtboard(doc(), v)!.content?.layers.find((l) => l.id === follower.id);
    expect(copy?.cels[0].length).toBe(2);
  });
});
