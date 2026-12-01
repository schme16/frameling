/**
 * The emitters behind native/goldens/particles and the particle pictures in native/goldens/render: every look, every preset, a
 * turned and stretched emitter, a symbol for a particle, and the odd corners (see-through colours, a cap, a stop time, nothing at all).
 * Used by particles.gen.test.ts (the numbers) and renderCases.ts (the pictures, and through them the export goldens).
 */
import { newDoc, uid } from '../../src/core/doc';
import type { Doc, Layer, ParticlesShape, SymbolDef } from '../../src/core/format';
import { newParticles, PARTICLE_PRESETS } from '../../src/particles/model';
import { addVectorLayer, ellipsePath, emptyOf, hold, rectPath, vectorDrawing } from '../../src/templates/build';

export interface ParticleDocCase {
  name: string;
  doc: string;
  frame: number;
  note: string;
}

const W = 320;
const H = 200;
const DARK = '#262536';
const LIGHT = '#f4f1ea';

function mk(name: string, shapes: ParticlesShape[], bg: string, length = 24, symbols?: Record<string, SymbolDef>): Doc {
  const d = emptyOf(newDoc({ name, width: W, height: H, fps: 12, length, background: bg }));
  if (symbols) d.symbols = symbols;
  const l = addVectorLayer(d, 'particles');
  hold(l, vectorDrawing(d, shapes as never).id, 0, length);
  return d;
}

const stage = { width: W, height: H };

/** A preset emitter with the settings changed. */
function emitter(preset: string, at: { x: number; y: number }, patch: Partial<ParticlesShape> = {}, seed = 7): ParticlesShape {
  return { ...newParticles(uid('pt'), preset, at, stage, seed), ...patch } as ParticlesShape;
}

/** A small burst of one look, so each look can be seen on its own. */
function burst(sprite: ParticlesShape['sprite'], at: { x: number; y: number }, patch: Partial<ParticlesShape> = {}, seed = 3): ParticlesShape {
  return emitter('sparkle', at, { sprite, rate: 0, burst: 14, life: 2, variance: 0.4, speed: 50, spread: 180, drag: 1, gravity: 0, sizeStart: 16, sizeEnd: 12, opacityStart: 1, opacityEnd: 1, spin: 120, colorStart: '#ffd166', colorEnd: '#ef476f', ...patch }, seed);
}

/** A two-frame symbol: a blue ball, then a red square. */
function ballSymbol(d: Doc): SymbolDef {
  const a = vectorDrawing(d, [{ id: uid('s'), type: 'path', paths: [ellipsePath(0, 0, 12, 12)], fill: '#3e63dd', stroke: null, opacity: 1 }]);
  const b = vectorDrawing(d, [{ id: uid('s'), type: 'path', paths: [rectPath(-10, -10, 20, 20)], fill: '#e5484d', stroke: null, opacity: 1 }]);
  const layer: Layer = { id: uid('l'), name: 'ball', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [] };
  hold(layer, a.id, 0, 1);
  hold(layer, b.id, 1, 1);
  return { id: 'ball', name: 'Ball', layers: [layer], length: 2, origin: { x: 0, y: 0 } };
}

export interface ParticleSet {
  docs: Record<string, Doc>;
  cases: ParticleDocCase[];
  /** Every emitter, by document, for the numbers. */
  shapes: { doc: string; shape: ParticlesShape }[];
}

