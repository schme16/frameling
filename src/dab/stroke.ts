/**
 * A pixel brush stroke: dabs laid along the pointer's path (see maths.ts), each one reaching the pixels under its tip.
 * The stroke keeps how much paint it has put on every pixel (flow builds it up dab by dab, opacity is the ceiling), and
 * every pixel is worked out from the picture as it was before the stroke, so a pixel is never painted over itself.
 * With a crisp edge a pixel is all or nothing: the paint is dithered, so only colours that already exist are used.
 */
import type { Doc, PixelLayer } from '../core/format';
import type { RGBA } from '../canvas/pixels';
import { tileModeOn, wrap } from '../tiles/state';
import { PixelSession } from '../tools/pixelSession';
import { threshold, paintOver, mixTowards, type EdgeMode } from '../soft/maths';
import { palettePicker, type Pt } from '../soft/stroke';
import type { BlendMode } from '../core/format';
import { blendPaint } from './blend';
import { shiftColour, mixRgb, pickUp, type Rgb } from './colour';
import { touchesColour } from './dynamics';
import { cleanDab, DabPath, gritty, makeRng, MOVING_FADE_POWER, mirrorDabs, samplerFor, snapAxis, taperAt, type Dab, type DabBrush, type Sampler, type Sense } from './maths';
import { LAID_MAX_PIXELS } from './dualLaid';
import { blendChannel } from './pblend';
import { dualAt, dualTile, grainCut, grainIsSmooth, grainTile, placeTilePx, riseCut, tileMips, tileSide, type GrainPlace } from './texture';
import { TILE, type PaperKind } from '../dry/paper';

/** Somewhere a stroke reads the old picture from and writes new pixels to: a pixel session, or any buffer. */
export interface Surface {
  readonly width: number;
  readonly height: number;
  /** The pixel as it was before the stroke, written into `out` (r, g, b, a). */
  read(x: number, y: number, out: Uint8ClampedArray | number[]): void;
  write(x: number, y: number, r: number, g: number, b: number, a: number): void;
  /** The pixel as it is now, with what this stroke has already put there. Left out: the same as `read`. */
  now?(x: number, y: number, out: Uint8ClampedArray | number[]): void;
}

/** A pixel session as a surface. */
export function sessionSurface(s: PixelSession): Surface {
  const px: [number, number, number, number] = [0, 0, 0, 0];
  return {
    width: s.width,
    height: s.height,
    read(x, y, out) {
      s.baseInto(x, y, out);
    },
    now(x, y, out) {
      const c = s.get(x, y);
      out[0] = c[0];
      out[1] = c[1];
      out[2] = c[2];
      out[3] = c[3];
    },
    write(x, y, r, g, b, a) {
      px[0] = r;
      px[1] = g;
      px[2] = b;
      px[3] = a;
      s.set(x, y, px);
    },
  };
}

/** A plain RGBA buffer as a surface (for pictures of a brush, and for tests). The buffer is written in place. */
export function bufferSurface(pixels: Uint8ClampedArray, width: number, height: number): Surface {
  const was = pixels.slice();
  return {
    width,
    height,
    read(x, y, out) {
      const i = (y * width + x) * 4;
      out[0] = was[i];
      out[1] = was[i + 1];
      out[2] = was[i + 2];
      out[3] = was[i + 3];
    },
    now(x, y, out) {
      const i = (y * width + x) * 4;
      out[0] = pixels[i];
      out[1] = pixels[i + 1];
      out[2] = pixels[i + 2];
      out[3] = pixels[i + 3];
    },
    write(x, y, r, g, b, a) {
      const i = (y * width + x) * 4;
      pixels[i] = r;
      pixels[i + 1] = g;
      pixels[i + 2] = b;
      pixels[i + 3] = a;
    },
  };
}

export interface DabParams {
  brush: DabBrush;
  color: RGBA;
  /** The back colour: where a brush whose colour mixes (a "mix" route in its dynamics) goes toward. The paint colour when left out. */
  back?: RGBA | null;
  /** Crisp: a pixel is all or nothing. Smooth: see-through edges. */
  edge: EdgeMode;
  /** The sheet's paper, for a grain that does not keep one of its own. Medium when left out. */
  sheet?: PaperKind;
  mirror?: { mode: 'off' | 'h' | 'v' | 'both'; ax2: number; ay2: number };
  /** Turns a pixel into one from the layer's palette, when the palette is locked. */
  snap?: ReturnType<typeof palettePicker>;
  /** Seeds the scatter and jitter, so a test can repeat a stroke. */
  seed?: number;
  /**
   * Retouch brushes (clone, blur, sharpen): instead of one flat colour, each pixel is mixed toward a colour worked out
   * from the picture. Given the pixel as it was before the stroke, it writes the colour this pixel should become into `out`.
   * The paint share the dab put there decides how far it goes, so flow, opacity, hardness and dynamics all work as usual.
   */
  pick?: (x: number, y: number, was: Uint8ClampedArray, out: Uint8ClampedArray | number[]) => void;
}

