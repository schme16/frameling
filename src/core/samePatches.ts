// Does a change really change anything? immer records a patch for any assignment of a new object, even one equal to
// what was there, so "Move layer to front" on the front layer would leave an empty step in Undo. A change whose every
// patch puts back an equal value is no change.
import type { Patch } from 'immer';

function same(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (typeof a !== 'object' || typeof b !== 'object' || a === null || b === null) return Number.isNaN(a) && Number.isNaN(b);
  // Pixels and other binary data count as the same only when they are the very same buffer: comparing megabytes byte by
  // byte on every change would cost more than the empty step it saves, and a fresh buffer is always a real write.
  if (ArrayBuffer.isView(a) || ArrayBuffer.isView(b) || a instanceof ArrayBuffer || b instanceof ArrayBuffer) return false;
  if (Array.isArray(a) !== Array.isArray(b)) return false;
  if (Array.isArray(a)) {
    const bb = b as unknown[];
    return a.length === bb.length && a.every((v, i) => same(v, bb[i]));
  }
  const ka = Object.keys(a);
  const kb = Object.keys(b);
  if (ka.length !== kb.length) return false;
  return ka.every((k) => Object.prototype.hasOwnProperty.call(b, k) && same((a as Record<string, unknown>)[k], (b as Record<string, unknown>)[k]));
}

function at(root: unknown, path: readonly (string | number)[]): { found: boolean; value: unknown } {
  let v = root;
  for (const k of path) {
    if (v === null || typeof v !== 'object' || !Object.prototype.hasOwnProperty.call(v, k)) return { found: false, value: undefined };
    v = (v as Record<string | number, unknown>)[k];
  }
  return { found: true, value: v };
}

/** True when every patch only puts back a value equal to the one already at its place in `before`. */
export function changesNothing(before: unknown, patches: readonly Patch[]): boolean {
  return patches.every((p) => {
    if (p.op !== 'replace') return false;
    const old = at(before, p.path);
    return old.found && same(old.value, p.value);
  });
}
