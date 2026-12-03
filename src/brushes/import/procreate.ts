// Procreate brushes: a .brush (one brush) and a .brushset (many). Each brush is a zip holding `Brush.archive` (the settings,
// an Apple keyed archive: see bplist.ts), `Shape.png` (the tip), sometimes `Grain.png` (the paper), `QuickLook/Thumbnail.png`
// (Procreate's own picture of a stroke) and, for a dual brush, a `Sub01` folder. A set is a zip of one such folder per brush
// with a list, `brushset.plist`, for the set's name and the order.
//
// Read from real free files (a CC0 pack and an MIT repo), from notes others published about the format (topsd's, CC BY 4.0)
// and from Procreate's own handbook for what each setting is called. Not from any code with a copyleft licence. Procreate
// does not publish the format, so what a number means on screen was settled by laying a stroke drawn here beside Procreate's
// own thumbnail of the same brush (docs/brush-import.md says what that settled and what is still a guess). Anything that
// could not be mapped honestly is left out with a note, never guessed at silently. Pure, no DOM.
import { cleanDab, WIDE_SIZE_MAX } from '../../dab/maths';
import type { BlendMode } from '../../core/format';
import type { PaperKind } from '../../dry/paper';
import { cleanCurve } from '../../dab/curve';
import { type DynRoute, type DynSource, type DynTarget, MAX_ROUTES } from '../../dab/dynamics';
import { fileTextureSide, pictureFromPixels } from '../../dab/texturePicture';
import { paperScale } from './procreatePaper';
import { parsePlist, PlistDate, Uid, unarchive, type PlistDict, type PlistValue } from './bplist';
import { decodeTipPng } from './krita';
import { tipFrom, type PixelReader } from './tip';
import { MAX_SOFT_STAMP } from '../stamps';
import { BrushProblem, plural, type ImportedBrush, type ImportResult } from './types';
import { applyLoadRules, isBlankBuiltIn } from './loadRules';
import { fibrePaper } from './standInPaper';
import { standInTip } from './standInTip';
import { canvasPaper, charcoalPaper, pastelPaper, splatterPaper } from './standInGrit';
import type { TexturePicture } from '../../dab/texturePicture';
import { openZip, type Zip, type ZipItem } from './zip';
import { pickSize, previewSlider, tipDiameter } from './procreateSize';
import { LAID_SIZE, LAID_SPACING, type LaidTip } from '../../dab/dualLaid';

/** The most one brush's settings may unpack to (the biggest real ones are about 10 KB). */
const MAX_ARCHIVE_BYTES = 2 * 1024 * 1024;
const MAX_PICTURE_BYTES = 32 * 1024 * 1024;
const MAX_LIST_BYTES = 4 * 1024 * 1024;
/** Tip and grain pixels a whole file may decode: a set of full size tips stops here, with a note, not after a minute of work. */
const MAX_PIXEL_BUDGET = 256 * 1024 * 1024;

/**
 * How big a brush comes in when there is nothing better to go on. Procreate keeps the size as a 0 to 1 number
 * (`paintSize`) and says nowhere how many pixels that is, and the same brush saved at two different sizes keeps the same
 * stroke picture, so `paintSize` cannot be turned into pixels. This is a choice, not a finding: 1 is a hundred pixels.
 * Nearly every real file carries a stroke picture, so this is the fallback, not the usual road: see `strokeWidth`.
 */
export const PIXELS_PER_SIZE = 100;

/** The widest a brush comes in at, whatever its stroke picture shows. */
const MAX_SIZE = 300;
/** The biggest a tip drawn as big as the page comes in at: the widest a brush may be. */
const PATTERN_MAX = WIDE_SIZE_MAX;

/**
 * Procreate keeps a tip as a grey picture with the usual screen gamma on it, and paints with it as light, not as the
 * number in the file: a grey of 20 in 255 lays down under half a percent of paint, not eight. Graphite ink and Velvet int
 * both have a tip that is 20 all over where it looks black, and Procreate's own pictures of their strokes are clean
 * between the specks. Read as the plain number, that haze piled up dab on dab into a solid band.
 */
const TIP_GAMMA = 2.2;
const TIP_LIGHT = Array.from({ length: 256 }, (_, v) => 255 * Math.pow(v / 255, TIP_GAMMA));
/**
 * The faint speckle round a soft tip (the dust at the edge of Velvet int's claw) is thrown away by that curve, and it is
 * what makes Procreate's soft cloud: where only a few dabs reach, a faint speckle is a haze, and the solid middle is
 * built from the strong parts of the same dabs. So the curve keeps this much of the straight value as a floor. It is
 * taken only when it adds a halo that is really there (see HALO_MIN); every other tip is read as before.
 */
export const TIP_HAZE = 0.4;
const TIP_LIGHT_HAZE = TIP_LIGHT.map((v, i) => Math.max(v, 255 * TIP_HAZE * (i / 255)));
/** A haze counts when it pushes the furthest reach of the tip out by at least this much... */
const HALO_MIN = 1.15;
/** ...and the brush is at least this many pixels across: on a thinner line the haze is under a pixel wide (Fuzzy ink, 18 pixels, keeps its ragged edge). */
const HALO_MIN_SIZE = 40;

/** A tip under this share covered (cells with over a tenth of paint) is a few specks on empty paper: Graphite ink 4%, Velvet int 14%, the solid tips 30% and up. */
export const SPECKLED_UNDER = 0.1;
/** True for a tip that is mostly empty, a scatter of specks (see SPECKLED_UNDER). */
export function speckled(st: { colours: string[]; cells: number[] }): boolean {
  const strong = st.colours.map((h) => (h.length > 7 ? parseInt(h.slice(7, 9), 16) : 255) > 25);
  let n = 0;
  for (const c of st.cells) if (c > 0 && strong[c - 1]) n++;
  return st.cells.length > 0 && n / st.cells.length < SPECKLED_UNDER;
}

/** How far the tip's farthest visible cell is from its centre, as a share of half its longer side (1 is a tip that fills its square). */
export function reachOf(st: { w: number; h: number; cells: number[] }): number {
  const cx = (st.w - 1) / 2;
  const cy = (st.h - 1) / 2;
  let far = 0;
  for (let y = 0; y < st.h; y++) for (let x = 0; x < st.w; x++) if (st.cells[y * st.w + x]) far = Math.max(far, Math.hypot(x - cx, y - cy));
  return far / Math.max(0.5, (Math.max(st.w, st.h) - 1) / 2);
}

/**
 * How long a taper of 1 is, in pixels of Procreate's own picture of the stroke (which is the scale a brush's size is
 * measured in): half the picture's width. Measured off the pictures: Ink Bleed 1 has no pressure on size at all, so
 * its width is the taper alone, and it reaches full width a fifth of the way along with a start of 0.26; the copy of it
 * with a start of 0.59 takes twice as long. Dry Ink v2 (end 1) and Graphite ink (start 0.86, end 1) fit the same rule
 * at 14 and 80 pixels across, so the length does not go with the brush's size.
 */
const TAPER_PIXELS = 530;
/** From this spacing on, a brush's stamps stand apart (half a tip or more between them). */
const WIDE_SPACING = 0.5;
/**
 * How much further apart a newer file's wide stamps sit than the number says. Measured off Procreate's own pictures with the
 * steps counted from the average width of the two stamps either side (what the dab engine does now), Bullseye and Hatching
 * both come to about 1.38, a little under the square root of two. 1.35 keeps Hatching's fourth cluster inside the stroke the lab
 * draws, where Procreate's sits a few pixels past its last point.
 */
export const WIDE_FACTOR = 1.35;
/**
 * Between a tenth and half, a newer file's stamps (Square Target, 0.144) sit further apart still: the spec's step rule adds a half pixel and
 * a hundredth of the width to each step, which counts for more the closer the spacing, and Procreate's picture of Square Target has
 * clearly fewer, clearer frames than the plain number gave. Closer than a tenth the stamps run together and the step is left alone.
 */
const CLOSE_WIDE_SPACING = 0.1;
const CLOSE_WIDE_FACTOR = 1.5;
/** The width of the picture most files carry; sizes and lengths here are in pixels of a picture this wide. */
export const PREVIEW_WIDTH = 1060;
/** How many pixels of a 1060 wide picture one pixel of a picture `width` wide is. */
export const previewScale = (width: number): number => PREVIEW_WIDTH / Math.max(1, width);

/**
 * A taper's fade (`pencilTaperOpacity`) counts only for a taper whose size is under this: the thinning leaves a tip to
 * fade. At 1 it comes to a point (the 6B Pencil, Dry Ink 1: as dark at the tip as in the middle). At 0 there is no
 * thinning at all (Shenbot's Background: only the pressure fades it, which fits Procreate's picture to 0.05 rms
 * against 0.16 with the taper fading it as well). In between the fade counts: Inking Pen, Inking Pen 1 and Dry Ink v2
 * (all 0.829) end grey and wide where a point would end solid and thin.
 */
const TAPER_FADE_MAX = 0.95;
/** The power Procreate raises a taper's opacity loss to (spec: `pow(taperOpacity * (1 - amount ^ shape), 2.5)`). */
const TAPER_FADE_POWER = 2.5;
/** The power the pen's opacity controls (pressure, speed, tilt) are raised to: a light touch is lighter than a straight line says (Procreate's `pow(scaled, 2.5)`; 2 reads closer here, where dabs add up instead of the strongest one holding). */
const OPACITY_POWER = 2;
/**
 * Procreate's pressure on size is steeper than a straight line: a plain diagonal in the file draws about a quarter too wide
 * at the shoulders of the preview stroke (the 6B Pencil, Velvet int). A power curve of this stands in for it.
 */
const PRESSURE_SIZE_POWER = 1.5;

/** The curve y = x^p as a few points, for a pen route. */
export function powerCurve(p: number): [number, number][] {
  return [0, 0.25, 0.5, 0.75, 1].map((x) => [x, Math.round(Math.pow(x, p) * 1000) / 1000]);
}
/** A tip stamped this many times at each step or more fills in so fast that a light pen touch leaves it solid. */
const MANY_STAMPS = 8;

/**
 * How far Procreate's jitter throws a dab off the line, as a share of the brush width for a jitter of 1. Settled by
 * eye against Procreate's own pictures: Graphite ink (0.54) is a loose cloud about half as wide again as its tip, and
 * Basic 01 (1.67) has a ragged edge but is still one stroke.
 */
const JITTER_THROW = 0.19;
/** How far a jitter throws a dab, as a share of the brush width: it grows faster than the slider does (see JITTER_THROW). */
const throwOf = (jitter: number): number => JITTER_THROW * Math.pow(jitter, 1.5);

/** The smallest a brush comes in at: a hairline, one pixel across (1px, Line and Sketch brush are one or two pixel lines in Procreate). */
const MIN_SIZE = 1;