/** A brush's paint per pixel is kept in square blocks, made on first touch. */
const TS = 64;
const SHIFT = 6;
const MASK = TS - 1;

export class DabStroke {
  private readonly path: DabPath;
  private readonly tiles: (Float32Array | undefined)[];
  // Wet paint: the colour this stroke has laid on each pixel (a paint-weighted mix of every dab that touched it), in the same blocks.
  private readonly mixTiles: (Float32Array | undefined)[] | null;
  private readonly across: number;
  private readonly w: number;
  private readonly h: number;
  private readonly base = new Uint8ClampedArray(4);
  private readonly out = new Uint8ClampedArray(4);
  private readonly col: [number, number, number, number] = [0, 0, 0, 0];
  private readonly crisp: boolean;
  private readonly keep: boolean;
  private readonly blend: BlendMode;
  private readonly wrapEdges: boolean;
  // Texture: the paper and the dual dots, looked up per pixel, and where this stroke's own scatter of dots starts.
  private readonly grainTile: Uint8Array | null;
  private readonly grainDepth: number;
  private readonly grainScale: number;
  /** A smooth paper arrives already scaled, this many pixels across (0 when the loop scales a plain tile itself). */
  private readonly grainSide: number;
  /** A fine paper: the page pixel averages the cut over a 2 by 2 patch of a tile built at twice the scale. */
  private readonly grainFine: boolean;
  private readonly placeStride: number;
  private readonly grainMoving: boolean;
  private readonly grainThin: boolean;
  private readonly grainRise: 'height' | 'linear' | number | null;
  private readonly grainHold: number;
  private readonly dual: Uint8Array | null;
  private readonly dualOx: number;
  private readonly dualOy: number;
  // A dual brush laid along the stroke: its own path of dabs, and what it has drawn so far (how much of the first brush may land on each pixel).
  private readonly laidPath: DabPath | null;
  private readonly laidBrush: DabBrush | null;
  private readonly laidShare: number;
  // A second brush laid afresh through each dab (`LaidTip.each`): its tip, scatter and how much it turns, and the tip placed for the dab being stamped.
  private readonly each: { brush: DabBrush; share: number; scatter: number; turn: number } | null;
  private eachNow: { sm: Sampler; ox: number; oy: number } | null = null;
  private readonly eachRng: () => number;
  private readonly maskTiles: (Float32Array | undefined)[] | null;
  /**
   * How the second stroke combines with the paint (`LaidTip.blend`). Anything but the plain cap (1) puts a second half in each of the
   * stroke's tiles: the paint amount before the blend, which the blend is worked out from.
   */
  private readonly dualBlend: number;
  private readonly tileLen: number;
  private gOx = 0;
  private gOy = 0;
  // Procreate's way of laying a grain picture (`Grain.place`): per dab, how many picture pixels one page pixel covers, and where the picture starts.
  private readonly place: GrainPlace | null;
  private readonly placeMips: Uint8Array[] | null;
  private readonly placeSide: number;
  private pk = 1;
  private pLevel = 0;
  private pOx = 0;
  private pOy = 0;
  private pPrev: { x: number; y: number } | null = null;
  private pCos = 1;
  private pSin = 0;
  private readonly look: () => number;
  // Colour: the one a dab paints with, which dynamics and wet mode can move away from the colour picked.
  private readonly colourFx: boolean;
  private readonly cur: Rgb;
  // Counts dabs from 1, so a pixel's wet stamp says which dab last put paint on it (0 is never).
  private dabNo = 0;
  // A dab only picks up its own stroke's paint from pixels laid at least this many dabs ago: the trail just behind it is the brush's own wake, not paint it has met.
  private readonly wake: number;
  private readonly load: Rgb;
  private readonly under = new Uint8ClampedArray(4);
  // The end taper. The line can only thin toward its end once the pen has lifted, so the last stretch is kept in a
  // form that can be drawn again: the dabs that made it, and what each block of paint held before each short run of
  // them (`runs`). Older runs are let go as the line moves on, so a long stroke keeps only its tail.
  private tailOn: boolean;
  private readonly tailLen: number;
  private readonly runLen: number;
  private runs: { start: number; saved: Map<number, Float32Array | null> }[] = [];
  private readonly tileRun: Int32Array;
  private runNo = 0;
  private tailDabs: Dab[] = [];

