/**
 * Reference Illustrator files for the native exporter's last wave (native/crates/fl-export, `ai.rs` and `ai_text.rs`). Today's TypeScript
 * (`ai-native.ts`, `ai-text.ts`, `ai-fonts.ts`) run over the render goldens' documents and a set of small documents of our own that
 * hold what a .ai is about: layers and folders, hidden ones, opacity and blend, gradients and gradient lines, dashes, compound paths,
 * live text, several artboards. What it writes goes into native/goldens/export:
 *
 *   ai.json.gz        the whole .ai file for each case (base64), and how it was asked for
 *   ai/docs/          the small documents (`.frameling`), read back by the native tests
 *
 * Only runs with NATIVE_GOLDENS=1:
 *   NATIVE_GOLDENS=1 npx vitest run test/native/export4.gen.test.ts
 */
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, expect, it } from 'vitest';
import type { Doc, Gradient, InstanceShape, Layer, LayerFolder, PathShape, TextShape } from '../../src/core/format';
import { newDoc, newVectorLayer, uid } from '../../src/core/doc';
import { addVectorLayer, hold, vectorDrawing } from '../../src/templates/build';
import { boneBetween } from '../../src/rig/math';
import { loadFile, saveFile } from '../../src/io/file';
import { pdfFile } from '../../src/export/layered-run';
import { loadShapeExports } from '../../src/export/shapeExport';

const ROOT = join(__dirname, '../..');
const RENDER = join(ROOT, 'native/goldens/render');
const OUT = join(ROOT, 'native/goldens/export');
const run = process.env.NATIVE_GOLDENS === '1';

const write = (rel: string, data: string | Uint8Array) => {
  mkdirSync(join(OUT, rel, '..'), { recursive: true });
  writeFileSync(join(OUT, rel), data);
};

const pt = (x: number, y: number) => ({ x, y });
const rect = (id: string, x: number, y: number, w: number, h: number, fill: string | null, extra: Partial<PathShape> = {}): PathShape => ({
  id,
  type: 'path',
  paths: [{ closed: true, points: [pt(x, y), pt(x + w, y), pt(x + w, y + h), pt(x, y + h)] }],
  fill,
  stroke: null,
  opacity: 1,
  ...extra,
});

const text = (id: string, t: string, x: number, y: number, extra: Partial<TextShape> = {}): TextShape => ({
  id,
  type: 'text',
  text: t,
  font: 'Arial',
  size: 20,
  weight: 400,
  color: '#ff3366',
  align: 'left',
  lineHeight: 1.2,
  letterSpacing: 0,
  opacity: 1,
  transform: { x, y, scaleX: 1, scaleY: 1, rotation: 0, skew: 0 },
  ...extra,
});

/** A one-frame document with these layers: each its shapes, in a drawing of its own. */
function build(width: number, height: number, layers: { name: string; shapes: (PathShape | TextShape)[]; extra?: Record<string, unknown> }[], folders: LayerFolder[] = [], length = 1): Doc {
  const doc = newDoc({ width, height, background: '#ffffff' });
  doc.drawings = {};
  doc.layers = layers.map((l, i) => {
    const layer = Object.assign(newVectorLayer(l.name), { id: `L${i}` }, l.extra ?? {});
    const cels = [];
    for (let f = 0; f < length; f++) {
      const id = `d${i}_${f}`;
      doc.drawings[id] = { id, kind: 'vector', shapes: f === 0 ? l.shapes : l.shapes.map((s) => (s.type === 'path' ? { ...s, paths: s.paths.map((p) => ({ ...p, points: p.points.map((q) => ({ ...q, x: q.x + f * 6 })) })) } : s)) };
      cels.push({ id: `c${i}_${f}`, start: f, length: 1, drawingId: id });
    }
    layer.cels = cels;
    return layer;
  });
  doc.folders = Object.fromEntries(folders.map((f) => [f.id, f]));
  doc.length = length;
  return doc;
}

const folder = (id: string, name: string, extra: Partial<LayerFolder> = {}): LayerFolder => ({ id, name, visible: true, opacity: 1, ...extra }) as LayerFolder;

