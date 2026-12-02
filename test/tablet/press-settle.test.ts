import { describe, expect, it } from 'vitest';
import { penFields } from '../../src/tablet/input';
import { DEFAULT_PEN } from '../../src/tablet/settings';
import { SETTLE_MS, settlingZero, zeroPressSince } from '../../src/tablet/stream';

const pen = (pressure: number, time: number, buttons = 1) => ({ pointerType: 'pen', pressure, buttons, time });

describe('a press that says 0 and the move right after it', () => {
  it('only a pen that pressed with 0 starts the wait', () => {
    expect(zeroPressSince(pen(0, 1000))).toBe(1000);
    expect(zeroPressSince(pen(0.3, 1000))).toBeNull();
    expect(zeroPressSince({ ...pen(0, 1000), pointerType: 'mouse' })).toBeNull();
    expect(zeroPressSince(pen(0, 1000, 0))).toBeNull();
  });

  it('a 0 inside the settling time reads as the press, so the lightest touch, not a medium one', () => {
    const r = settlingZero(pen(0, 1010), 1000);
    expect(r.settling).toBe(true);
    const asPress = penFields({ type: 'pointerdown', pointerType: 'pen', pressure: 0, buttons: 1 }, DEFAULT_PEN.pen);
    const asMove = penFields({ type: 'pointermove', pointerType: 'pen', pressure: 0, buttons: 1 }, DEFAULT_PEN.pen);
    expect(asPress.pressure).toBeLessThan(asMove.pressure);
  });

  it('after the settling time, or once a real pressure came, a 0 is a pen with no pressure', () => {
    expect(settlingZero(pen(0, 1000 + SETTLE_MS + 1), 1000).settling).toBe(false);
    const real = settlingZero(pen(0.2, 1005), 1000);
    expect(real).toEqual({ settling: false, zeroSince: null });
    expect(settlingZero(pen(0, 1010), real.zeroSince).settling).toBe(false);
  });
});