  constructor(
    private readonly surface: Surface,
    private readonly p: DabParams,
  ) {
    this.path = new DabPath(p.brush, makeRng(p.seed ?? (Math.random() * 1e9) | 0));
    this.w = surface.width;
    this.h = surface.height;
    this.across = Math.ceil(this.w / TS);
    this.tiles = new Array(this.across * Math.ceil(this.h / TS));
    this.maskTiles = p.brush.dual?.laid && !p.brush.dual.laid.each ? new Array(this.tiles.length) : null;
    this.dualBlend = p.brush.dual?.laid?.blend ?? 1;
    this.tileLen = this.dualBlend !== 1 && !p.brush.dual?.laid?.each ? 2 * TS * TS : TS * TS;
    this.crisp = p.edge === 'crisp';
    this.mixTiles = p.brush.wet > 0 && !p.pick && !(p.brush.tip === 'picture' && p.brush.picture?.keep) ? new Array(this.tiles.length) : null;
    this.blend = p.brush.blend;
    this.keep = p.brush.tip === 'picture' && !!p.brush.picture?.keep;
    this.wrapEdges = tileModeOn();
    const g = p.brush.grain;
    this.grainTile = g && g.depth > 0 ? grainTile(g, p.sheet, p.brush.aliased) : null;
    const smooth = !!g && grainIsSmooth(g, p.brush.aliased);
    this.grainSide = smooth && this.grainTile ? tileSide(this.grainTile) : 0;
    this.grainFine = smooth && !!g?.fine && !g.place && !g.rise;
    this.grainDepth = g?.depth ?? 0;
    this.grainScale = smooth ? 1 : g?.scale ?? 1;
    this.place = g?.place && g.picture && this.grainTile ? g.place : null;
    this.placeMips = this.place && this.grainTile ? tileMips(this.grainTile) : null;
    this.placeSide = g?.picture?.side ?? 256;
    this.placeStride = this.grainTile ? tileSide(this.grainTile) : TILE;
    // A picture that stays put on the page holds the stroke back like a paper that does not move; one that is stamped does not.
    this.grainMoving = this.place ? this.place.drift < 0.5 : !!g?.moving;
    this.grainThin = !!g?.thin;
    this.grainRise = g?.rise ?? null;
    this.grainHold = (g?.depth ?? 0) * (g?.hold ?? 1);
    const d = p.brush.dual;
    this.dual = d && !d.laid ? dualTile(d) : null;
    const l = d?.laid;
    const laidAll = l ? cleanDab({ tip: l.tip, picture: l.picture ?? null, size: 1, hardness: l.hardness, roundness: l.roundness, spacing: l.spacing, scatter: l.scatter, angleJitter: l.angleJitter, follow: l.follow, aliased: false, dynamics: [], taper: null }) : null;
    this.each = l?.each && laidAll ? { brush: laidAll, share: l.size, scatter: l.scatter, turn: l.angleJitter } : null;
    // A second brush laid through each dab has no stroke-wide mask.
    this.laidBrush = this.each ? null : laidAll;
    this.laidShare = l ? l.size : 0;
    this.laidPath = this.laidBrush ? new DabPath(this.laidBrush, makeRng((p.seed ?? 1) + 313)) : null;
    this.eachRng = makeRng((p.seed ?? 1) + 557);
    const start = makeRng((p.seed ?? 1) + 77);
    this.dualOx = (start() * TILE) | 0;
    this.dualOy = (start() * TILE) | 0;
    this.look = makeRng((p.seed ?? 1) + 991);
    this.wake = Math.max(2, Math.ceil(1 / Math.max(0.05, p.brush.spacing)) + 1);
    const tp = p.brush.taper;
    this.tailLen = tp && tp.end > 0 ? tp.end * p.brush.size : 0;
    this.runLen = Math.max(16, this.tailLen / 3);
    // Not for a picked, coloured picture or sharp pixel line: those are left as they were drawn, because drawing
    // the tail again would not give the same paint back. A wet brush gets its tail: the colour it picks up is only
    // slightly different the second time round, and an inking pen with a wet mix (Dry Ink v2) must still come to a point.
    this.tailOn = this.tailLen > 0 && !this.crisp && !p.pick && !this.keep;
    this.tileRun = this.tailOn ? new Int32Array(this.tiles.length).fill(-1) : new Int32Array(0);
    this.colourFx = touchesColour(p.brush.dynamics) || p.brush.wet > 0;
    this.cur = [p.color[0], p.color[1], p.color[2]];
    this.load = [p.color[0], p.color[1], p.color[2]];
  }