const lin: Gradient = { kind: 'linear', stops: [{ at: 0, color: '#0000ff' }, { at: 0.4, color: '#00ff00ff' }, { at: 1, color: '#0000ff00' }], from: pt(10, 0), to: pt(90, 0) };
const rad: Gradient = { kind: 'radial', stops: [{ at: 0, color: '#ffffff' }, { at: 1, color: '#ff0000' }], from: pt(50, 25), to: pt(70, 25) };
const ang: Gradient = { kind: 'angular', stops: [{ at: 0, color: '#ff0000' }, { at: 0.5, color: '#00ff00' }, { at: 1, color: '#0000ff' }], from: pt(50, 25), to: pt(70, 25) };
const dia: Gradient = { kind: 'diamond', stops: [{ at: 0, color: '#ffffff' }, { at: 1, color: '#223344' }], from: pt(50, 25), to: pt(80, 25) };
const diag: Gradient = { kind: 'linear', stops: [{ at: 0, color: '#ff8800' }, { at: 0.5, color: '#ffee00' }, { at: 1, color: '#0088ff' }], from: pt(0, 0), to: pt(100, 50) };

/** A symbol whose layers blend: a red base, a multiply shade at 80% and a screen glow over it, then four copies on the page (plain, turned and grown, half see-through, tinted). */
function symbolBlendDoc(): Doc {
  const doc = newDoc({ width: 128, height: 96, background: '#ffffff' });
  doc.drawings = {};
  doc.layers = [];
  const part = (name: string, shapes: PathShape[], extra: Partial<Layer> = {}): Layer => {
    const l = Object.assign(newVectorLayer(name), extra) as Layer;
    hold(l, vectorDrawing(doc, shapes).id, 0, 1);
    return l;
  };
  const base = part('base', [rect(uid('s'), -16, -16, 32, 32, '#e5484d')]);
  const shade = part('shade', [rect(uid('s'), -20, 0, 40, 14, '#3e63dd')], { blend: 'multiply', opacity: 0.8 });
  const glow = part('glow', [rect(uid('s'), -6, -22, 12, 40, '#f5c542')], { blend: 'screen' });
  doc.symbols = { sym: { id: 'sym', name: 'Blended', layers: [base, shade, glow], length: 1, origin: { x: 0, y: 0 } } };
  const inst = (x: number, y: number, scale: number, rotation: number, extra: Partial<InstanceShape> = {}): InstanceShape => ({ id: uid('i'), type: 'instance', symbolId: 'sym', transform: { x, y, scaleX: scale, scaleY: scale, rotation, skew: 0 }, opacity: 1, play: 'loop', firstFrame: 0, ...extra });
  const stage = addVectorLayer(doc, 'Copies');
  hold(stage, vectorDrawing(doc, [] as PathShape[]).id, 0, 1);
  doc.drawings[stage.cels[0].drawingId] = { id: stage.cels[0].drawingId, kind: 'vector', shapes: [inst(32, 28, 1, 0), inst(92, 30, 1.4, 25), inst(32, 70, 1, 0, { opacity: 0.5 }), inst(92, 70, 1, 0, { tint: { color: '#30a46c', amount: 0.5 } })] };
  doc.length = 1;
  return doc;
}

/** An arm on bones, over four frames: two bones that turn, a rigid part following each (one blended and faded), and the bones layer on top as the app puts it. */
function bonesDoc(): Doc {
  const doc = newDoc({ width: 160, height: 100, background: '#ffffff' });
  doc.drawings = {};
  doc.layers = [];
  const upper = boneBetween(uid('b'), 'Upper arm', { x: 30, y: 50 }, { x: 70, y: 50 }, null);
  const lower = boneBetween(uid('b'), 'Lower arm', { x: 70, y: 50 }, { x: 110, y: 50 }, upper.id);
  const bones = addVectorLayer(doc, 'Bones');
  bones.rig = { bones: [upper, lower], poses: [] };
  const p0 = vectorDrawing(doc, []);
  p0.pose = {};
  const p1 = vectorDrawing(doc, []);
  p1.pose = { [upper.id]: { r: 20 }, [lower.id]: { r: -60 } };
  bones.cels.push({ id: uid('c'), start: 0, length: 2, drawingId: p0.id, tween: { ease: 'linear' } });
  bones.cels.push({ id: uid('c'), start: 2, length: 2, drawingId: p1.id });
  const sleeve = addVectorLayer(doc, 'Sleeve');
  hold(sleeve, vectorDrawing(doc, [rect(uid('s'), 26, 44, 48, 12, '#8e4ec6', { stroke: { color: '#1d1b26', width: 2, join: 'round', cap: 'round' } })]).id, 0, 4);
  sleeve.bind = { rig: bones.id, bone: upper.id };
  const hand = addVectorLayer(doc, 'Hand');
  hold(hand, vectorDrawing(doc, [rect(uid('s'), 104, 42, 16, 16, '#30a46c')]).id, 0, 4);
  hand.bind = { rig: bones.id, bone: lower.id };
  hand.blend = 'multiply';
  hand.opacity = 0.7;
  doc.layers.splice(doc.layers.indexOf(bones), 1);
  doc.layers.push(bones);
  doc.length = 4;
  return doc;
}

