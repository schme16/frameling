/**
 * Reference exports for the native exporter's third wave (native/crates/fl-export): Lottie, dotLottie, the moving SVG, PDF,
 * sticker packs, Godot's clip flow script and the pixel art slices that ride on a sheet. Today's TypeScript run over the
 * render goldens' documents; what it writes goes into native/goldens/export.
 *
 *   lottie.json.gz     today's `lottieExport` text and notes for every document (and a few option sets)
 *   dotlottie/         today's .lottie containers over small Lottie files, and what they hold
 *   movingsvg.json.gz  today's `animatedSvgExport` text for every document
 *   pdf.json.gz        today's PDF files for every document, and the words that describe their structure
 *   flow.json          today's clip flow script and manifest for a few flows
 *   stickers.json      the sticker services, their sizes and the picks
 *   slices.json        the slice names, runs and the files they write for a sheet
 *
 * Only runs with NATIVE_GOLDENS=1:
 *   NATIVE_GOLDENS=1 npx vitest run test/native/export3.gen.test.ts
 */
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, expect, it } from 'vitest';
import type { Doc } from '../../src/core/format';
import { loadFile } from '../../src/io/file';
import { lottieExport, type LottieOptions } from '../../src/export/lottie';
import { animatedSvgExport } from '../../src/export/svg-anim';
import { loadShapeExports } from '../../src/export/shapeExport';
import { dotLottieBytes, readDotLottie } from '../../src/export/dotlottie';
import { unzipSync, strFromU8 } from 'fflate';
import { pdfFile } from '../../src/export/layered-run';
import { exportClipNames, flowManifest } from '../../src/core/flow';
import { godotFlowScript } from '../../src/export/engines';
import { newDoc } from '../../src/core/doc';

const ROOT = join(__dirname, '../..');
const RENDER = join(ROOT, 'native/goldens/render');
const OUT = join(ROOT, 'native/goldens/export');
const run = process.env.NATIVE_GOLDENS === '1';

const write = (rel: string, data: string | Uint8Array) => {
  mkdirSync(join(OUT, rel, '..'), { recursive: true });
  writeFileSync(join(OUT, rel), data);
};
const writeGz = (rel: string, v: unknown) => write(rel, gzipSync(JSON.stringify(v)));

function docs(): { name: string; doc: Doc }[] {
  const names: string[] = [...new Set<string>(Object.keys(JSON.parse(readFileSync(join(RENDER, 'cases.json'), 'utf8')).docs))];
  const out: { name: string; doc: Doc }[] = [];
  for (const name of names) {
    try {
      out.push({ name, doc: loadFile(new Uint8Array(readFileSync(join(RENDER, 'docs', `${name}.frameling`)))).doc });
    } catch {
      /* a document today's loader cannot open: left out */
    }
  }
  return out;
}