export function particleDocs(): ParticleSet {
  const docs: Record<string, Doc> = {};
  const cases: ParticleDocCase[] = [];
  const shapes: ParticleSet['shapes'] = [];
  const add = (name: string, doc: Doc, frames: number[], note: string) => {
    docs[name] = doc;
    for (const d of Object.values(doc.drawings)) if (d.kind === 'vector') for (const s of d.shapes) if (s.type === 'particles') shapes.push({ doc: name, shape: s });
    for (const f of frames) cases.push({ name: `${name}-f${f}`, doc: name, frame: f, note });
  };

  // Every look, a small burst each, on a dark page; one of them in a see-through colour pair.
  add(
    'particles-looks',
    mk(
      'particles-looks',
      [
        burst('dot', { x: 50, y: 50 }),
        burst('soft', { x: 130, y: 50 }, { sizeStart: 34, sizeEnd: 34, opacityStart: 0.8, colorStart: '#9fc7ff', colorEnd: '#9fc7ff' }),
        burst('square', { x: 210, y: 50 }),
        burst('star', { x: 290, y: 50 }),
        burst('spark', { x: 50, y: 150 }),
        burst('streak', { x: 130, y: 150 }, { sizeStart: 3, sizeEnd: 3, speed: 90, gravity: 60 }),
        burst('confetti', { x: 210, y: 150 }, { colorBy: 'random', colorStart: '#ff5d8f', colorEnd: '#3ec7ff', gravity: 80, spin: 400 }),
        burst('flake', { x: 290, y: 150 }, { colorStart: '#ffffff', colorEnd: '#eaf4ff', sizeStart: 18, sizeEnd: 18, wobble: 6 }),
      ],
      DARK,
    ),
    [4, 10, 18],
    'Every look a particle can have, as a burst of fourteen: dot, soft puff, square, star, twinkle, streak, paper bit and snowflake.',
  );

  // The ready-made effects, each on its own page.
  const spots: Record<string, { x: number; y: number }> = { sparkle: { x: 160, y: 100 }, smoke: { x: 160, y: 170 }, rain: { x: 160, y: -20 }, snow: { x: 160, y: -20 }, confetti: { x: 160, y: 170 }, dust: { x: 160, y: 100 } };
  const frames: Record<string, number[]> = { sparkle: [2, 8], smoke: [0, 12], rain: [0, 6], snow: [0, 12], confetti: [3, 12], dust: [0, 12] };
  for (const p of PARTICLE_PRESETS) {
    const dark = p.id !== 'dust' && p.id !== 'smoke';
    add(`particles-${p.id}`, mk(`particles-${p.id}`, [emitter(p.id, spots[p.id], {}, p.id.length * 11)], dark ? DARK : LIGHT), frames[p.id], `The ${p.label.toLowerCase()} preset, as it comes.`);
  }

  // An emitter that is turned, squashed and skewed, with a box to start from, a cap, a stop time and a see-through colour.
  add(
    'particles-transform',
    mk(
      'particles-transform',
      [
        emitter('dust', { x: 160, y: 100 }, { transform: { x: 160, y: 100, scaleX: 1.5, scaleY: 0.7, rotation: 30, skew: 10 }, width: 200, height: 120, rate: 40, life: 1.2, speed: 60, direction: -45, sprite: 'square', sizeStart: 10, sizeEnd: 4, colorStart: '#ff5d8f80', colorEnd: '#3ec7ffcc', max: 20, emitFor: 0.5, prewarm: false, opacity: 0.8, opacityStart: 1, opacityEnd: 0.6 }, 5),
      ],
      DARK,
    ),
    [3, 9, 20],
    'A box emitter turned 30 degrees, squashed and skewed, with a cap of 20 particles, a stop after half a second and see-through colours.',
  );

  // A symbol for a particle: the symbol plays from each particle's birth.
  {
    const d = emptyOf(newDoc({ name: 'particles-symbol', width: W, height: H, fps: 12, length: 24, background: LIGHT }));
    d.symbols = { ball: ballSymbol(d) };
    const l = addVectorLayer(d, 'particles');
    const e = emitter('sparkle', { x: 160, y: 100 }, { sprite: 'symbol', symbolId: 'ball', rate: 0, burst: 10, life: 2, speed: 70, drag: 0.5, sizeStart: 20, sizeEnd: 20, spin: 90, opacityStart: 0.9, opacityEnd: 0.5 }, 9);
    hold(l, vectorDrawing(d, [e] as never).id, 0, 24);
    add('particles-symbol', d, [3, 9], 'A little animated symbol (a ball that turns into a square) standing in for each particle.');
  }

  // Nothing at all, and a lonely stream, so the empty and thin cases hold too.
  add(
    'particles-quiet',
    mk(
      'particles-quiet',
      [emitter('sparkle', { x: 80, y: 100 }, { opacity: 0 }), emitter('smoke', { x: 240, y: 170 }, { rate: 2, life: 1, prewarm: undefined, sizeStart: 14, sizeEnd: 30, opacityStart: 0.9 }, 2)],
      LIGHT,
    ),
    [3, 9],
    'An emitter at no opacity (draws nothing) beside a thin trickle of smoke.',
  );

  // The showcase for the side by side clips: smoke, sparkles, rain, snow, confetti and dust at once on one wide page (frame 14 here).
  {
    const d = emptyOf(newDoc({ name: 'particles-showcase', width: 384, height: 216, fps: 12, length: 36, background: '#1c2333' }));
    const wide = { width: 384, height: 216 };
    const mkp = (preset: string, at: { x: number; y: number }, patch: Partial<ParticlesShape>, seed: number) => ({ ...newParticles(uid('pt'), preset, at, wide, seed), ...patch }) as ParticlesShape;
    const l = addVectorLayer(d, 'particles');
    const shapesHere = [
      mkp('dust', { x: 192, y: 108 }, { rate: 9, sizeStart: 2, sizeEnd: 2 }, 3),
      mkp('rain', { x: 66, y: -12 }, { width: 138, rate: 60, speed: 500, sizeStart: 1.5, sizeEnd: 1.5 }, 4),
      mkp('snow', { x: 318, y: -12 }, { width: 138, rate: 14, life: 6, speed: 40, sizeStart: 6, sizeEnd: 6 }, 5),
      mkp('smoke', { x: 240, y: 207 }, { colorStart: '#aab4d0', colorEnd: '#e4e9f5', speed: 40, sizeStart: 14, sizeEnd: 54 }, 6),
      mkp('sparkle', { x: 192, y: 90 }, { rate: 16, burst: 0, life: 1.1, speed: 160, sizeStart: 10 }, 7),
      mkp('confetti', { x: 150, y: 207 }, { rate: 14, burst: 0, life: 2.2, speed: 300, gravity: 260, sizeStart: 8, sizeEnd: 8 }, 8),
    ];
    hold(l, vectorDrawing(d, shapesHere as never).id, 0, 36);
    add('particles-showcase', d, [14], 'All six effects at once on one wide page: dust, rain, snow, smoke, sparkles and confetti.');
  }

  return { docs, cases, shapes };
}