  /** Adds this much paint to a pixel (up to the opacity) and repaints it when its look changed. */
  private touch(x: number, y: number, add: number, cell: Uint8Array, ceiling = 1, edge = false, second = -1): void {
    // `ceiling` already holds the dab's own opacity when a pen control drives it (see stampAt).
    if (this.wrapEdges) {
      x = wrap(x, this.w);
      y = wrap(y, this.h);
    } else if (x < 0 || y < 0 || x >= this.w || y >= this.h) return;
    const ti = (y >> SHIFT) * this.across + (x >> SHIFT);
    let t = this.tiles[ti];
    if (this.tailOn && this.tileRun[ti] !== this.runNo) {
      // First touch of this block in this run of the line: keep what it held, so the tail can be taken back.
      this.tileRun[ti] = this.runNo;
      this.runs[this.runs.length - 1]?.saved.set(ti, t ? t.slice() : null);
    }
    if (!t) t = this.tiles[ti] = new Float32Array(this.tileLen);
    const i = (y & MASK) * TS + (x & MASK);
    const have = t[i];
    // A paper that stays put holds the stroke back, not each dab: once a valley has taken all the paint the paper lets
    // it have, more dabs over the same spot cannot fill it in. That is what keeps a pencil speckled all the way through
    // when its dabs sit a twentieth of a width apart. A paper that moves finds fresh ground for every dab, so it holds
    // nothing back across the stroke.
    const cap = this.p.brush.opacity * ceiling;
    let next: number;
    if (second >= 0) {
      // The paint piles up as it would on its own (the second half of the tile), and the second stroke is then blended with the
      // result: what shows is the blend, so it can rise as the second stroke grows over a pixel the first has finished with.
      const raw = t[TS * TS + i];
      let up = edge ? Math.max(raw, add) : raw + add * (1 - raw);
      if (up > cap) up = cap;
      if (up > raw) t[TS * TS + i] = up;
      next = Math.min(cap, blendChannel(this.dualBlend, Math.max(up, raw), second));
    } else {
      if (have >= cap) return;
      // On the anti-aliasing ramp of a hard tip the stroke keeps the widest coverage instead of piling dabs up: a line of
      // dabs a hundredth of a width apart would otherwise turn the ramp into a hard, stair-stepped edge.
      next = edge ? Math.max(have, add) : have + add * (1 - have);
      if (next > cap) next = cap;
    }
    if (next <= have) return;
    t[i] = next;
    let s = next;
    // Wet: this dab's paint joins the paint the stroke already laid here, in proportion to how much of each there is.
    let own: Float32Array | undefined;
    if (this.mixTiles) {
      let m = this.mixTiles[ti];
      if (!m) m = this.mixTiles[ti] = new Float32Array(TS * TS * 4);
      own = m;
      const k = (y & MASK) * TS * 4 + (x & MASK) * 4;
      const share = (next - have) / next;
      const cu = this.cur;
      m[k + 3] = this.dabNo;
      if (have <= 0) {
        m[k] = cu[0];
        m[k + 1] = cu[1];
        m[k + 2] = cu[2];
      } else {
        m[k] += (cu[0] - m[k]) * share;
        m[k + 1] += (cu[1] - m[k + 1]) * share;
        m[k + 2] += (cu[2] - m[k + 2]) * share;
      }
    }
    // A smooth pixel whose paint moved by less than one step of see-through looks just the same: leave it be.
    if (!this.crisp && !this.keep && ((next * 255 + 0.5) | 0) === ((have * 255 + 0.5) | 0)) return;
    if (this.crisp) {
      // All or nothing: the pixel goes on once the paint passes its dither threshold, and stays on.
      // With a grain the paper decides which pixels go on, so the page's dither only counts for what the grain leaves.
      const th = this.grainDepth > 0 ? threshold(x, y) * (1 - this.grainDepth) : threshold(x, y);
      if (next <= th) return;
      if (have > th && !this.keep) return;
      s = 1;
    }
    const b = this.base;
    this.surface.read(x, y, b);
    const c = this.col;
    const pc = this.p.color;
    if (this.keep) {
      c[0] = cell[0];
      c[1] = cell[1];
      c[2] = cell[2];
      c[3] = Math.round((cell[3] * pc[3]) / 255);
    } else if (own) {
      const k = (y & MASK) * TS * 4 + (x & MASK) * 4;
      c[0] = Math.round(own[k]);
      c[1] = Math.round(own[k + 1]);
      c[2] = Math.round(own[k + 2]);
      c[3] = pc[3];
    } else {
      c[0] = this.cur[0];
      c[1] = this.cur[1];
      c[2] = this.cur[2];
      c[3] = pc[3];
    }
    const o = this.out;
    if (this.p.pick) {
      this.p.pick(x, y, b, c);
      mixTowards(b, c, s, o);
    } else if (this.blend !== 'normal') blendPaint(this.blend, b, c, s, o);
    else paintOver(b, 0, c, s, o);
    this.p.snap?.(o);
    this.surface.write(x, y, o[0], o[1], o[2], o[3]);
  }

