// What Procreate does to a brush's settings as it opens the file (`-[ValkyrieBrush initWithCoder:]`), so a file saved by an
// older Procreate, or one that leaves a setting out, reads the way Procreate itself reads it. The rules were taken from
// the app's own loading code (board doc procreate-rev-engineer-spec, section 2.2) and run first, so everything after
// reads one settled set of keys. The same rules, in the same order, are in native/crates/fl-import/src/brushes/procreate.rs.
import type { PlistDict } from './bplist';

const has = (d: PlistDict, k: string): boolean => d[k] !== undefined && d[k] !== null;

/** The six pencil taper settings and the finger taper setting each one falls back to. */
export const PENCIL_TAPER_KEYS: [string, string][] = [
  ['pencilTaperStartLength', 'taperStartLength'],
  ['pencilTaperEndLength', 'taperEndLength'],
  ['pencilTaperShape', 'taperShape'],
  ['pencilTaperOpacity', 'taperOpacity'],
  ['pencilTaperSize', 'taperSize'],
  ['pencilTaperSizeLinked', 'taperSizeLinked'],
];

/** The four settings an old `dynamicsPressureSpeed` fills in. */
export const PRESSURE_RESPONSE_KEYS = ['dynamicsPressureResponse', 'dynamicsPressureOpacitySpeed', 'dynamicsPressureSizeSpeed', 'dynamicsPressureBleedSpeed'];

/**
 * Procreate's load rules, applied to a copy of the settings:
 * 1. `extendedBlend`, when the file has it, is the blend mode (even a 0); `blendMode` only when it does not.
 * 2. A `dualBlendMode` of 3 (Add) becomes 0 (Normal).
 * 3. A missing `textureOrientation` is read from `grainOrientation`.
 * 4. Each `pencilTaper...` setting the file leaves out is read from its `taper...` twin.
 * 5. A missing `dynamicsWetAccumulation` is read from `dynamicsSmudgeAccumulation` (0.5 when that is missing too).
 * 6. An old `dynamicsPressureSpeed` sets all four pressure response settings the file leaves out.
 * Rules 7 and 8 (a blank built in is solid white; a `Reset/` folder is never a brush) are about files, not settings: see
 * `isBlankBuiltIn` and the zip reading in procreate.ts.
 */
export function applyLoadRules(src: PlistDict): PlistDict {
  const d = Object.assign(Object.create(null), src) as PlistDict;
  if (typeof d.extendedBlend === 'number') d.blendMode = d.extendedBlend;
  if (d.dualBlendMode === 3) d.dualBlendMode = 0;
  if (!has(d, 'textureOrientation') && has(d, 'grainOrientation')) d.textureOrientation = d.grainOrientation;
  for (const [pencil, finger] of PENCIL_TAPER_KEYS) if (!has(d, pencil) && has(d, finger)) d[pencil] = d[finger];
  if (!has(d, 'dynamicsWetAccumulation')) d.dynamicsWetAccumulation = typeof d.dynamicsSmudgeAccumulation === 'number' ? d.dynamicsSmudgeAccumulation : 0.5;
  if (typeof d.dynamicsPressureSpeed === 'number') for (const k of PRESSURE_RESPONSE_KEYS) if (!has(d, k)) d[k] = d.dynamicsPressureSpeed;
  return d;
}

/** The built in "no picture" tip or paper Procreate names for a brush that has none: it binds a solid white texture. */
export const isBlankBuiltIn = (name: string | undefined): boolean => !!name && /blank/i.test(name.replace(/^.*[/\\]/, ''));
