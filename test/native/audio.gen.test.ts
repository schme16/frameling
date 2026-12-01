// @vitest-environment jsdom
/**
 * Reference runs for the native (Rust) sound and lip sync: today's TypeScript, written to native/goldens/audio/.
 *
 * - units.json.gz: the pure functions called with plain numbers and words: { group, fn, args, ret }. Typed arrays come out as
 *   plain arrays, and `Infinity` as the text "Infinity".
 * - analysis.json.gz: the listening part on three fixed clips (`test/lipsync/fixtures/*.wav` and the help clip): for each one
 *   its rate and length, how many steps it has, every fifth step's measurements, every step's odds, and the mouths for each
 *   frame rate with and without the typed line.
 * - apply.json.gz: `applyMouths` and `setMouthAt` on a small mouth drawing, the document after each step.
 * - small-sound.frameling and .loaded.json: a drawing with two sounds as today's saver writes it, and what today's loader reads from it.
 * - ops.json.gz: the sound actions through the real store (add, move, volume, mute, rename, remove, undo, redo): the sounds,
 *   the length and the Undo and Redo words after each step.
 *
 * Ids made while running come from a counter, `${prefix}#${n}`, started again for every script.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/audio.gen.test.ts
 */
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, it, vi } from 'vitest';
import { newDoc, setUidSource } from '../../src/core/doc';
import type { Doc, Layer, VectorDrawing } from '../../src/core/format';
import { audibleClips, clipEnd, clipFrames, clipGain, clipOffset, mimeFor, soundName } from '../../src/audio/clips';
import { planVoices } from '../../src/audio/engine';
import { frameSlice } from '../../src/audio/export';
import { planMix } from '../../src/audio/mix';
import { columnPeaks, computePeaks, displayGain } from '../../src/audio/peaks';
import { alignLine, blendAligned } from '../../src/lipsync/align';
import { DEFAULT_TUNING, guessMouths, holdAtLeast, poolSteps, smoothPath, toMono } from '../../src/lipsync/analysis';
import { applyMouths, setMouthAt } from '../../src/lipsync/apply';
import { CHART, frameForMouth, mouthForLabel, normLabel, type Mouth } from '../../src/lipsync/chart';
import { classifySteps } from '../../src/lipsync/classify';
import { expectedFromText } from '../../src/lipsync/dict';
import { measureSteps, stepCount, stepRows } from '../../src/lipsync/dsp';
import { lineMouths, wordMouths } from '../../src/lipsync/text';
import { numberWords, spokenWords } from '../../src/lipsync/words';
import { cleanLabels } from '../../src/lipsync/NameFrames';
import { soundFrames } from '../../src/lipsync/run';
import { seeded } from './geomShared';

const OUT = join(__dirname, '../../native/goldens/audio');
const run = process.env.NATIVE_GOLDENS === '1';

function plain<T>(v: T): any {
  const text = JSON.stringify(v, (_k, x) => {
    if (x instanceof Float32Array || x instanceof Float64Array || x instanceof Uint8Array || x instanceof Int16Array) return Array.from(x);
    if (typeof x === 'number' && !Number.isFinite(x)) return String(x);
    return x;
  });
  return text === undefined ? null : JSON.parse(text);
}

function write(name: string, data: unknown): void {
  mkdirSync(OUT, { recursive: true });
  writeFileSync(join(OUT, name), gzipSync(JSON.stringify(data)));
}