  /** One dab that is already where it goes: every pixel its tip reaches gets its share of paint. */
  private stampAt(d: Dab, sm: Sampler): void {
    const reach = sm.reach + 1;
    const y0 = Math.floor(d.y - reach);
    const y1 = Math.ceil(d.y + reach);
    const cell = sm.cell;
    const cap = this.p.brush.opacity;
    const w = this.w;
    const h = this.h;
    const tiles = this.tiles;
    const across = this.across;
    const plain = !this.wrapEdges;
    // A round tip that is not squashed is a circle, so each row only needs the pixels inside the circle's chord.
    const circle = this.p.brush.tip === 'round' && this.p.brush.roundness === 1;
    const r2 = reach * reach;
    const dual = this.dual;
    const each = this.eachNow;
    const grain = this.grainTile;
    const gs = this.grainScale;
    const gside = this.grainSide;
    const fine = this.grainFine;
    const depth = this.grainDepth;
    const thin = this.grainThin;
    const rise = this.grainRise;
    const hold = this.grainHold;
    // A pen control on opacity: this dab can only take a pixel so far, however many like it overlap. A heavier dab later lifts it.
    const dabCap = d.cap ?? 1;
    const hardEdge = sm.hardEdge === true && dual === null;
    const gox = this.gOx;
    // Procreate's grain placing: the level of the picture to read and where this dab starts in it.
    const pl = this.place;
    const pmip = pl ? this.placeMips![this.pLevel] : null;
    const pside = pl ? this.placeSide >> this.pLevel : 0;
    const pmask = pside - 1;
    const pstride = pl ? this.placeStride >> this.pLevel : 0;
    const pk = this.pk;
    const pox = this.pOx / 2 ** this.pLevel;
    const poy = this.pOy / 2 ** this.pLevel;
    const pcrisp = pl?.crisp ?? true;
    const pc = this.pCos;
    const ps = this.pSin;
    const goy = this.gOy;
    const dox = this.dualOx;
    const doy = this.dualOy;
    const mask = this.maskTiles;
    for (let y = y0; y <= y1; y++) {
      const dy = y + 0.5 - d.y;
      let x0 = Math.floor(d.x - reach);
      let x1 = Math.ceil(d.x + reach);
      if (circle) {
        const c = Math.sqrt(Math.max(0, r2 - dy * dy));
        x0 = Math.max(x0, Math.floor(d.x - c));
        x1 = Math.min(x1, Math.ceil(d.x + c));
      }
      const row = plain ? (y >> SHIFT) * across : 0;
      const ty = (y & MASK) * TS;
      const inRow = plain && y >= 0 && y < h;
      for (let x = x0; x <= x1; x++) {
        // A pixel that already holds all the paint it can is skipped before its coverage is even worked out.
        if (inRow && x >= 0 && x < w) {
          const t = tiles[row + (x >> SHIFT)];
          if (t !== undefined && t[ty + (x & MASK)] >= cap) continue;
        }
        if (dual !== null && dual[(((y + doy) & (TILE - 1)) * TILE) + ((x + dox) & (TILE - 1))] === 0) continue;
        const c = sm.cov(x + 0.5 - d.x, dy);
        if (c <= 0) continue;
        let add = c * d.flow;
        if (each !== null) {
          const m = each.sm.cov(x + 0.5 - d.x - each.ox, dy - each.oy);
          if (m <= 0) continue;
          add *= m;
        }
        let ceiling = dabCap;
        if (grain !== null) {
          let height: number;
          let fineAdd = -1;
          if (pmip !== null) {
            const ax = x + 0.5 - d.x;
            const fx = (ax * pc + dy * ps) * pk + pox;
            const fy = (dy * pc - ax * ps) * pk + poy;
            if (pcrisp) {
              height = pmip[(Math.floor(fy) & pmask) * pstride + (Math.floor(fx) & pmask)] / 255;
            } else {
              const gx = fx - 0.5;
              const gy = fy - 0.5;
              const ix = Math.floor(gx);
              const iy = Math.floor(gy);
              const tx = gx - ix;
              const ty = gy - iy;
              const x0 = ix & pmask;
              const x1 = (ix + 1) & pmask;
              const r0 = (iy & pmask) * pstride;
              const r1 = ((iy + 1) & pmask) * pstride;
              height = ((pmip[r0 + x0] * (1 - tx) + pmip[r0 + x1] * tx) * (1 - ty) + (pmip[r1 + x0] * (1 - tx) + pmip[r1 + x1] * tx) * ty) / 255;
            }
          } else if (gside === 0) {
            const sx = gs > 1 ? Math.floor(x / gs) : x;
            const sy = gs > 1 ? Math.floor(y / gs) : y;
            height = grain[(((sy + goy) & (TILE - 1)) * TILE) + ((sx + gox) & (TILE - 1))] / 255;
          } else {
            // A smooth paper, already scaled: a square `gside` across, any size, so it wraps with a remainder.
            let sx = ((fine ? 2 * x : x) + gox) % gside;
            if (sx < 0) sx += gside;
            let sy = ((fine ? 2 * y : y) + goy) % gside;
            if (sy < 0) sy += gside;
            height = grain[sy * gside + sx] / 255;
            if (fine) {
              // The other three of the 2 by 2 patch, each cut on its own, then averaged.
              const sx1 = sx + 1 === gside ? 0 : sx + 1;
              const sy1 = sy + 1 === gside ? 0 : sy + 1;
              const h1 = grain[sy * gside + sx1] / 255;
              const h2 = grain[sy1 * gside + sx] / 255;
              const h3 = grain[sy1 * gside + sx1] / 255;
              fineAdd = (grainCut(add, height, depth) + grainCut(add, h1, depth) + grainCut(add, h2, depth) + grainCut(add, h3, depth)) / 4;
              height = (height + h1 + h2 + h3) / 4;
            }
          }
          if (rise !== null) {
            // A blend by number works on the tip's own shape (`c`) before the dab's flow takes its share.
            add = typeof rise === 'number' ? riseCut(c, height, depth, rise) * d.flow : riseCut(add, height, depth, rise);
            if (add <= 0) continue;
          } else if (thin) {
            // A paper that thins: every dab leaves a share of its paint wherever it lands, so a light touch is an
            // even grey with the paper showing through, not specks on the peaks. One that stays put still says how
            // dark each pixel may get in the stroke.
            add *= 1 - depth * (1 - height);
            if (add <= 0) continue;
            if (!this.grainMoving) ceiling = dabCap * (1 - hold * (1 - height));
          } else {
            add = fineAdd >= 0 ? fineAdd : grainCut(add, height, depth);
            if (add <= 0) continue;
            if (!this.grainMoving) ceiling = dabCap * (1 - hold * (1 - height));
          }
        }
        let second = -1;
        if (mask !== null) {
          const m = this.maskAt(x, y);
          if (this.dualBlend === 1) {
            // The second brush's stroke is a mask on the whole stroke: the pixel can only get as much paint as the mask lets through.
            if (m <= 0) continue;
            ceiling *= m;
          } else second = m;
        }
        this.touch(x, y, add, cell, ceiling, hardEdge && c < 1 && grain === null, second);
      }
    }
  }

