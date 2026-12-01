// @vitest-environment jsdom
/**
 * Reference runs for the native (Rust) panels: Colours, Tool options and Layers (native/crates/fl-app/src/app/colours, tool_options,
 * layers, and the logic they stand on in fl-doc: colour.rs, tool_options.rs, the layer edits in tl/). What goes in the goldens is what today's
 * TypeScript does with plain inputs:
 *
 * - `colour.json`: hex reading and writing, the colour maths, see-through, the percent box, the picker's drags and keys (the
 *   formulas from ColourPicker.tsx, run with the same library calls), the recent list (src/tools/recent.ts), the swatch edits
 *   (the recipes in ColorsPanel.tsx, through the real store) and the fill and outline boxes (src/tools/wells.ts, through the real store).
 * - `tool-options.json`: the slider's maths (src/canvas/controls.tsx), how far the size sliders reach (src/tools/brushRange.ts), the
 *   brush's controls (src/tools/options/BrushOptions.tsx), the saved tool settings (src/tools/settings.ts) and the pen options
 *   (src/tablet/settings.ts, setToolPen).
 * - `layers.json`: scenes run through the real layer edits (src/timeline/ops.ts and src/effects/ops.ts): the document, the
 *   undo and redo lists and the active layer after every action.
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/panels):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/panels.gen.test.ts
 */
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest';
import type { Doc } from '../../src/core/format';
import { setUidSource } from '../../src/core/doc';
import { setChoiceAsker } from '../../src/core/choices';
import { resetStore, setHistorySteps, store } from '../../src/core/store';
import { alphaByte, alphaPercent, hasAlpha, hexToHsv, hsvToHex, hsvToRgb, parseHex, readColourText, rgbToHsv, solidOf, toHex, withAlpha, withAlphaPercent, type HSV } from '../../src/canvas/colors';
import { clampPercent, nudgePercent, parsePercent, swatchesCount, swatchesWhere, tileColumns } from '../../src/canvas/paintKinds';
import { uid } from '../../src/core/doc';
import { activeColor, resetColors, setActiveColor, setActiveNone, shapeColors, swapColors, toggleWell } from '../../src/tools/wells';
import { brushRange, typedSize } from '../../src/tools/brushRange';
import { curvePos, curveValue, keyStep, sliderValueAt } from '../../src/canvas/controls';
import { DEFAULT_TOOL_SETTINGS } from '../../src/tools/settings';
import { cleanPen, DEFAULT_PEN } from '../../src/tablet/settings';
import * as ops from '../../src/timeline/ops';
import * as eops from '../../src/effects/ops';
import { toggleSolo } from '../../src/timeline/layerExtras';
import { BLEND_MODES } from '../../src/effects/model';

const OUT = join(__dirname, '../../native/goldens/panels');
const run = process.env.NATIVE_GOLDENS === '1';

const json = <T>(x: T): T => JSON.parse(JSON.stringify(x));

// ---------------------------------------------------------------------------------------------------------------------
// Colour