/** Emitters that need no page: the odd corners of the maths, for the numbers only. */
export function loneEmitters(): { name: string; shape: ParticlesShape }[] {
  const at = { x: 100, y: 100 };
  const base = (patch: Partial<ParticlesShape>, seed = 1) => ({ ...newParticles('lone', 'sparkle', at, stage, seed), ...patch }) as ParticlesShape;
  return [
    { name: 'no-drag-no-spread', shape: base({ drag: 0, spread: 0, burst: 5, rate: 5, gravity: 100, wind: -30 }) },
    { name: 'line-prewarm-cap', shape: base({ emitter: 'line', width: 300, rate: 400, burst: 0, life: 3, prewarm: true, max: 50 }, 4) },
    { name: 'area-wobble', shape: base({ emitter: 'area', width: 120, height: 80, rate: 12, burst: 3, life: 2, wobble: 9 }, 8) },
    { name: 'stop-after', shape: base({ rate: 30, burst: 4, emitFor: 1.25, life: 1 }, 12) },
    { name: 'negative-seed', shape: base({ seed: -123456, burst: 10, rate: 10 }) },
    { name: 'big-seed', shape: base({ seed: 4294967299.5, burst: 10, rate: 10 }) },
    { name: 'variance-one', shape: base({ variance: 1, burst: 12, rate: 8 }, 6) },
    { name: 'variance-zero', shape: base({ variance: 0, burst: 12, rate: 8 }, 6) },
    { name: 'turned-and-flipped', shape: base({ transform: { x: 50, y: 60, scaleX: -2, scaleY: 1.5, rotation: -75, skew: -20 }, burst: 10, rate: 10, direction: 30, spread: 90 }, 3) },
    { name: 'confetti-flips', shape: { ...newParticles('lone', 'confetti', at, stage, 21) } as ParticlesShape },
    { name: 'tiny-life', shape: base({ life: 0.02, variance: 0.9, rate: 500, burst: 3 }) },
    { name: 'zero-rate-zero-burst', shape: base({ rate: 0, burst: 0 }) },
    { name: 'sprite-star-cap-1', shape: base({ sprite: 'star', max: 1, burst: 6, rate: 6 }) },
    { name: 'opacity-fades', shape: base({ opacityStart: 0.2, opacityEnd: 0.9, sizeStart: 2, sizeEnd: 40, burst: 8, rate: 8 }, 31) },
  ];
}