function fnv(bytes: ArrayLike<number>): string {
  let h = 0x811c9dc5;
  for (let i = 0; i < bytes.length; i++) {
    h ^= bytes[i];
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return h.toString(16).padStart(8, '0');
}

/** Rounds to 6 places, which is more than the comparisons need, so the files stay small. */
const r6 = (a: ArrayLike<number>): number[] => Array.from(a, (v) => Math.round(v * 1e6) / 1e6);

// ---------------------------------------------------------------- the pure functions

function units(): any[] {
  const out: any[] = [];
  const add = (group: string, fn: string, args: unknown, ret: unknown) => out.push({ group, fn, args: plain(args), ret: plain(ret) });
  const rnd = seeded(11);

  const clip = (id: string, extra: object = {}) => ({ id, name: id, start: 0, data: new Uint8Array([1]), mime: 'audio/wav', duration: 2, ...extra });
  for (const [dur, fps] of [[2, 24], [2.01, 24], [0, 12], [undefined, 12], [0.01, 24], [3.5, 8], [1.0000000001, 24]] as const) add('clips', 'clipFrames', { duration: dur, fps }, clipFrames({ duration: dur }, fps));
  for (const [start, dur, fps] of [[10, 1, 12], [-4, 2, 24], [0, undefined, 24]] as const) add('clips', 'clipEnd', { start, duration: dur, fps }, clipEnd({ start, duration: dur }, fps));
  for (const [start, frame, fps] of [[12, 36, 24], [12, 0, 24], [-3, 5, 8]] as const) add('clips', 'clipOffset', { start, frame, fps }, clipOffset({ start }, frame, fps));
  for (const c of [{}, { volume: 0.3 }, { volume: 3 }, { volume: -1 }, { volume: 0.5, muted: true }, { volume: NaN }, { muted: false }]) add('clips', 'clipGain', c, clipGain(c as any));
  add('clips', 'audibleClips', { clips: [clip('a'), clip('b', { muted: true }), clip('c', { volume: 0 }), clip('d', { volume: 0.2 })].map(({ data: _d, ...c }) => c) }, audibleClips([clip('a'), clip('b', { muted: true }), clip('c', { volume: 0 }), clip('d', { volume: 0.2 })]).map((c) => c.id));
  for (const [n, t] of [['x.MP3', ''], ['x.wav', 'audio/x-wav'], ['voice.m4a', ''], ['voice.OGG', 'application/ogg'], ['noext', ''], ['a.b.c.flac', ''], ['clip.webm', ''], ['song.opus', ''], ['weird.xyz', '']] as const) add('clips', 'mimeFor', { name: n, type: t }, mimeFor(n, t));
  for (const n of ['my.voice.take2.mp3', 'plain', '.hidden', 'a b.wav', 'x.']) add('clips', 'soundName', { name: n }, soundName(n));

  // Peaks.
  const chan = (n: number, k: number) => Array.from({ length: n }, (_, i) => Math.sin(i * k) * (0.2 + 0.7 * rnd()) * (i % 97 < 40 ? 1 : 0.1));
  for (const [n, rate, per, ch] of [[4800, 48000, 400, 2], [44100, 44100, 400, 1], [1000, 8000, 400, 2], [0, 48000, 400, 1], [9999, 22050, 100, 2]] as const) {
    const channels = Array.from({ length: ch }, (_, c) => chan(n, 0.01 + c * 0.003));
    const peaks = computePeaks(channels, rate, per);
    add('peaks', 'computePeaks', { channels: channels.map(r6), rate, per }, peaks);
    add('peaks', 'displayGain', { peaks: Array.from(peaks) }, displayGain(peaks));
    for (const [t0, spp, w] of [[0, 0.01, 30], [0.05, 0.002, 40], [0.1, 0.0005, 20], [100, 0.01, 5]] as const) add('peaks', 'columnPeaks', { peaks: Array.from(peaks), t0, secPerPx: spp, width: w, perSecond: per }, columnPeaks(peaks, t0, spp, w, per));
  }
  add('peaks', 'displayGain', { peaks: [0, 0, 0] }, displayGain(new Uint8Array(3)));
  add('peaks', 'displayGain', { peaks: [255, 10] }, displayGain(Uint8Array.from([255, 10])));
  add('peaks', 'displayGain', { peaks: [30, 10] }, displayGain(Uint8Array.from([30, 10])));

  // What plays from a frame, and the export's mix plan.
  const dur = (c: any) => c.duration ?? 0;
  const set = [clip('a', { start: 10 }), clip('b', { start: 30, duration: 1 }), clip('c', { start: -12, duration: 3 }), clip('d', { muted: true }), clip('e', { duration: 0 }), clip('f', { start: 0, volume: 0.25 })];
  const strip = set.map(({ data: _d, ...c }) => c);
  for (const [fps, frame] of [[24, 0], [24, 34], [24, 6], [24, 100], [12, 40], [8, 3]] as const) {
    add('voices', 'planVoices', { clips: strip, fps, frame }, planVoices(set as any, fps, frame, dur).map((p) => ({ id: p.clip.id, delay: p.delay, offset: p.offset })));
  }
  for (const [fps, start, count] of [[24, 0, 48], [24, 12, 24], [12, 30, 10], [24, -5, 20], [24, 200, 10], [24, 0, 1]] as const) {
    add('mix', 'planMix', { clips: strip, fps, start, count }, planMix(set as any, fps, start, count, dur).map((p) => ({ id: p.clip.id, when: p.when, offset: p.offset, length: p.length, gain: p.gain })));
  }
  for (const [i, count, fps, rate, total] of [[0, 10, 24, 48000, 20000], [9, 10, 24, 48000, 20000], [4, 10, 12, 44100, 30000], [3, 10, 24, 48000, 1000]] as const) add('mix', 'frameSlice', { i, count, fps, rate, total }, frameSlice(i, count, fps, rate, total));

  // The chart.
  const labelSets = [CHART.map((m) => m.label), ['A', 'E', 'O'], ['x', 'a', 'b', 'c'], ['Rest', 'ai', 'ee', 'oh', 'oo', 'mbp', 'fv', 'l', 'w', 'cons'], []];
  for (const labels of labelSets) for (const m of CHART) add('chart', 'frameForMouth', { labels, mouth: m.id }, frameForMouth(labels, m.id));
  for (const l of ['Rest', 'A I', 'a', 'M B P', 'mbp', 'closed', 'Other', 'cdgknrstyz', 'zzz', '', 'W Q', 'th', 'x']) {
    add('chart', 'mouthForLabel', { label: l }, mouthForLabel(l));
    add('chart', 'normLabel', { label: l }, normLabel(l));
  }
  for (const l of [[' a ', 'b', '', ''], ['', ''], ['A', '', 'E'], ['x']]) add('chart', 'cleanLabels', { labels: l }, cleanLabels(l) ?? null);
  for (const [start, d, fps, len] of [[0, 2, 24, 48], [10, 2, 24, 48], [-12, 2, 24, 48], [40, 2, 24, 48], [60, 1, 24, 48], [0, 0, 24, 48], [0, 5, 12, 10]] as const) add('run', 'soundFrames', { start, duration: d, fps, length: len }, soundFrames({ start, duration: d }, fps, len));

  // Typed words.
  const words = ['hello', 'the', 'through', 'cough', 'laugh', 'nation', 'vision', 'phone', 'ring', 'thumb', 'lamb', 'knight', 'write', 'queen', 'when', 'beautiful', 'rhythm', 'you', 'yes', 'my', 'fire', 'cure', 'moon', 'coat', 'boy', 'aw', 'eye', 'ee', 'a', 'x', 'strength', 'quiet', 'bubble', 'happy', 'give', 'cake', 'size', 'late', 'mate', 'ball'];
  for (const w of words) add('text', 'wordMouths', { word: w }, wordMouths(w));
  for (const l of ['Hello there, my friend!', "Don't you worry, I'm fine", 'It was 1999 and 42 dogs', 'Rain, rain; go away.', '', '   ', 'wh-what? no!']) add('text', 'lineMouths', { text: l }, lineMouths(l));
  for (const d of ['0', '7', '13', '20', '42', '100', '101', '999', '1000', '1999', '2005', '2020', '2100', '1,000', '3500000', '12345678901', '007', '1234567890123']) add('words', 'numberWords', { digits: d }, numberWords(d.replace(/,/g, '')));
  for (const t of ['hello', 'Hello', '42', '3.5', '1,000', '2nd', '3rd', '21st', '11th', '12th', '100th', '5th', '9th', '80th', '0.25']) add('words', 'spokenWords', { token: t }, spokenWords(t));
  return out;
}

// ---------------------------------------------------------------- numbers that need the pronunciation list (async)

async function lines(): Promise<any[]> {
  const out: any[] = [];
  for (const t of ['Hello there, my friend!', "Don't you worry, I'm fine", 'It was 1999 and 42 dogs', 'The moon rose slowly over the quiet hills', 'running jumping played boxes cats happily darkness', "can't won't shan't let's you're they're", 'xyzzy plugh', '3rd place, 21st century and 1,000 ideas', 'Aaron’s café']) {
    out.push({ text: t, expected: await expectedFromText(t) });
  }
  return out;
}

// ---------------------------------------------------------------- the listening part

function readWav(path: string): { samples: Float32Array; rate: number } {
  const b = readFileSync(path);
  const rate = b.readUInt32LE(24);
  const n = (b.length - 44) / 2;
  const samples = new Float32Array(n);
  for (let i = 0; i < n; i++) samples[i] = b.readInt16LE(44 + i * 2) / 32768;
  return { samples, rate };
}

const CLIPS: { name: string; path: string; text: string }[] = [
  { name: 'moon-slt', path: join(__dirname, '../lipsync/fixtures/moon-slt.wav'), text: 'The moon rose slowly over the quiet hills' },
  { name: 'moon-espeak', path: join(__dirname, '../lipsync/fixtures/moon-espeak.wav'), text: 'The moon rose slowly over the quiet hills' },
  { name: 'hello-speech', path: join(__dirname, '../../scripts/docs/help/assets/hello-speech.wav'), text: 'Hello there' },
];

async function analysis(): Promise<any[]> {
  const out: any[] = [];
  for (const c of CLIPS) {
    const { samples, rate } = readWav(c.path);
    const steps = stepCount(samples.length, rate);
    const feats = measureSteps(samples, rate, 0, steps);
    const rows = stepRows(feats);
    const { odds, classes } = classifySteps(rows);
    const expected = await expectedFromText(c.text);
    const cases: any[] = [];
    for (const fps of [12, 24]) {
      const frames = Math.ceil((samples.length / rate) * fps) + 2;
      for (const withText of [false, true]) {
        cases.push({ fps, frames, text: withText ? c.text : '', mouths: guessMouths(samples, rate, fps, frames, withText ? { expected } : {}) });
      }
    }
    const frames = Math.ceil((samples.length / rate) * 24);
    cases.push({ fps: 24, frames, text: '', minHold: 1, lead: 2, mouths: guessMouths(samples, rate, 24, frames, { minHold: 1, lead: 2 }) });
    cases.push({ fps: 24, frames, text: c.text, minHold: 3, textWeight: 0.7, mouths: guessMouths(samples, rate, 24, frames, { minHold: 3, expected, tune: { textWeight: 0.7, switchCost: 1.4 } }) });
    out.push({
      name: c.name,
      rate,
      length: samples.length,
      sum: Math.round(Array.from(samples).reduce((s, v) => s + v, 0) * 1e6) / 1e6,
      steps,
      feats: { count: feats.length, level: r6(feats.map((f) => f.level)), voicing: r6(feats.map((f) => f.voicing)), f1: r6(feats.map((f) => f.f1)), f2: r6(feats.map((f) => f.f2)) },
      rows: rows.map((row, i) => (i % 5 === 0 ? r6(row) : null)),
      odds: odds.map(r6),
      classes,
      text: c.text,
      expected,
      cases,
    });
  }
  // A made-up signal too: bursts of tone and hiss with silence between, stereo folded to mono.
  const rate = 48000;
  const n = rate * 2;
  const rnd = seeded(5);
  const left = new Float32Array(n);
  const right = new Float32Array(n);
  for (let i = 0; i < n; i++) {
    const t = i / rate;
    const burst = Math.sin(t * 9) > 0.1 ? 1 : 0;
    const tone = Math.sin(2 * Math.PI * 140 * t) * 0.5 + Math.sin(2 * Math.PI * 700 * t) * 0.25 + Math.sin(2 * Math.PI * 1800 * t) * 0.1;
    left[i] = burst * (t < 1 ? tone : (rnd() - 0.5) * 0.4);
    right[i] = left[i] * 0.5;
  }
  const mono = toMono([left, right]);
  const feats = measureSteps(mono, rate, 0, stepCount(mono.length, rate));
  const rows = stepRows(feats);
  const synth = { name: 'synthetic', rate, length: n, steps: feats.length, mono: r6(mono.subarray(0, 4800)), rows: rows.map((row, i) => (i % 5 === 0 ? r6(row) : null)), cases: [] as any[] };
  for (const fps of [12, 24]) {
    const frames = Math.ceil(2 * fps);
    synth.cases.push({ fps, frames, text: '', mouths: guessMouths(mono, rate, fps, frames) });
  }
  return [...out, synth];
}

/** Steps of the smoothing and pooling pieces on made-up odds. */
function pieces(): any[] {
  const out: any[] = [];
  const rnd = seeded(23);
  const classes = CHART.map((m) => m.id);
  const oddsOf = (n: number, sharp: number): Float32Array[] =>
    Array.from({ length: n }, () => {
      const row = new Float32Array(classes.length);
      let s = 0;
      for (let c = 0; c < row.length; c++) s += row[c] = Math.pow(rnd(), sharp);
      for (let c = 0; c < row.length; c++) row[c] /= s;
      return row;
    });
  for (const [n, sharp, cost, hold, free] of [[30, 3, 0.8, 2, 5], [50, 6, 1.5, 3, 5], [12, 1, 0.2, 1, -1], [1, 2, 0.8, 2, 5], [0, 2, 0.8, 2, 5], [40, 4, 0.8, 4, -1]] as const) {
    const odds = oddsOf(n, sharp);
    out.push({ fn: 'smoothPath', odds: odds.map(r6), cost, hold, free, ret: smoothPath(odds, cost, hold, free) });
  }
  for (const [steps, fps, frames] of [[100, 24, 20], [100, 12, 30], [37, 24, 9], [10, 30, 12]] as const) {
    const odds = oddsOf(steps, 3);
    out.push({ fn: 'poolSteps', odds: odds.map(r6), fps, frames, boosts: { MBP: 2, FV: 1.2 }, ret: poolSteps(odds, fps, frames, { MBP: 2, FV: 1.2 }, classes).map(r6) });
  }
  for (const seed of [1, 2, 3]) {
    const r = seeded(seed);
    const mouths: Mouth[] = [];
    for (let i = 0; i < 60; i++) mouths.push(classes[Math.floor(r() * (i % 7 < 3 ? 3 : 10))]);
    for (const min of [1, 2, 3, 5]) out.push({ fn: 'holdAtLeast', mouths, min, ret: holdAtLeast(mouths, min) });
  }
  for (const [n, sharp, lineText] of [[120, 4, 'hello there my friend'], [60, 3, 'the moon'], [200, 5, 'a b c d e f g'], [3, 2, 'hello']] as const) {
    const odds = oddsOf(n, sharp);
    const expected = lineMouths(lineText);
    const aligned = alignLine(odds, classes, expected);
    out.push({ fn: 'alignLine', odds: odds.map(r6), expected, ret: aligned, blended: aligned ? blendAligned(odds, classes, aligned, DEFAULT_TUNING.textWeight).map(r6) : null });
  }
  out.push({ fn: 'alignLine', odds: [], expected: lineMouths('hi'), ret: null, blended: null });
  out.push({ fn: 'alignLine', odds: oddsOf(5, 2).map(r6), expected: [], ret: null, blended: null });
  return out;
}

// ---------------------------------------------------------------- mouths on a layer

/** A tiny mouth: a symbol with the chart's frame names and a head layer, one mouth layer holding the symbol. */
function mouthDoc(length = 24): Doc {
  const doc = newDoc({ name: 'Mouth', width: 200, height: 160, fps: 12, length });
  const symLayer: Layer = { id: 'sl', name: 'Mouth shapes', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [] } as any;
  CHART.forEach((m, i) => {
    const d: VectorDrawing = { id: `sd${i}`, kind: 'vector', shapes: [{ id: `ss${i}`, type: 'fill', paths: [], color: '#aa3355', opacity: 1 } as any] };
    doc.drawings[d.id] = d;
    symLayer.cels.push({ id: `sc${i}`, start: i, length: 1, drawingId: d.id });
  });
  doc.symbols = { sym: { id: 'sym', name: 'Mouth', layers: [symLayer as any], length: CHART.length, origin: { x: 100, y: 120 }, frameLabels: CHART.map((m) => m.label) } as any };
  const head: VectorDrawing = { id: 'hd', kind: 'vector', shapes: [{ id: 'hs', type: 'fill', paths: [], color: '#ffcc66', opacity: 1 } as any] };
  const mouth: VectorDrawing = { id: 'md', kind: 'vector', shapes: [{ id: 'mi', type: 'instance', symbolId: 'sym', transform: { x: 100, y: 120, scaleX: 1, scaleY: 1, rotation: 0, skew: 0 }, opacity: 1, play: 'single', firstFrame: 0 } as any] };
  doc.drawings.hd = head;
  doc.drawings.md = mouth;
  doc.layers = [
    { id: 'head', name: 'Head', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [{ id: 'hc', start: 0, length, drawingId: 'hd' }] } as any,
    { id: 'mouth', name: 'Mouth', kind: 'vector', visible: true, locked: false, opacity: 1, cels: [{ id: 'mc', start: 0, length, drawingId: 'md' }] } as any,
  ];
  return doc;
}

const LABEL_INDEX = (m: Mouth) => frameForMouth(CHART.map((c) => c.label), m);

function applyCases(): any[] {
  const out: any[] = [];
  type Step = { do: 'apply'; layer: string; start: number; mouths: Mouth[] } | { do: 'set'; layer: string; frame: number; index: number };
  const scripts: { name: string; length: number; steps: Step[] }[] = [
    { name: 'one-run', length: 24, steps: [{ do: 'apply', layer: 'mouth', start: 4, mouths: ['rest', 'A', 'A', 'A', 'O', 'O', 'MBP'] }] },
    { name: 'cut-both-ends', length: 24, steps: [{ do: 'apply', layer: 'mouth', start: 6, mouths: ['E', 'E', 'L', 'L', 'U'] }, { do: 'apply', layer: 'mouth', start: 8, mouths: ['O', 'O'] }] },
    { name: 'before-start', length: 12, steps: [{ do: 'apply', layer: 'mouth', start: -3, mouths: ['A', 'A', 'A', 'E', 'E', 'rest', 'FV'] }] },
    { name: 'past-end', length: 10, steps: [{ do: 'apply', layer: 'mouth', start: 7, mouths: ['WQ', 'WQ', 'etc', 'etc', 'etc'] }] },
    { name: 'whole', length: 16, steps: [{ do: 'apply', layer: 'mouth', start: 0, mouths: ['rest', 'rest', 'A', 'A', 'E', 'MBP', 'MBP', 'O', 'O', 'O', 'U', 'rest', 'L', 'FV', 'etc', 'rest'] }] },
    { name: 'not-a-mouth', length: 12, steps: [{ do: 'apply', layer: 'head', start: 0, mouths: ['A', 'E'] }, { do: 'apply', layer: 'nope', start: 0, mouths: ['A'] }, { do: 'apply', layer: 'mouth', start: 30, mouths: ['A'] }] },
    {
      name: 'by-hand',
      length: 12,
      steps: [
        { do: 'set', layer: 'mouth', frame: 3, index: LABEL_INDEX('A') },
        { do: 'set', layer: 'mouth', frame: 3, index: LABEL_INDEX('A') },
        { do: 'set', layer: 'mouth', frame: 0, index: LABEL_INDEX('O') },
        { do: 'set', layer: 'mouth', frame: 11, index: LABEL_INDEX('E') },
        { do: 'set', layer: 'mouth', frame: 4, index: LABEL_INDEX('A') },
        { do: 'set', layer: 'mouth', frame: 3, index: 0 },
        { do: 'set', layer: 'mouth', frame: 20, index: 1 },
      ],
    },
    {
      name: 'hand-then-auto',
      length: 20,
      steps: [
        { do: 'apply', layer: 'mouth', start: 2, mouths: ['A', 'A', 'A', 'A', 'E', 'E'] },
        { do: 'set', layer: 'mouth', frame: 3, index: LABEL_INDEX('MBP') },
        { do: 'set', layer: 'mouth', frame: 3, index: LABEL_INDEX('A') },
        { do: 'set', layer: 'mouth', frame: 12, index: LABEL_INDEX('U') },
        { do: 'set', layer: 'mouth', frame: 13, index: LABEL_INDEX('U') },
      ],
    },
  ];
  for (const sc of scripts) {
    let n = 0;
    setUidSource((p) => `${p}#${++n}`);
    const doc = mouthDoc(sc.length);
    n = 0;
    const start = plain(doc);
    const steps: any[] = [];
    for (const s of sc.steps) {
      const ret = s.do === 'apply' ? applyMouths(doc, s.layer, s.start, s.mouths) : setMouthAt(doc, s.layer, s.frame, s.index);
      steps.push({ ...s, ret, doc: plain(doc) });
    }
    setUidSource(null);
    out.push({ name: sc.name, start, steps });
  }
  return out;
}

// ---------------------------------------------------------------- the sound actions, through the real store

async function opCases(): Promise<any[]> {
  const out: any[] = [];
  const bytesOf = (n: number, seed: number) => Uint8Array.from({ length: n }, (_, i) => (i * 31 + seed) & 255);
  type Step = any;
  const scripts: { name: string; length: number; steps: Step[] }[] = [
    {
      name: 'add-move-volume',
      length: 24,
      steps: [
        { do: 'add', name: 'voice take.wav', mime: 'audio/wav', bytes: 40, seed: 3, duration: 1.5 },
        { do: 'move', index: 0, start: 7.4 },
        { do: 'move', index: 0, start: 9.6 },
        { do: 'volume', index: 0, volume: 0.5 },
        { do: 'volume', index: 0, volume: 0.25 },
        { do: 'volume', index: 0, volume: 1 },
        { do: 'volume', index: 0, volume: 7 },
        { do: 'mute', index: 0, muted: true },
        { do: 'mute', index: 0, muted: false },
        { do: 'rename', index: 0, name: '  Narration ' },
        { do: 'rename', index: 0, name: '   ' },
        { do: 'undo' },
        { do: 'undo' },
        { do: 'redo' },
        { do: 'remove', index: 0 },
        { do: 'undo' },
      ],
    },
    {
      name: 'long-sound-extends',
      length: 12,
      steps: [
        { do: 'choice', id: 'audio.longSound', value: 'extend' },
        { do: 'add', name: 'music.mp3', mime: 'audio/mpeg', bytes: 20, seed: 9, duration: 3 },
        { do: 'add', name: 'effect.ogg', mime: 'audio/ogg', bytes: 10, seed: 1, duration: 0.5, start: 30 },
        { do: 'undo' },
        { do: 'undo' },
        { do: 'redo' },
      ],
    },
    {
      name: 'long-sound-kept',
      length: 12,
      steps: [
        { do: 'choice', id: 'audio.longSound', value: 'keep' },
        { do: 'add', name: 'music.flac', mime: 'audio/flac', bytes: 20, seed: 4, duration: 3 },
        { do: 'remove', index: 0 },
      ],
    },
    {
      name: 'two-sounds',
      length: 48,
      steps: [
        { do: 'add', name: 'a.wav', mime: 'audio/wav', bytes: 8, seed: 1, duration: 1 },
        { do: 'add', name: 'b.wav', mime: 'audio/wav', bytes: 8, seed: 2, duration: 1 },
        { do: 'move', index: 1, start: 12 },
        { do: 'mute', index: 0, muted: true },
        { do: 'remove', index: 0 },
        { do: 'remove', index: 0 },
        { do: 'undo' },
      ],
    },
  ];
  for (const sc of scripts) {
    vi.resetModules();
    vi.doMock('../../src/audio/decode', () => ({
      audioSupported: () => true,
      decodeClip: async (c: any) => ({ duration: (globalThis as any).__dur?.get(c.data) ?? 0, numberOfChannels: 1, sampleRate: 48000, getChannelData: () => new Float32Array(1) }),
      readyBuffer: () => null,
      onDecoded: () => () => undefined,
    }));
    vi.doMock('../../src/io/notify', () => ({ notify: () => undefined }));
    vi.doMock('../../src/platform', () => ({ pickUpload: async () => null }));
    const storeM = await import('../../src/core/store');
    const docm = await import('../../src/core/doc');
    const choices = await import('../../src/core/choices');
    const ach = await import('../../src/audio/choices');
    const ops = await import('../../src/audio/ops');
    for (const c of ach.audioChoices) choices.registerChoice(c);
    let n = 0;
    docm.setUidSource((p) => `${p}#${++n}`);
    (globalThis as any).__dur = new WeakMap();
    const doc = docm.newDoc({ name: 'Sound', fps: 24, length: sc.length });
    const s = storeM.resetStore(doc);
    n = 0;
    const steps: any[] = [];
    const snap = () => {
      const st = s.get();
      return plain({ audio: (st.doc.audio ?? []).map((c: any) => ({ ...c, data: { bytes: c.data.length, fnv: fnv(c.data) } })), length: st.doc.length, hasAudio: 'audio' in st.doc, undo: s.undoLabel(), redo: s.redoLabel?.() ?? null, can: [s.canUndo(), s.canRedo()] });
    };
    for (const step of sc.steps) {
      let ret: unknown = null;
      const clipAt = (i: number) => s.get().doc.audio![i];
      switch (step.do) {
        case 'choice':
          choices.setChoice(step.id, step.value);
          break;
        case 'add': {
          const bytes = bytesOf(step.bytes, step.seed);
          (globalThis as any).__dur.set(bytes, step.duration);
          const clip = await ops.addSound(bytes, step.name, step.mime, step.start ?? 0);
          ret = clip ? { id: clip.id, name: clip.name, duration: clip.duration } : null;
          break;
        }
        case 'move':
          ops.moveClip(clipAt(step.index).id, step.start);
          break;
        case 'volume':
          ops.setVolume(clipAt(step.index).id, step.volume);
          break;
        case 'mute':
          ops.setMuted(clipAt(step.index).id, step.muted);
          break;
        case 'rename':
          ops.renameClip(clipAt(step.index).id, step.name);
          break;
        case 'remove':
          ops.removeClip(clipAt(step.index).id);
          break;
        case 'undo':
          s.undo();
          break;
        case 'redo':
          s.redo();
          break;
      }
      steps.push({ ...step, ret, after: snap() });
    }
    docm.setUidSource(null);
    out.push({ name: sc.name, length: sc.length, steps });
  }
  return out;
}

describe.skipIf(!run)('write the sound and lip sync goldens', () => {
  it('units', async () => {
    write('units.json.gz', { units: units(), lines: await lines(), pieces: pieces() });
  });
  it('analysis', async () => {
    write('analysis.json.gz', await analysis());
  });
  it('apply', () => {
    write('apply.json.gz', applyCases());
  });
  it('ops', async () => {
    write('ops.json.gz', await opCases());
  });
});

// ---------------------------------------------------------------- drawings with a sound, for the pictures and for the file checks

/**
 * AUDIO_DEMO=<folder>: writes drawings with sound in them, as today's saver writes them: the Lip sync template with a spoken line on
 * the timeline, a plain animation with the same line, and a small one for the file tests. Both apps open these for the side-by-side
 * pictures.
 */
describe.skipIf(!process.env.AUDIO_DEMO && !run)('write drawings with a sound', () => {
  it('makes them', async () => {
    const { saveFile } = await import('../../src/io/file');
    const { makeLipSync } = await import('../../src/templates/lip-sync');
    const { TEMPLATES } = await import('../../src/templates');
    // With NATIVE_GOLDENS=1 only the small one is written, into the goldens, for the native file tests.
    const out = process.env.AUDIO_DEMO ?? join(OUT, '..', '..', 'target', 'audio-demo');
    mkdirSync(out, { recursive: true });
    const wav = readFileSync(join(__dirname, '../../scripts/docs/help/assets/hello-speech.wav'));
    const duration = (wav.length - 44) / 2 / wav.readUInt32LE(24);
    const clip = (id: string, name: string, start: number, volume?: number) => ({ id, name, start, data: new Uint8Array(wav), mime: 'audio/wav', duration, ...(volume === undefined ? {} : { volume }) });
    const lip = makeLipSync();
    lip.audio = [clip('au1', 'hello-speech', 0)];
    writeFileSync(join(out, 'lipsync-demo.frameling'), saveFile(lip, 'demo', new Date(Date.UTC(2026, 11, 1))));
    const ball = TEMPLATES.find((t) => t.id === 'bouncing-ball')!.make();
    ball.audio = [clip('au1', 'hello-speech', 4), clip('au2', 'second take', 20, 0.4)];
    writeFileSync(join(out, 'sound-demo.frameling'), saveFile(ball, 'demo', new Date(Date.UTC(2026, 11, 1))));
    // A small one whose bytes are the file's own, so the native reader and writer can be held to it.
    const small = newDoc({ name: 'Small', width: 320, height: 200, fps: 12, length: 8 });
    small.audio = [{ id: 'au1', name: 'short', start: 2, data: Uint8Array.from({ length: 64 }, (_, i) => (i * 7 + 3) & 255), mime: 'audio/wav', duration: 0.5, volume: 0.5 }, { id: 'au2', name: 'quiet', start: -3, muted: true, data: Uint8Array.from({ length: 16 }, (_, i) => i), mime: 'audio/mpeg', duration: 1 }];
    writeFileSync(join(out, 'small-sound.frameling'), saveFile(small, 'demo', new Date(Date.UTC(2026, 11, 1))));
    const { loadFile } = await import('../../src/io/file');
    const back = loadFile(new Uint8Array(readFileSync(join(out, 'small-sound.frameling'))));
    writeFileSync(join(out, 'small-sound.loaded.json'), JSON.stringify(plain({ audio: back.doc.audio?.map((c: any) => ({ ...c, data: { bytes: c.data.length, fnv: fnv(c.data) } })) })));
    if (run) {
      for (const f of ['small-sound.frameling', 'small-sound.loaded.json']) writeFileSync(join(OUT, f), readFileSync(join(out, f)));
    }
  });
});