function colourGoldens() {
  const texts = ['#ff9e6d', 'FF9E6D', '  #abc  ', '#abcd', '#ff9e6d80', 'ff9e6d80', '#12', '#12345', '#1234567', '#xyz', '', '#', 'red', '#ffff', '#FFFFFF00', ' #00ff00 ', '#ggg111'];
  const parse = texts.map((t) => ({ text: t, parsed: parseHex(t), solid: readColourText(t, false), alpha: readColourText(t, true) }));
  const rgbs: number[][] = [[0, 0, 0], [255, 255, 255], [255, 158, 109], [29, 27, 38], [128, 128, 128], [255, 0, 0], [0, 255, 0], [0, 0, 255], [12, 200, 77], [250, 250, 5], [1, 2, 3], [254, 254, 255]];
  const toHexCases = [...rgbs.map((c) => ({ args: [...c, 255] })), { args: [10, 20, 30, 128] }, { args: [10.5, 20.4, 29.5, 254.5] }, { args: [300, -5, 0, 255] }, { args: [0, 0, 0, 0] }, { args: [255, 255, 255, 254] }].map((c) => ({ args: c.args, hex: toHex(c.args[0], c.args[1], c.args[2], c.args[3]) }));
  const hsv = rgbs.map(([r, g, b]) => {
    const h = rgbToHsv(r, g, b);
    return { rgb: [r, g, b], hsv: h, back: hsvToHex(h), rgbBack: hsvToRgb(h) };
  });
  const hsvIn: HSV[] = [{ h: 0, s: 1, v: 1 }, { h: 60, s: 0.5, v: 0.5 }, { h: 359.9, s: 0.3, v: 0.8 }, { h: -30, s: 1, v: 1 }, { h: 720, s: 0.2, v: 0.2 }, { h: 200, s: 0, v: 0.4 }, { h: 120, s: 1, v: 0 }, { h: 300, s: 0.77, v: 0.91 }];
  const fromHsv = hsvIn.map((h) => ({ hsv: h, rgb: hsvToRgb(h), hex: hsvToHex(h) }));
  const hexes = ['#ff9e6d', '#ff9e6d80', '#000000', '#ffffff00', '#123456', '#abc', 'nope'];
  const alpha = hexes.map((h) => ({ hex: h, byte: alphaByte(h), has: hasAlpha(h), solid: solidOf(h), percent: alphaPercent(h), with: [0, 1, 127.5, 128, 200, 254.4, 254.5, 255, 300, -4].map((a) => withAlpha(h, a)), withPercent: [0, 1, 33, 50, 99, 100, 150, -5].map((p) => withAlphaPercent(h, p)) }));
  const percents = ['50', ' 50 ', '50%', '50 %', '-5', '120', '33.4', '33.5', '1e2', '', '%', 'abc', '--4', '4.', '.5', '1.5.5', '100%'];
  const percent = percents.map((t) => ({ text: t, parsed: parsePercent(t) }));
  const clamp = [-1, 0, 0.4, 0.5, 49.5, 99.5, 100, 100.4, 101].map((n) => ({ n, clamped: clampPercent(n) }));
  const nudge = [[0, 1, false], [0, -1, false], [100, 1, false], [95, 1, true], [5, -1, true], [50, 1, true]].map(([p, d, s]) => ({ pct: p, dir: d, shift: s, result: nudgePercent(p as number, d as 1 | -1, s as boolean) }));

  // The picker: the formulas in ColourPicker.tsx, with the same library calls. State is the hsv and the colour sent out.
  const clamp01 = (n: number) => Math.min(1, Math.max(0, n));
  type PStep = { do: string; x?: number; y?: number; dx?: number; dy?: number; dir?: number; shift?: boolean; pct?: number; hex?: string; to?: string; value?: string; alpha: boolean };
  const pickerRuns = [
    { start: '#ff9e6d', alpha: true, steps: [{ do: 'square', x: 0.5, y: 0.5 }, { do: 'square', x: 1.2, y: -0.3 }, { do: 'hue', x: 0.25 }, { do: 'hue', x: 1 }, { do: 'opacity', x: 0.5 }, { do: 'opacity', x: 0.333 }, { do: 'square', x: 0, y: 1 }, { do: 'hue', x: 0.7 }, { do: 'hex', hex: '#12ab3480' }, { do: 'keySquare', dx: 1, dy: 0 }, { do: 'keySquare', dx: 0, dy: -1, shift: true }, { do: 'keyHue', dir: 1 }, { do: 'keyHue', dir: -1, shift: true }, { do: 'keyOpacity', to: 'less' }, { do: 'keyOpacity', to: 'more', shift: true }, { do: 'keyOpacity', to: 'home' }, { do: 'keyOpacity', to: 'end' }, { do: 'setOpacity', pct: 37.4 }, { do: 'follow', value: '#00ff00' }, { do: 'follow', value: '#000000' }] },
    { start: '#1d1b26', alpha: false, steps: [{ do: 'square', x: 0.9, y: 0.1 }, { do: 'hue', x: 0.5 }, { do: 'square', x: 0.5, y: 1 }, { do: 'hue', x: 0.1 }, { do: 'hex', hex: '#ffffff' }, { do: 'hue', x: 0.3 }, { do: 'keyHue', dir: 1 }, { do: 'follow', value: '#808080' }, { do: 'hue', x: 0.8 }] },
  ].map((r) => {
    let hsv: HSV = hexToHsv(solidOf(r.start)) ?? { h: 0, s: 0, v: 0 };
    let value = r.start;
    const out: unknown[] = [];
    for (const raw of r.steps as Omit<PStep, 'alpha'>[]) {
      const st = { ...raw, alpha: r.alpha };
      const a = r.alpha ? alphaByte(value) : 255;
      const send = (n: HSV, byte = a) => {
        hsv = n;
        const hex = hsvToHex(n);
        value = r.alpha ? withAlpha(hex, byte) : hex;
        return value;
      };
      let sent: string | null = null;
      const pct = Math.round((a / 255) * 100);
      switch (st.do) {
        case 'square': sent = send({ ...hsv, s: st.x!, v: 1 - st.y! }); break;
        case 'hue': sent = send({ ...hsv, h: st.x! * 360 }); break;
        case 'opacity': sent = send(hsv, Math.round(clamp01(st.x!) * 100) * 2.55); break;
        case 'keySquare': { const d = st.shift ? 0.1 : 0.02; sent = send({ ...hsv, s: clamp01(hsv.s + st.dx! * d), v: clamp01(hsv.v + st.dy! * d) }); break; }
        case 'keyHue': sent = send({ ...hsv, h: (hsv.h + st.dir! * (st.shift ? 20 : 4) + 360) % 360 }); break;
        case 'keyOpacity': {
          const step = st.shift ? 10 : 1;
          const next = st.to === 'less' ? pct - step : st.to === 'more' ? pct + step : st.to === 'home' ? 0 : 100;
          sent = send(hsv, (Math.min(100, Math.max(0, next)) / 100) * 255);
          break;
        }
        case 'setOpacity': sent = send(hsv, (clampPercent(st.pct!) / 100) * 255); break;
        case 'hex': sent = send(hexToHsv(st.hex!) ?? hsv, r.alpha ? alphaByte(st.hex!) : 255); break;
        case 'follow': {
          value = st.value!;
          const solid = solidOf(value);
          if (hsvToHex(hsv).toLowerCase() !== solid.toLowerCase()) {
            const next = hexToHsv(solid);
            if (next) hsv = next;
          }
          break;
        }
      }
      out.push({ step: st, hsv, sent, value });
    }
    return { start: r.start, alpha: r.alpha, steps: out };
  });
  const picker = { runs: pickerRuns };
  const columns = [[100, 6], [215, 5], [216, 5], [259, 6], [260, 6], [300, 6], [0, 5], [500, 5], [240, 4]].map(([w, n]) => ({ width: w, tiles: n, columns: tileColumns(w, n) }));

  // The recent list: the real module, fresh each time.
  return (async () => {
    const recentRuns: unknown[] = [];
    const sequences: { saved: unknown; notes: string[] }[] = [
      { saved: undefined, notes: ['#ff0000', '#00ff00', '#FF0000', '#0000ff', '#0000ff', '#00ff0080', '#ABCDEF', '#111111', '#222222', '#333333', '#444444', '#555555', '#666666'] },
      { saved: ['#aaaaaa', 5, '#bbbbbb', null, '#cccccc'], notes: ['#BBBBBB', '#dddddd'] },
      { saved: ['#1', '#2', '#3', '#4', '#5', '#6', '#7', '#8', '#9', '#10'], notes: ['#3'] },
      { saved: { not: 'a list' }, notes: ['#ffffff'] },
    ];
    for (const sq of sequences) {
      localStorage.clear();
      if (sq.saved !== undefined) localStorage.setItem('frameling.recentColors', JSON.stringify(sq.saved));
      vi.resetModules();
      const m = await import('../../src/tools/recent');
      const steps = [{ note: null as string | null, list: [...m.getRecentColors()] }];
      for (const n of sq.notes) {
        m.noteColorUsed(n);
        steps.push({ note: n, list: [...m.getRecentColors()] });
      }
      recentRuns.push({ saved: sq.saved ?? null, steps });
    }
    localStorage.clear();

    // Swatch edits, through the real store (the recipes in ColorsPanel.tsx).
    setUidSource((p) => `${p}1`);
    const s = resetStore(structuredClone({ format: 'frameling', version: 5, id: 'sw', name: 'x', width: 100, height: 100, fps: 12, length: 12, background: '#fff', layers: [{ id: 'L1', name: 'Layer 1', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [] }], drawings: {}, clips: [], markers: [], swatches: [{ id: 's0', name: 'Ink', color: '#1d1b26' }] }) as unknown as Doc);
    const swatchSteps: unknown[] = [];
    const snap = (what: string) => {
      const { done, undone } = s.historyList();
      swatchSteps.push({ what, swatches: json(s.get().doc.swatches), done: done.map((e) => e.label), undone: undone.map((e) => e.label) });
    };
    const add = (color: string) => {
      const has = s.get().doc.swatches.some((x) => x.color.toLowerCase() === color.toLowerCase());
      if (!has) s.update('Add swatch', (d) => void d.swatches.push({ id: uid('s'), name: color, color }));
      return has;
    };
    snap('start');
    const hasA = add('#ff9e6d');
    snap(`add #ff9e6d (already there: ${hasA})`);
    const hasB = add('#FF9E6D');
    snap(`add #FF9E6D (already there: ${hasB})`);
    const hasC = add('#12345680');
    snap(`add #12345680 (already there: ${hasC})`);
    s.update('Rename swatch', (d) => void (d.swatches.find((x) => x.id === 's0')!.name = 'Pen black'));
    snap('rename s0');
    s.update('Remove swatch', (d) => void (d.swatches = d.swatches.filter((x) => x.id !== 's1')));
    snap('remove s1');
    s.undo();
    snap('undo');
    s.undo();
    snap('undo');
    s.redo();
    snap('redo');
    setUidSource(null);
    const swatches = { steps: swatchSteps, where: [0, 1, 5].map((n) => swatchesWhere(n)), count: [0, 1, 2, 10].map((n) => swatchesCount(n)) };

    // The fill and outline boxes, through the real wells code.
    const wellDoc = () => resetStore(structuredClone({ format: 'frameling', version: 5, id: 'w', name: 'x', width: 100, height: 100, fps: 12, length: 12, background: '#fff', layers: [{ id: 'L1', name: 'Layer 1', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [] }], drawings: {}, clips: [], markers: [], swatches: [] }) as unknown as Doc);
    const ws = wellDoc();
    const wellSteps: unknown[] = [];
    const wsnap = (what: string) => {
      const ui = ws.get().ui;
      wellSteps.push({ what, color: ui.color, fillColor: ui.fillColor, strokeOn: ui.strokeOn, activeWell: ui.activeWell, active: activeColor(ui), shapes: shapeColors(ui) });
    };
    wsnap('start');
    setActiveColor('#ff0000'); wsnap('stroke red');
    setActiveColor('#ff0000'); wsnap('stroke red again');
    toggleWell(); wsnap('toggle');
    setActiveColor('#00ff00'); wsnap('fill green');
    setActiveNone(); wsnap('fill none');
    setActiveColor('#0000ff80'); wsnap('fill blue see-through');
    toggleWell(); wsnap('toggle');
    setActiveNone(); wsnap('stroke none');
    wsnap('(read)');
    setActiveColor('#123456'); wsnap('stroke 123456 turns it on');
    swapColors(); wsnap('swap');
    swapColors(); wsnap('swap back');
    toggleWell(); setActiveNone(); wsnap('fill none');
    swapColors(); wsnap('swap with a none fill');
    swapColors(); wsnap('swap again');
    resetColors(); wsnap('reset');
    const wells = { steps: wellSteps, themeFill: '#ffc94a' };

    return { columns, parse, toHex: toHexCases, hsv, fromHsv, alpha, percent, clamp, nudge, picker, recent: recentRuns, swatches, wells };
  })();
}

