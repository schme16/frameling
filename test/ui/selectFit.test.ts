import { describe, expect, it } from 'vitest';
import { ARROW_ROOM, escapeBelongsToList, nextIndex, steppedIndex, widthFor } from '../../src/ui/selectFit';

describe('the width of a drop-down', () => {
  it('is the longest answer plus the arrow room plus the box padding and border', () => {
    expect(widthFor([40, 90.5, 62], 18)).toBe(Math.round((90.5 + 18 + ARROW_ROOM) * 10) / 10);
  });
  it('rounds to a tenth of a pixel, so the same answers always give the same style text', () => {
    expect(widthFor([33.333333], 10)).toBe(64);
    expect(String(widthFor([10.04], 0))).toBe('30.7');
  });
  it('does not shrink or grow when the answers come in another order', () => {
    expect(widthFor([12, 80, 31], 8)).toBe(widthFor([80, 31, 12], 8));
  });
  it('still has room for the arrow when there are no answers yet', () => {
    expect(widthFor([], 8)).toBe(Math.round((8 + ARROW_ROOM) * 10) / 10);
  });
});

describe('Escape on an open list', () => {
  it('belongs to the list only while one is open, so the dialog behind stays', () => {
    expect(escapeBelongsToList('Escape', 1)).toBe(true);
    expect(escapeBelongsToList('Escape', 0)).toBe(false);
  });
  it('never takes any other key', () => {
    expect(escapeBelongsToList('Enter', 1)).toBe(false);
    expect(escapeBelongsToList('ArrowDown', 2)).toBe(false);
  });
});

describe('arrow keys on a closed drop-down', () => {
  const off = [false, true, false, false, true];
  it('step to the next answer that is not greyed out', () => {
    expect(steppedIndex(off, 0, 1)).toBe(2);
    expect(steppedIndex(off, 3, -1)).toBe(2);
    expect(steppedIndex(off, 2, -1)).toBe(0);
  });
  it('stop at either end instead of wrapping', () => {
    expect(steppedIndex(off, 0, -1)).toBe(-1);
    expect(steppedIndex(off, 3, 1)).toBe(-1);
    expect(steppedIndex([], -1, 1)).toBe(-1);
  });
  it('start from the top when nothing is picked yet', () => {
    expect(steppedIndex(off, -1, 1)).toBe(0);
  });
});

describe('Tab out of an open list', () => {
  it('goes to the next control, and back with Shift', () => {
    expect(nextIndex(5, 2, false)).toBe(3);
    expect(nextIndex(5, 2, true)).toBe(1);
  });
  it('wraps round at the ends, so a Tab in a dialog stays in it', () => {
    expect(nextIndex(5, 4, false)).toBe(0);
    expect(nextIndex(5, 0, true)).toBe(4);
  });
  it('has nowhere to go from a control that is not in the list', () => {
    expect(nextIndex(5, -1, false)).toBe(-1);
    expect(nextIndex(0, 0, false)).toBe(-1);
  });
});