/** A round tip this soft or softer, with no paper, builds up dab by dab (see `softRound`). */
const SOFT_ROUND_MAX = 0.5;
/** How much of its paint a soft round brush lays along a run of dabs one tip wide (what the airbrush's picture peaks near). */
const SOFT_BUILD = 0.99;
/** Under this many pixels across a soft tip is a fine line, not a spray, and keeps its full strength (Line is 4 pixels and dark in Procreate's picture). */
const SOFT_ROUND_MIN_SIZE = 12;

/** How hard the edge is for Procreate's own round presets, which are not in the file (`Brush-Preset-Soft.png`). Settled against Procreate's pictures. */
function presetHardness(shape: string): number | null {
  const m = /^brush-preset-(.*?)(\.[a-z]+)?$/i.exec(shape);
  if (!m) return null;
  const table: Record<string, number> = { hard: 1, 'medium-hard': 0.75, medium: 0.5, soft: 0.25, 'ultra-soft': 0 };
  return table[m[1].toLowerCase()] ?? null;
}

/** A stroke picture's line this many pixels across or less is a hairline, measured by its ink and not by how far it smears. */
const HAIRLINE_RUN = 4;

/** The built in blank grain Procreate names when a brush has no paper: nothing to catch on. */
const BLANK_GRAIN = /blank/i;
// (rule 7 of loadRules.ts: a blank built in binds a solid white texture; for a tip that is a plain square, below)

/**
 * Procreate's own papers are not inside a .brush: the file only names one (`Brush-Artery-Charcoal-Corse.jpg`), and the
 * picture itself stays in Procreate. A pencil that arrives with no paper at all is smooth where Procreate's is gritty,
 * which is the single biggest thing that made an imported pencil look wrong.
 *
 * So a named paper is matched by its words to the nearest paper Frameling draws itself, and the brush says which one it
 * asked for and which one stood in. Frameling's papers are its own (see texture.ts); nothing is copied out of Procreate.
 * A paper whose words say nothing about tooth gets no stand in. Splatters does count as grit: Shenbot's Inking Pen
 * names it and draws a smooth line, but that is its grain being stamped (movement 0.04), where every dab finds new
 * paper and they fill each other in. Dry Ink 1 names the same paper, rolling, and its stroke is rough all through.
 */
const PAPER_STAND_INS: { words: RegExp; paper: PaperKind; crisp?: boolean; fibre?: boolean; make?: () => TexturePicture; thin?: boolean; hold?: number; scale?: number; grit: boolean; share: number; what: string; fine?: boolean }[] = [
  // Charcoal is held to the 6B Pencil on the exact stroke: its middle is 97% covered with a few pin holes, so it takes 0.7 of the depth
  // (1 left it 20% open), drawn at the finest size a smooth paper goes (0.25), as the grain in Procreate's picture is finer than a pixel or two.
  // `fine` makes each pixel read a 2 by 2 patch of that paper and average it: Procreate's picture is a canvas shrunk by a third, so its
  // dust is soft grey where one reading per pixel gave black and white dither (6B Pencil's detail was 2.1 times Procreate's, now 1.0).
  // Papers drawn here (standInGrit.ts), each matched by eye to Procreate's picture of a stroke made with it, so they
  // come before the general words below. Charcoal is the 6B Pencil's paper, Splatters the Dry Inks', Pastel Paper the
  // Background brush's.
  { words: /charcoal|corse|coarse/i, paper: 'fine', make: charcoalPaper, hold: 0.15, scale: 0.25, grit: true, share: 0.7, what: 'a gritty paper drawn to look like charcoal paper', fine: true },
  { words: /splatter/i, paper: 'fine', crisp: true, make: splatterPaper, hold: 0.05, grit: true, share: 0.98, what: 'a speckled paper' },
  { words: /pastel/i, paper: 'laid', make: pastelPaper, fibre: true, grit: false, share: 1, what: 'a fine toothed paper drawn to look like pastel paper' },
  // Canvas, drawn with threads 8 pixels apart and blown up a quarter: in Procreate's picture of Simple Oil Blender (the one
  // of the six brushes naming Canvas that shows the weave) the lattice is 11 across by 9 down, so about 10.
  { words: /canvas|linen|weave|cloth/i, paper: 'laid', make: canvasPaper, scale: 1.25, grit: false, share: 0.7, what: 'a canvas weave' },
  // Grit (charcoal, graphite, sand): the paint catches on the peaks first, so the soft edge of the tip and a light
  // touch break into specks, and the middle of a firm stroke fills in nearly solid. That is Procreate's own picture of
  // the 6B Pencil: 97% covered in the middle with pin holes through it, ragged and speckled at the edge and the ends.
  // So it keeps Frameling's own way with paper (see `grainCut`), and holds the whole stroke back only a little.
  { words: /charcoal|coarse|corse|rough|grit|chalk|sand|noise|grain|graphite|pencil|concrete|stone|gravel|splatter/i, paper: 'fine', grit: true, share: 0.75, what: 'a gritty paper' },
  // A soft paper (pastel, watercolour, cotton) is drawn here, with fibres and a tooth (see standInPaper.ts), because
  // none of Frameling's tidy papers looks like one: the laid paper that stood in at first is a ruled grid, and
  // Procreate's own picture of Shenbot's Background brush (Pastel Paper) is wavy fibres lying across the stroke.
  { words: /pastel|watercolou?r|cotton|paper|fibre|fiber|felt|wash/i, paper: 'laid', fibre: true, grit: false, share: 1, what: 'a soft fibrous paper' },
  // A weave (canvas, linen) is Frameling's laid paper, thinning the paint as Procreate's grain does. Its bumps are
  // spread evenly from pit to peak, which bites harder than a photograph of cloth, so it takes 0.7 of the depth.
  { words: /canvas|linen|laid|weave|cloth/i, paper: 'laid', grit: false, share: 0.7, what: 'a paper with a weave' },
];

/**
 * The stand in for a named paper. A crisp one (pin pricks a pixel or two across) is only for a brush that does not
 * filter its paper: Dry Ink 1 has `textureFilter` off and is speckled all through in Procreate's picture, where the
 * Inking Pens name the same paper with it on and draw a solid line, the pricks smoothed away. Those go on to the
 * general grit.
 */
function standInFor(s: Settings, name: string): (typeof PAPER_STAND_INS)[number] | undefined {
  const filtered = s.bool('textureFilter');
  return PAPER_STAND_INS.find((g) => g.words.test(name) && !(g.crisp && filtered));
}

/** Whether the brush's named paper is a soft one (pastel, watercolour), which is the kind that gets the blotch tip's soft edge. */
const onSoftPaper = (s: Settings): boolean => !!PAPER_STAND_INS.find((g) => g.words.test(s.str('bundledGrainPath') ?? ''))?.fibre;

/**
 * A grain picture this shallow (under a quarter of the way down) is left out. Graphite ink asks for 0.16, and Procreate's
 * own picture of it is solid black in the middle, 56% of its ink fully dark; Frameling's paper at that depth held the
 * whole stroke back to about 0.9 and greyed it. A paper that shallow barely shows in Procreate, so it comes without one.
 */
const SHALLOW_GRAIN = 0.25;

/** How much of a gritty stand in's depth holds the whole stroke back: enough for pin holes, not enough to grey it. */
const GRIT_HOLD = 0.12;

// ---------------------------------------------------------------- the settings

class Settings {
  constructor(readonly d: PlistDict) {}
  num(k: string, fallback: number): number {
    const v = this.d[k];
    return typeof v === 'number' && Number.isFinite(v) ? v : fallback;
  }
  /** A number only when the file really has one. */
  has(k: string): boolean {
    return typeof this.d[k] === 'number';
  }
  bool(k: string): boolean {
    return this.d[k] === true;
  }
  str(k: string): string | undefined {
    const v = this.d[k];
    return typeof v === 'string' && v ? v : undefined;
  }
  /** A pen curve (`{ points: ["{0.0, 0.0}", ...] }`) as points, or null when it is not one or not there. */
  curve(k: string): [number, number][] | null {
    const v = this.d[k];
    if (typeof v !== 'object' || v === null || Array.isArray(v) || v instanceof Uint8Array || v instanceof PlistDate) return null;
    const pts = (v as PlistDict).points;
    if (!Array.isArray(pts)) return null;
    const out: [number, number][] = [];
    for (const p of pts.slice(0, 64)) {
      if (typeof p !== 'string') continue;
      const m = /^\s*\{\s*(-?[\d.eE+-]+)\s*,\s*(-?[\d.eE+-]+)\s*\}\s*$/.exec(p);
      if (m && Number.isFinite(+m[1]) && Number.isFinite(+m[2])) out.push([+m[1], +m[2]]);
    }
    return out.length >= 2 ? out : null;
  }
}

/** The settings of a brush's `Brush.archive`. Throws a `BrushProblem` when it is not a Procreate brush's. */
function settingsOf(bytes: Uint8Array): Settings {
  const root = unarchive(parsePlist(bytes));
  const ok = typeof root === 'object' && root !== null && !Array.isArray(root) && !(root instanceof Uint8Array) && !(root instanceof PlistDate);
  if (!ok) throw new BrushProblem('That does not look like a Procreate brush: the settings in it are not in the shape Procreate keeps them.');
  const d = root as PlistDict;
  // A brush has at least a size or a name and says its class; anything else is some other keyed archive.
  if (d.$classname !== 'SilicaBrush' && !('paintSize' in d) && !('plotSpacing' in d)) throw new BrushProblem('That does not look like a Procreate brush: it has none of the settings a brush has.');
  return new Settings(applyLoadRules(d));
}

// ---------------------------------------------------------------- pictures

export interface Pictures {
  shape: Uint8Array | null;
  grain: Uint8Array | null;
  /** Procreate's own picture of a stroke with this brush (`QuickLook/Thumbnail.png`), when the file carries one. */
  thumb: Uint8Array | null;
  /** The brush has a second brush inside it (a dual brush). */
  sub: boolean;
  /** The dual brush's own `Sub01/Brush.archive`, `Sub01/Shape.png` and why they could not be read, when the file has them. */
  subArchive?: Uint8Array | null;
  subShape?: Uint8Array | null;
  subProblem?: string;
}

/** Spends the file's pixel budget; throws a plain message when it is gone. */
export class Budget {
  left = MAX_PIXEL_BUDGET;
  spend(px: number): void {
    this.left -= px;
    if (this.left < 0) throw new BrushProblem('That file has more tip pictures than Frameling will open at once.');
  }
}

