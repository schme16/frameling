// Tips to stand in for the built in shapes of Procreate's that a .brush only names (`Brush-Preset-Blotch.jpg`,
// `Brush-Pocket-Brick.png`). Each is drawn here from a fixed recipe and matched by eye against Procreate's own picture
// of a stroke made with it, never copied from it. A tip is a square or a brick of paint, 0 to 255, which the importer
// then treats exactly as it treats a tip picture that came inside a file. Pure, no DOM.

export interface StandInTip {
  w: number;
  h: number;
  /** How much paint the tip lays at pixel (x, y), 0 to 255. */
  paint: (x: number, y: number) => number;
  what: string;
  /** Sample the tip as it is, without smoothing it down: a tip of fine specks keeps them as crisp pixels, the way Procreate lays it. */
  sharp?: boolean;
  /** True: the tip has bristle streaks that lie along the stroke, so the random turn Procreate's file asks for is left off (turned at random each dab they would fill in as mush). */
  streaks?: boolean;
  /** How much bigger than measured the brush is drawn, for a tip whose sparse fringe shows less than its outline (1 when left out). */
  grow?: number;
}

/** A number from two whole numbers and a seed, the same every time, 0 to 1. */
function hash(a: number, b: number, seed: number): number {
  let h = (Math.imul(a | 0, 374761393) + Math.imul(b | 0, 668265263) + Math.imul(seed | 0, 2147483647)) | 0;
  h = Math.imul(h ^ (h >>> 13), 1274126177);
  return ((h ^ (h >>> 16)) >>> 0) / 4294967296;
}
const ease = (t: number): number => t * t * (3 - 2 * t);

/** Smooth noise with a grid `s` pixels apart (no wrapping: a tip is drawn once, not repeated). */
function noise(x: number, y: number, s: number, seed: number): number {
  const gx = x / s;
  const gy = y / s;
  const ix = Math.floor(gx);
  const iy = Math.floor(gy);
  const fx = ease(gx - ix);
  const fy = ease(gy - iy);
  const a = hash(ix, iy, seed);
  const b = hash(ix + 1, iy, seed);
  const c = hash(ix, iy + 1, seed);
  const d = hash(ix + 1, iy + 1, seed);
  return a + (b - a) * fx + (c - a) * fy + (a - b - c + d) * fx * fy;
}

/** Ragged: speck sized and blotch sized bumps together, 0 to 1, with 0.5 the middle. */
const ragged = (x: number, y: number, seed: number): number => noise(x, y, 2, seed) * 0.45 + noise(x, y, 5, seed + 1) * 0.35 + noise(x, y, 11, seed + 2) * 0.2;

/** Dust: a finer ragged, for the edge of a tip that is meant to look rubbed rather than blotted. */
const dust = (x: number, y: number, seed: number): number => noise(x, y, 1.5, seed) * 0.45 + noise(x, y, 3, seed + 1) * 0.35 + noise(x, y, 7, seed + 2) * 0.2;

/** A coarser dust, for a tip that is drawn small: a pen of 40 pixels is this stamp shrunk threefold, so finer specks vanish. */
const grist = (x: number, y: number, seed: number): number => noise(x, y, 2.5, seed) * 0.4 + noise(x, y, 5, seed + 1) * 0.35 + noise(x, y, 10, seed + 2) * 0.25;

const clamp01 = (v: number): number => Math.min(1, Math.max(0, v));

const smooth = (t: number): number => t * t * (3 - 2 * t);

/**
 * The paint at a spot `d` of the way out to the rim (0 middle, 1 rim): solid in the middle, fading over the last `ramp`
 * of the way, with `grit` (0 to 1, middle 0.5) shoving the fade in and out by up to `rough` of it, so the edge is ragged
 * rather than a clean ring.
 */
const edge = (d: number, ramp: number, grit: number, rough: number): number => smooth(clamp01((1 - d) / ramp + (grit - 0.5) * rough));

const SIDE = 128;

/**
 * A blotch: a round dab whose edge wanders in and out and frays into specks, soft rather than cut. Procreate's
 * Background brush has an edge like this, a ragged blur, and so do the pens that use the same tip.
 */