  /** How much of the second brush's stroke is on a pixel so far, 0 to 1. */
  private maskAt(x: number, y: number): number {
    if (this.wrapEdges) {
      x = wrap(x, this.w);
      y = wrap(y, this.h);
    } else if (x < 0 || y < 0 || x >= this.w || y >= this.h) return 0;
    const t = this.maskTiles![(y >> SHIFT) * this.across + (x >> SHIFT)];
    return t ? t[(y & MASK) * TS + (x & MASK)] : 0;
  }

  /** One dab of the second brush: adds what its tip covers to the mask (two dabs over a pixel make it more covered, never less). */
  private stampMask(d: Dab, sm: Sampler): void {
    const reach = sm.reach + 1;
    const y0 = Math.floor(d.y - reach);
    const y1 = Math.ceil(d.y + reach);
    const circle = this.laidBrush!.tip === 'round' && this.laidBrush!.roundness === 1;
    const r2 = reach * reach;
    const tiles = this.maskTiles!;
    for (let y = y0; y <= y1; y++) {
      const dy = y + 0.5 - d.y;
      let x0 = Math.floor(d.x - reach);
      let x1 = Math.ceil(d.x + reach);
      if (circle) {
        const c = Math.sqrt(Math.max(0, r2 - dy * dy));
        x0 = Math.max(x0, Math.floor(d.x - c));
        x1 = Math.min(x1, Math.ceil(d.x + c));
      }
      let py = y;
      if (this.wrapEdges) py = wrap(y, this.h);
      else if (y < 0 || y >= this.h) continue;
      if (!this.wrapEdges) {
        x0 = Math.max(x0, 0);
        x1 = Math.min(x1, this.w - 1);
      }
      for (let x = x0; x <= x1; x++) {
        const c = sm.cov(x + 0.5 - d.x, dy);
        if (c <= 0) continue;
        const px = this.wrapEdges ? wrap(x, this.w) : x;
        const ti = (py >> SHIFT) * this.across + (px >> SHIFT);
        let t = tiles[ti];
        if (!t) t = tiles[ti] = new Float32Array(TS * TS);
        const i = (py & MASK) * TS + (px & MASK);
        const have = t[i];
        if (have < 1) t[i] = have + c * (1 - have);
      }
    }
  }

  /** Lays the second brush's dabs into the mask (mirrored like the first brush's). */
  private layMask(dabs: Dab[]): void {
    const b = this.laidBrush!;
    const m = this.p.mirror;
    for (const d of dabs) {
      const sm = samplerFor(b, d.size, d.angle, this.crisp);
      if (!m || m.mode === 'off') this.stampMask(d, sm);
      else mirrorDabs(m.mode, m.ax2, m.ay2, d).forEach((e, i) => this.stampMask(e, i === 0 ? sm : samplerFor(b, e.size, e.angle, this.crisp)));
    }
  }

  /** The colour this dab paints with: the one picked, mixed toward the back colour, shifted in hue, saturation and lightness, and carrying what it picked up when wet. */
  private colourFor(d: Dab): void {
    this.dabNo++;
    const pc = this.p.color;
    const cur = this.cur;
    cur[0] = pc[0];
    cur[1] = pc[1];
    cur[2] = pc[2];
    const wet = this.p.brush.wet;
    if (wet > 0) {
      // Colour from under the middle of the dab joins the load, and the dab paints with a share of the load.
      const x = Math.floor(d.x);
      const y = Math.floor(d.y);
      if (x >= 0 && y >= 0 && x < this.w && y < this.h) {
        // Paint this stroke laid a while ago counts as paint under the brush (a loop smears its own earlier line); its wake does not.
        const m = this.mixTiles?.[(y >> SHIFT) * this.across + (x >> SHIFT)];
        const stamp = m ? m[((y & MASK) * TS + (x & MASK)) * 4 + 3] : 0;
        if (stamp > 0 && this.dabNo - stamp >= this.wake && this.surface.now) this.surface.now(x, y, this.under);
        else this.surface.read(x, y, this.under);
        pickUp(this.load, this.under);
      }
      mixRgb(pc, this.load, wet, cur);
    }
    if (d.mix) mixRgb(cur, this.p.back ?? pc, d.mix, cur);
    if (d.hue || d.sat || d.light) shiftColour(cur[0], cur[1], cur[2], d.hue ?? 0, d.sat ?? 0, d.light ?? 0, cur);
  }