/** Dark means paint? No: in Procreate's tip, white paints. `inverted` flips it, as the brush's own flag does. */
function shapeTip(png: Uint8Array, inverted: boolean, budget: Budget, crop = 1) {
  const full = decodeTipPng(png);
  budget.spend(full.w * full.h);
  let { w, h, px } = full;
  // Only the middle of the picture (`crop` of each side): a tip drawn far wider than a brush can be shows just its middle.
  if (crop < 0.999) {
    const cw = clamp(Math.round(w * crop), 8, w);
    const ch = clamp(Math.round(h * crop), 8, h);
    const ox = Math.floor((w - cw) / 2);
    const oy = Math.floor((h - ch) / 2);
    const out = new Uint8ClampedArray(cw * ch * 4);
    for (let y = 0; y < ch; y++) out.set(px.subarray(((oy + y) * w + ox) * 4, ((oy + y) * w + ox + cw) * 4), y * cw * 4);
    px = out;
    w = cw;
    h = ch;
  }
  const lum = (i: number): number => (px[i] * 77 + px[i + 1] * 151 + px[i + 2] * 28) >> 8;
  const paintWith = (light: number[]) => (i: number): number => (light[inverted ? 255 - lum(i) : lum(i)] * px[i + 3]) / 255;
  const paint = paintWith(TIP_LIGHT);
  // A tip that is white all over (some brushes paint with a plain square) is a square, not a picture of one.
  let weakest = 255;
  for (let i = 0; i < px.length && weakest > 250; i += 4) weakest = Math.min(weakest, paint(i));
  const readWith = (f: (i: number) => number): PixelReader => (x, y, out) => {
    out[0] = out[1] = out[2] = 0;
    out[3] = f((y * w + x) * 4);
  };
  if (weakest > 250) return { solid: true as const, w, h };
  const plain = tipFrom(w, h, readWith(paint), false, MAX_SOFT_STAMP);
  // Does the faint speckle add a halo? Then keep it, and say how much further out the tip now reaches: a tip that turns
  // sweeps a cloud as wide as its reach, so the size measured off the picture has to come down by as much.
  const hazy = tipFrom(w, h, readWith(paintWith(TIP_LIGHT_HAZE)), false, MAX_SOFT_STAMP);
  const halo = reachOf(hazy.stamp) / Math.max(0.01, reachOf(plain.stamp));
  return { solid: false as const, w, h, tip: plain, hazy: halo >= HALO_MIN ? hazy : null, halo };
}

/**
 * How wide one dab is in Procreate's own picture of the stroke, in pixels, or null when the picture cannot say.
 *
 * Every .brush carries `QuickLook/Thumbnail.png`: Procreate drawing one stroke with this brush. `paintSize` cannot be
 * turned into pixels (the same brush saved at two sizes keeps one picture), but the picture itself can be measured, and
 * it is the picture the artist chose the brush by. Down each column, the longest unbroken run of paint is one dab across
 * the line: a gap between scattered dabs breaks the run, so scatter does not widen it. The ninth of ten is taken rather
 * than the widest, so a blotch on one column cannot decide the whole brush, and the thin tapered ends are left out.
 *
 * Checked against the three brushes whose dabs were measured by hand off their pictures: Sequins comes out 57 where the
 * hand said 57, Seed 219 where the hand said 190, Plain Stitch 27 where the hand said 34.
 */
function strokeWidth(png: Uint8Array, budget: Budget, thrown = false, slanted = false, ran?: { length: number; width?: number; height?: number }): number | null {
  const { w, h, px } = decodeTipPng(png);
  budget.spend(w * h);
  if (w < 8 || h < 8) return null;
  const runs: number[] = [];
  // How much ink each column holds, as pixels of full paint: a hairline shrunk into a small picture is only a faint smear a
  // pixel or two wide, so its run overstates it, and this is the width it would have as a solid line.
  const ink: number[] = [];
  for (let x = 0; x < w; x++) {
    let best = 0;
    let run = 0;
    let first = -1;
    let last = -1;
    for (let y = 0; y < h; y++) {
      if (px[(y * w + x) * 4 + 3] > 12) {
        run++;
        if (run > best) best = run;
        if (first < 0) first = y;
        last = y;
      } else run = 0;
    }
    // A brush that throws its dabs off the line draws a cloud: there the longest unbroken run is one speck, so the
    // whole reach of the cloud is measured instead, and the caller takes the throw back off it.
    if (best > 0) {
      runs.push(thrown ? last - first + 1 : best);
      let sum = 0;
      for (let y = 0; y < h; y++) sum += px[(y * w + x) * 4 + 3] / 255;
      ink.push(sum);
    }
  }
  if (runs.length < 8) return null;
  if (ran) {
    ran.length = runs.length;
    ran.width = w;
    ran.height = h;
  }
  runs.sort((a, b) => a - b);
  // A long thin tip that turns along the line (a stitch, a dash) is cut on the slant by most columns, which reads it
  // thicker than it is: there the middle column is the fair one, not the ninth of ten.
  const wide = runs[Math.floor(runs.length * (slanted ? 0.5 : 0.9))];
  // A stroke that fills the picture top to bottom was drawn bigger than the picture: it cannot say how wide the dab is.
  if (wide >= h - 1) return null;
  // A line four pixels across or less is a hairline: measured by its ink, as the width it would have solid.
  if (wide > 0 && wide <= HAIRLINE_RUN && !thrown) {
    ink.sort((a, b) => a - b);
    return Math.min(wide, Math.max(0.5, ink[Math.floor(ink.length * 0.9)]));
  }
  return wide > 0 ? wide : null;
}

// ---------------------------------------------------------------- one brush

const clamp = (v: number, lo: number, hi: number): number => Math.min(hi, Math.max(lo, v));
const pct = (v: number): string => `${Math.round(v * 100)}%`;

/** The wet mix settings besides Dilution that a brush sets, named as the Handbook names them, with their amounts. */
function wetMixOthers(s: Settings): string[] {
  const out: string[] = [];
  const add = (label: string, v: number | null, minAbs = 0.01): void => {
    if (v !== null && Math.abs(v) > minAbs) out.push(`${label} ${pct(v)}`);
  };
  add('Charge', s.num('dynamicsLoad', 0));
  add('Attack', s.num('dynamicsPressureMix', 0));
  // Older files keep the Pull under the smudge's name.
  add('Pull', s.has('dynamicsWetAccumulation') ? s.num('dynamicsWetAccumulation', 0) : s.num('dynamicsSmudgeAccumulation', 0));
  add('Grade', s.num('dynamicsMixSoftening', 0));
  add('Wetness Jitter', s.num('dynamicsWetnessJitter', 0));
  return out;
}

/**
 * Procreate's brush blend mode numbers. Two published readings of Procreate's own files agree on this table (the decoder
 * that matched each setting to the app's screen, and notes made by taking the app apart), checked by us only for what it
 * could show: Procreate's pictures of a stroke are drawn on nothing, so a blend mode cannot be seen in them. The numbers
 * are the layer blend list's, but the list is not in order of the names. A name is Frameling's brush blend, or null where
 * Frameling's brushes have none like it.
 */
const BLEND_NAMES: Record<number, { term: string; mode: BlendMode | null }> = {
  1: { term: 'Multiply', mode: 'multiply' },
  2: { term: 'Screen', mode: 'screen' },
  3: { term: 'Add', mode: 'linear-dodge' },
  4: { term: 'Lighten', mode: 'lighten' },
  5: { term: 'Exclusion', mode: 'exclusion' },
  6: { term: 'Difference', mode: 'difference' },
  7: { term: 'Subtract', mode: 'subtract' },
  8: { term: 'Linear burn', mode: null },
  9: { term: 'Colour dodge', mode: 'color-dodge' },
  10: { term: 'Colour burn', mode: 'color-burn' },
  11: { term: 'Overlay', mode: 'overlay' },
  12: { term: 'Hard light', mode: 'hard-light' },
  13: { term: 'Colour', mode: 'color' },
  14: { term: 'Luminosity', mode: 'luminosity' },
  15: { term: 'Hue', mode: 'hue' },
  16: { term: 'Saturation', mode: 'saturation' },
  17: { term: 'Soft light', mode: 'soft-light' },
  18: { term: 'Behind', mode: null },
  19: { term: 'Darken', mode: 'darken' },
  20: { term: 'Hard mix', mode: null },
  21: { term: 'Vivid light', mode: null },
  22: { term: 'Linear light', mode: null },
  23: { term: 'Pin light', mode: null },
  24: { term: 'Lighter colour', mode: null },
  25: { term: 'Darker colour', mode: null },
  26: { term: 'Divide', mode: 'divide' },
  34: { term: 'Darken', mode: 'darken' },
};

/** The blend mode number a file asks for: the newer key holds the modes the old one has no room for. */
export function blendNumber(blendMode: number, extendedBlend: number, extendedBlend2: number): number {
  const ext = extendedBlend2 !== 0 ? extendedBlend2 : extendedBlend;
  return Math.round(ext !== 0 ? ext : blendMode);
}

/** How many times Procreate stamps the tip at each step: its count slider runs 1 to 16 and the file keeps the count over 16. */
export function stampCount(raw: number): number {
  return Math.max(1, Math.min(16, Math.round(clamp(raw, 0, 1) * 16)));
}


/** Where each source of a pen control sits: the part of the setting's name, and our input. */
const SOURCES: { word: string; from: DynSource; what: string }[] = [
  { word: 'Pressure', from: 'pressure', what: 'pressure' },
  { word: 'Tilt', from: 'tilt', what: 'tilt' },
  { word: 'Speed', from: 'speed', what: 'speed' },
  { word: 'Roll', from: 'twist', what: 'pen twist' },
];
const TARGETS: { words: string[]; to: DynTarget; what: string }[] = [
  { words: ['Size'], to: 'size', what: 'size' },
  { words: ['Opacity'], to: 'opacity', what: 'opacity' },
  { words: ['Hue'], to: 'hue', what: 'hue' },
  { words: ['Saturation'], to: 'saturation', what: 'saturation' },
  { words: ['Brightness', 'Lightness'], to: 'lightness', what: 'brightness' },
];