function blotch(): StandInTip {
  const half = SIDE / 2;
  return {
    w: SIDE,
    h: SIDE,
    what: 'a blotch with a ragged soft edge',
    paint: (x, y) => {
      const dx = (x + 0.5 - half) / half;
      const dy = (y + 0.5 - half) / half;
      const d = Math.hypot(dx, dy);
      const t = Math.atan2(dy, dx);
      const rim = 0.94 + 0.04 * Math.sin(3 * t + 0.6) + 0.03 * Math.sin(5 * t + 2.1) + 0.02 * Math.sin(9 * t + 4.0) + 0.012 * Math.sin(17 * t + 1.3);
      return Math.round(255 * edge(d / rim, 0.3, ragged(x, y, 71), 1.1));
    },
  };
}

/**
 * A brick: a blunt block with its corners well rounded and its edge fraying. It is square, not oblong: a longer tip turns
 * with the line and widens it (a first try, twice as long as it was tall, drew the 6B Pencil's stroke twice as wide as
 * Procreate's), and what the picture of the stroke shows is a blunt, rubbed edge, which is what this keeps.
 */
function brick(): StandInTip {
  const w = SIDE;
  const h = SIDE;
  return {
    w,
    h,
    what: 'a blunt block with a rough edge',
    paint: (x, y) => {
      const nx = (x + 0.5 - w / 2) / (w / 2);
      const ny = (y + 0.5 - h / 2) / (h / 2);
      // A rounded box: its corners are cut so that a tip that turns as it goes does not show them.
      const d = (Math.abs(nx) ** 2.5 + Math.abs(ny) ** 2.5) ** (1 / 2.5);
      return Math.round(255 * edge(d, 0.4, dust(x, y, 81), 1.5));
    },
  };
}

/** A round with a rough edge, nearly hard: a pen that is not quite clean, as an ink pen on rough paper. */
function roughRound(): StandInTip {
  const half = SIDE / 2;
  return {
    w: SIDE,
    h: SIDE,
    what: 'a round with a rough edge',
    paint: (x, y) => {
      const d = Math.hypot((x + 0.5 - half) / half, (y + 0.5 - half) / half);
      return Math.round(255 * edge(d, 0.16, grist(x, y, 91), 1.1));
    },
  };
}

/**
 * Ink2: a round pen with no clean edge. Procreate's picture of Ink Bleed 1 and Rough Sketch shows a solid core with a
 * fringe of pixel sized specks thinning outwards, black and grey together, and the fringe is uneven along the line. So the
 * tip is specks whose chance of being there falls from certain near the middle to none at the rim, each with its own
 * strength, and the point where they start thinning wanders with slow noise. It is sampled as it is (`sharp`), so the
 * specks stay pixels. The fringe shows less than a clean outline would, so the pen is drawn a little bigger (`grow`).
 */
function ink2(): StandInTip {
  const side = 384;
  const half = side / 2;
  const core = 0.2;
  return {
    w: side,
    h: side,
    what: 'a round with a ragged fringe of specks',
    sharp: true,
    grow: 1.12,
    paint: (x, y) => {
      const d = Math.hypot((x + 0.5 - half) / half, (y + 0.5 - half) / half);
      const wander = (noise(x, y, 14, 301) - 0.5) * 0.14 + (noise(x, y, 5, 302) - 0.5) * 0.08;
      const t = (d - (core + wander)) / (1 - core);
      if (t <= 0) return 255;
      if (t >= 1) return 0;
      if (hash(x, y, 303) >= 1 - ease(t)) return 0;
      return Math.round(255 * (0.35 + 0.65 * hash(x, y, 304)));
    },
  };
}


/**
 * Chinese ink: a round brush tip whose edge is all hair. Procreate's picture of Dry Brush Pen shows a body with a fuzzy, ragged edge
 * a little deeper than a pen's, the fringe made of short strokes rather than specks, so the rim wanders with slow noise and
 * is eaten into by a finer one.
 */
