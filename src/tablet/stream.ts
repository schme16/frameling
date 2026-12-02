// Two small decisions the canvas makes about a pen stroke, kept here as pure functions so the tests (and the native app,
// which ports them) can run the very same rules the canvas runs.
import type { ToolPointer } from '../core/registry';

export interface ReleaseLike {
  pointerType: string;
  pressure: number;
  buttons: number;
}

/**
 * A move with no release before it: the button is no longer down, or a pen's tip has lifted but a barrel button is held.
 * `penPressed` is whether this stroke's pen has reported a real pressure yet (a pressure of 0 only counts as a lift after
 * that: the first sample of a press may read 0). Gives the new `penPressed` along with the answer.
 */
export function releaseWentMissing(e: ReleaseLike, penPressed: boolean, hoverDrag: boolean): { missing: boolean; penPressed: boolean } {
  const pressed = penPressed || (e.pointerType === 'pen' && e.pressure > 0);
  if (e.pointerType !== 'pen' && e.pointerType !== 'mouse') return { missing: false, penPressed: pressed };
  // A tool that is drawn by hovering carries on with no button and no pressure.
  if (hoverDrag) return { missing: false, penPressed: pressed };
  if (e.buttons === 0) return { missing: true, penPressed: pressed };
  return { missing: e.pointerType === 'pen' && e.pressure === 0 && pressed, penPressed: pressed };
}

/** The pointer a stroke ends with. A lifted pen reports no pressure, so the last real sample's pen fields stand for it. */
export function liftPointer(raw: ToolPointer, last: ToolPointer, fromPen: boolean): ToolPointer {
  return fromPen ? { ...raw, pressure: last.pressure, hasPressure: last.hasPressure, tiltX: last.tiltX, tiltY: last.tiltY, twist: last.twist } : raw;
}

/** How long after a press that said 0 a move that still says 0 counts as the lightest touch (ms), before it is a pen without pressure. */
export const SETTLE_MS = 80;

export interface SettleLike {
  pointerType: string;
  pressure: number;
  buttons: number;
  /** Milliseconds, on the same clock as `zeroSince`. */
  time: number;
}

/** When a pen press that said 0 went down, or null: the start of the wait for its real pressure (X11 sends the press with none). */
export function zeroPressSince(e: SettleLike): number | null {
  return e.pointerType === 'pen' && e.pressure === 0 && e.buttons !== 0 ? e.time : null;
}

/**
 * A move right after a press that said 0, still saying 0, is the same lightest touch, not a pen with no pressure: `settling`
 * is true for it (read it as the press). A real pressure ends the wait. Gives the new `zeroSince` along with the answer.
 */
export function settlingZero(e: SettleLike, zeroSince: number | null): { settling: boolean; zeroSince: number | null } {
  if (e.pressure > 0) return { settling: false, zeroSince: null };
  const settling = e.pointerType === 'pen' && e.buttons !== 0 && zeroSince !== null && e.time - zeroSince < SETTLE_MS;
  return { settling, zeroSince };
}