// ---------------------------------------------------------------------------------------------------------------------
// Tool options

function toolOptionGoldens() {
  const specs = [
    { min: 0, max: 100, step: 1, width: 200, left: 10 },
    { min: 1, max: 880, step: 1, width: 240, left: 0, curve: true },
    { min: 0, max: 1, step: 0.01, width: 180, left: 5 },
    { min: 1, max: 24, step: 1, width: 100, left: 0 },
    { min: 0.5, max: 60, step: 0.5, width: 222, left: 3, curve: true },
  ];
  const xs = [-20, 0, 7, 33, 100, 150, 199, 240, 400];
  const drag: unknown[] = [];
  for (const sp of specs) {
    for (const x of xs) {
      for (const mode of ['plain', 'coarse', 'fine'] as const) {
        const fineStart = { x: sp.left + sp.width * 0.4, value: sp.min + (sp.max - sp.min) * 0.4 };
        const args = { x, left: sp.left, width: sp.width, min: sp.min, max: sp.max, step: sp.step, fine: mode === 'fine' ? fineStart : null, coarse: mode === 'coarse', curve: !!sp.curve };
        drag.push({ args, value: sliderValueAt(args) });
      }
    }
  }
  const curve = [[1, 1, 880], [0, 1, 880], [10, 1, 880], [440, 1, 880], [880, 1, 880], [2000, 1, 880], [5, 5, 5], [3, 1, 10]].map(([v, mn, mx]) => ({ value: v, min: mn, max: mx, pos: curvePos(v, mn, mx), back: curveValue(curvePos(v, mn, mx), mn, mx), at: [0, 0.25, 0.5, 1, 1.5, -1].map((p) => curveValue(p, mn, mx)) }));
  const keys = [[1, 1, false], [100, 1, true], [4000, 1, true], [8, 0.5, true], [3, 1, true], [0, 1, true]].map(([v, st, c]) => ({ value: v, step: st, curve: c, step_: keyStep(v as number, st as number, c as boolean) }));
  const clampTo = (v: number, min: number, max: number) => Math.min(max, Math.max(min, Number(v.toFixed(6))));
  const keyMoves: unknown[] = [];
  for (const [value, step, min, max, curveOn] of [[10, 1, 1, 100, false], [100, 1, 1, 100, false], [100, 1, 1, 880, true], [0.5, 0.5, 0.5, 60, true], [7.3, 0.1, 0, 10, false]] as [number, number, number, number, boolean][]) {
    for (const dir of [1, -1]) {
      for (const [shift, fine] of [[false, false], [true, false], [false, true]]) {
        let result: number | null;
        if (dir > 0 && value >= max) result = null;
        else {
          const one = keyStep(value, step, curveOn);
          const by = shift ? one * 10 : fine ? step / 10 : one;
          result = clampTo(value + dir * by, min, max);
        }
        keyMoves.push({ value, dir, step, min, max, curve: curveOn, shift, fine, result });
      }
    }
  }
  const typedTexts = ['12', ' 12 px', '12.5', '-3', '1e2', 'abc', '', '9999999', '0', '+7', '7-3', '..5', '3.2.1', 'px 5', '1,5'];
  const typed = [[1, 100, 100], [1, 120, 100000], [0, 1, 1]].flatMap(([min, max, tmax]) => typedTexts.map((t) => {
    const n = parseFloat(t.replace(/[^0-9.+-eE]/g, ''));
    return { text: t, min, max, typeMax: tmax, result: Number.isFinite(n) ? clampTo(n, min, Math.max(max, tmax)) : null };
  }));
  const ranges = [[400, 300, 1], [1280, 720, 1], [64, 64, 8], [1, 1, 1], [0, 0, 1], [Number.NaN, 100, 1], [200000, 10, 1], [1280, 720, 0.5], [100, 100, 3]].map(([w, h, p]) => ({ w: Number.isNaN(w) ? null : w, h, pixelSize: p, range: brushRange(w, h, p) }));
  const sizes = [-5, 0, 0.5, 1, 2.4, 2.5, 99999, 100001, 1e9].flatMap((n) => [false, true].map((whole) => ({ n, whole, result: typedSize(n, whole) })));

  // The brush's controls: what each does to the brush settings (BrushOptions.tsx).
  const base = { size: 8, thinning: 0.6, smoothing: 0.5, streamline: 0.5, taperStart: 0, taperEnd: 0, capStart: true, capEnd: true };
  const brushMoves: unknown[] = [];
  for (const v of [0, 1, 25, 50, 99, 100]) brushMoves.push({ do: 'smoothing', v, brush: { ...base, streamline: v / 100, smoothing: v / 100 }, shown: Math.round(v / 100 * 100) });
  for (const on of [true, false]) brushMoves.push({ do: 'pressure', on, brush: { ...base, thinning: on ? 0.6 : 0 } });
  for (const v of [5, 40, 100]) brushMoves.push({ do: 'amount', v, brush: { ...base, thinning: v / 100 } });
  const taper = [0, 1, 30, 120, 2.5].map((v) => ({ v, words: v ? `${v}px` : 'Off' }));

  // The saved tool settings, read the way settings.ts reads them.
  const readSaved = (saved: unknown) => {
    const state: Record<string, unknown> = { ...DEFAULT_TOOL_SETTINGS };
    if (saved && typeof saved === 'object') {
      for (const k of Object.keys(DEFAULT_TOOL_SETTINGS)) {
        const sv = saved as Record<string, unknown>;
        if (k in sv && typeof sv[k] === typeof (DEFAULT_TOOL_SETTINGS as unknown as Record<string, unknown>)[k]) state[k] = sv[k];
        else if (k in sv && sv[k] === null) state[k] = null;
      }
    }
    return { pencilSize: state.pencilSize, eraserSize: state.eraserSize, pencilClean: state.pencilClean };
  };
  const saved = [undefined, {}, { pencilSize: 5, eraserSize: 30, pencilClean: true }, { pencilSize: '5', eraserSize: 'big', pencilClean: 1 }, { pencilSize: 0.5, other: 7 }, [], 'text'].map((sv) => ({ saved: sv ?? null, read: readSaved(sv) }));

  // The pen options: setToolPen then cleanPen.
  const pen = (id: string, patch: Record<string, unknown>) => {
    const cur = DEFAULT_PEN;
    const next = 'stabilizer' in patch ? { ...patch, stabSet: true } : patch;
    const cleaned = cleanPen({ ...cur, tools: { ...cur.tools, [id]: { ...(cur.tools as unknown as Record<string, object>)[id], ...next } } } as never);
    return { id, patch, tool: (cleaned.tools as never as Record<string, unknown>)[id] };
  };
  const penMoves = [pen('brush', { stabilizer: 40 }), pen('brush', { stabilizer: 0 }), pen('brush', { stabilizer: 150 }), pen('brush', { stabilizer: 33.6 }), pen('pencil', { size: true, opacity: true }), pen('eraser', { size: true }), pen('brush', { tilt: true }), pen('brush', { stabMode: 'average' }), pen('pencil', { stabMode: 'string', stabilizer: 7 }), pen('brush', { flow: true })];
  const blends = BLEND_MODES.map((b) => ({ mode: b.mode, label: b.label, term: b.term }));
  return { drag, curve, keys, keyMoves, typed, ranges, sizes, brushMoves, taper, saved, penMoves, blends };
}