  /** Notes a dab for the end taper, and starts a new run of the line when this one has gone far enough. */
  private note(d: Dab): void {
    const at = d.at ?? 0;
    const runs = this.runs;
    if (runs.length === 0 || at >= runs[runs.length - 1].start + this.runLen) {
      runs.push({ start: at, saved: new Map() });
      this.runNo++;
      // A run is let go once the next one starts before the tail could: the tail can never reach back into it.
      while (runs.length > 1 && runs[1].start <= at - this.tailLen) runs.shift();
      const from = runs[0].start;
      if (this.tailDabs.length > 0 && (this.tailDabs[0].at ?? 0) < from) this.tailDabs = this.tailDabs.filter((x) => (x.at ?? 0) >= from);
    }
    this.tailDabs.push(d);
  }

  /** The pen has lifted: takes back the last stretch of the line and draws it again thinning to its end. */
  private taperEnd(): void {
    const tp = this.p.brush.taper;
    const dabs = this.tailDabs;
    const runs = this.runs;
    this.tailOn = false;
    if (!tp || dabs.length === 0 || runs.length === 0) return;
    const total = dabs[dabs.length - 1].at ?? 0;
    // A line shorter than its two tapers shares itself between them, so a quick flick is still a line and not a dot. A stacked
    // taper (Procreate's) thins the whole last stretch instead, on top of the start taper: its pictures of the Base color and
    // Coloring brushes (a line 800 pixels long, two tapers of 530) are 57% of full width at the widest, the two ramps multiplied.
    const startLen = tp.start * this.p.brush.size;
    const len = Math.min(this.tailLen, startLen > 0 && !tp.stack ? (total * this.tailLen) / (this.tailLen + startLen) : total);
    if (len <= 0) return;
    const from = total - len;
    let k = 0;
    while (k + 1 < runs.length && runs[k + 1].start <= from) k++;
    // Back to how the paint stood before run k: the newest runs first, so the oldest keeping of each block wins.
    const was = new Map<number, Float32Array>();
    for (let j = runs.length - 1; j >= k; j--)
      for (const [ti, kept] of runs[j].saved) {
        const now = this.tiles[ti];
        if (now && !was.has(ti)) was.set(ti, now);
        this.tiles[ti] = kept ? kept.slice() : new Float32Array(this.tileLen);
      }
    const grit = gritty(this.p.brush);
    const gp = this.p.brush.grain?.moving ? MOVING_FADE_POWER : 1;
    const again: Dab[] = [];
    for (const d of dabs) {
      const at = d.at ?? 0;
      if (at < runs[k].start) continue;
      if (at <= from) again.push(d);
      else {
        const f = taperAt(tp, total - at, len);
        again.push(grit ? { ...d, size: Math.max(0.5, d.size * f.size), flow: d.flow * (gp === 1 ? f.cap : Math.pow(f.cap, gp)) } : { ...d, size: Math.max(0.5, d.size * f.size), cap: (d.cap ?? 1) * f.cap });
      }
    }
    this.lay(again);
    // Any pixel left with less paint than it had is put back to what that paint makes of it.
    const b = this.base;
    const o = this.out;
    const pc = this.p.color;
    const c = this.col;
    for (const [ti, old] of was) {
      const now = this.tiles[ti];
      if (!now) continue;
      const tx = (ti % this.across) << SHIFT;
      const ty = Math.floor(ti / this.across) << SHIFT;
      for (let i = 0; i < TS * TS; i++) {
        const s = now[i];
        if (s >= old[i] || ((s * 255 + 0.5) | 0) === ((old[i] * 255 + 0.5) | 0)) continue;
        const x = tx + (i & MASK);
        const y = ty + (i >> SHIFT);
        if (x >= this.w || y >= this.h) continue;
        this.surface.read(x, y, b);
        // The colour the stroke ended on (the one picked, unless a pen control was moving it).
        c[0] = this.cur[0];
        c[1] = this.cur[1];
        c[2] = this.cur[2];
        c[3] = pc[3];
        if (this.blend !== 'normal') blendPaint(this.blend, b, c, s, o);
        else paintOver(b, 0, c, s, o);
        this.p.snap?.(o);
        this.surface.write(x, y, o[0], o[1], o[2], o[3]);
      }
    }
    this.tailDabs = [];
    this.runs = [];
  }