function chineseInk(): StandInTip {
  const half = SIDE / 2;
  return {
    w: SIDE,
    h: SIDE,
    what: 'a round with a fuzzy hairy edge',
    paint: (x, y) => {
      const dx = (x + 0.5 - half) / half;
      const dy = (y + 0.5 - half) / half;
      const d = Math.hypot(dx, dy);
      const t = Math.atan2(dy, dx);
      const rim = 0.9 + 0.05 * Math.sin(7 * t + 1.1) + 0.03 * Math.sin(13 * t + 0.4) + 0.02 * Math.sin(29 * t + 2.2);
      return Math.round(255 * edge(d / rim, 0.22, dust(x, y, 111), 1.9));
    },
  };
}

/** A rough blob: a solid paint dab whose edge is torn, nearly hard (Procreate's Paint Dab 2 leaves a ragged solid with few holes). */
function paintDab(): StandInTip {
  const half = SIDE / 2;
  return {
    w: SIDE,
    h: SIDE,
    what: 'a solid dab with a torn edge',
    paint: (x, y) => {
      const d = Math.hypot((x + 0.5 - half) / half, (y + 0.5 - half) / half);
      return Math.round(255 * edge(d, 0.2, ragged(x, y, 121), 3));
    },
  };
}

/**
 * A sponge: a big blot with holes in it, its edge broken up in lumps. Dirty Old Sponge (Acrylic Dab 6) lays chunky dark blotches
 * with gaps, not a smooth line, so the tip is a round whose paint is kept only where slow and medium noise run high.
 */
function sponge(): StandInTip {
  const side = 192;
  const half = side / 2;
  return {
    w: side,
    h: side,
    what: 'a sponge dab, a blot with holes',
    sharp: true,
    paint: (x, y) => {
      const d = Math.hypot((x + 0.5 - half) / half, (y + 0.5 - half) / half);
      if (d >= 1) return 0;
      const n = noise(x, y, 7, 131) * 0.5 + noise(x, y, 3, 132) * 0.3 + noise(x, y, 14, 133) * 0.2;
      // The holes grow toward the rim: the middle is nearly solid.
      const keep = n + 0.55 * (1 - d) - 0.3;
      return keep > 0.45 ? Math.round(255 * clamp01(0.7 + 0.3 * (keep - 0.45) * 4)) : 0;
    },
  };
}

/**
 * Bristles: a brush whose hairs leave streaks along the line. The tip is rows of hairs, each row its own strength (a few left
 * out altogether, so the paint shows gaps), and each hair its own length, so the ends of the line fray into streaks of
 * different lengths. Procreate's pictures of Gouache Dry Brush Flat and Messy Flat Oil show exactly that: dark streaks
 * with thin bare lines between, a ragged left and right end. `bare` is the share of rows left out, `width` how many rows a
 * hair is wide, `fray` how much the hairs' lengths differ (0 to 1).
 */
function bristles(seed: number, what: string, width: number, bare: number, fray: number, rim: number, length = 64, dry = 0.45): StandInTip {
  const side = 192;
  const half = side / 2;
  const lhalf = length / 2;
  return {
    w: length,
    h: side,
    what,
    streaks: true,
    paint: (x, y) => {
      const dy = (y + 0.5 - half) / half;
      const dx = (x + 0.5 - lhalf) / lhalf;
      // The hair this row belongs to: its strength, and whether it is one of the bare ones.
      const hair = Math.floor((y + 0.5) / width);
      const strength = 1 - dry * hash(hair, 0, seed);
      if (hash(hair, 1, seed + 5) < bare) return 0;
      // Hairs thin out toward the top and bottom of the brush, and the shortest ones fall away first.
      const reach = 1 - fray * hash(hair, 2, seed + 9) - rim * Math.abs(dy) ** 2;
      const t = Math.abs(dx) / Math.max(0.05, reach);
      if (t >= 1) return 0;
      const along = smooth(clamp01((1 - t) / 0.18));
      // A hair is not even: it thins and thickens a little along its length.
      const wob = 0.85 + 0.15 * noise(x, y, 9, seed + 13);
      return Math.round(255 * clamp01(strength * along * wob * (1 - 0.6 * Math.abs(dy) ** 6)));
    },
  };
}