// ---------------------------------------------------------------------------------------------------------------------
// Layers

const vec = (id: string, name: string, extra: Record<string, unknown> = {}) => ({ id, name, kind: 'vector', visible: true, locked: false, opacity: 1, cels: [], ...extra });
const cel = (id: string, drawingId: string, start: number, length: number) => ({ id, drawingId, start, length });
const shapes = (n: number, tag: string) => Array.from({ length: n }, (_, i) => ({ id: `${tag}s${i}`, type: 'stroke', points: [0, 0, 10, 10 + i], color: '#000000', width: 3 }));

function layersDoc(withFolders: boolean): Doc {
  const layers = [
    vec('L1', 'Background', { cels: [cel('c1', 'd1', 0, 12)] }),
    vec('L2', 'Lines', { cels: [cel('c2', 'd2', 0, 6), cel('c3', 'd3', 6, 6)], ...(withFolders ? { folder: 'F1' } : {}) }),
    vec('L3', 'Colour', { cels: [cel('c4', 'd4', 0, 12)], ...(withFolders ? { folder: 'F2' } : {}) }),
    { id: 'L4', name: 'Pixels', kind: 'pixel', pixelSize: 4, visible: true, locked: false, opacity: 0.5, cels: [] },
    vec('L5', 'Top', { cels: [cel('c5', 'd5', 0, 12)] }),
  ];
  return {
    format: 'frameling', version: 5, id: 'ld', name: 'Layers run', width: 400, height: 300, fps: 12, length: 12, background: '#ffffff',
    layers,
    ...(withFolders ? { folders: { F1: { id: 'F1', name: 'Folder 1', visible: true, opacity: 1 }, F2: { id: 'F2', name: 'Inner', visible: true, opacity: 0.8, parent: 'F1' } } } : {}),
    drawings: { d1: { id: 'd1', kind: 'vector', shapes: shapes(2, 'a') }, d2: { id: 'd2', kind: 'vector', shapes: shapes(1, 'b') }, d3: { id: 'd3', kind: 'vector', shapes: shapes(3, 'c') }, d4: { id: 'd4', kind: 'vector', shapes: shapes(1, 'd') }, d5: { id: 'd5', kind: 'vector', shapes: [{ id: 'ts', type: 'text', text: 'hi', onPath: { source: 'es0' } }, ...shapes(1, 'e')] } },
    clips: [], markers: [], swatches: [],
  } as unknown as Doc;
}

