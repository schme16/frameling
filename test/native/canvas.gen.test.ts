/**
 * Reference files for native/crates/fl-app (src/app/canvas): today's view maths, turn, wheel and onion skin, and the
 * controller and playback driven through the real store. Written to native/goldens/canvas/<name>.json.gz.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/canvas.gen.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { gzipSync } from 'node:zlib';
import { join } from 'node:path';
import { afterEach, describe, it } from 'vitest';
import type { Doc } from '../../src/core/format';
import { resetStore } from '../../src/core/store';
import { agreedNotch, NotchLearner } from '../../src/canvas/wheelNotch';
import { WheelStream, isWhole } from '../../src/canvas/wheelStream';
import { SpaceTap, wheelIntent, zoomStep, type WheelLike } from '../../src/canvas/input';
import { altPressMoved, altPressReleased, altTurnPress, turnSlop } from '../../src/canvas/altPress';
import * as ctl from '../../src/canvas/controller';
import { onionFrames, onionKeys, onionShading, onionSpan, onionTrimmed } from '../../src/canvas/onion';
import * as tv from '../../src/canvas/turn';
import * as vw from '../../src/canvas/view';
import { clipAtFrame } from '../../src/core/clipScope';
import { poseAt } from '../../src/core/symbols';
import { ghostItems } from '../../src/canvas/ghost';
import { lightTableItems } from '../../src/canvas/lightTable';
import { bakedPositions, cycleLength, directedPosition, entryPosition, holdPosition, indexOfPosition, clipPlays, clipDirection } from '../../src/core/clipPlay';
import * as pb from '../../src/timeline/playback';
import { inOutRange } from '../../src/timeline/inout';
import { setTl } from '../../src/timeline/state';
import { docWith } from '../timeline/helpers';
import { seeded } from './geomShared';

const run = process.env.NATIVE_GOLDENS === '1';
const OUT = join(__dirname, '../../native/goldens/canvas');

/** Writes `{ cases }` gzipped (numbers JSON cannot hold become strings, as the geom goldens do). */
function write(name: string, cases: unknown[]): void {
  mkdirSync(OUT, { recursive: true });
  const text = JSON.stringify({ cases }, (_k, x) => (typeof x === 'number' && !Number.isFinite(x) ? String(x) : x));
  writeFileSync(join(OUT, `${name}.json.gz`), gzipSync(text + '\n', { level: 9 }));
}

const pick = <T,>(rnd: () => number, list: readonly T[]): T => list[Math.floor(rnd() * list.length)];
const between = (rnd: () => number, a: number, b: number) => a + rnd() * (b - a);