function smallDocs(): { name: string; doc: Doc }[] {
  const out: { name: string; doc: Doc }[] = [];
  const add = (name: string, doc: Doc) => out.push({ name, doc });

  add(
    'ai-layers',
    build(
      100,
      50,
      [
        { name: 'Sky', shapes: [rect('r1', 0, 0, 100, 20, '#7ec8ff')], extra: { folder: 'f1' } },
        { name: 'Hills (far)', shapes: [rect('r2', 10, 30, 40, 10, '#00ff00')], extra: { folder: 'f1', opacity: 0.5, blend: 'multiply' } },
        { name: 'Ünï 日本 \\ back', shapes: [rect('r3', 60, 5, 20, 20, '#ff0000', { stroke: { color: '#000000', width: 2, join: 'miter', cap: 'butt' } })] },
      ],
      [folder('f1', 'Scenery', { opacity: 0.7 })],
    ),
  );
  add(
    'ai-nested-folders',
    build(
      120,
      60,
      [
        { name: 'a', shapes: [rect('a1', 0, 0, 30, 30, '#112233')], extra: { folder: 'inner' } },
        { name: 'b', shapes: [rect('b1', 40, 0, 30, 30, '#445566')], extra: { folder: 'outer', blend: 'screen', opacity: 0.8 } },
        { name: 'c', shapes: [rect('c1', 80, 0, 30, 30, '#778899')] },
      ],
      [folder('outer', 'Outer', { opacity: 0.6, blend: 'overlay' }), folder('inner', 'Inner', { parent: 'outer' })],
    ),
  );
  add(
    'ai-hidden',
    build(
      100,
      50,
      [
        { name: 'On', shapes: [rect('s1', 0, 0, 50, 25, '#0a0')] },
        { name: 'Off', shapes: [rect('s2', 50, 25, 50, 25, '#a00')], extra: { visible: false } },
        { name: 'In an off folder', shapes: [rect('s3', 20, 10, 20, 20, '#00a')], extra: { folder: 'off' } },
        { name: 'In an on folder', shapes: [rect('s4', 70, 5, 10, 10, '#aa0')], extra: { folder: 'on' } },
      ],
      [folder('off', 'Switched off', { visible: false }), folder('on', 'Switched on')],
    ),
  );
  add(
    'ai-gradients',
    build(100, 50, [
      { name: 'Linear', shapes: [rect('g1', 0, 0, 100, 20, '#ffffff', { fillGradient: lin })] },
      { name: 'Radial', shapes: [rect('g2', 0, 25, 40, 25, '#ffffff', { fillGradient: rad })] },
      { name: 'Slanted', shapes: [rect('g3', 50, 25, 50, 25, '#ffffff', { fillGradient: diag, opacity: 0.8 })] },
      { name: 'Same one again', shapes: [rect('g4', 0, 0, 10, 10, '#ffffff', { fillGradient: lin })] },
    ]),
  );
  add(
    'ai-other-gradients',
    build(100, 50, [
      { name: 'Angular', shapes: [rect('a1', 0, 0, 50, 50, '#ffffff', { fillGradient: ang })] },
      { name: 'Diamond', shapes: [rect('a2', 50, 0, 50, 50, '#ffffff', { fillGradient: dia })] },
    ]),
  );
  add(
    'ai-gradient-lines',
    build(100, 60, [
      { name: 'Linear line', shapes: [rect('l1', 5, 5, 40, 20, null, { stroke: { color: '#000000', width: 4, join: 'round', cap: 'round' }, strokeGradient: lin })] },
      { name: 'Radial line', shapes: [rect('l2', 55, 5, 40, 20, null, { stroke: { color: '#000000', width: 3, join: 'miter', cap: 'butt' }, strokeGradient: rad, opacity: 0.7 })] },
      { name: 'Angular line', shapes: [rect('l3', 5, 30, 40, 20, null, { stroke: { color: '#000000', width: 3, join: 'round', cap: 'round' }, strokeGradient: ang })] },
      {
        name: 'Curve line',
        shapes: [
          {
            id: 'l4',
            type: 'path',
            paths: [{ closed: false, points: [pt(55, 50), { ...pt(70, 30), c1: pt(60, 40), c2: pt(65, 30) }, { ...pt(95, 50), c1: pt(80, 30), c2: pt(90, 40) }] }],
            fill: null,
            stroke: { color: '#000000', width: 5, join: 'round', cap: 'round' },
            strokeGradient: lin,
            opacity: 1,
          } as PathShape,
        ],
      },
    ]),
  );
  add(
    'ai-lines',
    build(120, 70, [
      { name: 'Dashed', shapes: [rect('d1', 5, 5, 50, 20, null, { stroke: { color: '#223344', width: 3, join: 'bevel', cap: 'square', dash: [3, 2], dashOffset: 1 } })] },
      { name: 'Fill and line, different strength', shapes: [rect('d2', 65, 5, 50, 20, '#ff0000', { stroke: { color: '#0000ff', width: 4, join: 'miter', cap: 'butt' }, opacity: 0.6 })] },
      {
        name: 'Compound',
        shapes: [
          {
            id: 'd3',
            type: 'path',
            paths: [
              { closed: true, points: [pt(5, 35), pt(55, 35), pt(55, 65), pt(5, 65)] },
              { closed: true, points: [pt(15, 42), pt(45, 42), pt(45, 58), pt(15, 58)] },
            ],
            fill: '#33aa77',
            stroke: null,
            opacity: 0.9,
          } as PathShape,
        ],
      },
      {
        name: 'Curves',
        shapes: [
          {
            id: 'd4',
            type: 'path',
            paths: [{ closed: true, points: [{ ...pt(70, 50), c1: pt(70, 40), c2: pt(70, 40) }, { ...pt(100, 38), c1: pt(80, 30), c2: pt(95, 30) }, { ...pt(110, 62), c1: pt(110, 45), c2: pt(115, 55) }] }],
            fill: '#aa33cc',
            stroke: { color: '#000000', width: 1.5, join: 'round', cap: 'round' },
            opacity: 1,
          } as PathShape,
        ],
      },
    ]),
  );
  add(
    'ai-fades',
    build(
      100,
      50,
      [
        { name: 'Faded layer', shapes: [rect('f1', 0, 0, 60, 25, '#ff0000'), rect('f2', 20, 10, 60, 25, '#0000ff')], extra: { opacity: 0.5 } },
        { name: 'Blended layer', shapes: [rect('f3', 30, 20, 60, 25, '#00ff00', { fillGradient: lin })], extra: { blend: 'difference' } },
        { name: 'Soft shape', shapes: [rect('f4', 70, 0, 30, 30, '#ff00ff', { opacity: 0.4 })] },
      ],
      [],
    ),
  );
  add(
    'ai-text',
    build(320, 220, [
      { name: 'Plain', shapes: [text('t1', 'Hello', 10, 30)] },
      { name: 'Centre and right', shapes: [text('t2', 'Two\nlines here', 160, 60, { align: 'center', font: 'Nunito', weight: 800 }), text('t3', 'Right (aligned)', 310, 120, { align: 'right', italic: true, size: 16, letterSpacing: 2 })] },
      { name: 'Turned', shapes: [text('t4', 'Turned \\ text', 40, 180, { size: 24, transform: { x: 40, y: 180, scaleX: 1, scaleY: 1, rotation: 0.4, skew: 0 }, color: '#2244aa', opacity: 0.7 })] },
      { name: 'Squashed', shapes: [text('t5', 'Squashed', 200, 200, { font: 'Inter', weight: 300, transform: { x: 200, y: 200, scaleX: 2, scaleY: 0.7, rotation: 0, skew: 0 }, lineHeight: 1.5 })] },
      { name: 'Other fonts', shapes: [text('t6', 'Times', 10, 90, { font: 'Times New Roman', weight: 700 }), text('t7', 'Odd (name)', 10, 110, { font: 'Some Font', weight: 300, italic: true }), text('t8', '日本語 ünï', 100, 90)] },
      { name: 'Empty', shapes: [text('t9', '   ', 10, 10)] },
    ]),
  );
  add(
    'ai-text-and-shapes',
    build(200, 100, [
      { name: 'Back', shapes: [rect('b1', 0, 0, 200, 100, '#ffeecc')] },
      { name: 'Words', shapes: [text('w1', 'Frameling', 20, 60, { size: 40, font: 'Nunito', weight: 900, color: '#336699' })], extra: { opacity: 0.85 } },
    ]),
  );
  add(
    'ai-frames',
    build(
      80,
      40,
      [
        { name: 'Moves', shapes: [rect('m1', 0, 0, 20, 20, '#cc3300')] },
        { name: 'Stays', shapes: [rect('m2', 50, 10, 20, 20, '#0033cc', { fillGradient: lin })] },
      ],
      [],
      3,
    ),
  );
  add('ai-symbol-blend', symbolBlendDoc());
  add('ai-bones', bonesDoc());
  return out;
}

