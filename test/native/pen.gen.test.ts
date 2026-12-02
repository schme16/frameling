// @vitest-environment jsdom
/**
 * Reference runs for the native (Rust) pen code: src/tablet/ (curve, tilt, input, buttons, tool, dynamics, stabilizer,
 * settings, touch, stream) and src/penmods/ (filter, wobble, active), plus the path a pointer event takes in
 * src/canvas/engine.ts before a tool sees it. Everything is called through today's functions and the results written
 * beside the inputs, so the Rust side (native/crates/fl-pen/tests/pen.rs) can be held to them:
 *
 *   curve.json.gz     curveAt, mapPressure, cleanCurve, cleanRange, isPlainCurve and presetOf over grids and odd values.
 *   tilt.json.gz      altitudeOf, azimuthOf and leanOf over a grid of tilts and the edges.
 *   settings.json.gz  cleanPen and stabilizerFor over good, partial and garbage saved settings, and the defaults.
 *   input.json.gz     penFields over mouse, touch and pen events (including the X11 press that says 0 pressure).
 *   buttons.json.gz   barrelBits, penPress and meaningOfPress over every button combination, the host swaps and settings.
 *   tool.json.gz      ToolGuess (the eraser end under X11) over sequences of events.
 *   dynamics.json.gz  the pressure, tilt, opacity and flow factors, and vectorDynamics' widths and opacities.
 *   stabilizer.json.gz  Stabilizer, Wobble and PenFilter (with and without a pen modifier) over made-up paths.
 *   touch.json.gz     PenTracker and the palm rejection rule over sequences.
 *   streams.json.gz   whole strokes: pointer events in, what the tool is told out (the engine's pen path).
 *
 * The event streams are synthetic (written to match what the notes in src/tablet/*.ts say Chromium sends on X11,
 * Windows and macOS, and what a hand does), not recordings from a real pen.
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/pen):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/pen.gen.test.ts
 */
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, expect, it } from 'vitest';
import { barrelBits, meaningOfPress, penPress, setPenHost } from '../../src/tablet/buttons';
import { CURVE_PRESETS, cleanCurve, cleanRange, curveAt, isPlainCurve, mapPressure, presetOf, type Curve } from '../../src/tablet/curve';
import { flowFactor, opacityFactor, pressureSize, sizeFactor, tiltSize, vectorDynamics } from '../../src/tablet/dynamics';
import { penFields } from '../../src/tablet/input';
import { DEFAULT_PEN, PEN_TOOLS, cleanPen, penStore, stabilizerFor, type PenTool } from '../../src/tablet/settings';
import { Stabilizer, type Sample } from '../../src/tablet/stabilizer';
import { liftPointer, releaseWentMissing, settlingZero, zeroPressSince } from '../../src/tablet/stream';
import { altitudeOf, azimuthOf, leanOf } from '../../src/tablet/tilt';
import { ToolGuess } from '../../src/tablet/tool';
import { PenTracker } from '../../src/tablet/touch';
import { effectiveToolPen, type PenEffect } from '../../src/penmods/active';
import { PenFilter } from '../../src/penmods/filter';
import { Wobble } from '../../src/penmods/wobble';
import type { ToolPointer } from '../../src/core/registry';

const OUT = join(__dirname, '../../native/goldens/pen');
const run = process.env.NATIVE_GOLDENS === '1';

const write = (name: string, value: unknown) => writeFileSync(join(OUT, name), gzipSync(Buffer.from(JSON.stringify(value)), { level: 9 }));