/** Settings that Frameling has nothing for, said only when the brush really uses them (more than this). */
const DROPS: { keys: string[]; flag?: boolean; over?: number; words: string }[] = [
  { keys: ['shapeFlipXJitter', 'shapeFlipYJitter'], flag: true, words: 'Its random flipping of the tip.' },
  { keys: ['shapeAzimuth', 'shapeRoll'], flag: true, words: "Its tip turning with the pen's direction or roll." },
  { keys: ['plotSmoothing', 'plotMovingAverageStabilization', 'plotFFTSmoothingAmount', 'dynamicsPressureSmoothing'], over: 0.01, words: "Its stroke smoothing. Frameling's stabiliser is a setting of the tool, not of the brush." },
  { keys: ['metallicAmount'], over: 0.01, words: 'Its metallic look.' },
  { keys: ['burntEdgesAmount'], over: 0.01, words: 'Its burnt edges.' },
  { keys: ['wetEdgesAmount'], over: 0.01, words: 'Its wet edges.' },
  { keys: ['dynamicsGlaze', 'renderingModulatedTransfer', 'renderingRecursiveMixing'], flag: true, words: 'Its glazing (how the paint builds up over itself).' },
  { keys: ['dynamicsPressureBleed', 'dynamicsTiltBleed', 'dynamicsRollBleed', 'dynamicsBlur', 'dynamicsBlurJitter'], over: 0.01, words: 'Its bleed and blur.' },
  { keys: ['dynamicsPressureSecondaryColor', 'dynamicsTiltSecondaryColor', 'dynamicsRollSecondaryColor', 'jitterSecondary', 'jitterStrokeSecondary'], over: 0.01, words: 'Its secondary colour.' },
  { keys: ['dynamicsJitterStrokeHue', 'dynamicsJitterStrokeSaturation', 'dynamicsJitterStrokeLightness', 'dynamicsJitterStrokeDarkness'], over: 0.01, words: 'Its colour change from one stroke to the next.' },
  { keys: ['dynamicsJitterDarkness'], over: 0.01, words: 'Its darkness jitter.' },
];