const oneLayerDoc = (): Doc => ({ ...layersDoc(false), layers: [vec('L1', 'Only', { cels: [cel('c1', 'd1', 0, 12)] })], drawings: { d1: { id: 'd1', kind: 'vector', shapes: shapes(1, 'a') } } }) as unknown as Doc;

type Act =
  | { do: 'addVector'; above?: string | null }
  | { do: 'addPixel'; above?: string | null; size?: number }
  | { do: 'delete'; id?: string }
  | { do: 'duplicate'; id?: string }
  | { do: 'rename'; id: string; name: string }
  | { do: 'reorder'; id: string; to: number }
  | { do: 'step'; id: string; dir: 'up' | 'down' }
  | { do: 'visible'; id: string; on: boolean }
  | { do: 'locked'; id: string; on: boolean }
  | { do: 'opacity'; id: string; value: number }
  | { do: 'onion'; id: string; on: boolean }
  | { do: 'solo'; id: string }
  | { do: 'blend'; layer?: string; folder?: string; mode: string }
  | { do: 'renameFolder'; id: string; name: string }
  | { do: 'folderVisible'; id: string; on: boolean }
  | { do: 'folderOpacity'; id: string; value: number }
  | { do: 'moveNode'; drag: { layer: string } | { folder: string }; target: { layer: string } | { folder: string }; where: 'above' | 'below' | 'into' | 'into-bottom' }
  | { do: 'ui'; patch: Record<string, unknown> }
  | { do: 'undo' }
  | { do: 'redo' };