  /** Works out how the grain picture lies under this dab (Procreate's moving grain): its size, and where it starts. */
  private placeFor(d: Dab): void {
    const pl = this.place!;
    const mips = this.placeMips!;
    const tilePx = placeTilePx(pl, d.size / 2);
    // Picture pixels (the picture repeats every `placeSide` of them) in a page pixel.
    const k = this.placeSide / tilePx;
    const maxLevel = Math.min(mips.length - 1, Math.round(Math.log2(this.placeSide)));
    const level = pl.crisp ? 0 : Math.min(maxLevel, Math.max(0, Math.round(Math.log2(Math.max(k, 1e-9)))));
    const unit = this.placeSide / tilePx; // picture pixels per page pixel
    const prev = this.pPrev;
    if (!prev) {
      if (pl.jitter) {
        this.pOx = this.look() * this.placeSide;
        this.pOy = this.look() * this.placeSide;
      } else {
        this.pOx = d.x * unit * pl.drift;
        this.pOy = d.y * unit * pl.drift;
      }
    } else {
      this.pOx += (d.x - prev.x) * unit * pl.drift;
      this.pOy += (d.y - prev.y) * unit * pl.drift;
    }
    this.pPrev = { x: d.x, y: d.y };
    // Procreate turns the picture by its Rotation times the dab's angle, which counts a quarter turn of its own on top of the tip's turn. The picture
    // moves with the dab by the plain distance it travelled (not turned with it), so a turned picture that rolls smears into streaks.
    const turn = -(pl.turn ?? 0) * (Math.PI / 4 + d.angle);
    this.pCos = Math.cos(turn);
    this.pSin = Math.sin(turn);
    this.pk = unit / 2 ** level;
    this.pLevel = level;
  }

  private lay(dabs: Dab[]): void {
    const { brush, mirror: m } = this.p;
    for (const d of dabs) {
      if (this.tailOn) this.note(d);
      if (this.colourFx) this.colourFor(d);
      if (this.place) this.placeFor(d);
      else if (this.grainMoving) {
        const span = this.grainSide || TILE;
        this.gOx = (this.look() * span) | 0;
        this.gOy = (this.look() * span) | 0;
      }
      const sm = samplerFor(brush, d.size, d.angle, this.crisp);
      const e = this.each;
      if (e) {
        // The second brush's tip lands somewhere new for each dab, turned any way, and speckles only that dab.
        const px = Math.min(LAID_MAX_PIXELS, Math.max(0.5, d.size * e.share));
        // It lands anywhere that still keeps the dab inside it (`scatter` is how much of that margin it may use).
        const margin = Math.max(0, (px - d.size) / 2);
        const a = this.eachRng() * Math.PI * 2;
        const r = Math.min(e.scatter, 1) * margin * Math.sqrt(this.eachRng());
        const turn = (this.eachRng() * 2 - 1) * Math.PI * e.turn;
        this.eachNow = { sm: samplerFor(e.brush, px, turn, false), ox: Math.cos(a) * r, oy: Math.sin(a) * r };
      }
      // An aliased brush puts its middle on the pixel grid, so its shape is the same wherever it lands. Snap first and
      // mirror after, so the images are snapped too (the mirror lines sit on whole or half pixels).
      const at = brush.aliased ? { ...d, x: snapAxis(d.x, sm.acrossX), y: snapAxis(d.y, sm.acrossY) } : d;
      if (!m || m.mode === 'off') this.stampAt(at, sm);
      else mirrorDabs(m.mode, m.ax2, m.ay2, at).forEach((e, i) => this.stampAt(e, i === 0 ? sm : samplerFor(brush, e.size, e.angle, this.crisp)));
    }
  }

  /** Moves the brush to `to` (art pixels, fractions allowed), laying dabs on the way. `size` is how wide it is now; `flow` is the paint per dab, 0 to 1; `sense` is what the pen and hand are doing, for the brush's dynamics. */
  moveTo(to: Pt, size: number, flow: number, sense?: Sense): void {
    if (this.laidPath) this.layMask(this.laidPath.to(to, Math.min(LAID_MAX_PIXELS, Math.max(0.5, size * this.laidShare)), 1));
    this.lay(this.path.to(to, size, flow, sense));
  }

  /** The stroke is over. A click with no movement still lays its dab. */
  finish(): void {
    if (this.laidPath) this.layMask(this.laidPath.end());
    this.lay(this.path.end());
    if (this.tailOn) this.taperEnd();
  }
}

/** A stroke on a pixel session, ready to use: the layer's palette lock and mirror drawing are picked up from it. */
export function sessionStroke(session: PixelSession, doc: Doc, layer: PixelLayer, p: Omit<DabParams, 'snap' | 'mirror'>): DabStroke {
  const m = session.mirror;
  return new DabStroke(sessionSurface(session), { ...p, snap: palettePicker(doc, layer), mirror: { mode: m.mode, ax2: m.ax2, ay2: m.ay2 } });
}
