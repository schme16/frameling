/**
 * Procreate's blend modes on a single number (0 to 1): how a brush's grain and a dual brush's second stroke combine with the paint's
 * amount. `base` is the paint amount so far, `blend` is the grain or the second stroke. The numbers are Procreate's (0 Normal, 1
 * Multiply ... 10 Color Burn ... 28 Linear Height); the formulas are the usual ones for those names. The modes that work on colour
 * (Color, Luminosity, Hue, Saturation) have nothing to do on one number, so they act as Normal. Mirrors `fl-dab/src/pblend.rs`.
 */

const colorBurn = (b: number, s: number): number => (b >= 1 ? 1 : s <= 0 ? 0 : 1 - Math.min(1, (1 - b) / s));
const colorDodge = (b: number, s: number): number => (b <= 0 ? 0 : s >= 1 ? 1 : Math.min(1, b / (1 - s)));
const hardLight = (b: number, s: number): number => (s <= 0.5 ? 2 * b * s : 1 - 2 * (1 - b) * (1 - s));
const softLight = (b: number, s: number): number => {
  if (s <= 0.5) return b - (1 - 2 * s) * b * (1 - b);
  const d = b <= 0.25 ? ((16 * b - 12) * b + 4) * b : Math.sqrt(b);
  return b + (2 * s - 1) * (d - b);
};

export function blendChannel(mode: number, base: number, blend: number): number {
  const b = Math.min(1, Math.max(0, base));
  const s = Math.min(1, Math.max(0, blend));
  let v: number;
  switch (mode) {
    case 1: v = b * s; break;
    case 2: v = b + s - b * s; break;
    case 3: v = b + s; break;
    case 4:
    case 24: v = Math.max(b, s); break;
    case 5: v = b + s - 2 * b * s; break;
    case 6: v = Math.abs(b - s); break;
    case 7: v = b - s; break;
    case 8: v = b + s - 1; break;
    case 9: v = colorDodge(b, s); break;
    case 10: v = colorBurn(b, s); break;
    case 11: v = hardLight(s, b); break;
    case 12: v = hardLight(b, s); break;
    case 17: v = softLight(b, s); break;
    case 18: v = b; break;
    case 19:
    case 25: v = Math.min(b, s); break;
    case 20: v = b + s >= 1 ? 1 : 0; break;
    case 21: v = s <= 0.5 ? colorBurn(b, 2 * s) : colorDodge(b, 2 * (s - 0.5)); break;
    case 22: v = b + 2 * s - 1; break;
    case 23: v = s < 0.5 ? Math.min(b, 2 * s) : Math.max(b, 2 * (s - 0.5)); break;
    case 26: v = s <= 0 ? 1 : b / s; break;
    case 0:
    case 13:
    case 14:
    case 15:
    case 16: v = s; break;
    // The Height modes (27, 28) are not a plain blend; as a dual brush they thin by the second stroke.
    default: v = b * s;
  }
  return Math.min(1, Math.max(0, v));
}