interface LScene { name: string; doc: Doc; actions: Act[] }

function layerScenes(): LScene[] {
  const out: LScene[] = [];
  const add = (name: string, doc: Doc, actions: Act[]) => out.push({ name, doc, actions });
  add('add', layersDoc(false), [
    { do: 'ui', patch: { activeLayerId: 'L2' } },
    { do: 'addVector' }, { do: 'addPixel' }, { do: 'addVector', above: null }, { do: 'addPixel', above: 'L4' }, { do: 'addPixel', above: 'L1', size: 2 }, { do: 'addVector', above: 'L5' },
    { do: 'undo' }, { do: 'undo' }, { do: 'redo' },
  ]);
  add('add-to-empty-selection', layersDoc(false), [{ do: 'ui', patch: { activeLayerId: null } }, { do: 'addVector' }, { do: 'addPixel' }, { do: 'addPixel' }]);
  add('switches', layersDoc(false), [
    { do: 'rename', id: 'L1', name: '  Sky  ' }, { do: 'rename', id: 'L1', name: 'Sky' }, { do: 'rename', id: 'L2', name: '   ' }, { do: 'rename', id: 'nope', name: 'x' },
    { do: 'visible', id: 'L2', on: false }, { do: 'visible', id: 'L2', on: false }, { do: 'visible', id: 'L2', on: true },
    { do: 'locked', id: 'L3', on: true }, { do: 'locked', id: 'L3', on: false }, { do: 'locked', id: 'L5', on: true },
    { do: 'opacity', id: 'L1', value: 0.8 }, { do: 'opacity', id: 'L1', value: 0.6 }, { do: 'opacity', id: 'L1', value: 0.4 }, { do: 'opacity', id: 'L1', value: 1.5 }, { do: 'opacity', id: 'L1', value: 1.5 }, { do: 'opacity', id: 'L2', value: -1 },
    { do: 'undo' }, { do: 'undo' }, { do: 'redo' },
  ]);
  add('onion-and-solo', layersDoc(false), [
    { do: 'onion', id: 'L2', on: false }, { do: 'onion', id: 'L2', on: false }, { do: 'onion', id: 'L2', on: true },
    { do: 'visible', id: 'L3', on: false },
    { do: 'solo', id: 'L2' }, { do: 'solo', id: 'L2' }, { do: 'solo', id: 'L4' }, { do: 'solo', id: 'L5' }, { do: 'undo' }, { do: 'undo' }, { do: 'redo' },
  ]);
  add('delete', layersDoc(false), [
    { do: 'ui', patch: { activeLayerId: 'L3' } },
    { do: 'delete', id: 'L2' }, { do: 'delete' }, { do: 'delete', id: 'L5' }, { do: 'delete', id: 'nope' },
    { do: 'undo' }, { do: 'undo' }, { do: 'redo' }, { do: 'redo' },
  ]);
  add('delete-last', oneLayerDoc(), [{ do: 'delete' }, { do: 'delete', id: 'L1' }, { do: 'duplicate' }, { do: 'delete', id: 'L1' }, { do: 'delete', id: 'L1' }]);
  add('duplicate', layersDoc(false), [
    { do: 'ui', patch: { activeLayerId: 'L2' } },
    { do: 'duplicate' }, { do: 'duplicate', id: 'L5' }, { do: 'duplicate', id: 'L4' }, { do: 'duplicate', id: 'nope' },
    { do: 'undo' }, { do: 'redo' },
  ]);
  add('reorder', layersDoc(false), [
    { do: 'reorder', id: 'L1', to: 3 }, { do: 'reorder', id: 'L1', to: 3 }, { do: 'reorder', id: 'L5', to: 0 }, { do: 'reorder', id: 'L2', to: 99 }, { do: 'reorder', id: 'L3', to: -4 }, { do: 'reorder', id: 'L3', to: 1.5 },
    { do: 'step', id: 'L1', dir: 'up' }, { do: 'step', id: 'L1', dir: 'down' }, { do: 'step', id: 'L1', dir: 'down' }, { do: 'step', id: 'L5', dir: 'up' },
    { do: 'undo' }, { do: 'undo' }, { do: 'redo' },
  ]);
  add('blend-and-folders', layersDoc(true), [
    { do: 'blend', layer: 'L2', mode: 'multiply' }, { do: 'blend', layer: 'L2', mode: 'multiply' }, { do: 'blend', layer: 'L2', mode: 'normal' }, { do: 'blend', layer: 'L1', mode: 'screen' }, { do: 'blend', folder: 'F1', mode: 'overlay' }, { do: 'blend', folder: 'F1', mode: 'normal' }, { do: 'blend', layer: 'L1', mode: 'linear-dodge' },
    { do: 'renameFolder', id: 'F1', name: ' Characters ' }, { do: 'renameFolder', id: 'F1', name: 'Characters' }, { do: 'renameFolder', id: 'F2', name: '' },
    { do: 'folderVisible', id: 'F2', on: false }, { do: 'folderVisible', id: 'F2', on: false }, { do: 'folderVisible', id: 'F2', on: true },
    { do: 'folderOpacity', id: 'F1', value: 0.5 }, { do: 'folderOpacity', id: 'F1', value: 0.25 }, { do: 'folderOpacity', id: 'F1', value: 3 },
    { do: 'undo' }, { do: 'undo' }, { do: 'redo' },
  ]);
  // The drags: every kind of drop, and the refusals.
  const drags: Act[] = [
    { do: 'moveNode', drag: { layer: 'L5' }, target: { layer: 'L1' }, where: 'below' },
    { do: 'moveNode', drag: { layer: 'L5' }, target: { layer: 'L1' }, where: 'below' },
    { do: 'moveNode', drag: { layer: 'L5' }, target: { layer: 'L2' }, where: 'above' },
    { do: 'moveNode', drag: { layer: 'L1' }, target: { folder: 'F1' }, where: 'into' },
    { do: 'moveNode', drag: { layer: 'L4' }, target: { folder: 'F2' }, where: 'into-bottom' },
    { do: 'moveNode', drag: { layer: 'L1' }, target: { layer: 'L1' }, where: 'above' },
    { do: 'moveNode', drag: { layer: 'L1' }, target: { layer: 'L2' }, where: 'into' },
    { do: 'moveNode', drag: { folder: 'F1' }, target: { folder: 'F2' }, where: 'into' },
    { do: 'moveNode', drag: { folder: 'F1' }, target: { layer: 'L1' }, where: 'above' },
    { do: 'moveNode', drag: { folder: 'F2' }, target: { layer: 'L5' }, where: 'above' },
    { do: 'moveNode', drag: { folder: 'F2' }, target: { folder: 'F1' }, where: 'below' },
    { do: 'moveNode', drag: { layer: 'L3' }, target: { folder: 'F2' }, where: 'below' },
    { do: 'undo' }, { do: 'undo' }, { do: 'redo' },
    { do: 'reorder', id: 'L2', to: 4 }, { do: 'reorder', id: 'L3', to: 0 }, { do: 'delete', id: 'L2' }, { do: 'delete', id: 'L3' },
  ];
  add('drags-with-folders', layersDoc(true), drags);
  add('drags-plain', layersDoc(false), [
    { do: 'moveNode', drag: { layer: 'L1' }, target: { layer: 'L5' }, where: 'above' },
    { do: 'moveNode', drag: { layer: 'L4' }, target: { layer: 'L2' }, where: 'below' },
    { do: 'moveNode', drag: { layer: 'L3' }, target: { layer: 'L3' }, where: 'below' },
    { do: 'moveNode', drag: { layer: 'L3' }, target: { layer: 'L4' }, where: 'above' },
  ]);
  return out;
}