describe.skipIf(!run)('canvas goldens', () => {
  it('view maths', () => {
    const rnd = seeded(41);
    const cases: unknown[] = [];
    // clampZoom, nextZoomStep, wheelPixels
    for (const z of [0, -1, NaN, Infinity, 0.01, 0.05, 0.0501, 0.07, 0.1, 0.125, 0.5, 0.9999, 1, 1.0005, 1.5, 3, 63.9, 64, 64.1, 1000]) {
      cases.push({ fn: 'clampZoom', z, out: vw.clampZoom(z) });
      for (const dir of [1, -1] as const) cases.push({ fn: 'nextZoomStep', zoom: z, dir, out: vw.nextZoomStep(z, dir) });
    }
    for (let k = 0; k < 40; k++) {
      const z = Math.exp(between(rnd, Math.log(0.04), Math.log(80)));
      for (const dir of [1, -1] as const) cases.push({ fn: 'nextZoomStep', zoom: z, dir, out: vw.nextZoomStep(z, dir) });
    }
    for (const dm of [0, 1, 2]) for (const dy of [-120, -100, -45, -3.5, 0, 1, 16, 53, 100, 240]) for (const dpr of [1, 1.25, 2, 0]) cases.push({ fn: 'wheelPixels', deltaY: dy, deltaMode: dm, dpr, out: vw.wheelPixels(dy, dm, dpr) });
    for (let k = 0; k < 120; k++) {
      const deltaY = pick(rnd, [-1, 1]) * pick(rnd, [1, 2.5, 4, 16, 45, 53, 100, 120, 400, 3000, 0.37]);
      const deltaMode = pick(rnd, [0, 0, 0, 1, 2]);
      const step = pick(rnd, ['fine', 'normal', 'coarse'] as const);
      const kind = pick(rnd, ['wheel', 'pinch'] as const);
      const dpr = pick(rnd, [1, 1.5, 2]);
      const speed = pick(rnd, [0.6, 1, 1.6]);
      const notch = pick(rnd, [100, 45, 53, 120, 0]);
      cases.push({ fn: 'wheelZoomFactor', deltaY, deltaMode, step, kind, dpr, speed, notch, out: vw.wheelZoomFactor(deltaY, deltaMode, step, kind, dpr, speed, notch) });
    }
    for (let k = 0; k < 60; k++) {
      const v = { zoom: between(rnd, 0.05, 20), panX: between(rnd, -3000, 3000), panY: between(rnd, -3000, 3000) };
      const sx = between(rnd, 0, 1600);
      const sy = between(rnd, 0, 1000);
      const z = between(rnd, 0.03, 90);
      cases.push({ fn: 'screenToDoc', v, sx, sy, out: vw.screenToDoc(v, sx, sy) });
      cases.push({ fn: 'docToScreen', v, x: sx, y: sy, out: vw.docToScreen(v, sx, sy) });
      cases.push({ fn: 'zoomAbout', v, zoom: z, sx, sy, out: vw.zoomAbout(v, z, sx, sy) });
      const dw = pick(rnd, [64, 320, 1280, 1920, 4000]);
      const dh = pick(rnd, [64, 180, 720, 1080, 3000]);
      const vwid = between(rnd, 200, 1800);
      const vhei = between(rnd, 150, 1100);
      cases.push({ fn: 'centerView', v, vw: vwid, vh: vhei, dw, dh, out: vw.centerView(v, vwid, vhei, dw, dh) });
      cases.push({ fn: 'clampPan', v, vw: vwid, vh: vhei, dw, dh, keep: 96, out: vw.clampPan(v, vwid, vhei, dw, dh) });
      cases.push({ fn: 'clampPan', v, vw: vwid, vh: vhei, dw, dh, keep: 20, out: vw.clampPan(v, vwid, vhei, dw, dh, 20) });
      const dpr = pick(rnd, [1, 1.25, 1.5, 2]);
      cases.push({ fn: 'stageDeviceRect', v, dw, dh, dpr, out: vw.stageDeviceRect(v, dw, dh, dpr) });
      // fitView: plain, padded, art pixel sizes, turned room
      const padding = pick(rnd, [48, 48, 16, 0, 100]);
      const whole = pick(rnd, [false, true, 0, 2, 4, 8]) as boolean | number;
      const angle = pick(rnd, [0, 0, 15, 30, 45, 90, 137.5]);
      const room = rnd() < 0.4 ? { w: between(rnd, 150, 1700), h: between(rnd, 150, 1000), angle } : undefined;
      cases.push({ fn: 'fitView', vw: vwid, vh: vhei, dw, dh, padding, whole, room: room ?? null, out: vw.fitView(vwid, vhei, dw, dh, padding, whole, room) });
      const r = { x: between(rnd, -200, 200), y: between(rnd, -200, 200), w: between(rnd, 0, 3000), h: between(rnd, 0, 2000) };
      const zp = pick(rnd, [16, 16, 40]);
      cases.push({ fn: 'zoomToRect', r, vw: vwid, vh: vhei, padding: zp, out: vw.zoomToRect(r, vwid, vhei, zp) });
    }
    write('view', cases);
    const rects: unknown[] = [];
    const rnd2 = seeded(42);
    for (let k = 0; k < 40; k++) {
      const r = { x: between(rnd2, -200, 200), y: between(rnd2, -200, 200), w: between(rnd2, 0, 3000), h: between(rnd2, 0, 2000) };
      const vwid = between(rnd2, 200, 1800);
      const vhei = between(rnd2, 150, 1100);
      const padding = pick(rnd2, [48, 16, 0]);
      const above = pick(rnd2, [0, 28]);
      rects.push({ fn: 'fitRectView', r, vw: vwid, vh: vhei, padding, above, out: vw.fitRectView(r, vwid, vhei, padding, above) });
    }
    write('view-rect', rects);
  });

  it('turn', () => {
    const rnd = seeded(43);
    const cases: unknown[] = [];
    const angles = [0, 15, 30, 37, 44.9, 45, 90, 137.5, 180, 270, 359.9, 360, 400, -15, -90, NaN];
    for (const a of angles) {
      cases.push({ fn: 'snapAngle', deg: a, out: tv.snapAngle(a) }, { fn: 'normAngle', deg: a, out: tv.normAngle(a) });
      for (const flip of [false, true]) {
        for (const steps of [-3, -1, 1, 1, 2, 5]) cases.push({ fn: 'turnedBy', t: { angle: a, flip }, steps, out: tv.turnedBy({ angle: a, flip }, steps) });
        cases.push({ fn: 'turnBox', w: 900, h: 600, t: { angle: a, flip }, out: tv.turnBox(900, 600, { angle: a, flip }) });
        cases.push({ fn: 'boxOffset', w: 901, h: 599, t: { angle: a, flip }, out: tv.boxOffset(901, 599, { angle: a, flip }) });
        cases.push({ fn: 'unturnVector', t: { angle: a, flip }, dx: 120.5, dy: -33.25, out: tv.unturnVector({ angle: a, flip }, 120.5, -33.25) });
        cases.push({ fn: 'turnVector', t: { angle: a, flip }, x: 120.5, y: -33.25, out: tv.turnVector({ angle: a, flip }, 120.5, -33.25) });
        cases.push({ fn: 'windowToBox', t: { angle: a, flip }, w: 900, h: 600, x: 17.5, y: 411, out: tv.windowToBox({ angle: a, flip }, 900, 600, 17.5, 411) });
      }
      cases.push({ fn: 'turnedSize', w: 1280, h: 720, angle: a, out: tv.turnedSize(1280, 720, a) });
      cases.push({ fn: 'angleText', deg: a, out: tv.angleText(a) });
      cases.push({ fn: 'turnAngleFor', from: a, now: 20, out: tv.turnAngleFor(a, 20) });
    }
    for (let k = 0; k < 80; k++) {
      const from = between(rnd, 0, 360);
      const swung = between(rnd, -400, 400);
      const flip = rnd() < 0.5;
      const steps = rnd() < 0.3;
      cases.push({ fn: 'dragAngle', from, swung, flip, steps, out: tv.dragAngle(from, swung, flip, steps) });
      // near the quarter turns, where the magnet works
      const q = pick(rnd, [0, 90, 180, 270]);
      const near = q + between(rnd, -4, 4);
      cases.push({ fn: 'dragAngle', from: near, swung: 0, flip: false, steps: false, out: tv.dragAngle(near, 0, false, false) });
      const w = Math.round(between(rnd, 100, 1800));
      const h = Math.round(between(rnd, 100, 1100));
      const t = { angle: between(rnd, 0, 360), flip: rnd() < 0.5 };
      const x = between(rnd, 0, w);
      const y = between(rnd, 0, h);
      cases.push({ fn: 'windowToBox', t, w, h, x, y, out: tv.windowToBox(t, w, h, x, y) });
      cases.push({ fn: 'turnBox', w, h, t, out: tv.turnBox(w, h, t) });
      cases.push({ fn: 'turnCss', t, out: tv.turnCss(t) });
      cases.push({ fn: 'describeTurn', t, out: tv.describeTurn(t) });
    }
    write('turn', cases);
  });

  it('wheel and input', () => {
    const rnd = seeded(44);
    const cases: unknown[] = [];
    // wheelIntent and zoomStep over every modifier and both modes, with straight, sideways and line events
    for (const mode of ['zoom', 'scroll'] as const) for (const ctrlBig of ['same', 'bigger'] as const) {
      for (let bits = 0; bits < 16; bits++) {
        for (const [dx, dy, dm] of [[0, 100, 0], [0, -53.5, 0], [12, 40, 0], [0, 3, 1], [0, 1, 2], [-7, 0, 0]] as const) {
          const e: WheelLike = { deltaX: dx, deltaY: dy, deltaMode: dm, ctrlKey: !!(bits & 1), metaKey: !!(bits & 2), shiftKey: !!(bits & 4), altKey: !!(bits & 8) };
          cases.push({ fn: 'wheelIntent', e, mode, ctrlBig, out: wheelIntent(e, mode, ctrlBig) });
          cases.push({ fn: 'zoomStep', e, mode, ctrlBig, out: zoomStep(e, mode, ctrlBig) });
        }
      }
    }
    const notchCases: unknown[] = [];
    for (let k = 0; k < 40; k++) {
      const n = 3 + Math.floor(rnd() * 14);
      const base = pick(rnd, [100, 45, 53, 120, 48, 20, 200]);
      const recent = Array.from({ length: n }, () => (rnd() < 0.6 ? base + pick(rnd, [0, 0, 0.3, -0.4, 2]) : between(rnd, 1, 400)));
      notchCases.push({ fn: 'agreedNotch', recent, out: agreedNotch(recent) });
    }
    // a learner fed events one at a time
    for (let k = 0; k < 12; k++) {
      const seed = pick(rnd, [100, 45, 5000, 30, 160]);
      const base = pick(rnd, [100, 45, 53, 120, 48]);
      const l = new NotchLearner(seed);
      const seen: number[] = [];
      const after: { notch: number; settled: boolean }[] = [];
      for (let i = 0; i < 30; i++) {
        const px = (rnd() < 0.8 ? base : between(rnd, 1, 300)) * pick(rnd, [-1, 1]);
        seen.push(px);
        l.see(px);
        after.push({ notch: l.notch, settled: l.settled });
      }
      notchCases.push({ fn: 'learner', seed, seen, out: after });
    }
    // wheel streams: runs of events with times
    for (let k = 0; k < 30; k++) {
      const s = new WheelStream(new NotchLearner());
      const events: unknown[] = [];
      let t = 1000;
      const kind = pick(rnd, ['wheel', 'pinch', 'mixed']);
      const dpr = pick(rnd, [1, 2, 1.5]);
      for (let i = 0; i < 24; i++) {
        t += pick(rnd, [4, 8, 16, 40, 120, 400]);
        const ctrl = kind === 'pinch' || (kind === 'mixed' && rnd() < 0.4);
        const fractional = ctrl || (kind === 'mixed' && rnd() < 0.3);
        const deltaY = (fractional ? between(rnd, 0.2, 9) : pick(rnd, [100, 100, 53, 120, 16])) * pick(rnd, [-1, 1]);
        const deltaMode = !fractional && rnd() < 0.1 ? 1 : 0;
        const step = pick(rnd, ['fine', 'normal', 'coarse'] as const);
        const speed = pick(rnd, [0.6, 1, 1.6]);
        const e = { deltaY, deltaMode, ctrlKey: ctrl, metaKey: false };
        events.push({ e, t, step, speed, out: s.read(e, t, { step, dpr, speed }) });
      }
      notchCases.push({ fn: 'stream', dpr, events });
    }
    for (const x of [0, 1, 2.004, 2.5, -3.0099, 100, 99.995]) notchCases.push({ fn: 'isWhole', n: x, out: isWhole(x) });
    write('wheel', cases);
    write('wheel-notch', notchCases);

    // space taps and alt presses
    const misc: unknown[] = [];
    for (let k = 0; k < 40; k++) {
      const st = new SpaceTap();
      const script: unknown[] = [];
      const t0 = 5000;
      let t = t0;
      for (let i = 0; i < 8; i++) {
        const op = pick(rnd, ['press', 'press', 'spoil', 'release', 'release', 'reset'] as const);
        t += pick(rnd, [10, 50, 150, 190, 200, 201, 260, 900]);
        if (op === 'press') {
          st.press(t);
          script.push({ op, t });
        } else if (op === 'release') script.push({ op, t, out: st.release(t) });
        else if (op === 'spoil') {
          st.spoil();
          script.push({ op });
        } else {
          st.reset();
          script.push({ op });
        }
      }
      misc.push({ fn: 'spaceTap', script });
    }
    for (const pt of ['mouse', 'pen', 'touch']) {
      misc.push({ fn: 'turnSlop', pointerType: pt, out: turnSlop(pt) });
      for (const [dx, dy] of [[0, 0], [3, 4], [6, 0], [6.1, 0], [5, 5], [9, 0], [9.1, 0], [-6, -1]]) {
        for (const state of ['waiting', 'turning'] as const) misc.push({ fn: 'altPressMoved', state, dx, dy, pointerType: pt, out: altPressMoved(state, dx, dy, pt) });
      }
    }
    for (const state of ['waiting', 'turning'] as const) misc.push({ fn: 'altPressReleased', state, out: altPressReleased(state) });
    for (const tool of ['brush', 'pencil', 'hand', 'select', 'zoom', 'pixel-brush', 'eyedropper']) {
      for (let bits = 0; bits < 16; bits++) {
        const o = { alt: !!(bits & 1), shift: !!(bits & 2), mod: !!(bits & 4), button: bits & 8 ? 2 : 0, tool, pointerType: bits % 5 === 0 ? 'touch' : 'mouse' };
        misc.push({ fn: 'altTurnPress', o, out: altTurnPress(o) });
      }
    }
    write('input', misc);
  });

  const docs: Doc[] = [];
  afterEach(() => void (docs.length = 0));

  it('controller', () => {
    const rnd = seeded(45);
    const scenarios: unknown[] = [];
    for (let k = 0; k < 40; k++) {
      const width = pick(rnd, [64, 320, 800, 1280, 1920, 4096]);
      const height = pick(rnd, [64, 180, 600, 720, 1080, 2160]);
      const pixelSizes = pick(rnd, [[], [], [4], [8, 2], [1]]);
      const doc = docWith([[0, 3]], 12);
      doc.width = width;
      doc.height = height;
      for (const ps of pixelSizes) (doc.layers as unknown[]).push({ id: `p${ps}`, name: 'px', kind: 'pixel', pixelSize: ps, visible: true, locked: false, opacity: 1, cels: [] });
      resetStore(doc);
      let viewport = { w: 900, h: 600, dpr: 1, room: undefined as undefined | { w: number; h: number; angle: number } };
      ctl.setViewport({ ...viewport });
      ctl.setView({ zoom: 1, panX: 0, panY: 0 }, false);
      ctl.fit(true);
      const log: unknown[] = [];
      const snap = (op: unknown) => log.push({ op, view: ctl.getView(), auto: ctl.isAutoFit() });
      const ops = 12 + Math.floor(rnd() * 10);
      for (let i = 0; i < ops; i++) {
        const kind = pick(rnd, ['viewport', 'fit', 'fitAuto', 'zoom100', 'center', 'zoomStep', 'zoomTo', 'zoomBy', 'panBy', 'setView', 'zoomAtDoc', 'zoomToDocRect'] as const);
        if (kind === 'viewport') {
          const turned = rnd() < 0.3;
          const w = Math.round(between(rnd, 300, 1700));
          const h = Math.round(between(rnd, 200, 1000));
          viewport = { w, h, dpr: pick(rnd, [1, 1.25, 2]), room: turned ? { w: Math.round(w * 0.8), h: Math.round(h * 0.8), angle: pick(rnd, [15, 30, 45, 90]) } : undefined };
          ctl.setViewport({ ...viewport });
          const op = { kind, ...viewport };
          // the engine refits an automatic view after a resize
          if (ctl.isAutoFit()) ctl.fit(true);
          snap(op);
        } else if (kind === 'fit') {
          ctl.fit();
          snap({ kind });
        } else if (kind === 'fitAuto') {
          ctl.fit(true);
          snap({ kind });
        } else if (kind === 'zoom100') {
          ctl.zoom100();
          snap({ kind });
        } else if (kind === 'center') {
          ctl.center();
          snap({ kind });
        } else if (kind === 'zoomStep') {
          const dir = pick(rnd, [1, -1] as const);
          const at = rnd() < 0.5 ? { sx: between(rnd, 0, viewport.w), sy: between(rnd, 0, viewport.h) } : {};
          ctl.zoomStep(dir, (at as { sx?: number }).sx, (at as { sy?: number }).sy);
          snap({ kind, dir, ...at });
        } else if (kind === 'zoomTo') {
          const zoom = Math.exp(between(rnd, Math.log(0.02), Math.log(100)));
          ctl.zoomTo(zoom);
          snap({ kind, zoom });
        } else if (kind === 'zoomBy') {
          const factor = Math.exp(between(rnd, -1, 1));
          const sx = between(rnd, 0, viewport.w);
          const sy = between(rnd, 0, viewport.h);
          ctl.zoomBy(factor, sx, sy);
          snap({ kind, factor, sx, sy });
        } else if (kind === 'panBy') {
          const dx = between(rnd, -1500, 1500);
          const dy = between(rnd, -1500, 1500);
          ctl.panBy(dx, dy);
          snap({ kind, dx, dy });
        } else if (kind === 'setView') {
          const v = { zoom: between(rnd, 0.01, 80), panX: between(rnd, -9000, 9000), panY: between(rnd, -9000, 9000) };
          const user = rnd() < 0.7;
          ctl.setView(v, user);
          snap({ kind, v, user });
        } else if (kind === 'zoomAtDoc') {
          const x = between(rnd, 0, width);
          const y = between(rnd, 0, height);
          const zoom = Math.exp(between(rnd, Math.log(0.1), Math.log(40)));
          ctl.zoomAtDoc(zoom, x, y);
          snap({ kind, x, y, zoom });
        } else {
          const r = { x: between(rnd, 0, width), y: between(rnd, 0, height), w: between(rnd, 1, width), h: between(rnd, 1, height) };
          ctl.zoomToDocRect(r);
          snap({ kind, r });
        }
      }
      scenarios.push({ width, height, pixelSizes, log });
    }
    write('controller', scenarios);
  });

  /** A document with layers and cels the onion skin reads, and clips. */
  function onionDoc(rnd: () => number): Doc {
    const length = 6 + Math.floor(rnd() * 40);
    const doc = docWith([], length);
    doc.layers.length = 0;
    const n = 1 + Math.floor(rnd() * 4);
    for (let i = 0; i < n; i++) {
      const kind = pick(rnd, ['vector', 'vector', 'vector', 'pixel', 'tilemap', 'camera'] as const);
      const cels: unknown[] = [];
      let at = Math.floor(rnd() * 3);
      while (at < length + 3 && rnd() < 0.92) {
        const len = 1 + Math.floor(rnd() * 5);
        cels.push({ id: `c${i}_${at}`, start: at, length: len, drawingId: `d${i}_${at}` });
        at += len + (rnd() < 0.2 ? Math.floor(rnd() * 3) : 0);
      }
      (doc.layers as unknown[]).push({ id: `l${i}`, name: `L${i}`, kind, ...(kind === 'pixel' || kind === 'tilemap' ? { pixelSize: 1 + Math.floor(rnd() * 8) } : {}), visible: rnd() < 0.85, locked: false, opacity: 1, ...(rnd() < 0.15 ? { onion: false } : {}), cels });
    }
    const clips = Math.floor(rnd() * 4);
    for (let i = 0; i < clips; i++) {
      const a = Math.floor(rnd() * length);
      const b = Math.floor(rnd() * length);
      doc.clips.push({ id: `k${i}`, name: `K${i}`, start: a, end: b, loop: rnd() < 0.5, ...(rnd() < 0.4 ? { direction: pick(rnd, ['forward', 'reverse', 'pingpong', 'pingpong-reverse'] as const) } : {}), ...(rnd() < 0.3 ? { repeat: 1 + Math.floor(rnd() * 4) } : {}) });
    }
    return doc;
  }

  it('onion skin', () => {
    const rnd = seeded(46);
    const cases: unknown[] = [];
    for (let k = 0; k < 60; k++) {
      const doc = onionDoc(rnd);
      const probes: unknown[] = [];
      for (let q = 0; q < 14; q++) {
        const frame = Math.floor(rnd() * (doc.length + 2)) - 1;
        const onion = { before: Math.floor(rnd() * 5), after: Math.floor(rnd() * 5), keysOnly: rnd() < 0.4 ? true : rnd() < 0.5 ? false : undefined, acrossClips: rnd() < 0.4 ? true : rnd() < 0.5 ? false : undefined };
        probes.push({
          frame,
          onion,
          span: onionSpan(doc, frame, onion.acrossClips) ?? null,
          keys: onionKeys(doc, onionSpan(doc, frame, onion.acrossClips)),
          frames: onionFrames(doc, frame, onion),
          shading: onionShading(doc, frame, onion),
          trimmed: onionTrimmed(doc, frame, onion),
          clipAt: clipAtFrame(doc, frame)?.id ?? null,
        });
      }
      cases.push({ doc: { length: doc.length, clips: doc.clips, layers: doc.layers }, probes });
    }
    write('onion', cases);
  });

  it('ghosts and the light table', () => {
    const rnd = seeded(49);
    const cases: unknown[] = [];
    for (let k = 0; k < 40; k++) {
      const doc = onionDoc(rnd);
      // real drawings, some held across cels so a drawing can be "the same one"
      for (const layer of doc.layers) {
        let last: string | null = null;
        for (const c of layer.cels) {
          const id: string = last && rnd() < 0.3 ? last : `dr_${layer.id}_${c.start}`;
          c.drawingId = id;
          last = id;
          if (!doc.drawings[id]) {
            doc.drawings[id] = layer.kind === 'tilemap' ? ({ id, kind: 'tilemap', columns: 1, rows: 1, cells: new Uint32Array(1) } as never) : layer.kind === 'camera' ? ({ id, kind: 'camera', view: { x: 0, y: 0, zoom: 1, rotation: 0 } } as never) : ({ id, kind: 'vector', shapes: [] } as never);
          }
        }
      }
      const probes: unknown[] = [];
      for (let q = 0; q < 10; q++) {
        const frame = Math.floor(rnd() * doc.length);
        const traced = doc.layers.filter(() => rnd() < 0.3).map((l) => l.id);
        const lightTable = rnd() < 0.7 ? { frame: Math.floor(rnd() * (doc.length + 2)) - 1, ...(rnd() < 0.4 ? { layerId: pick(rnd, doc.layers).id } : {}), opacity: 0.3 } : null;
        const ghostFrame = Math.floor(rnd() * doc.length);
        const out = (items: { layerId?: string; drawing: { id: string }; pixelSize: number }[]) => items.map((g) => ({ layerId: g.layerId, drawingId: g.drawing.id, pixelSize: g.pixelSize }));
        // what pipeline.ts's paintOnion works out for one ghost frame
        const onionLayers: { layerId: string; drawing: { id: string }; pixelSize: number }[] = [];
        for (const layer of doc.layers) {
          if (!layer.visible || layer.onion === false) continue;
          const d = poseAt(doc, layer, ghostFrame);
          if (!d || d === poseAt(doc, layer, frame)) continue;
          if (d.kind === 'tilemap') continue;
          onionLayers.push({ layerId: layer.id, drawing: d, pixelSize: layer.kind === 'pixel' ? layer.pixelSize : 1 });
        }
        probes.push({ frame, traced, lightTable, ghostFrame, ghost: out(ghostItems(doc, frame, new Set(traced))), lightItems: out(lightTableItems(doc, lightTable, frame)), onionLayers: out(onionLayers) });
      }
      cases.push({ doc: JSON.parse(JSON.stringify({ length: doc.length, clips: doc.clips, layers: doc.layers, drawings: doc.drawings })), probes });
    }
    write('ghost', cases);
  });

  it('play order and the play range', () => {
    const rnd = seeded(47);
    const order: unknown[] = [];
    for (const dir of ['forward', 'reverse', 'pingpong', 'pingpong-reverse'] as const) {
      for (const len of [1, 2, 3, 4, 7]) {
        for (const plays of [1, 2, 3, 4, 5, Infinity]) {
          const idxs = [0, 1, 2, 3, 5, 8, 13, 21, 40, 100];
          order.push({ fn: 'cycleLength', len, dir, out: cycleLength(len, dir) });
          order.push({ fn: 'holdPosition', len, dir, plays, out: holdPosition(len, dir, plays) });
          order.push({ fn: 'entryPosition', len, dir, out: entryPosition(len, dir) });
          for (const idx of idxs) order.push({ fn: 'directedPosition', idx, len, dir, plays, out: directedPosition(idx, len, dir, plays) });
          for (const pos of [-1, 0, 1, len - 1, len + 3]) order.push({ fn: 'indexOfPosition', pos, len, dir, out: indexOfPosition(pos, len, dir) });
          if (Number.isFinite(plays)) order.push({ fn: 'bakedPositions', len, dir, plays, out: bakedPositions(len, dir, plays) });
        }
      }
    }
    for (const c of [{ loop: true }, { loop: false }, { loop: false, repeat: 3 }, { loop: false, repeat: 0 }, { loop: false, repeat: 2.6 }, { loop: false, repeat: 1000 }, { loop: false, direction: 'pingpong' }, { loop: true, direction: 'bogus' }]) {
      order.push({ fn: 'clipPlays', c, out: clipPlays(c as never) }, { fn: 'clipDirection', c, out: clipDirection(c as never) });
    }
    write('play-order', order);

    const ranges: unknown[] = [];
    for (let k = 0; k < 50; k++) {
      const doc = onionDoc(rnd);
      if (rnd() < 0.5) (doc as { inOut?: unknown }).inOut = { start: Math.floor(rnd() * doc.length), end: Math.floor(rnd() * doc.length) };
      const stepKeys: unknown[] = [];
      resetStore(doc);
      const pickClip = rnd() < 0.5 && doc.clips.length ? pick(rnd, doc.clips).id : null;
      setTl({ clipId: pickClip });
      const probes: unknown[] = [];
      for (let q = 0; q < 8; q++) {
        const from = Math.floor(rnd() * (doc.length + 1)) - 1;
        const count = 1 + Math.floor(rnd() * 8);
        const loop = rnd() < 0.5;
        const pingPong = rnd() < 0.4;
        probes.push({ from, count, loop, pingPong, out: pb.upcomingFrames(doc, from, count, loop, pickClip, pingPong) });
      }
      for (let q = 0; q < 6; q++) {
        const frame = Math.floor(rnd() * doc.length);
        const s = resetStore(doc);
        const layerId = rnd() < 0.7 ? pick(rnd, doc.layers).id : null;
        s.setUi({ frame, activeLayerId: layerId });
        const dir = pick(rnd, ['prev', 'next'] as const);
        const ok = pb.stepKey(dir);
        stepKeys.push({ frame, layerId, dir, ok, to: s.get().ui.frame });
      }
      setTl({ clipId: pickClip });
      ranges.push({ doc: { length: doc.length, clips: doc.clips, layers: doc.layers, inOut: (doc as { inOut?: unknown }).inOut ?? null }, clipId: pickClip, range: pb.playRange(doc, pickClip), inOut: inOutRange(doc), probes, stepKeys, neighbours: [0, 3, doc.length - 1].map((f) => ({ f, reach: 2, out: pb.neighbourFrames(f, doc.length, 2) })) });
    }
    write('play-range', ranges);
  });

  it('playback ticks', () => {
    const rnd = seeded(48);
    const scenarios: unknown[] = [];
    for (let k = 0; k < 50; k++) {
      let t = 1000;
      const tick: { cb: ((n: number) => void) | null } = { cb: null };
      pb.setScheduler({ now: () => t, request: (fn) => ((tick.cb = fn), 1), cancel: () => void (tick.cb = null) });
      const doc = onionDoc(rnd);
      doc.fps = pick(rnd, [6, 12, 24, 30]);
      if (rnd() < 0.3) (doc as { inOut?: unknown }).inOut = { start: Math.floor(rnd() * doc.length), end: Math.floor(rnd() * doc.length) };
      const clipId = rnd() < 0.5 && doc.clips.length ? pick(rnd, doc.clips).id : null;
      setTl({ clipId });
      const s = resetStore(doc);
      const loop = rnd() < 0.5;
      const pingPong = rnd() < 0.3 ? true : undefined;
      s.setUi({ loopPlayback: loop, ...(pingPong ? { pingPong } : {}), frame: Math.floor(rnd() * doc.length) });
      const startFrame = s.get().ui.frame;
      const off = pb.installPlayback(s);
      const log: unknown[] = [];
      s.setUi({ playing: true });
      log.push({ op: 'play', frame: s.get().ui.frame, playing: s.get().ui.playing });
      for (let i = 0; i < 30 && s.get().ui.playing; i++) {
        const r = rnd();
        if (r < 0.12) {
          // someone scrubs
          const to = Math.floor(rnd() * doc.length);
          s.setUi({ frame: to });
          log.push({ op: 'scrub', to });
        }
        const dt = pick(rnd, [8, 16, 16, 33, 50, 120, 400, 700]);
        t += dt;
        const f = tick.cb;
        tick.cb = null;
        f?.(t);
        log.push({ op: 'tick', dt, frame: s.get().ui.frame, playing: s.get().ui.playing });
      }
      off();
      pb.setScheduler(null);
      scenarios.push({ doc: { length: doc.length, fps: doc.fps, clips: doc.clips, layers: doc.layers, inOut: (doc as { inOut?: unknown }).inOut ?? null }, clipId, loop, pingPong: pingPong ?? null, startFrame, log });
    }
    write('playback', scenarios);
  });
});