/** A small seeded random source, so the generated cases are the same every run. */
function rng(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** JSON has no undefined, no NaN, no -0: say so out loud rather than lose a value quietly. */
const clean = <T,>(v: T): T => JSON.parse(JSON.stringify(v, (_k, x) => (typeof x === 'number' && !Number.isFinite(x) ? `NONFINITE:${x}` : x)));

// ---------------------------------------------------------------------------------------------------------------------

function curveGolden() {
  const curves: Curve[] = [
    CURVE_PRESETS.soft,
    CURVE_PRESETS.normal,
    CURVE_PRESETS.firm,
    { x1: 0, y1: 0, x2: 1, y2: 1 },
    { x1: 1, y1: 0, x2: 0, y2: 1 },
    { x1: 0.9, y1: 0.9, x2: 0.1, y2: 0.1 },
    { x1: 0.02, y1: 0.98, x2: 0.98, y2: 0.02 },
  ];
  const r = rng(11);
  for (let i = 0; i < 20; i++) curves.push({ x1: r(), y1: r(), x2: r(), y2: r() });
  const ts = [-1, -0.001, 0, 1e-9, 0.001, 0.01, 0.05, 0.1, 0.25, 0.3333333333333333, 0.5, 0.6180339887, 0.75, 0.9, 0.99, 0.999, 1, 1.5];
  for (let i = 0; i < 30; i++) ts.push(r());
  const at = curves.map((c) => ({ curve: c, out: ts.map((t) => curveAt(c, t)) }));
  const shapes = [
    { min: 0, max: 1 },
    { min: 0.1, max: 0.9 },
    { min: 0.5, max: 0.55 },
    { min: 0.25, max: 0.5 },
    { min: 0, max: 0.5 },
  ];
  const mapped: unknown[] = [];
  for (const c of curves.slice(0, 12))
    for (const s of shapes) mapped.push({ shape: { curve: c, ...s }, raw: ts, out: ts.map((t) => mapPressure(t, { curve: c, ...s })) });
  const odd: unknown[] = [undefined, null, 'x', {}, { x1: 0.2 }, { x1: 2, y1: -3, x2: 0.5, y2: 0.5 }, { x1: 'a', y1: null, x2: true, y2: [] }, { x1: 0.3, y1: 0.4, x2: 0.5, y2: 0.6 }, CURVE_PRESETS.soft, { x1: 0.34, y1: 0.33, x2: 0.67, y2: 0.66 }];
  const cleaned: unknown[] = odd.map((c) => ({ in: c ?? null, fallback: null, out: cleanCurve(c as Partial<Curve> | undefined) }));
  cleaned.push({ in: { x1: 'a' }, fallback: CURVE_PRESETS.firm, out: cleanCurve({ x1: 'a' } as never, CURVE_PRESETS.firm) });
  const ranges = [
    [undefined, undefined],
    [0, 1],
    [0.7, 0.3],
    [0.5, 0.5],
    [0.6, 0.62],
    [0.45, 0.46],
    [-1, 2],
    ['a', 'b'],
    [0.49, 0.5],
    [0.5, 0.55],
    [0.2, 0.25],
    [null, 0.3],
  ].map(([lo, hi]) => ({ in: [lo ?? null, hi ?? null], out: cleanRange(lo, hi) }));
  const presets = [...curves.slice(0, 12), { x1: 0.34, y1: 0.33, x2: 0.67, y2: 0.66 }, { x1: 0.4, y1: 0.4, x2: 0.7, y2: 0.7 }, { x1: 0.15, y1: 0.55, x2: 0.4, y2: 0.96 }].map((c) => ({ curve: c, plain: isPlainCurve(c), preset: presetOf(c) }));
  return { at, mapped, cleaned, ranges, presets, presetCurves: CURVE_PRESETS };
}

function tiltGolden() {
  const tilts: number[] = [];
  for (let t = -90; t <= 90; t += 7.5) tilts.push(t);
  tilts.push(0, -89.9, 89.9, 89.95, -89.95, 1e-9, 45, -45, 30, 60);
  const cases: unknown[] = [];
  for (const x of tilts) for (const y of tilts) cases.push({ x, y, alt: altitudeOf(x, y), az: azimuthOf(x, y), lean: leanOf(x, y) });
  return { cases };
}

function settingsGolden() {
  const r = rng(5);
  const raws: unknown[] = [
    null,
    undefined,
    'string',
    42,
    [],
    {},
    { pen: {}, touch: {}, tools: {} },
    DEFAULT_PEN,
    { seen: true },
    { seen: 'yes' },
    { pen: { curve: { x1: 0.1, y1: 0.9, x2: 0.5, y2: 1 }, min: 0.2, max: 0.8, tiltAmount: 33.6, eraserEnd: false, barrel1: 'pan', barrel2: 'eraser', swapButtons: true } },
    { pen: { min: 0.9, max: 0.1, tiltAmount: 400, barrel1: 'nope', barrel2: 5, eraserEnd: 'no', swapButtons: 1 } },
    { pen: { tiltAmount: -5 } },
    { pen: { tiltAmount: 12.5 } },
    { pen: { tiltAmount: 'x' } },
    { touch: { oneFinger: 'pan', twoFingers: false, palmRejection: false } },
    { touch: { oneFinger: 'tickle', twoFingers: 'sure', palmRejection: null } },
    { tools: { brush: { size: true, opacity: true, flow: true, tilt: true, stabilizer: 80, stabMode: 'average', stabSet: true } } },
    { tools: { brush: { stabilizer: 0 } } },
    { tools: { brush: { stabilizer: 0, stabSet: true } } },
    { tools: { brush: { stabilizer: 30 } } },
    { tools: { brush: { stabilizer: 30, stabSet: false } } },
    { tools: { brush: { stabilizer: 130.4, stabSet: true } } },
    { tools: { brush: { stabilizer: -4 } } },
    { tools: { brush: { stabilizer: 'a', stabSet: true } } },
    { tools: { brush: { stabMode: 'wiggle' }, pencil: { size: 'yes', tilt: 1 }, spray: { flow: false }, nothing: { size: true } } },
    { tools: { 'soft-brush': { size: false }, smudge: { size: false }, 'pixel-brush': { flow: false } } },
  ];
  // Generated: random mixes of valid and invalid values for every field.
  const pick = <T,>(xs: T[]): T => xs[Math.floor(r() * xs.length)];
  for (let i = 0; i < 40; i++) {
    const tools: Record<string, unknown> = {};
    for (const k of PEN_TOOLS) if (r() < 0.6) tools[k] = { size: pick([true, false, 'x', undefined]), opacity: pick([true, false, 0]), flow: pick([true, false]), tilt: pick([true, false, null]), stabilizer: pick([0, 5, 12, 47.5, 100, 140, -3, 'a', undefined, 33]), stabMode: pick(['string', 'average', 'x', undefined]), stabSet: pick([true, false, undefined, 'maybe']) };
    raws.push({
      pen: { curve: pick([undefined, { x1: r(), y1: r(), x2: r(), y2: r() }, { x1: 4, y1: 'q' }]), min: pick([undefined, r(), r() * 2 - 0.5, 'a']), max: pick([undefined, r(), r() * 2 - 0.5]), tiltAmount: pick([undefined, r() * 140 - 20, 60]), eraserEnd: pick([true, false, undefined]), barrel1: pick(['eyedropper', 'pan', 'eraser', 'back', 'none', 'zzz', undefined]), barrel2: pick(['eyedropper', 'pan', 'eraser', 'back', 'none', 'zzz', undefined]), swapButtons: pick([true, false, undefined]) },
      touch: { oneFinger: pick(['draw', 'pan', 'off', 'x']), twoFingers: pick([true, false, undefined]), palmRejection: pick([true, false, undefined]) },
      tools,
      seen: pick([true, false, undefined]),
    });
  }
  const cleaned = raws.map((raw) => ({ in: raw === undefined ? null : raw, out: cleanPen(raw) }));
  const flags = [
    [undefined, undefined],
    [0, undefined],
    [0, true],
    [0, false],
    [20, undefined],
    [20, false],
    [20, true],
    [-5, true],
    [250, undefined],
    [12.6, undefined],
    ['9', true],
    ['9', undefined],
    [NaN, undefined],
    [null, true],
    [null, false],
  ].map(([s, f]) => ({ saved: Number.isNaN(s as number) ? 'NaN' : (s ?? null), flag: f ?? null, out: stabilizerFor(s, f) }));
  return { cleaned, flags, defaults: DEFAULT_PEN, penTools: PEN_TOOLS };
}

function inputGolden() {
  const pens = [cleanPen({}).pen, cleanPen({ pen: { curve: CURVE_PRESETS.soft, min: 0.1, max: 0.9 } }).pen, cleanPen({ pen: { curve: CURVE_PRESETS.firm, min: 0.05, max: 0.7 } }).pen];
  const events: unknown[] = [];
  for (const pointerType of ['pen', 'mouse', 'touch'])
    for (const type of ['pointerdown', 'pointermove', 'pointerup'])
      for (const buttons of [0, 1, 2, 32])
        for (const pressure of [0, 0.04, 0.3, 0.5, 1])
          for (const tilt of [null, [0, 0], [30, -45], [-90, 90]])
            for (const twist of [undefined, 0, 270]) {
              const e: Record<string, unknown> = { type, pointerType, pressure, buttons };
              if (tilt) {
                e.tiltX = tilt[0];
                e.tiltY = tilt[1];
              }
              if (twist !== undefined) e.twist = twist;
              events.push(e);
            }
  // The no-type event, and one with only one tilt axis.
  events.push({ pointerType: 'pen', pressure: 0, buttons: 1 }, { pointerType: 'pen', pressure: 0.6, buttons: 1, tiltX: 10 }, { pointerType: 'pen', pressure: 0.6, buttons: 1, tiltY: 10 });
  return {
    pens,
    cases: events.map((e, i) => ({ pen: i % pens.length, in: e, out: penFields(e as Parameters<typeof penFields>[0], pens[i % pens.length]) })),
  };
}

function buttonsGolden() {
  const press: unknown[] = [];
  const meaning: unknown[] = [];
  const hosts = [
    { swapBarrels: false, userSwap: false },
    { swapBarrels: true, userSwap: false },
    { swapBarrels: false, userSwap: true },
    { swapBarrels: true, userSwap: true },
  ];
  const settings = [
    { eraserEnd: true, barrel1: 'eyedropper', barrel2: 'pan' },
    { eraserEnd: false, barrel1: 'eraser', barrel2: 'back' },
    { eraserEnd: true, barrel1: 'none', barrel2: 'eyedropper' },
    { eraserEnd: true, barrel1: 'back', barrel2: 'eraser' },
    { eraserEnd: false, barrel1: 'pan', barrel2: 'none' },
  ] as const;
  const bits: number[] = [];
  for (let b = 0; b < 64; b++) bits.push(b);
  for (const host of hosts) {
    setPenHost(host);
    for (const pointerType of ['pen', 'mouse', 'touch'])
      for (const button of [-1, 0, 1, 2, 3, 5])
        for (const buttons of bits) {
          const e = { pointerType, button, buttons };
          for (const extra of [undefined, { eraser: true }, { swapBarrels: true }, { swapBarrels: false }]) press.push({ host, in: e, extra: extra ?? null, out: penPress(e, extra) });
        }
    // The meanings: fewer, since they are the same function of press.
    for (const s of settings)
      for (const button of [0, 1, 2, 5])
        for (const buttons of [0, 1, 2, 3, 4, 5, 6, 7, 32, 33])
          for (const eraser of [false, true]) {
            const e = { pointerType: 'pen', button, buttons };
            meaning.push({ host, settings: s, in: e, eraser, out: meaningOfPress(e, s, { eraser }) });
          }
  }
  setPenHost({ swapBarrels: false, userSwap: false });
  const bit = bits.flatMap((buttons) => [0, 1, 2, 5].map((button) => ({ button, buttons, out: barrelBits({ button, buttons }) })));
  return { press, meaning, bit };
}

function toolGolden() {
  const r = rng(21);
  const seqs: unknown[] = [];
  const mk = (pointerType: string, persistentDeviceId: number | undefined, button: number, buttons: number) => ({ pointerType, persistentDeviceId, button, buttons });
  const fixed = [
    [mk('pen', 2, 0, 1), mk('pen', 3, 0, 1), mk('pen', 2, 0, 1), mk('pen', 3, 0, 1)],
    [mk('pen', 3, 0, 1), mk('pen', 2, 0, 1)],
    [mk('pen', undefined, 0, 1), mk('pen', 0, 0, 1)],
    [mk('pen', 2, 0, 1), mk('pen', 3, 5, 32), mk('pen', 3, 0, 1)],
    [mk('pen', 2, 0, 0), mk('pen', 3, 0, 0), mk('pen', 3, 0, 1)],
    [mk('mouse', 4, 0, 1), mk('touch', 5, 0, 1), mk('pen', 2, 0, 1)],
    [mk('pen', 2, 0, 33), mk('pen', 4, 0, 1)],
    [mk('pen', 2, 5, 0), mk('pen', 3, 0, 1)],
  ];
  const all = [...fixed];
  for (let i = 0; i < 20; i++) {
    const n = 3 + Math.floor(r() * 8);
    all.push(Array.from({ length: n }, () => mk(r() < 0.9 ? 'pen' : 'mouse', r() < 0.15 ? undefined : 1 + Math.floor(r() * 4), r() < 0.1 ? 5 : 0, r() < 0.1 ? 32 : r() < 0.8 ? 1 : 0)));
  }
  for (const enabled of [true, false])
    for (const events of all) {
      const g = new ToolGuess(enabled);
      const steps = events.map((e) => {
        g.observe(e);
        return { eraser: g.isEraser(e), tip: g.tip, devices: [...g.devices], bitSeen: g.bitSeen };
      });
      // A reset at the end must clear it.
      g.reset();
      seqs.push({ enabled, events: clean(events), steps, afterReset: { tip: g.tip, devices: [...g.devices], bitSeen: g.bitSeen } });
    }
  return { cases: seqs };
}

function dynamicsGolden() {
  const r = rng(33);
  const setups = [
    {},
    { tools: { brush: { size: true, opacity: true, flow: true, tilt: true }, pencil: { size: true, opacity: true, tilt: true }, eraser: { size: true, tilt: true, flow: true, opacity: true }, spray: { flow: true, tilt: true }, 'soft-brush': { size: true, flow: true, tilt: true } }, pen: { tiltAmount: 100 } },
    { tools: { brush: { size: false, opacity: true, tilt: true }, pencil: { size: false, tilt: false, opacity: false } }, pen: { tiltAmount: 30 } },
    { tools: { brush: { tilt: true, size: true }, pencil: { tilt: true, size: true } }, pen: { tiltAmount: 0 } },
  ];
  const ptrs: Partial<ToolPointer>[] = [
    { pressure: 0, hasPressure: true },
    { pressure: 0.02, hasPressure: true },
    { pressure: 0.5, hasPressure: true },
    { pressure: 1, hasPressure: true },
    { pressure: 1.4, hasPressure: true },
    { pressure: 0.5, hasPressure: false },
    { pressure: 0.7, hasPressure: true, tiltX: 0, tiltY: 0 },
    { pressure: 0.7, hasPressure: true, tiltX: 40, tiltY: -20 },
    { pressure: 0.2, hasPressure: true, tiltX: -80, tiltY: 85 },
    { pressure: 0.9, hasPressure: true, tiltX: 10 },
    { pressure: 0.5, hasPressure: false, tiltX: 50, tiltY: 50 },
  ];
  for (let i = 0; i < 15; i++) ptrs.push({ pressure: r(), hasPressure: r() < 0.9, tiltX: r() < 0.8 ? r() * 180 - 90 : undefined, tiltY: r() < 0.8 ? r() * 180 - 90 : undefined });
  const full = (p: Partial<ToolPointer>): ToolPointer => ({ x: 0, y: 0, shift: false, alt: false, mod: false, button: 0, pointerType: 'pen', time: 0, pressure: 0.5, hasPressure: false, ...p });
  const cases: unknown[] = [];
  for (const s of setups) {
    penStore.set(cleanPen(s));
    const tools: PenTool[] = ['brush', 'pencil', 'eraser', 'spray', 'soft-brush', 'smudge'];
    const rows = ptrs.map((p) => ({
      ptr: clean(p),
      factors: tools.map((t) => ({ tool: t, pressureSize: pressureSize(t, full(p)), tiltSize: tiltSize(t, full(p)), size: sizeFactor(t, full(p)), opacity: opacityFactor(t, full(p)), flow: flowFactor(t, full(p)) })),
    }));
    const vectors: unknown[] = [];
    for (const id of ['brush', 'pencil'] as const)
      for (const thinning of [0, 0.2, 0.5, 0.8, -0.3])
        for (const first of [undefined, full({ tiltX: 5, tiltY: 5, hasPressure: true }), full({ hasPressure: true })]) {
          const v = vectorDynamics(id, { thinning } as never, first);
          vectors.push({ id, thinning, first: first ? { tilt: first.tiltX !== undefined } : null, outThinning: (v.brush as { thinning: number }).thinning, hasOpacity: !!v.opacity, rows: ptrs.map((p) => ({ width: v.width(full(p)), opacity: v.opacity ? v.opacity(full(p)) : null })) });
        }
    cases.push({ settings: s, rows, vectors });
  }
  return { cases };
}

/** Made-up pointer paths. Positions are in document pixels. */
function paths(): { name: string; pts: Sample[] }[] {
  const r = rng(77);
  const out: { name: string; pts: Sample[] }[] = [];
  const circle: Sample[] = [];
  for (let i = 0; i <= 80; i++) circle.push({ x: 200 + 120 * Math.cos(i / 12.7), y: 150 + 90 * Math.sin(i / 12.7), pressure: 0.2 + 0.7 * Math.abs(Math.sin(i / 20)) });
  out.push({ name: 'circle', pts: circle });
  const jitter: Sample[] = [];
  for (let i = 0; i < 120; i++) jitter.push({ x: 10 + i * 3 + (r() - 0.5) * 8, y: 100 + (r() - 0.5) * 8, pressure: r() });
  out.push({ name: 'jittery line', pts: jitter });
  const walk: Sample[] = [{ x: 50, y: 50, pressure: 0.5 }];
  for (let i = 0; i < 200; i++) {
    const l = walk[walk.length - 1];
    walk.push({ x: l.x + (r() - 0.5) * 30, y: l.y + (r() - 0.5) * 30, pressure: Math.min(1, Math.max(0, l.pressure + (r() - 0.5) * 0.2)) });
  }
  out.push({ name: 'random walk', pts: walk });
  out.push({ name: 'one point', pts: [{ x: 5, y: 6, pressure: 0.3 }] });
  out.push({ name: 'still', pts: Array.from({ length: 10 }, () => ({ x: 20, y: 20, pressure: 0.5 })) });
  out.push({ name: 'fast zigzag', pts: Array.from({ length: 40 }, (_, i) => ({ x: i % 2 ? 400 : 0, y: i * 5, pressure: 0.5 })) });
  return out;
}

function stabilizerGolden() {
  const stab: unknown[] = [];
  for (const p of paths())
    for (const mode of ['string', 'average'] as const)
      for (const amount of [0, 12, 50, 100, 140, -5])
        for (const zoom of [0.5, 4]) {
          const s = new Stabilizer(mode, amount, zoom);
          const [first, ...rest] = p.pts;
          const start = s.start(first);
          const pushed = rest.map((q) => s.push(q));
          const last = p.pts[p.pts.length - 1];
          const lift = { x: last.x + 7, y: last.y - 3, pressure: last.pressure };
          const fin = s.finish(lift);
          stab.push({ path: p.name, mode, amount, zoom, active: s.active, start, pushed, positionAfterFinish: s.position(), lift, finish: fin, after: s.position() });
        }
  // A stabilizer pushed before it was started starts itself.
  const lazy = new Stabilizer('string', 40, 1);
  const lazyOut = [lazy.push({ x: 1, y: 2, pressure: 0.5 }), lazy.push({ x: 100, y: 2, pressure: 0.6 })];

  const wobble: unknown[] = [];
  for (const p of paths())
    for (const amount of [0, 0.3, 1, 2, -1])
      for (const zoom of [0.5, 2])
        for (const phases of [undefined, [0.1, 0.4, 0.7, 0.9]]) {
          const w = phases ? new Wobble(amount, zoom, phases) : new Wobble(amount, zoom);
          wobble.push({ path: p.name, amount, zoom, phases: phases ?? null, out: p.pts.slice(0, 60).map((q) => w.push(q)) });
        }

  const effects: (PenEffect | null)[] = [null, {}, { stabilizer: 60 }, { stabilizer: 5, stabMode: 'average' }, { wobble: 0.5 }, { stabilizer: 90, stabMode: 'string', wobble: 1 }, { wobble: 0.2, size: 2 }, { stabilizer: 500 }, { stabilizer: -20 }];
  const toolPens = [
    { size: false, opacity: false, flow: false, tilt: false, stabilizer: 12, stabMode: 'string' as const, stabSet: false },
    { size: false, opacity: false, flow: false, tilt: false, stabilizer: 0, stabMode: 'string' as const, stabSet: true },
    { size: false, opacity: false, flow: false, tilt: false, stabilizer: 40, stabMode: 'average' as const, stabSet: true },
  ];
  const effective = effects.flatMap((fx) => toolPens.map((tp) => ({ fx, tp, out: effectiveToolPen(tp, fx) })));
  const filters: unknown[] = [];
  for (const p of paths())
    for (const fx of effects)
      for (const tp of toolPens) {
        const phases = [0.05, 0.3, 0.55, 0.8];
        const f = new PenFilter(tp, 1.5, p.pts[0], fx, phases);
        const pushed = p.pts.slice(1).map((q) => f.push(q));
        const last = p.pts[p.pts.length - 1];
        const up = { x: last.x + 2, y: last.y + 2, pressure: last.pressure };
        filters.push({ path: p.name, fx, tp, zoom: 1.5, phases, active: f.active, pushed, up, finish: f.finish(up) });
      }
  return { paths: Object.fromEntries(paths().map((p) => [p.name, p.pts])), stab, lazy: lazyOut, wobble, effective, filters };
}

function touchGolden() {
  const r = rng(91);
  const cases: unknown[] = [];
  const seqs: unknown[][] = [
    [['active', 0]],
    [['seen', 100], ['active', 200], ['active', 9000], ['active', 10200], ['active', 10101]],
    [['down', 100], ['active', 100000], ['up', 100200], ['active', 100300], ['active', 100700]],
    [['seen', 0], ['left', 50], ['active', 100], ['active', 449], ['active', 451]],
    [['down', 10], ['left', 20], ['active', 21]],
  ];
  for (let i = 0; i < 30; i++) {
    const ops = ['seen', 'down', 'up', 'left', 'active', 'rejects'];
    let t = 0;
    seqs.push(Array.from({ length: 12 }, () => [ops[Math.floor(r() * ops.length)], (t += Math.floor(r() * 3000))]));
  }
  for (const palmRejection of [true, false]) {
    penStore.set(cleanPen({ touch: { palmRejection } }));
    for (const ops of seqs) {
      const tr = new PenTracker();
      const out = ops.map((o) => {
        const [op, t] = o as [string, number];
        switch (op) {
          case 'seen': return tr.seen(t as number) ?? null;
          case 'down': return tr.down(t as number) ?? null;
          case 'up': return tr.up(t as number) ?? null;
          case 'left': return tr.left(t as number) ?? null;
          case 'rejects': return tr.rejectsTouch(t as number);
          default: return tr.active(t as number);
        }
      });
      cases.push({ palmRejection, ops, out });
    }
  }
  return { cases };
}

// The engine's pen path, written out with today's functions --------------------------------------------------------

interface Ev {
  type: 'down' | 'move' | 'up' | 'cancel' | 'lost';
  pointerType: string;
  button: number;
  buttons: number;
  pressure: number;
  x: number;
  y: number;
  time: number;
  tiltX?: number;
  tiltY?: number;
  twist?: number;
  persistentDeviceId?: number;
  shift?: boolean;
  alt?: boolean;
  mod?: boolean;
  coalesced?: Omit<Ev, 'type' | 'coalesced'>[];
}

interface StreamCfg {
  pen: unknown;
  tool: string;
  zoom: number;
  guess: boolean;
  fx: PenEffect | null;
  phases: number[];
  hoverDrag: boolean;
  paintWells: boolean;
  hand: boolean;
}

function runStream(cfg: StreamCfg, events: Ev[]) {
  penStore.set(cleanPen(cfg.pen));
  const pen = penStore.get();
  setPenHost({ swapBarrels: false, userSwap: pen.pen.swapButtons });
  const guess = new ToolGuess(cfg.guess);
  const out: unknown[] = [];
  let g: { kind: 'tool' | 'pan'; tool: string; restore: string | null } | null = null;
  let filter: PenFilter | null = null;
  let last: ToolPointer | null = null;
  let penPressed = false;
  let zeroSince: number | null = null;
  const toPtr = (e: Omit<Ev, 'type' | 'coalesced'> & { type?: string }, type: string): ToolPointer => ({
    x: e.x,
    y: e.y,
    ...penFields({ type, pointerType: e.pointerType, pressure: e.pressure, buttons: e.buttons, tiltX: e.tiltX, tiltY: e.tiltY, twist: e.twist }, pen.pen),
    shift: !!e.shift,
    alt: !!e.alt,
    mod: !!e.mod,
    button: e.button,
    pointerType: e.pointerType,
    time: e.time,
  });
  const steady = (p: ToolPointer): ToolPointer => {
    if (!filter) return p;
    const s = filter.push({ x: p.x, y: p.y, pressure: p.pressure });
    return { ...p, x: s.x, y: s.y, pressure: s.pressure };
  };
  const finish = (e: Ev | null) => {
    const gg = g!;
    g = null;
    if (gg.kind === 'tool') {
      const raw = e ? toPtr(e, 'pointerup') : last;
      const up = raw && last ? liftPointer(raw, last, !e || e.pointerType === 'pen') : raw;
      if (up) {
        let lift = up;
        if (filter) {
          const end = filter.finish({ x: up.x, y: up.y, pressure: up.pressure });
          for (const s of end.before) out.push({ call: 'move', ptr: { ...up, x: s.x, y: s.y, pressure: s.pressure }, catchUp: true });
          lift = { ...up, x: end.last.x, y: end.last.y };
        }
        out.push({ call: 'up', ptr: lift, tool: gg.tool, restore: gg.restore });
      } else out.push({ call: 'cancel', tool: gg.tool, restore: gg.restore });
      filter = null;
    } else out.push({ call: 'pan-end' });
    last = null;
  };
  for (const e of events) {
    if (e.type === 'down') {
      if (e.pointerType === 'pen') guess.observe(e);
      if (g) {
        out.push({ call: 'ignored', why: 'busy' });
        continue;
      }
      penPressed = e.pointerType === 'pen' && e.pressure > 0;
      zeroSince = zeroPressSince(e);
      const meaning = e.pointerType === 'pen' ? meaningOfPress(e, pen.pen, { eraser: guess.isEraser(e) }) : null;
      const button = meaning ? meaning.button : e.button;
      const penEraser = !!meaning?.eraser;
      const pick = !!meaning?.pick;
      const wantPan = button === 1 || (button === 0 && cfg.hand && !penEraser && !pick);
      if (wantPan) {
        g = { kind: 'pan', tool: 'hand', restore: null };
        out.push({ call: 'pan-start', button, meaning });
        continue;
      }
      const rightClick = button === 2 && !penEraser && cfg.paintWells;
      if (button !== 0 && !penEraser && !rightClick) {
        out.push({ call: 'ignored', why: 'button' });
        continue;
      }
      const tool = penEraser ? 'eraser' : pick ? 'eyedropper' : cfg.tool;
      const restore = penEraser && cfg.tool !== 'eraser' ? cfg.tool : null;
      g = { kind: 'tool', tool, restore };
      const ptr = toPtr(e, 'pointerdown');
      last = ptr;
      filter = null;
      const tp = (PEN_TOOLS as string[]).includes(tool) && !pick && !rightClick ? pen.tools[tool as PenTool] : null;
      const f = tp ? new PenFilter(tp, cfg.zoom, { x: ptr.x, y: ptr.y, pressure: ptr.pressure }, cfg.fx, cfg.phases) : null;
      if (f?.active) filter = f;
      out.push({ call: 'down', ptr, tool, restore, pick, rightClick, backColour: rightClick, filter: !!filter, meaning });
    } else if (e.type === 'move') {
      if (e.pointerType === 'pen') guess.observe(e);
      if (g && g.kind === 'tool') {
        // The engine asks this for every move while a gesture is open.
        const r = releaseWentMissing(e, penPressed, cfg.hoverDrag);
        penPressed = r.penPressed;
        if (r.missing) {
          finish(null);
          out.push({ call: 'lost-release' });
          // The move is then taken as a hover.
          out.push(hover(e));
          continue;
        }
      } else if (g && g.kind === 'pan') {
        const r = releaseWentMissing(e, penPressed, false);
        penPressed = r.penPressed;
        if (r.missing) {
          finish(null);
          out.push({ call: 'lost-release' });
          out.push(hover(e));
          continue;
        }
        out.push({ call: 'pan-move' });
        continue;
      }
      if (!g) {
        out.push(hover(e));
        continue;
      }
      const list = e.coalesced && e.coalesced.length ? e.coalesced : [e];
      let ptr: ToolPointer = last!;
      for (const ce of list) {
        const z = settlingZero(ce, zeroSince);
        zeroSince = z.zeroSince;
        ptr = steady(toPtr(ce, z.settling ? 'pointerdown' : 'pointermove'));
        out.push({ call: 'move', ptr });
      }
      last = ptr;
    } else if (e.type === 'up') {
      if (g) finish(e);
    } else if (e.type === 'cancel') {
      if (g) {
        const gg = g;
        g = null;
        filter = null;
        last = null;
        out.push({ call: 'cancel', tool: gg.tool, restore: gg.restore });
      }
    } else if (e.type === 'lost') {
      if (g) finish(null);
    }
  }
  function hover(e: Ev) {
    if (e.buttons !== 0 && e.pointerType !== 'pen') return { call: 'ignored', why: 'hover buttons' };
    if (e.pointerType === 'touch') return { call: 'ignored', why: 'touch' };
    const hoverEraser = e.pointerType === 'pen' && pen.pen.eraserEnd && ((e.buttons & 32) !== 0 || guess.isEraser(e));
    return { call: 'hover', ptr: toPtr(e, 'pointermove'), hoverEraser };
  }
  return out;
}

function streamsGolden() {
  const r = rng(404);
  const base = (over: Partial<Ev>): Ev => ({ type: 'move', pointerType: 'pen', button: -1, buttons: 1, pressure: 0.5, x: 0, y: 0, time: 0, ...over });
  const cfgOf = (over: Partial<StreamCfg> = {}): StreamCfg => ({ pen: {}, tool: 'brush', zoom: 1, guess: false, fx: null, phases: [0, 0.25, 0.5, 0.75], hoverDrag: false, paintWells: true, hand: false, ...over });
  const cases: { name: string; cfg: StreamCfg; events: Ev[]; out?: unknown[] }[] = [];

  /** A stroke along a curve with a pressure shape, in `n` moves with `coalesce` samples in each. */
  const stroke = (o: { n: number; coalesce: number; pointerType?: string; start?: number; downPressure?: number; buttons?: number; devId?: number; downButton?: number; upPressure?: number; tilt?: boolean; hoverBefore?: number; hoverAfter?: number; time0?: number }): Ev[] => {
    const pointerType = o.pointerType ?? 'pen';
    const pen = pointerType === 'pen';
    const evs: Ev[] = [];
    let t = o.time0 ?? 1000;
    const tilt = (i: number) => (o.tilt ? { tiltX: Math.round(40 * Math.sin(i / 7)), tiltY: Math.round(30 * Math.cos(i / 9)), twist: (i * 11) % 360 } : {});
    const at = (i: number) => ({ x: 20 + i * 2.5 + 6 * Math.sin(i / 3), y: 40 + 25 * Math.sin(i / 9), pressure: pen ? Math.min(1, Math.max(0.01, 0.1 + 0.9 * Math.sin((i / (o.n * o.coalesce)) * Math.PI))) : 0.5 });
    const bits = pointerType === 'pen' ? (o.buttons ?? 1) : 1;
    for (let i = 0; i < (o.hoverBefore ?? 0); i++) evs.push(base({ pointerType, buttons: 0, ...at(i), pressure: 0, ...tilt(i), time: (t += 4), persistentDeviceId: o.devId }));
    const p0 = at(0);
    evs.push(base({ type: 'down', pointerType, button: o.downButton ?? 0, buttons: bits, ...p0, pressure: pen ? (o.downPressure ?? 0) : 0.5, ...tilt(0), time: (t += 4), persistentDeviceId: o.devId }));
    let k = 1;
    for (let i = 0; i < o.n; i++) {
      const coalesced: Ev['coalesced'] = [];
      for (let c = 0; c < o.coalesce; c++) {
        const a = at(k++);
        coalesced.push({ pointerType, button: -1, buttons: bits, ...a, ...tilt(k), time: (t += 2), persistentDeviceId: o.devId });
      }
      const lastC = coalesced[coalesced.length - 1];
      evs.push(base({ pointerType, buttons: bits, x: lastC.x, y: lastC.y, pressure: lastC.pressure, tiltX: lastC.tiltX, tiltY: lastC.tiltY, twist: lastC.twist, time: lastC.time, persistentDeviceId: o.devId, coalesced }));
    }
    const a = at(k);
    evs.push(base({ type: 'up', pointerType, button: o.downButton ?? 0, buttons: 0, ...a, pressure: pen ? (o.upPressure ?? 0) : 0.5, time: (t += 4), persistentDeviceId: o.devId }));
    for (let i = 0; i < (o.hoverAfter ?? 0); i++) evs.push(base({ pointerType, buttons: 0, ...at(k + i), pressure: 0, ...tilt(k + i), time: (t += 4), persistentDeviceId: o.devId }));
    return evs;
  };

  const withTool = (tool: string, pen: unknown = {}, over: Partial<StreamCfg> = {}) => cfgOf({ tool, pen, ...over });
  const penAll = { tools: Object.fromEntries(PEN_TOOLS.map((t) => [t, { size: true, opacity: true, flow: true, tilt: true, stabilizer: 0, stabSet: true }])), pen: { tiltAmount: 80 } };
  const penStab = (amount: number, mode: string) => ({ tools: Object.fromEntries(PEN_TOOLS.map((t) => [t, { stabilizer: amount, stabMode: mode, stabSet: true }])) });

  cases.push({ name: 'pen on X11: press says 0 then real pressure', cfg: withTool('brush'), events: stroke({ n: 20, coalesce: 3, tilt: true, hoverBefore: 3, hoverAfter: 2 }) });
  cases.push({ name: 'pen, default stabiliser (12 string)', cfg: withTool('brush', {}), events: stroke({ n: 25, coalesce: 2, downPressure: 0.05 }) });
  cases.push({ name: 'pen, no stabiliser, all pen options on', cfg: withTool('pencil', penAll), events: stroke({ n: 15, coalesce: 4, tilt: true, downPressure: 0.1 }) });
  cases.push({ name: 'pen, string 60 at zoom 2', cfg: withTool('brush', penStab(60, 'string'), { zoom: 2 }), events: stroke({ n: 30, coalesce: 2, downPressure: 0.3, tilt: true }) });
  cases.push({ name: 'pen, average 70', cfg: withTool('brush', penStab(70, 'average'), { zoom: 0.5 }), events: stroke({ n: 30, coalesce: 1, downPressure: 0.3 }) });
  cases.push({ name: 'pen modifier: shaky hand', cfg: withTool('brush', penStab(10, 'string'), { fx: { stabilizer: 50, stabMode: 'string', wobble: 0.8 } }), events: stroke({ n: 20, coalesce: 3, downPressure: 0.2 }) });
  cases.push({ name: 'mouse stroke', cfg: withTool('brush', penStab(40, 'string')), events: stroke({ n: 12, coalesce: 1, pointerType: 'mouse', hoverBefore: 2, hoverAfter: 2 }) });
  cases.push({ name: 'touch stroke is left alone by hover', cfg: withTool('brush'), events: stroke({ n: 5, coalesce: 1, pointerType: 'touch', hoverBefore: 2, hoverAfter: 2 }) });
  cases.push({ name: 'pen with a custom curve and range', cfg: withTool('brush', { pen: { curve: CURVE_PRESETS.firm, min: 0.1, max: 0.8 } }), events: stroke({ n: 18, coalesce: 2, downPressure: 0.12 }) });
  cases.push({ name: 'barrel 1 picks a colour', cfg: withTool('brush'), events: stroke({ n: 6, coalesce: 1, buttons: 3, downButton: 2, downPressure: 0.3 }) });
  cases.push({ name: 'barrel 2 pans', cfg: withTool('brush'), events: stroke({ n: 6, coalesce: 1, buttons: 5, downButton: 1, downPressure: 0.3 }) });
  cases.push({ name: 'barrel 1 erases, barrel 2 paints with back', cfg: withTool('brush', { pen: { barrel1: 'eraser', barrel2: 'back' } }), events: [...stroke({ n: 5, coalesce: 2, buttons: 3, downButton: 2, downPressure: 0.3 }), ...stroke({ n: 5, coalesce: 2, buttons: 5, downButton: 1, downPressure: 0.3, time0: 5000 })] });
  cases.push({ name: 'eraser end by its bit', cfg: withTool('brush'), events: stroke({ n: 8, coalesce: 2, buttons: 33, downButton: 5, downPressure: 0.4, hoverAfter: 1 }) });
  cases.push({ name: 'eraser end off', cfg: withTool('brush', { pen: { eraserEnd: false } }), events: stroke({ n: 8, coalesce: 2, buttons: 33, downButton: 5, downPressure: 0.4 }) });
  cases.push({ name: 'eraser end already the eraser tool', cfg: withTool('eraser'), events: stroke({ n: 8, coalesce: 2, buttons: 33, downButton: 5, downPressure: 0.4 }) });
  cases.push({ name: 'eraser end by device (X11)', cfg: withTool('brush', {}, { guess: true }), events: [...stroke({ n: 6, coalesce: 2, devId: 2, downPressure: 0.2 }), ...stroke({ n: 6, coalesce: 2, devId: 3, downPressure: 0.2, hoverBefore: 1, time0: 4000 }), ...stroke({ n: 6, coalesce: 2, devId: 2, downPressure: 0.2, time0: 8000 })] });
  cases.push({ name: 'two buttons swapped by the person', cfg: withTool('brush', { pen: { swapButtons: true } }), events: stroke({ n: 5, coalesce: 1, buttons: 3, downButton: 2, downPressure: 0.3 }) });
  cases.push({ name: 'right click paints with back (mouse)', cfg: withTool('brush'), events: stroke({ n: 5, coalesce: 1, pointerType: 'mouse', buttons: 2, downButton: 2 }).map((e) => (e.type === 'move' ? { ...e, buttons: 2 } : e)) });
  cases.push({ name: 'right click does nothing without back', cfg: withTool('brush', {}, { paintWells: false }), events: stroke({ n: 5, coalesce: 1, pointerType: 'mouse', buttons: 2, downButton: 2 }) });
  cases.push({ name: 'hand tool pans with the tip', cfg: withTool('hand', {}, { hand: true }), events: stroke({ n: 5, coalesce: 1, downPressure: 0.3 }) });
  {
    // The release never comes: the tip lifts with a barrel button held, then a few hovers.
    const evs = stroke({ n: 10, coalesce: 2, downPressure: 0.2 });
    evs.splice(evs.length - 1, 1); // no up
    const t = evs[evs.length - 1].time;
    evs.push(base({ pointerType: 'pen', buttons: 2, pressure: 0, x: 90, y: 50, time: t + 4 }), base({ pointerType: 'pen', buttons: 0, pressure: 0, x: 91, y: 51, time: t + 8 }));
    cases.push({ name: 'tip lifted with a barrel button held', cfg: withTool('brush', penStab(30, 'string')), events: evs });
  }
  {
    // The first sample of the press says 0 pressure and a move too: only counts as a lift after a real pressure.
    const evs = stroke({ n: 5, coalesce: 1, downPressure: 0 });
    evs[1] = { ...evs[1], pressure: 0, coalesced: undefined };
    cases.push({ name: 'a zero pressure move before any real pressure', cfg: withTool('brush'), events: evs });
  }
  {
    const evs = stroke({ n: 6, coalesce: 2, pointerType: 'mouse' });
    const upAt = evs.findIndex((e) => e.type === 'up');
    evs.splice(upAt, 1, { ...evs[upAt], type: 'move', buttons: 0 });
    cases.push({ name: 'mouse released outside the window', cfg: withTool('brush', penStab(30, 'string')), events: evs });
  }
  {
    const evs = stroke({ n: 6, coalesce: 2, downPressure: 0.3 });
    evs.splice(evs.length - 1, 1, { ...evs[evs.length - 1], type: 'cancel' });
    cases.push({ name: 'a cancelled stroke', cfg: withTool('brush'), events: evs });
  }
  {
    const evs = stroke({ n: 6, coalesce: 2, downPressure: 0.3 });
    evs.splice(evs.length - 1, 1, { ...evs[evs.length - 1], type: 'lost' });
    cases.push({ name: 'the window lost the pointer', cfg: withTool('brush', penStab(50, 'string')), events: evs });
  }
  {
    const evs = stroke({ n: 6, coalesce: 2, downPressure: 0.3 });
    cases.push({ name: 'a second press while one is open', cfg: withTool('brush'), events: [evs[0], ...stroke({ n: 2, coalesce: 1 }).slice(0, 1), ...evs.slice(1)] });
  }
  cases.push({ name: 'hover drag tool carries on with no buttons', cfg: withTool('brush', {}, { hoverDrag: true }), events: [...stroke({ n: 4, coalesce: 1, downPressure: 0.3 }).slice(0, 4), base({ pointerType: 'pen', buttons: 0, pressure: 0, x: 70, y: 70, time: 9000 }), base({ type: 'up', pointerType: 'pen', buttons: 0, pressure: 0, x: 71, y: 71, time: 9004 })] });

  // Random strokes across the tools, settings and zoom levels.
  const toolIds = ['brush', 'pencil', 'eraser', 'spray', 'soft-brush', 'pixel-brush', 'smudge', 'fill', 'select'];
  for (let i = 0; i < 24; i++) {
    const tool = toolIds[Math.floor(r() * toolIds.length)];
    const pen = r() < 0.5 ? penAll : r() < 0.5 ? penStab(Math.floor(r() * 100), r() < 0.5 ? 'string' : 'average') : {};
    const cfg = withTool(tool, { ...pen, pen: { curve: { x1: r(), y1: r(), x2: r(), y2: r() }, min: r() * 0.4, max: 0.6 + r() * 0.4, tiltAmount: Math.floor(r() * 100) } }, { zoom: [0.25, 0.7, 1, 3][Math.floor(r() * 4)], guess: r() < 0.5, fx: r() < 0.3 ? { stabilizer: Math.floor(r() * 100), wobble: r() } : null, phases: [r(), r(), r(), r()] });
    cases.push({ name: `random ${i}`, cfg, events: stroke({ n: 5 + Math.floor(r() * 25), coalesce: 1 + Math.floor(r() * 4), tilt: r() < 0.6, downPressure: r() < 0.5 ? 0 : r() * 0.3, hoverBefore: Math.floor(r() * 3), hoverAfter: Math.floor(r() * 3), buttons: r() < 0.15 ? 3 : 1, downButton: 0 }) });
  }
  for (const c of cases) c.out = clean(runStream(c.cfg, c.events));
  return { cases: clean(cases) };
}

describe.skipIf(!run)('native pen goldens', () => {
  it('writes them', () => {
    rmSync(OUT, { recursive: true, force: true });
    mkdirSync(OUT, { recursive: true });
    write('curve.json.gz', curveGolden());
    write('tilt.json.gz', tiltGolden());
    write('settings.json.gz', settingsGolden());
    write('input.json.gz', inputGolden());
    write('buttons.json.gz', buttonsGolden());
    write('tool.json.gz', toolGolden());
    write('dynamics.json.gz', dynamicsGolden());
    write('stabilizer.json.gz', stabilizerGolden());
    write('touch.json.gz', touchGolden());
    const streams = streamsGolden();
    write('streams.json.gz', streams);
    // A stroke with a stabiliser must have moved the brush: a guard that the streams are not empty.
    expect(streams.cases.every((c) => (c.out as unknown[]).length > 0)).toBe(true);
  });
});