function snapshot(res: unknown) {
  const s = store();
  const { done, undone } = s.historyList();
  const st = s.get();
  return { doc: json(st.doc), done: done.map((e) => e.label), undone: undone.map((e) => e.label), activeLayerId: st.ui.activeLayerId, result: res };
}

function runLayerScene(sc: LScene) {
  let n = 0;
  setUidSource((p) => `${p}${++n}`);
  setHistorySteps(300);
  const s = resetStore(structuredClone(sc.doc));
  const after: unknown[] = [];
  const outcome = (o: { ok: boolean; reason?: string; id?: string }) => ({ ok: o.ok, reason: o.reason ?? null, id: o.id ?? null });
  try {
    for (const a of sc.actions) {
      let res: unknown = null;
      switch (a.do) {
        case 'addVector': res = outcome(ops.addVectorLayer(a.above)); break;
        case 'addPixel': res = outcome(ops.addPixelLayer(a.above, a.size)); break;
        case 'delete': res = outcome(ops.deleteLayer(a.id)); break;
        case 'duplicate': res = outcome(ops.duplicateLayer(a.id)); break;
        case 'rename': res = outcome(ops.renameLayer(a.id, a.name)); break;
        case 'reorder': res = outcome(ops.reorderLayer(a.id, a.to)); break;
        case 'step': res = outcome(ops.stepLayer(a.dir, a.id)); break;
        case 'visible': res = outcome(ops.setLayerVisible(a.id, a.on)); break;
        case 'locked': res = outcome(ops.setLayerLocked(a.id, a.on)); break;
        case 'opacity': res = outcome(ops.setLayerOpacity(a.id, a.value)); break;
        case 'onion': res = outcome(ops.setLayerOnion(a.id, a.on)); break;
        case 'solo': toggleSolo(a.id); break;
        case 'blend': res = eops.setBlend(a.layer ? { layer: a.layer } : { folder: a.folder! }, a.mode as never); break;
        case 'renameFolder': res = eops.renameFolder(a.id, a.name); break;
        case 'folderVisible': res = eops.setFolderVisible(a.id, a.on); break;
        case 'folderOpacity': res = eops.setFolderOpacity(a.id, a.value); break;
        case 'moveNode': res = eops.moveNode(a.drag, a.target, a.where); break;
        case 'ui': s.setUi(a.patch as never); break;
        case 'undo': s.undo(); break;
        case 'redo': s.redo(); break;
      }
      after.push(snapshot(res));
    }
  } finally {
    setUidSource(null);
  }
  return { name: sc.name, doc: sc.doc, actions: sc.actions, after };
}