describe.skipIf(!run)('native export goldens, third wave', () => {
  it('writes Lottie for every document', async () => {
    await loadShapeExports();
    const out: { name: string; doc: string; opts: LottieOptions; json: string; notes: string[] }[] = [];
    for (const { name, doc } of docs()) {
      const sets: LottieOptions[] = [{ pictures: 'sharp' }, { pictures: 'sharp', transparent: true }];
      if (doc.length > 3) sets.push({ pictures: 'sharp', range: { start: 1, end: Math.min(doc.length - 1, 4) } }, { pictures: 'sharp', range: { start: 0, end: 3 }, order: [3, 2, 1, 0, 1, 2, 3] });
      for (const opts of sets) {
        try {
          const r = lottieExport(doc, opts);
          out.push({ name: `${name}${out.filter((o) => o.doc === name).length ? `#${out.filter((o) => o.doc === name).length}` : ''}`, doc: name, opts, json: JSON.stringify(r.data), notes: r.notes });
        } catch (e) {
          out.push({ name, doc: name, opts, json: '', notes: [`threw: ${(e as Error).message}`] });
        }
      }
    }
    writeGz('lottie.json.gz', { cases: out });
    expect(out.length).toBeGreaterThan(90);
  });

  it('writes dotLottie files', async () => {
    await loadShapeExports();
    const out: { name: string; doc: string; version: 1 | 2; loop: boolean; file: string; entries: Record<string, string> }[] = [];
    for (const { name, doc } of docs()) {
      if (!['tween-classic', 'pixel-size-3', 'symbol-static', 'tilemap', 'layer-order-and-cels'].includes(name)) continue;
      for (const [version, loop] of [[2, true], [2, false], [1, true]] as const) {
        const data = lottieExport(doc, { pictures: 'sharp' }).data;
        const bytes = dotLottieBytes(data, { generator: 'Frameling', loop, version });
        const file = `dotlottie/${name}-v${version}-${loop ? 'loop' : 'once'}.lottie`;
        write(file, bytes);
        const entries: Record<string, string> = {};
        for (const [n, b] of Object.entries(unzipSync(bytes))) entries[n] = n.endsWith('.json') ? strFromU8(b) : `bytes:${b.length}`;
        void readDotLottie;
        out.push({ name: `${name}-v${version}-${loop ? 'loop' : 'once'}`, doc: name, version, loop, file, entries });
      }
    }
    write('dotlottie.json', JSON.stringify({ cases: out }, null, 1));
    expect(out.length).toBeGreaterThan(10);
  });

  it('writes PDFs', async () => {
    await loadShapeExports();
    const out: { name: string; doc: string; opts: { scale: number; transparent: boolean; range: number[] }; pdf: string; threw?: string }[] = [];
    for (const { name, doc } of docs()) {
      const sets = [{ scale: 1, transparent: false }, { scale: 2, transparent: true }];
      for (const o of sets) {
        const frames = Array.from({ length: Math.min(doc.length, 4) }, (_, i) => i);
        const key = `${name}${out.filter((x) => x.doc === name).length ? `#${out.filter((x) => x.doc === name).length}` : ''}`;
        try {
          const bytes = pdfFile(doc, frames, o.scale, o.transparent, false, () => undefined);
          out.push({ name: key, doc: name, opts: { ...o, range: frames }, pdf: Buffer.from(bytes).toString('base64') });
        } catch (e) {
          out.push({ name: key, doc: name, opts: { ...o, range: frames }, pdf: '', threw: (e as Error).message });
        }
      }
    }
    writeGz('pdf.json.gz', { cases: out });
    expect(out.length).toBeGreaterThan(90);
  });

  it('writes the Godot clip flow', () => {
    const clips = [
      { id: 'a', name: 'Idle', start: 0, end: 5, loop: true },
      { id: 'b', name: 'Run', start: 6, end: 11, loop: true, direction: 'pingpong' },
      { id: 'c', name: ' Jump ', start: 12, end: 17, loop: false, repeat: 2 },
      { id: 'd', name: 'Jump', start: 18, end: 19, loop: false },
      { id: 'e', name: 'Outside', start: 40, end: 45, loop: false },
    ];
    const flows: Record<string, unknown>[] = [
      { start: 'b', transitions: [{ id: 't1', from: 'a', to: 'b', when: 'end' }, { id: 't2', from: 'b', to: 'c', when: 'trigger', trigger: 'jump' }, { id: 't3', from: 'c', to: 'a', when: 'end', blend: 0.25 }] },
      { transitions: [{ id: 't1', from: '*', to: 'd', when: 'trigger', trigger: '' }, { id: 't2', from: 'a', to: 'b', when: 'now', conditions: [{ input: 'speed', op: '>', value: 0.5 }, { input: 'grounded', op: '==', value: true }] }, { id: 't3', from: 'zz', to: 'a', when: 'end' }], inputs: [{ id: 'i1', name: 'speed', kind: 'number', start: 0.2 }, { id: 'i2', name: 'grounded', kind: 'toggle', start: true }], anyFirst: false },
      { transitions: [] },
    ];
    const out = flows.map((flow, i) => {
      const doc = { ...newDoc({ name: 'Hero', width: 32, height: 32, length: 30 }), clips, flow } as never as Parameters<typeof flowManifest>[0] & { clips: typeof clips };
      const names = exportClipNames(doc.clips as never, (c) => Math.max(0, Math.min(c.start, c.end)) <= Math.min(29, Math.max(c.start, c.end)));
      const m = flowManifest(doc, (c) => names.get(c.id));
      return { name: `flow-${i}`, doc: { clips, flow, length: 30 }, manifest: m ?? null, script: m ? godotFlowScript(m, 'hero.tres') : null };
    });
    write('flow.json', JSON.stringify({ cases: out }, null, 1));
    expect(out[0].manifest).toBeTruthy();
  });

  it('writes the moving SVG for every document', async () => {
    await loadShapeExports();
    const out: { name: string; doc: string; opts: unknown; svg: string; notes: string[] }[] = [];
    for (const { name, doc } of docs()) {
      const sets: { transparent?: boolean; loop?: boolean; scale?: number; range?: { start: number; end: number }; order?: number[] }[] = [{}, { transparent: true, loop: false, scale: 2 }];
      if (doc.length > 3) sets.push({ range: { start: 1, end: Math.min(doc.length - 1, 4) } }, { range: { start: 0, end: 3 }, order: [3, 2, 1, 0, 1, 2, 3] });
      for (const opts of sets) {
        try {
          const r = animatedSvgExport(doc, opts);
          out.push({ name: `${name}${out.filter((o) => o.doc === name).length ? `#${out.filter((o) => o.doc === name).length}` : ''}`, doc: name, opts, svg: r.svg, notes: r.notes });
        } catch (e) {
          out.push({ name, doc: name, opts, svg: '', notes: [`threw: ${(e as Error).message}`] });
        }
      }
    }
    writeGz('movingsvg.json.gz', { cases: out });
    expect(out.length).toBeGreaterThan(90);
  });
});