function renderDocs(): { name: string; doc: Doc }[] {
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

interface Case {
  name: string;
  /** Where the document is: `render/docs` or `export/ai/docs`. */
  from: 'render' | 'ai';
  doc: string;
  opts: { scale: number; transparent: boolean; range: number[]; native: boolean };
  ai: string;
  threw?: string;
}

describe.skipIf(!run)('native Illustrator goldens', () => {
  it('writes .ai files', async () => {
    await loadShapeExports();
    const cases: Case[] = [];
    const take = (from: 'render' | 'ai', name: string, doc: Doc, scale: number, transparent: boolean, range: number[], native: boolean, key?: string) => {
      const label = key ?? name;
      try {
        const bytes = pdfFile(doc, range, scale, transparent, false, () => undefined, true, native);
        cases.push({ name: label, from, doc: name, opts: { scale, transparent, range, native }, ai: Buffer.from(bytes).toString('base64') });
      } catch (e) {
        cases.push({ name: label, from, doc: name, opts: { scale, transparent, range, native }, ai: '', threw: (e as Error).message });
      }
    };
    for (const { name, doc } of smallDocs()) {
      write(`ai/docs/${name}.frameling`, saveFile(doc));
      const all = Array.from({ length: doc.length }, (_, i) => i);
      take('ai', name, doc, 1, false, [0], true);
      take('ai', name, doc, 2, true, [0], true, `${name}#big`);
      if (doc.length > 1) {
        take('ai', name, doc, 1, false, all, true, `${name}#artboards`);
        take('ai', name, doc, 1, false, [1], true, `${name}#second`);
        take('ai', name, doc, 1, false, all, false, `${name}#pages`);
      }
    }
    for (const { name, doc } of renderDocs()) {
      const frames = Array.from({ length: Math.min(doc.length, 3) }, (_, i) => i);
      take('render', name, doc, 1, false, frames, true);
    }
    write('ai.json.gz', gzipSync(JSON.stringify({ cases })));
    const ok = cases.filter((c) => !c.threw).length;
    expect(ok).toBeGreaterThan(60);
  });
});

/** The documents of the render goldens whose layers need pictures from the renderer, written by Chromium (the built app, in Electron under xvfb). */
const PICTURE_DOCS = [
  'fx-glow', 'fx-glow-strong', 'fx-adjust', 'fx-adjust-grey', 'fx-outline', 'fx-outline-wide', 'fx-pixelate', 'fx-pixelate-odd', 'fx-grain', 'fx-wave', 'fx-fringe',
  'fx-vignette', 'fx-vignette-tint', 'fx-motionblur', 'fx-motionblur-trail', 'fx-stack', 'fx-shape', 'fx-symbol', 'fx-tooth-layer', 'fx-folder', 'fx-mask-soft',
  'fx-blur', 'fx-shadow', 'fx-animated-blur', 'kitchen-sink-no-effects',
];

describe.skipIf(!run)('native Illustrator and Lottie pictures goldens', () => {
  it('writes the Lottie and .ai of the documents that need pictures, in Chromium', () => {
    if (!existsSync(join(ROOT, 'dist/renderer/index.html'))) throw new Error('Build first: npm run build (the pictures come from the built app).');
    const have = PICTURE_DOCS.filter((n) => existsSync(join(RENDER, 'docs', `${n}.frameling`)));
    write('pictures-docs.json', JSON.stringify(have));
    execFileSync('xvfb-run', ['-a', '-s', '-screen 0 1600x1000x24', 'npx', 'electron', join(ROOT, 'scripts/native/export-pictures-goldens.cjs'), OUT], { cwd: ROOT, stdio: 'inherit', timeout: 900000 });
    expect(existsSync(join(OUT, 'pictures.json.gz'))).toBe(true);
  }, 1_000_000);
});