/** One brush from its settings and pictures, or a `BrushProblem` saying why not. */
export function brushFromArchive(archive: Uint8Array, pics: Pictures, fallbackName: string, budget: Budget = new Budget()): ImportedBrush {
  const s = settingsOf(archive);
  const name = (s.str('name') ?? fallbackName).replace(/\s+/g, ' ').trim().slice(0, 80) || fallbackName;
  const dropped: string[] = [];
  const changed: string[] = [];
  const raw: Record<string, unknown> = { aliased: false };

  // ---- the tip
  const inverted = s.bool('shapeInverted');
  let share = 1;
  let tipGrow = 1;
  // How much further out a hazy tip reaches than its strong part does (1 when it adds nothing).
  let hazy: ReturnType<typeof tipFrom> | null = null;
  let halo = 1;
  let tipSide = 1;
  // A soft round tip with no paper (Procreate's Soft and Ultra-Soft presets): it builds up by its own falloff, a dab at a time.
  let softRound = false;
  let pictureStamp = false;
  // A tip of bristle streaks keeps them lying along the line: no random turn of the tip.
  let tipStreaks = false;
  if (pics.shape) {
    const t = shapeTip(pics.shape, inverted, budget);
    if (t.solid) {
      raw.tip = 'square';
      raw.hardness = 1;
    } else {
      raw.tip = 'picture';
      raw.picture = t.tip.stamp;
      pictureStamp = true;
      // Procreate paints a tip without smoothing it down, so a tip that is a few specks (Graphite ink) keeps crisp black dots
      // where Frameling's smoothing made a soft grey haze: 56% of its ink pixels are fully dark in Procreate's picture, 40%
      // smoothed, 57% sampled as it is. A solid or soft shape looks the same either way, so only a speckled tip is switched.
      if (speckled(t.tip.stamp)) raw.sharp = true;
      hazy = t.hazy;
      halo = t.halo;
      tipSide = Math.max(t.w, t.h);
      share = clamp(t.tip.size / Math.max(t.w, t.h), 0.02, 1);
      if (t.tip.shrunk) changed.push(`Its tip picture was shrunk from ${t.w} by ${t.h} to ${t.tip.stamp.w} by ${t.tip.stamp.h} pixels, the most a picture tip holds, so fine detail is lost.`);
    }
  } else if (isBlankBuiltIn(s.str('bundledShapePath'))) {
    // "Brush-Preset-Blank.png" is Procreate's solid white tip: the dab is the whole square.
    raw.tip = 'square';
    raw.hardness = 1;
    changed.push('Its tip is Procreate\'s blank built in shape, a solid white square, so it came as a plain square tip.');
  } else if (standInTip((s.str('bundledShapePath') ?? '').replace(/^.*[/\\]/, ''), onSoftPaper(s))) {
    // A shape Procreate keeps to itself, drawn here from a recipe (standInTip.ts): it goes through the same reading as a
    // tip picture from a file, so its size and spacing are worked out the same way.
    const named = (s.str('bundledShapePath') ?? '').replace(/^.*[/\\]/, '').slice(0, 40);
    const made = standInTip(named, onSoftPaper(s))!;
    const tip = tipFrom(made.w, made.h, (x, y, out) => {
      out[0] = out[1] = out[2] = 0;
      out[3] = made.paint(x, y);
    }, false, MAX_SOFT_STAMP);
    raw.tip = 'picture';
    raw.picture = tip.stamp;
    if (made.sharp) raw.sharp = true;
    tipGrow = made.grow ?? 1;
    tipStreaks = !!made.streaks;
    pictureStamp = true;
    share = clamp(tip.size / Math.max(made.w, made.h), 0.02, 1);
    changed.push(`Its tip is one of Procreate's own built in shapes ("${named}"), which is not in the file, so ${made.what} of Frameling's own stood in for it.`);
  } else {
    raw.tip = 'round';
    // A brush with a paper is a pencil or a chalk, and Procreate's tips for those fade at the edge, which is where the
    // paper shows through. A pen with no paper keeps a hard edge.
    const hasPaper = !!pics.grain || (!!s.str('bundledGrainPath') && !BLANK_GRAIN.test(s.str('bundledGrainPath') ?? '') && PAPER_STAND_INS.some((g) => g.words.test(s.str('bundledGrainPath') ?? '')));
    // A soft paper's brush is softer still: Background's edge is a blur in Procreate's picture, the pencils' a ragged line.
    const softPaper = !pics.grain && !!PAPER_STAND_INS.find((g) => g.words.test(s.str('bundledGrainPath') ?? ''))?.fibre;
    const fromPaper = softPaper ? 0.3 : hasPaper ? 0.65 : 1;
    // Procreate's own round presets (Soft, Ultra-Soft) are not in the file; a brush with a paper keeps the paper's edge.
    const hardness = hasPaper ? fromPaper : presetHardness((s.str('bundledShapePath') ?? '').replace(/^.*[/\\]/, '')) ?? fromPaper;
    raw.hardness = hardness;
    softRound = !hasPaper && hardness <= SOFT_ROUND_MAX;
    const named = (s.str('bundledShapePath') ?? '').replace(/^.*[/\\]/, '').slice(0, 40);
    changed.push(`Its tip is one of Procreate's own built in shapes${named ? ` ("${named}")` : ''}, which is not in the file, so it came as a plain round tip.`);
  }

  // ---- size, spacing, scatter, angle
  const roundness = clamp(s.num('shapeRoundness', 1), 0.05, 1);
  raw.roundness = roundness;
  // How much of the brush's own size one dab actually lays across the line: a picture tip's longer side runs along the
  // line, so only its shorter side shows across, and roundness squashes either tip the same way.
  const stamp = raw.picture as { w: number; h: number } | undefined;
  const across = clamp((stamp ? stamp.h / Math.max(stamp.w, stamp.h) : 1) * roundness, 0.05, 1);
  // The size is measured off Procreate's own picture of the stroke, across the line, or worked out from the file's size
  // settings when the picture cannot be measured (see pickSize). `paintSize` is only where the slider was left.
  // How far a dab lands off the line is Procreate's jitter (Stroke path), a share of the brush width. Its scatter
  // (Shape) is something else: how far the tip is turned at random for each dab. The two were read as one thing at
  // first, which is what made inking pens arrive as clouds (their scatter is 1 and their jitter 0) and then, once
  // scatter was tied to the spacing to stop that, left Graphite ink (jitter 0.54) as a tight band with no cloud.
  const jitter = s.num('plotJitter', 0);
  let scatter = throwOf(jitter) / share;
  // Files from before Procreate 5 (they have no `shapeCount`) had one scatter that threw the tip as well as turning it:
  // Sequins (2015) has scatter 0.877, no jitter, and its sequins sit above and below the line. There the throw goes
  // with the spacing, which fits Sequins as it was measured, because its dabs sit a whole width apart.
  if (!s.has('shapeCount')) scatter += (s.num('shapeScatter', 0) * s.num('plotSpacing', 0.1)) / share;
  let measured: number | null = null;
  if (pics.thumb) {
    try {
      // Only a new file's jitter makes a cloud; an old file's scatter goes with wide spacing, where each dab stands alone.
      const thrown = throwOf(jitter) / share > 0.1;
      const ran: { length: number; width?: number; height?: number } = { length: 0 };
      let wide = strokeWidth(pics.thumb, budget, thrown, across < 0.5 && s.num('shapeRotation', 0) >= 0.5, ran);
      // Procreate draws every preview on one canvas and shrinks it, so a 327 wide picture shows a brush 3.24 times smaller than
      // a 1060 wide one. Sizes and lengths are worked in pixels of a 1060 wide picture, whatever picture the file carries.
      // Only a picture shaped like the preview canvas (the 2015 files carry a 440 by 276 one that was drawn some other way).
      const toPreview = ran.width && ran.height && ran.width / ran.height > 3 ? previewScale(ran.width) : 1;
      if (wide !== null) wide *= toPreview;
      ran.length = Math.round(ran.length * toPreview);
      // The picture is drawn with the taper on, so its widest point may be short of the brush's real width. A short
      // picture is the start of a stroke that never gets out of its start taper (Teardrop Ink's runs 177 pixels of a
      // taper 530 long). A whole one whose two tapers meet in the middle never reaches full width either (the 6B
      // Pencil's tapers are each two thirds of the stroke). So the width is divided by the most the tapers let through.
      const tv = s.has('pencilTaperStartLength') || s.has('pencilTaperEndLength') ? 'pencilTaper' : 'taper';
      const tEndLen = clamp(s.num(`${tv}EndLength`, 0), 0, 1) * TAPER_PIXELS;
      const tStartLen = clamp(s.num(`${tv}StartLength`, 0), 0, 1) * TAPER_PIXELS;
      const tAmount = clamp(s.num(`${tv}Size`, 0), 0, 1);
      if (wide !== null && tAmount > 0.01) {
        // A classic (version 0) taper's end is drawn when the pen lifts, so Procreate's picture of the stroke never shows it.
        const whole = ran.length >= 500 && s.num('taperVersion', 0) >= 1;
        let most = 0;
        for (let x = 0; x <= ran.length; x += 4) {
          const a = tStartLen > 0 ? 1 - tAmount * (1 - Math.min(1, x / tStartLen)) : 1;
          const b = whole && tEndLen > 0 ? 1 - tAmount * (1 - Math.min(1, (ran.length - x) / tEndLen)) : 1;
          most = Math.max(most, a * b);
        }
        wide /= Math.max(0.2, most);
      }
      // The picture shows the tip and the throw together; most dabs land well inside the furthest throw.
      // A tip that turns at random sweeps a cloud as wide as its reach, haze included.
      if (wide !== null) measured = Math.round(clamp(wide / (across + (thrown ? (1.5 * throwOf(jitter)) / share : 0)), MIN_SIZE, MAX_SIZE));
    } catch (e) {
      if (!(e instanceof BrushProblem)) throw e;
    }
  }
  // A wide brush with a haze round its tip takes the haze (see TIP_HAZE). The tip is bigger with it, and one that turns
  // at random sweeps a cloud as wide as its reach, so the size measured off the picture comes down by as much.
  if (hazy && measured !== null && measured >= HALO_MIN_SIZE) {
    raw.picture = hazy.stamp;
    share = clamp(hazy.size / tipSide, 0.02, 1);
    if (s.bool('shapeRandomise') || s.num('shapeScatter', 0) >= 0.5) measured = Math.max(MIN_SIZE, Math.round(measured / halo));
    changed.push('Its tip keeps the faint speckle round its edge, which is what makes the soft cloud round the line in Procreate.');
  }
  // The size the file's own numbers give, at the slider Procreate draws its picture with (procreateSize.ts), against the one
  // measured off that picture: pickSize says which to take.
  const previewAt = previewSlider({ maxSize: s.num('maxSize', 1), previewSize: s.num('previewSize', 0.3), speedSize: s.num('dynamicsSpeedSize', 0), stamp: s.bool('stamp') });
  const diameter = tipDiameter({ minSize: s.num('minSize', 0), maxSize: s.num('maxSize', 1), plotSpacing: s.num('plotSpacing', 0.1) }, previewAt);
  // A stamp drawn far bigger than a brush can be (Halftone Halo is 4096 pixels across, as big as Procreate allows) shows only its middle in
  // Procreate's picture of it. The brush is the middle of the tip at the biggest size, so the dots sit as far apart as Procreate's do.
  let cropped = false;
  if (pictureStamp && pics.shape && s.bool('stamp') && s.has('maxSize') && s.has('plotSpacingVersion') && diameter > MAX_SIZE * 1.2) {
    const t = shapeTip(pics.shape, inverted, budget, clamp(PATTERN_MAX / diameter, 0.03, 1));
    if (!t.solid) {
      raw.picture = t.tip.stamp;
      share = clamp(t.tip.size / Math.max(t.w, t.h), 0.02, 1);
      measured = Math.round(Math.min(diameter, PATTERN_MAX));
      cropped = true;
      hazy = null;
      changed.push(`Its tip is drawn ${Math.round(diameter)} pixels across in Procreate, as big as the page, so it came at ${measured} pixels with only the middle ${Math.round(clamp(PATTERN_MAX / diameter, 0.03, 1) * 100)}% of the tip (the rest would be off the page).`);
    }
  }
  const tapered = ['taper', 'pencilTaper'].some((v) => s.num(`${v}StartLength`, 0) > 0.02 || s.num(`${v}EndLength`, 0) > 0.02);
  // A file from before Procreate 5 (no `plotSpacingVersion`, and its `maxSize` was not seen to mean this) has nothing to work it out from: there `paintSize` is read the plain way.
  const wanted = Math.round(s.num('paintSize', 0.2) * PIXELS_PER_SIZE * share);
  const formula = s.has('maxSize') && s.has('plotSpacingVersion') ? Math.round(clamp(diameter * share, MIN_SIZE, MAX_SIZE)) : null;
  const picked = cropped ? { size: measured, fromFile: false } : pickSize({ measured, formula, stamp: s.bool('stamp'), plotSpacing: s.num('plotSpacing', 0.1), tapered, soft: softRound });
  measured = picked.size;
  raw.size = measured ?? clamp(wanted, MIN_SIZE, MAX_SIZE);
  // A drawn tip whose fringe is sparse shows less of its width than its outline says: it asks to be drawn a little bigger.
  if (tipGrow !== 1) raw.size = clamp(Math.round((raw.size as number) * tipGrow), MIN_SIZE, MAX_SIZE);
  if (picked.fromFile)
    changed.push(
      `It came ${picked.size} pixel${picked.size === 1 ? '' : 's'} across, worked out from the size settings in the file: they give how wide Procreate drew the tip in its own picture of the stroke, and that picture could not be measured here (separate marks, or a stroke that fills the picture). Set the size you want after it lands.`,
    );
  else if (measured !== null && !cropped)
    changed.push(
      `It came ${measured} pixels across, measured off Procreate's own picture of the stroke in the file. Procreate's size is a share of its own slider and never says how many pixels it is, so the picture is the closest thing to an answer the file has. Set the size you want after it lands.`,
    );
  else if (wanted < MIN_SIZE) changed.push(`It asked for a brush ${wanted} pixel${wanted === 1 ? '' : 's'} across, too small to draw with, so it came at ${MIN_SIZE}. Procreate's sizes are a share of its own slider and do not say how many pixels they are, so set the size you want after it lands.`);
  // Procreate counts spacing and scatter in the whole tip picture; ours count in the part you can see, which is `share` of it.
  // Procreate can stamp the tip several times at each step (count, 1 to 16), each turned its own way. Frameling lays
  // one dab a step, so the same number of dabs comes from steps that many times closer.
  const count = stampCount(s.num('shapeCount', 0));
  const newer = s.num('plotSpacingVersion', 0) >= 1;
  let spacing = s.num('plotSpacing', 0.1) / count;
  // A newer file's steps come out about 1.35 times (a little under the square root of two) further apart than the number says (spec section 4.3), which is what
  // Procreate's own pictures show for the stamps that stand apart (Bullseye, Hatching, the stipplers) once the tip is the size
  // the file's numbers give. It is only taken where the size came from those numbers: a size measured off a picture is not the
  // tip's true width, and there the plain number kept stitches, fills and chains closer (see docs/brush-import.md). Close
  // spacing is left alone as well: Square Target (0.144) came out sparser than Procreate's picture with it.
  const plotSpacing = s.num('plotSpacing', 0.1);
  const wider = newer && picked.fromFile && plotSpacing >= CLOSE_WIDE_SPACING;
  if (wider) spacing *= plotSpacing >= WIDE_SPACING ? WIDE_FACTOR : CLOSE_WIDE_FACTOR;
  if (count > 1) changed.push(`It stamps its tip ${count} times at each step. Frameling lays one dab a step, so its steps came ${count} times closer instead.`);
  raw.spacing = spacing / share;
  if ((raw.spacing as number) > 4) changed.push(`Its spacing of ${pct(spacing)} was wider than Frameling goes, so it came at the widest, 400%.`);
  if (wider) changed.push("This file keeps its spacing the way newer Procreate does, where the steps are about a third (1.35 times) further apart than the number says, so its stamps came that much further apart. That matched Procreate's own pictures of stamps that stand apart.");
  else if (newer && (raw.spacing as number) > 0.06) changed.push("This file keeps its spacing the way newer Procreate does. Procreate's own pictures put wide gaps between stamps about 1.4 to 1.75 times further apart than this reads them, but close brushes such as the 3D stitches fill in more solid, so the plain number was kept and the dabs may sit closer than in Procreate.");
  raw.scatter = clamp(scatter, 0, 2);
  if (scatter > 0.01) changed.push("Its jitter came as scatter, which spreads dabs in every direction, not only across the line. How far it throws them was matched by eye against Procreate's own picture of the stroke.");
  if (scatter > 2) changed.push('Its scatter was more than Frameling goes, so it came at the most, 200%.');
  const rot = s.num('shapeRotation', 0);
  if (rot >= 0.5) raw.follow = true;
  if (rot > 0.01 && rot < 0.99) changed.push(`Its tip follows the line ${pct(rot)} of the way; Frameling's tip either follows it or does not, so it came as ${rot >= 0.5 ? 'following' : 'not following'}.`);
  // Procreate's scatter turns the tip at random for each dab, up to the whole way round at 1. Its own pictures say
  // so: Cat Thorne's sequins lie at a different angle in every stamp, and Graphite ink, whose tip is a page of little
  // scratches, draws a cloud of specks rather than rows of combed scratches. A brush that leaves scatter alone (Plain
  // Stitch) keeps its stitches lined up along the line.
  const turn = tipStreaks ? 0 : s.bool('shapeRandomise') ? 1 : clamp(s.num('shapeScatter', 0), 0, 1);
  if (turn > 0.01) raw.angleJitter = turn;
  // ---- taper: the line thinning to a point at each end. Procreate keeps one for a pen and one for a finger; its own
  // pictures are drawn with the pen's (Ink Bleed 1 and its copy differ only there, and their pictures differ).
  const pen = s.has('pencilTaperStartLength') || s.has('pencilTaperEndLength') ? 'pencilTaper' : 'taper';
  const tEnd = clamp(s.num(`${pen}EndLength`, 0), 0, 1);
  // Classic taper (version 0): the start is its own length, and a start of 0 means no start taper at all, so the line begins blunt as
  // Procreate's does. (Frameling used to lend the end length to the start: that gave long thin tails Procreate's pictures do not have,
  // and a bigger size to make up for them.)
  const tStart = clamp(s.num(`${pen}StartLength`, 0) || (s.num('taperVersion', 0) < 1 ? s.num('taperStartLength', 0) : 0), 0, 1);
  const tSize = clamp(s.num(`${pen}Size`, 0), 0, 1);
  const tOpacity = clamp(s.num(`${pen}Opacity`, 0), 0, 1);
  // How far the opacity can move: from `minOpacity` up to `maxOpacity`. Detailing brush has both at 1, so its speed on opacity (full)
  // has no room and does nothing, and Procreate's picture of it is solid black. (A range with some room is left alone: Background's
  // pen fade, with a minimum of 13%, looks as Procreate's does at full.)
  const opacityRange = clamp(s.num('maxOpacity', 1) - s.num('minOpacity', 0), 0, 1);
  const opacityRoom = opacityRange >= 0.05;
  const tShapeRaw = clamp(s.num(`${pen}Shape`, 0), -1, 1);
  // How the taper climbs from its tip: Procreate raises the share of the way along to this power (a positive shape is a sharp tip,
  // which fills out quickly; a negative one is a blunt tip, which stays thin for longer).
  const tPower = tShapeRaw >= 0 ? 1 - 0.984375 * tShapeRaw : 1 / (1 + 0.6666666 * tShapeRaw);
  // How much of the pen's pressure the taper lets down as well (the line is thinner along the taper than its size alone makes it).
  // Only for an older (version 0) file: Teardrop Ink, Basic 01 and Velvet int (0.6) come out as thin as Procreate's pictures with it,
  // while the newer files that carry a full 1 (Smudge brush, Dry Ink 1) came out pinched at the ends, where Procreate's are cones.
  const tPressure = s.num('taperVersion', 0) < 1 ? clamp(s.num('taperPressure', 0), 0, 1) : 0;
  // The fade: Procreate takes the opacity off by `(asked for x how far from full)` to the power 2.5, so a moderate fade is light until near
  // the tip (0.5 is 18% at the very tip). It counts only where there is a tip left to fade (see TAPER_FADE_MAX: the 6B Pencil and Dry Ink 1,
  // size 1, are as dark at the tip as in the middle; Shenbot's Background, size 0, has only the pressure) and only as far as the opacity
  // range allows (Coloring brush keeps 79% at the least). `opacity` is the loss at the tip and `fade` the power.
  const tFade = tSize > 0.01 && tSize < TAPER_FADE_MAX ? Math.pow(tOpacity, TAPER_FADE_POWER) * opacityRange : 0;
  if ((tStart > 0.01 || tEnd > 0.01) && (tSize > 0.01 || tFade > 0.01 || tPressure > 0.02)) {
    const size = raw.size as number;
    raw.taper = {
      start: tStart > 0.01 ? (tStart * TAPER_PIXELS) / size : 0,
      end: tEnd > 0.01 ? (tEnd * TAPER_PIXELS) / size : 0,
      size: tSize,
      opacity: tFade,
      ...(Math.abs(tPower - 1) > 0.01 ? { shape: tPower } : {}),
      ...(tFade > 0.01 ? { fade: TAPER_FADE_POWER } : {}),
      ...(tPressure > 0.02 ? { pressure: tPressure } : {}),
      // A newer file's two tapers are both in its picture of the stroke, multiplied (see `Taper.stack`).
      ...(tStart > 0.01 && tEnd > 0.01 && s.num('taperVersion', 0) >= 1 ? { stack: true } : {}),
    };
    changed.push("Its taper came across: the line thins to a point at each end. The end is drawn when you lift the pen. How long a taper is was measured off Procreate's own pictures, at the size the brush came in at.");
    if (tFade > 0.01) changed.push(`Its taper also fades the line toward its tip (${pct(tFade)}), as Procreate's pictures of brushes like it do. How strongly was measured on only a few brushes.`);
  }
  if (tOpacity > 0.05 && tFade < 0.01 && (tStart > 0.01 || tEnd > 0.01)) dropped.push("Its taper's fade. Procreate's own picture of the stroke shows none, so the line only thins (or, when it does not thin, keeps its strength to the end).");
  const fixed = s.num('shapeAngle', 0);
  if (Math.abs(fixed) > 0.001) {
    // Procreate keeps the angle in radians: its values land on the quarter turns (1.571, 3.142, 4.712, 6.283), which turns
    // would not. It turns the tip anticlockwise on the screen (a published reading); Frameling's angles run clockwise.
    // None of Procreate's own pictures has a lopsided tip at a fixed angle, so which way it turns is not checked.
    raw.angle = (((-fixed * 180) / Math.PI) % 360 + 360) % 360;
    changed.push(`Its fixed tip angle came across (${Math.round((((fixed * 180) / Math.PI) % 360 + 360) % 360)} degrees, turning the tip anticlockwise). Procreate keeps it in radians, which its values show. Which way it turns has not been checked against Procreate, so a lopsided tip at an odd angle could lean the wrong way.`);
  }

  // ---- opacity and what the pen does
  // `paintOpacity` is where the opacity slider was left, like `paintSize` for size: Procreate's own picture of the
  // stroke is drawn at full strength whatever it says (the Sketch pencil is saved at 53% and its picture is black).
  raw.opacity = 1;
  const slider = s.num('paintOpacity', 1);
  if (slider < 0.97) changed.push(`It was saved with the opacity slider at ${pct(slider)}. It came at full strength, as in Procreate's own picture of the stroke: turn the opacity down if you want it as it was left.`);
  raw.flow = 1;
  // Under a gritty paper a lighter touch reaches fewer of the peaks, so the line breaks into specks instead of going
  // evenly faint: there Procreate's opacity controls come as flow. Everywhere else they come as opacity.
  const standIn = pics.grain ? undefined : standInFor(s, (s.str('bundledGrainPath') ?? '').replace(/^.*[/\\]/, ''));
  const fade: DynTarget = standIn?.grit && !BLANK_GRAIN.test(s.str('bundledGrainPath') ?? '') ? 'flow' : 'opacity';
  const routes: DynRoute[] = [];
  const used: string[] = [];
  for (const src of SOURCES)
    for (const tg of TARGETS) {
      const key = tg.words.map((w) => `dynamics${src.word}${w}`).find((k) => s.has(k));
      if (!key) continue;
      const v = s.num(key, 0);
      // A tip stamped many times at each step (Lineart: 16) builds a light touch up to solid in a few steps, so Procreate's
      // picture shows no pressure fade at the ends of the line: the pressure on opacity does nothing there.
      const builtUp = tg.to === 'opacity' && src.from === 'pressure' && count >= MANY_STAMPS;
      const amount = (tg.to === 'opacity' && !opacityRoom) || builtUp ? 0 : Math.abs(v);
      if (amount < 0.02) continue;
      // Procreate's speed runs the other way from its pressure: a positive number thins or fades the line as the hand
      // goes faster, so a slow hand draws at full strength.
      const route: DynRoute = { from: src.from, to: tg.to === 'opacity' ? fade : tg.to, amount: Math.min(1, amount), invert: src.from === 'speed' ? v > 0 : v < 0 };
      const curve = cleanCurve(s.curve(`${key}Curve`));
      if (curve) route.curve = curve;
      else if (src.from === 'pressure' && tg.to === 'size') route.curve = powerCurve(PRESSURE_SIZE_POWER);
      if (tg.to === 'opacity') route.power = OPACITY_POWER;
      if (routes.length >= MAX_ROUTES) {
        dropped.push(`Its ${src.what} control of ${tg.what}: Frameling holds at most ${MAX_ROUTES} pen controls.`);
        continue;
      }
      routes.push(route);
      used.push(`${src.what} on ${tg.what}`);
    }
  // Procreate keeps a second pressure-to-opacity setting beside the first, and published readers split on which is opacity and
  // which is flow. Its own pictures settle it: the first as flow (the decoder's name) fits the 77 brushes that only have the
  // first clearly worse than as opacity, so the first stays opacity; the second as opacity greys the solid strokes of the
  // pens that carry it (Base color, Pressure Round, Coloring), which Procreate draws solid. As flow they stay solid, as
  // Procreate's are, which is how ProCraft and ToonCraft read it.
  const pressure2 = s.num('dynamicsPressureOpacityTransfer', 0);
  // A soft round tip, or a picture tip (a fluff) whose only pen control is transfer, lays each dab thin, so the stroke builds up to a bell
  // across the line (Procreate's airbrush peaks at about 0.85 and has no flat top) instead of saturating: the share of paint a dab leaves
  // is what makes a whole run of them lay `SOFT_BUILD` of it.
  const onlyTransfer = routes.length === 0 && Math.abs(s.num('dynamicsJitterSize', 0)) < 0.02 && Math.abs(s.num('dynamicsJitterOpacity', 0)) < 0.02;
  const bigEnough = (raw.size as number) >= SOFT_ROUND_MIN_SIZE;
  const builds = (softRound && bigEnough) || (pictureStamp && pressure2 >= 0.5 && onlyTransfer && bigEnough);
  if (builds) raw.flow = clamp(1 - Math.pow(1 - SOFT_BUILD, raw.spacing as number), 0.05, 1);
  if (builds) {
    if (pressure2 >= 0.02 && routes.length < MAX_ROUTES) {
      routes.push({ from: 'pressure', to: 'flow', amount: Math.min(1, pressure2), invert: false });
      used.push('pressure on flow');
    }
  } else if (Math.abs(pressure2) >= 0.02) {
    if (routes.length >= MAX_ROUTES) dropped.push(`Its second pressure control (flow): Frameling holds at most ${MAX_ROUTES} pen controls.`);
    else {
      routes.push({ from: 'pressure', to: 'flow', amount: Math.min(1, Math.abs(pressure2)), invert: pressure2 < 0 });
      used.push('pressure on flow');
    }
  }
  raw.dynamics = routes;
  // The taper lets down the pen's pressure, which only thins a line whose width follows the pressure: Coloring brush and Lineart (pressure
  // on flow) keep their width in Procreate's pictures, and Teardrop Ink, Basic 01 (pressure on size) are thinner along the taper.
  const taper = raw.taper as { pressure?: number; size: number; opacity: number } | undefined;
  if (taper?.pressure !== undefined && !routes.some((r) => r.from === 'pressure' && r.to === 'size')) {
    delete taper.pressure;
    if (taper.size <= 0.01 && taper.opacity <= 0.01) delete raw.taper;
  }
  if (used.length)
    changed.push(`Its pen controls (${used.slice(0, 6).join(', ')}${used.length > 6 ? ', and more' : ''}) are read by their names only: they have not been checked against Procreate, so they may feel different.`);
  const jSize = Math.abs(s.num('dynamicsJitterSize', 0));
  if (jSize >= 0.02) raw.sizeJitter = Math.min(1, jSize);
  const jOpacity = opacityRoom ? Math.abs(s.num('dynamicsJitterOpacity', 0)) : 0;
  // A random strength for each dab comes as flow, not as a ceiling: the dabs overlap closely, so they build up to an even line, as Procreate's
  // picture of Ink Bleed 1 and Rough Sketch is, instead of a string of round beads each at its own strength.
  if (jOpacity >= 0.02 && routes.length < MAX_ROUTES) {
    routes.push({ from: 'random', to: 'flow', amount: Math.min(1, jOpacity), invert: false });
  }
  for (const [word, to] of [['Hue', 'hue'], ['Saturation', 'saturation'], ['Lightness', 'lightness'], ['Brightness', 'lightness']] as const) {
    const j = Math.abs(s.num(`dynamicsJitter${word}`, 0));
    if (j >= 0.02 && routes.length < MAX_ROUTES && !routes.some((r) => r.from === 'random' && r.to === to)) routes.push({ from: 'random', to, amount: Math.min(1, j), invert: false });
  }
  if (Math.abs(s.num('dynamicsPressureShapeRoundness', 0)) > 0.01 && s.num('dynamicsPressureShapeRoundnessMinimum', 1) < 0.99) dropped.push('Its tip getting rounder or flatter with pen pressure.');
  if (Math.abs(s.num('dynamicsTiltShapeRoundness', 0)) > 0.01 && s.num('dynamicsTiltShapeRoundnessMinimum', 1) < 0.99) dropped.push('Its tip getting rounder or flatter with pen tilt.');

  // ---- grain (the paper)
  const grainName = (s.str('bundledGrainPath') ?? '').replace(/^.*[/\\]/, '').slice(0, 40);
  const grainDepth = clamp(s.num('grainDepth', 0.8), 0, 1);
  if (pics.grain && grainDepth < SHALLOW_GRAIN) {
    changed.push(`Its grain picture is only ${pct(grainDepth)} deep, so faint that Procreate's own picture of the stroke shows none of it, and here it greyed the line. It came without the paper.`);
  } else if (pics.grain) {
    try {
      const g = decodeTipPng(pics.grain);
      budget.spend(g.w * g.h);
      // Procreate flips the grain first, then lifts it by brightness and contrast: both are baked into the picture here, in that
      // order, and Basic 01 lifts its grain by three quarters, which is why it draws a dense stroke with only the darkest threads showing.
      const bright = clamp(s.num('textureBrightness', 0), -1, 1);
      const contrast = clamp(s.num('textureContrast', 0), -1, 1);
      const flip = s.bool('textureInverted');
      if (flip || Math.abs(bright) > 0.01 || Math.abs(contrast) > 0.01) {
        const k = 1 + contrast;
        for (let i = 0; i < g.px.length; i += 4)
          for (let c = 0; c < 3; c++) {
            const v = flip ? 255 - g.px[i + c] : g.px[i + c];
            g.px[i + c] = Math.abs(bright) > 0.01 || Math.abs(contrast) > 0.01 ? clamp((v - 127.5) * k + 127.5 + bright * 255, 0, 255) : v;
          }
      }
      // The whole tile's worth of the picture is kept (up to 1024 across, or what the setting says), not the 64 a picture you pick is boiled down to:
      // the fine tooth is what makes Barely There a wisp of specks, and at 64 it was a few grey lumps.
      const r = pictureFromPixels(g.w, g.h, g.px, fileTextureSide());
      if (r.ok) {
        raw.grain = {
          picture: r.picture,
          depth: grainDepth,
          // Procreate's scale is a fraction of its own preview canvas (see procreatePaper.ts), so it is carried smoothly.
          // Sizes here are on the 1060 wide canvas whatever width the file's picture has (as the brush size is), so the paper is too.
          scale: paperScale(s.num('textureScale', 1), null, Math.max(g.w, g.h), r.picture.side),
          smooth: true,
          // A grain picture stays put under the stroke. Procreate's movement runs from stamped (0) to rolling (1),
          // but Barely There is nearly stamped (0.16) and its picture is a sparse wisp, which only a paper that
          // stays put and holds the stroke back gives: one that moved filled it in solid. Matching the paper in
          // Barely There's own picture (0.16) found it fixed to the canvas too, as the rolling brushes were.
          moving: false,
          thin: true,
          ...(s.num('grainBlendMode', 1) === 27
            ? { rise: 'height' as const }
            : s.num('grainBlendMode', 1) === 28
              ? { rise: 'linear' as const }
              : s.num('grainBlendMode', 1) > 1 && s.num('grainBlendMode', 1) < 27
                ? // Any other blend of the paint with the picture, by Procreate's number (Multiply is the plain default).
                  { rise: Math.round(s.num('grainBlendMode', 1)) }
                : {}),
          // A moving grain (Procreate's default) is laid through each dab by its own rules: see `placeTilePx`. A texturized grain is a paper under the page, which is what the rest of this reading is.
          ...(s.num('textureApplication', 0) === 0
            ? { place: { scale: clamp(s.num('textureScale', 1), 0.03125, 16), zoom: clamp(s.num('textureZoom', 0), 0, 1), drift: clamp(s.num('textureMovement', 1), 0, 1), crisp: !s.bool('textureFilter'), jitter: s.bool('textureOffsetJitter'), turn: clamp(s.num('textureRotation', 0), -1, 1) } }
            : {}),
        };
        // Its size was read off 20 texture brushes and Barely There (see procreatePaper.ts). What Procreate's Zoom means when
        // the brush is resized is not settled: every picture is drawn at one size, so none shows it.
        const zoom = s.has('textureZoom') ? clamp(s.num('textureZoom', 0), 0, 1) : 0;
        changed.push(
          `Its grain picture came as a repeating paper, at the size Procreate's own picture of the stroke shows. Which way round the light and dark parts catch the paint has not been checked against Procreate.${
            zoom > 0.01 ? ` Procreate's Zoom for the paper is ${pct(zoom)}, which may make the paper grow and shrink with the brush; here it keeps its size when the brush is resized.` : ''
          }`,
        );
      }
    } catch (e) {
      if (!(e instanceof BrushProblem)) throw e;
      dropped.push(`Its grain picture: ${e.message}`);
    }
  } else if (grainName && !BLANK_GRAIN.test(grainName)) {
    const stand = standInFor(s, grainName);
    if (stand) {
      raw.grain = {
        ...(stand.make ? { picture: stand.make() } : stand.fibre ? { picture: fibrePaper() } : { paper: stand.paper }),
        depth: clamp(s.num('grainDepth', 1) * stand.share, 0.1, 1),
        // `textureScale` is about Procreate's own picture of the paper, so it says nothing about a stand in's. A recipe
        // may say what size it should be drawn at, a fraction of a pixel included.
        scale: stand.scale ?? 1,
        ...(stand.scale ? { smooth: true } : {}),
        ...(stand.fine ? { fine: true } : {}),
        moving: s.num('textureMovement', 1) < 0.5,
        ...(stand.thin ?? !stand.grit ? { thin: true } : { hold: stand.hold ?? GRIT_HOLD }),
      };
      changed.push(`Its paper ("${grainName}") is one of Procreate's own, which is not in the file, so ${stand.what} of Frameling's own stood in for it. Pick another in the brush options if it is not the tooth you wanted.`);
    } else {
      dropped.push(`Its paper ("${grainName}") is one of Procreate's own, which is not in the file, and its name says nothing about the tooth it has, so this brush came with no paper. Pick one in the brush options if you want the paint to catch.`);
    }
  }

  // ---- wet mix, dual brush, blend
  const mix = s.num('dynamicsMix', 0);
  if (mix > 0.01) {
    raw.wet = clamp(mix, 0, 1);
    changed.push("Its wet mix came as Frameling's wet setting at the same amount. How the two compare has not been checked.");
    // The other wet mix settings do nothing without Dilution (the Handbook, and the other importers that read these files), so they are only
    // spoken of for a brush that has some. Procreate's pictures are drawn on a blank page, so none of them shows what these settings do.
    const others = wetMixOthers(s);
    if (others.length) dropped.push(`Its other wet mix settings (${others.join(', ')}) are not used: Procreate's own pictures are drawn on a blank page, so they never show what these do to paint that is already down.`);
  }
  if (pics.sub) {
    const dual = laidFromSub(s, pics, share, raw.scatter as number, budget);
    if (dual.laid) raw.dual = { ...DUAL_PLAIN, laid: dual.laid };
    changed.push(...dual.changed);
    dropped.push(...dual.dropped);
  }
  const blendNo = blendNumber(s.num('blendMode', 0), s.num('extendedBlend', 0), s.num('extendedBlend2', 0));
  if (blendNo !== 0) {
    const named = BLEND_NAMES[blendNo];
    if (named?.mode) {
      raw.blend = named.mode;
      changed.push(`Its blend mode (${named.term}) came across: the paint joins what is already on the layer that way. Procreate's own pictures of a stroke are drawn on nothing, so they cannot show a blend mode; the number was read from what others have published about Procreate's files.`);
    } else if (named) dropped.push(`Its blend mode (${named.term}). Frameling's brushes have no blend like it, so the paint goes on as normal.`);
    else dropped.push(`Its blend mode (number ${blendNo}). Frameling does not know that number, so the paint goes on as normal.`);
  }

  // ---- what Frameling has nothing for
  for (const d of DROPS) {
    const hit = d.keys.some((k) => (d.flag ? s.bool(k) : Math.abs(s.num(k, 0)) > (d.over ?? 0)));
    if (hit) dropped.push(d.words);
  }

  return { name, dab: cleanDab(raw, undefined, WIDE_SIZE_MAX), dropped, changed };
}

// ---------------------------------------------------------------- the dual brush

/** The plain dots a `dual` carries when it is a laid brush: they do not count, the laid brush does. */
const DUAL_PLAIN = { tip: 'round', size: 3, density: 0.4, cut: false };

/** Whether a tip picture is a plain solid disc (a dual brush's usual second tip), so a round tip can stand for it. */
function isDisc(st: { w: number; h: number; cells: number[] }): boolean {
  if (Math.abs(st.w - st.h) > 1 || st.w < 4) return false;
  const c = (st.w - 1) / 2;
  const half = (st.w - 1) / 2 + 0.5;
  let wrong = 0;
  for (let y = 0; y < st.h; y++)
    for (let x = 0; x < st.w; x++) {
      const r = Math.hypot(x - c, y - c);
      const on = st.cells[y * st.w + x] !== 0;
      if ((r < half * 0.9 && !on) || (r > half * 1.1 && on)) wrong++;
    }
  return wrong <= st.w * st.h * 0.01;
}

/**
 * The second brush of a dual brush (`Sub01/`), as a brush laid along the stroke on its own spacing that the first
 * brush is painted through. Read the way the main brush is: the same tip reading (light, gamma 2.2), the same spacing
 * and jitter. Only the size is new: it is the second brush's own size against the first's, taken off the two files'
 * `paintSize` and `maxSize` (the pixels per unit of `maxSize`, 256 in one reading and a 128 radius in another, cancel in the ratio, and
 * no dual brush in the pictures we have sits between the same size and many times wider, so none shows the ratio itself). A problem with the second brush costs only the dual.
 */
function laidFromSub(main: Settings, pics: Pictures, mainShare: number, mainScatter: number, budget: Budget): { laid: LaidTip | null; changed: string[]; dropped: string[] } {
  const changed: string[] = [];
  const dropped: string[] = [];
  const mode = Math.round(main.num('dualBlendMode', 0));
  const none = (why: string): { laid: null; changed: string[]; dropped: string[] } => ({ laid: null, changed, dropped: [...dropped, `Its dual brush (a second brush the first is painted through): ${why}`] });
  if (pics.subProblem) return none(pics.subProblem);
  if (!pics.subArchive) return none('Frameling could not find its settings.');
  let sub: Settings;
  try {
    sub = settingsOf(pics.subArchive);
  } catch (e) {
    if (!(e instanceof BrushProblem)) throw e;
    return none(e.message);
  }
  let tip: LaidTip['tip'] = 'round';
  let picture: LaidTip['picture'] = null;
  let share = 1;
  const hardness = 1;
  if (pics.subShape) {
    try {
      const t = shapeTip(pics.subShape, sub.bool('shapeInverted'), budget);
      if (t.solid) tip = 'square';
      else {
        share = clamp(t.tip.size / Math.max(t.w, t.h), 0.02, 1);
        if (!isDisc(t.tip.stamp)) {
          tip = 'picture';
          picture = t.tip.stamp;
        }
      }
    } catch (e) {
      if (!(e instanceof BrushProblem)) throw e;
      return none(e.message);
    }
  } else changed.push("The second brush's tip is one of Procreate's own built in shapes, which is not in the file, so it came as a plain round one.");
  // How wide it is against the first brush. Both are drawn from one slider, and the spec has each between its own smallest and biggest
  // size, which puts Graphite ink's second brush at 0.79 of the first and The Eraser's at 0.58: the strokes then come out 7% and 14%
  // narrower than Procreate's pictures, where a second tip as big as the first's (the same picture box, so the same size whatever is
  // drawn in it) comes out the same width and with the same amount of ink. The second brush's own `paintSize` is only where its
  // slider was left, and is not read.
  const ratio = share / Math.max(0.02, mainShare);
  const size = clamp(ratio, LAID_SIZE.min, LAID_SIZE.max);
  const count = stampCount(sub.num('shapeCount', 0));
  const spacing = clamp(sub.num('plotSpacing', 0.1) / count / share, LAID_SPACING.min, LAID_SPACING.max);
  const scatter = clamp(throwOf(sub.num('plotJitter', 0)) / share, 0, 2);
  const turn = sub.bool('shapeRandomise') ? 1 : clamp(sub.num('shapeScatter', 0), 0, 1);
  const laid: LaidTip = {
    tip,
    ...(tip === 'picture' ? { picture } : {}),
    size: Math.round(size * 1000) / 1000,
    hardness,
    roundness: clamp(sub.num('shapeRoundness', 1), 0.05, 1),
    spacing: Math.round(spacing * 1000) / 1000,
    scatter: Math.round(scatter * 1000) / 1000,
    angleJitter: Math.round(turn * 1000) / 1000,
    follow: sub.num('shapeRotation', 0) >= 0.5,
    // Procreate works the first brush's paint out on its own and then blends it with the second brush's stroke, in the mode the file names.
    ...(mode >= 2 && mode <= 26 && mode !== 3 ? { blend: mode } : {}),
  };
  const modeNote = mode >= 2 && mode <= 26 && mode !== 3 ? `The two are combined in ${BLEND_NAMES[mode] ? `${BLEND_NAMES[mode].term} mode` : `blend mode number ${mode}`}, the way Procreate does it: the first brush's paint is worked out on its own, then blended with the second brush's stroke.` : '';
  // A plain disc or square at least twice as wide as everything the first brush lays across the line lets all of it
  // through (Graphite ink's is eight times as wide): drawing it would only cost time.
  if ((tip === 'round' || tip === 'square') && laid.roundness >= 0.9 && ratio >= 2 * (1 + 2 * mainScatter)) {
    changed.push(`Its dual brush (a second brush the first is painted through) is a plain ${tip === 'square' ? 'square' : 'disc'} ${Math.round(ratio * 100)}% as wide as the first, wider than all of what the first paints, so it lets all of it through and Frameling left it out. That size comparison has not been checked against Procreate.`);
    return { laid: null, changed, dropped };
  }
  changed.push(
    `Its dual brush (a second brush the first is painted through) came as a second ${tip === 'picture' ? 'tip picture' : tip === 'square' ? 'square' : 'round'} tip laid along the line on its own spacing, ${Math.round(laid.size * 100)}% as wide as the first (its tip picture drawn as big as the first's), and the first only paints where it has been.${modeNote ? ` ${modeNote}` : ''}`,
  );
  if (ratio !== size) changed.push(`Its dual brush came out ${Math.round(ratio * 100)}% as wide as the first, more than Frameling goes, so it came at ${Math.round(size * 100)}%.`);
  return { laid, changed, dropped };
}

// ---------------------------------------------------------------- the files

const GENERAL_ERROR = 'Frameling could not read that Procreate file. It may be damaged.';

/** The folders of a zip that hold a brush: the part of each name before `Brush.archive`. A dual brush's inner folder and a reset copy are not brushes of their own. */
function brushFolders(zip: Zip): string[] {
  const out: string[] = [];
  for (const it of zip.items) {
    if (!/(^|\/)Brush\.archive$/i.test(it.name)) continue;
    const prefix = it.name.slice(0, it.name.length - 'Brush.archive'.length);
    if (/(^|\/)(Sub\d+|Reset)\/$/i.test(prefix) || /(^|\/)__MACOSX\//.test(prefix)) continue;
    if (!out.includes(prefix)) out.push(prefix);
  }
  return out.slice(0, 1000);
}

/** The brush folders of a set, in the order `brushset.plist` gives when it can be read, else by name. */
function orderFolders(zip: Zip, folders: string[]): { order: string[]; name: string | null; listed: boolean } {
  const byName = new Map(folders.map((f) => [f.replace(/\/$/, '').toLowerCase(), f]));
  const sorted = [...folders].sort((a, b) => a.localeCompare(b));
  const item = zip.items.find((i) => /^(?:[^/]+\/)?brushset\.plist$/i.test(i.name));
  if (!item) return { order: sorted, name: null, listed: false };
  try {
    const list = parsePlist(zip.read(item, MAX_LIST_BYTES));
    const strings: string[][] = [];
    let name: string | null = null;
    let seen = 0;
    const walk = (v: PlistValue, depth: number): void => {
      if (depth > 6 || ++seen > 5000) return;
      if (Array.isArray(v)) {
        const own = v.filter((x): x is string => typeof x === 'string');
        if (own.length && own.length === v.length) strings.push(own);
        for (const x of v) walk(x, depth + 1);
      } else if (v && typeof v === 'object' && !(v instanceof Uint8Array) && !(v instanceof PlistDate) && !(v instanceof Uid)) {
        for (const k of Object.keys(v as PlistDict)) {
          const x = (v as PlistDict)[k];
          if (k === 'name' && typeof x === 'string' && !name) name = x.replace(/\s+/g, ' ').trim().slice(0, 80) || null;
          walk(x, depth + 1);
        }
      }
    };
    walk(list, 0);
    // The first list whose entries are folders we have, whole or in part, is the order.
    for (const own of strings) {
      const hits = own.map((n) => byName.get(n.replace(/\/$/, '').toLowerCase())).filter((f): f is string => !!f);
      if (hits.length) {
        const rest = sorted.filter((f) => !hits.includes(f));
        return { order: [...new Set([...hits, ...rest])], name, listed: true };
      }
    }
    return { order: sorted, name, listed: false };
  } catch (e) {
    if (e instanceof BrushProblem && /far more than/.test(e.message)) throw e;
    return { order: sorted, name: null, listed: false };
  }
}

/** The dual brush's own files (`Sub01/`). A file that cannot be unpacked costs only the dual brush, unless it is the ceiling on the whole file. */
function readSub(zip: Zip, find: (n: string) => ZipItem | undefined): Partial<Pictures> {
  try {
    const arch = find('Sub01/Brush.archive');
    const shape = find('Sub01/Shape.png');
    return { subArchive: arch ? zip.read(arch, MAX_ARCHIVE_BYTES) : null, subShape: shape ? zip.read(shape, MAX_PICTURE_BYTES) : null };
  } catch (e) {
    if (!(e instanceof BrushProblem) || /far more than/.test(e.message)) throw e;
    return { subProblem: e.message };
  }
}

function readZipBrushes(bytes: Uint8Array, fileName: string, expectSet: boolean): ImportResult {
  const zip = openZip(bytes, 'Procreate brush');
  const folders = brushFolders(zip);
  if (!folders.length) return { ok: false, format: 'procreate', error: `That ${expectSet ? 'Procreate brush set' : 'Procreate brush'} has no brush in it (no Brush.archive file). It may be damaged, or not from Procreate.` };
  const isSet = folders.length > 1 || folders[0] !== '';
  const { order, name: setTitle, listed } = isSet ? orderFolders(zip, folders) : { order: folders, name: null, listed: true };
  const budget = new Budget();
  const brushes: ImportedBrush[] = [];
  let broken = 0;
  let firstReason = '';
  for (const folder of order) {
    if (brushes.length >= 1000) break;
    const find = (n: string): ZipItem | undefined => zip.items.find((i) => i.name.toLowerCase() === `${folder}${n}`.toLowerCase());
    try {
      const arch = find('Brush.archive');
      if (!arch) continue;
      const shape = find('Shape.png');
      const grain = find('Grain.png');
      const thumb = find('QuickLook/Thumbnail.png');
      const pics: Pictures = {
        shape: shape ? zip.read(shape, MAX_PICTURE_BYTES) : null,
        grain: grain ? zip.read(grain, MAX_PICTURE_BYTES) : null,
        thumb: thumb ? zip.read(thumb, MAX_PICTURE_BYTES) : null,
        sub: zip.items.some((i) => i.name.toLowerCase().startsWith(`${folder}sub`.toLowerCase()) && /\/Brush\.archive$/i.test(i.name)),
      };
      if (pics.sub) Object.assign(pics, readSub(zip, find));
      const fallback = folder.replace(/\/$/, '').split('/').pop() || fileName;
      brushes.push(brushFromArchive(zip.read(arch, MAX_ARCHIVE_BYTES), pics, isSet ? fallback.slice(0, 40) : fileName, budget));
    } catch (e) {
      if (!(e instanceof BrushProblem)) throw e;
      // A ceiling (too much unpacked) ends the whole file; anything else only costs that one brush.
      if (/far more than/.test(e.message)) throw e;
      if (!firstReason) firstReason = e.message;
      broken++;
    }
  }
  if (!brushes.length) return { ok: false, format: 'procreate', error: firstReason || GENERAL_ERROR };
  const notes: string[] = [];
  if (broken) notes.push(`${plural(broken, 'brush', 'brushes')} could not be read (damaged or not understood), so ${broken === 1 ? 'it was' : 'they were'} left out.`);
  if (isSet && !listed) notes.push("The set's own list of brushes could not be read, so the brushes are in name order, not the order Procreate shows them.");
  const setName = isSet ? (setTitle ?? (fileName.replace(/[_]+/g, ' ').trim() || 'Procreate brushes')) : brushes[0].name;
  return { ok: true, format: 'procreate', setName, brushes, notes };
}

/** A `.brush`: one Procreate brush (a set that was renamed is read as a set). */
export function readProcreateFile(bytes: Uint8Array, fileName: string): ImportResult {
  return readZipBrushes(bytes, fileName, false);
}

/** A `.brushset`: many Procreate brushes, one folder each. */
export function readBrushsetFile(bytes: Uint8Array, fileName: string): ImportResult {
  return readZipBrushes(bytes, fileName, true);
}