describe('native panels goldens', () => {
  beforeAll(() => {
    setChoiceAsker(null);
  });
  afterAll(() => {
    setUidSource(null);
  });
  it.skipIf(!run)('writes the panels reference runs', async () => {
    rmSync(OUT, { recursive: true, force: true });
    mkdirSync(OUT, { recursive: true });
    const colour = await colourGoldens();
    const tool = toolOptionGoldens();
    const scenes = layerScenes().map(runLayerScene);
    writeFileSync(join(OUT, 'colour.json'), JSON.stringify(colour) + '\n');
    writeFileSync(join(OUT, 'tool-options.json'), JSON.stringify(tool) + '\n');
    writeFileSync(join(OUT, 'layers.json'), JSON.stringify({ scenes }) + '\n');
    // Guards: the runs did something.
    expect(colour.picker.runs[0].steps.length).toBeGreaterThan(10);
    expect(scenes.every((s) => s.after.length > 2)).toBe(true);
    const labels = new Set(scenes.flatMap((s) => (s.after as { done: string[] }[]).flatMap((a) => a.done)));
    for (const l of ['Add vector layer', 'Add pixel layer', 'Delete layer', 'Duplicate layer', 'Rename layer', 'Move layer', 'Show layer', 'Hide layer', 'Change layer opacity', 'Rename folder']) expect(labels.has(l), l).toBe(true);
  });
});