/**
 * A splatter: a round of small hard blots, big and close in the middle and finer and further apart toward the rim, as Gouache-Splatter and
 * Artery Splatters stamp. Procreate's own picture of a stroke made with it is a cloud of specks a few pixels across, dense at the middle.
 */
function splatter(): StandInTip {
  const S = 256;
  const CELL = 16;
  const half = S / 2;
  return {
    w: S,
    h: S,
    what: 'a round of small blots, thick in the middle and thinning toward the rim',
    paint: (x, y) => {
      const px = x + 0.5;
      const py = y + 0.5;
      const cx = Math.floor(px / CELL);
      const cy = Math.floor(py / CELL);
      let best = 0;
      for (let j = -1; j <= 1; j++)
        for (let i = -1; i <= 1; i++) {
          const gx = cx + i;
          const gy = cy + j;
          // Where this cell's blot sits and how big it is.
          const bx = (gx + 0.15 + 0.7 * hash(gx, gy, 101)) * CELL;
          const by = (gy + 0.15 + 0.7 * hash(gx, gy, 102)) * CELL;
          const d = Math.hypot((bx - half) / half, (by - half) / half);
          // Thinner toward the rim: a blot is kept with the chance of (1 - d^2), and is smaller the further out it is.
          if (d >= 0.97 || hash(gx, gy, 103) > 0.95 - 0.5 * d * d) continue;
          const r = (1.4 + 2.6 * hash(gx, gy, 104)) * (1 - 0.4 * d);
          // Some blots are faint, as the specks in Procreate's pictures are.
          const weight = 0.6 + 0.4 * hash(gx, gy, 106);
          const dist = Math.hypot(px - bx, py - by);
          // A blot with a ragged rim, a pixel soft.
          const rim = r * (0.85 + 0.3 * noise(px, py, 2, 105));
          best = Math.max(best, clamp01(rim + 0.5 - dist) * weight);
        }
      return Math.round(255 * best);
    },
  };
}

const MADE: Record<string, StandInTip> = {};
const make = (key: string, f: () => StandInTip): StandInTip => (MADE[key] ??= f());

/** The tip drawn for a named Procreate shape (`onSoftPaper`: the brush's paper is a soft one), or null when none is drawn for it (it then comes as a plain round tip). */
export function standInTip(name: string, onSoftPaper = false): StandInTip | null {
  // The same Blotch is under a soft paper's brush and under the inking pens: soft and frayed in one, a rough clean line in the other.
  if (/blotch/i.test(name)) return onSoftPaper ? make('blotch', blotch) : make('rough', roughRound);
  if (/splatter/i.test(name)) return make('splatter', splatter);
  if (/brick/i.test(name)) return make('brick', brick);
  if (/ink-?2/i.test(name)) return make('ink2', ink2);
  // Mess: finer hairs in a rounder fan, a good many left out, so Circle Paint Brush and Gouache Wet read as a dragged tuft.
  if (/^brush-preset-mess/i.test(name)) return make('mess', () => bristles(411, 'a tuft of fine bristles', 2, 0, 0.9, 0.55, 160, 0.35));
  if (/chinese-?ink/i.test(name)) return make('chinese', chineseInk);
  if (/paint-?dab-?2/i.test(name)) return make('dab2', paintDab);
  if (/acrylic-?dab-?6/i.test(name)) return make('sponge', sponge);
  if (/flat-?marker/i.test(name)) return make('marker', () => bristles(421, 'a marker with fine streaks', 3, 0, 0.5, 0.02, 64, 0.3));
  // Oval: a hard edge, a little torn under a soft paper (Gouache Flat); the line art pens that name it are clean, so they keep the plain round.
  if (/^brush-preset-oval/i.test(name)) return onSoftPaper ? make('oval', () => roughRound()) : null;
  if (/flat-?brush-?2/i.test(name)) return make('flat2', () => bristles(401, 'a flat brush of bristles with a few bare lines', 4, 0.07, 0.9, 0.1, 140));
  return null;
}
