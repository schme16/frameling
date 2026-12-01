/**
 * Reference runs for the third pass over the native pixel leftovers (`wip/native-pixel-rest-3`), from today's TypeScript. The Rust side is held
 * to what is written here:
 *
 *   slice-owners.json.gz  slices on every board (`src/pixel/slices/model.ts`): which layers hold slices, the open board and the active layer first, and where a slice is found.
 *
 *   preview-boards.json.gz  what the Preview plays on several boards (`src/pixel/previewBoards.ts`, `quillFits`): the kind, each board's place in the long animation, which board a frame is on, the sprite picked, the box, and where Quill fits.
 *
 *   stamps.json.gz  brushes made from a selection on a vector layer (`vectorStampFrom` in `src/brushes/stamps.ts`): one silhouette from many shapes, simplified to fit.
 *
 *   convert.json.gz  Turn into pixels and Turn into shapes (`src/convert/`): sizes, which drawings a conversion reaches, colour separation, tracing into shapes, the pixel steps, putting it in the document, and the words.
 *
 *   tip-grid.json.gz  the picture tip editor's grid (`src/brushes/tipGrid.ts`): painting, filling, flips, turns, shifts, crisp edges, resizing, from a picture and to a tip.
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/pixelrest3):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/pixelrest3.gen.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, it } from 'vitest';
import type { Doc } from '../../src/core/format';
import { findSlice, sliceOwners } from '../../src/pixel/slices/model';
import { boardSlots, boardsBox, pickSprite, pinnedBoard, previewKind, previewPin, slotAt, slotsLength } from '../../src/pixel/previewBoards';
import { quillFits } from '../../src/pixel/preview';
import { activeId } from '../../src/artboards/model';
import { vectorStampFrom } from '../../src/brushes/stamps';
import type { Shape } from '../../src/core/format';
import { applyToPixels, applyToShapes, doneWords } from '../../src/convert/apply';
import { hardenEdges, modePixels } from '../../src/convert/rasterize';
import { bakesFor, clipAround, coversLayer, pictureCount } from '../../src/convert/scope';
import { separateColours } from '../../src/convert/separate';
import { DEFAULT_TRACE, pixelsToShapes, suggestTrace, traceAdvice, type TraceOptions } from '../../src/convert/shapes';
import { bytesWords, clampPixelSize, edgesForPixels, gridBytes, gridOf, isPixelArtDoc, sizeChoices, usualPixelSize } from '../../src/convert/size';
import { hasArt } from '../../src/convert/relevant';
import { setUidSource } from '../../src/core/doc';
import { gridPixels, trimPixels } from '../../src/core/pixelBounds';
import { seeded } from './geomShared';
import { cellAt, colourCount, copyGrid, fillFrom, flipAcross, flipDown, gridFromPicture, gridFromStamp, harden, invertShape, isEmpty, newGrid, paintLine, resizeGrid, setCell, shift, stampFromGrid, turnRight, type Cell, type TipGrid } from '../../src/brushes/tipGrid';

const run = process.env.NATIVE_GOLDENS === '1';
const OUT = join(__dirname, '..', '..', 'native', 'goldens', 'pixelrest3');

function writeGz(name: string, data: unknown): void {
  mkdirSync(OUT, { recursive: true });
  writeFileSync(join(OUT, name), gzipSync(Buffer.from(JSON.stringify(data)), { level: 9 }));
}

const J = <T>(v: T): T => JSON.parse(JSON.stringify(v)) as T;

describe('native pixel rest 3 goldens', () => {
  it.skipIf(!run)('slices on every board', () => {
    const slice = (id: string, x: number) => ({ id, name: id, x, y: 0, w: 8, h: 8 });
    const pixel = (id: string, slices: unknown[] | undefined, extra: Record<string, unknown> = {}) => ({ id, kind: 'pixel', name: `Layer ${id}`, visible: true, cels: [], ...(slices ? { slices } : {}), ...extra });
    const content = (layers: unknown[]) => ({ width: 32, height: 32, length: 1, layers });
    const base = (o: Record<string, unknown>): Doc => ({ id: 'd', width: 32, height: 32, length: 1, fps: 12, drawings: {}, layers: [], ...o }) as unknown as Doc;
    const docs: Doc[] = [
      // One board, no artboards.
      base({ layers: [pixel('a', [slice('s1', 0)]), pixel('b', undefined), pixel('c', [slice('s2', 4), slice('s3', 8)])] }),
      // Three boards; the second is open.
      base({
        activeArtboard: 'b2',
        artboards: [
          { id: 'b1', name: 'Idle', x: 0, y: 0, content: content([pixel('p1', [slice('t1', 0)]), pixel('p2', [slice('t2', 2)], { reference: true })]) },
          { id: 'b2', name: 'Run', x: 40, y: 0 },
          { id: 'b3', name: 'Jump', x: 80, y: 0, content: content([pixel('q1', [slice('u1', 0), slice('u2', 5)]), { id: 'v1', kind: 'vector', name: 'Shapes', visible: true, cels: [], slices: [slice('nope', 0)] }]) },
        ],
        layers: [pixel('r1', [slice('o1', 1)]), pixel('r2', [slice('o2', 3)], { visible: false }), pixel('r3', undefined)],
      }),
      // Shared layers: listed once, on the open board.
      base({
        sharedLayers: true,
        activeArtboard: 'b1',
        artboards: [
          { id: 'b1', name: 'One', x: 0, y: 0 },
          { id: 'b2', name: 'Two', x: 40, y: 0, content: { ...content([]), cels: [] } },
        ],
        layers: [pixel('x1', [slice('w1', 0)]), pixel('x2', [slice('w2', 6)])],
      }),
    ];
    const ids = ['s1', 's2', 's3', 'o1', 'o2', 't1', 't2', 'u1', 'u2', 'w1', 'w2', 'nope', 'missing'];
    const out = docs.map((doc) => {
      const actives = [null, ...doc.layers.map((l) => l.id), 'q1', 'zzz'];
      const owners = actives.map((active) => ({ active, owners: sliceOwners(doc, active).map((o) => ({ board: o.boardId, name: o.boardName, open: o.open, layer: o.layer.id })) }));
      const found = ids.map((id) => {
        const f = findSlice(doc, id);
        return { id, found: f ? { layer: f.layer.id, open: f.open, index: (f.layer.slices ?? []).findIndex((s) => s.id === id) } : null };
      });
      return { doc: J(doc), owners, found };
    });
    writeGz('slice-owners.json.gz', out);
  });

  it.skipIf(!run)('what the preview plays on several boards', () => {
    const pixel = (id: string) => ({ id, kind: 'pixel', name: id, visible: true, cels: [] });
    const board = (id: string, name: string, w: number, h: number, length: number, open = false) => ({ id, name, x: 0, y: 0, ...(open ? {} : { content: { width: w, height: h, length, layers: [pixel(`l-${id}`)] } }) });
    const base = (o: Record<string, unknown>): Doc => ({ id: 'doc', width: 32, height: 32, length: 1, fps: 12, drawings: {}, clips: [], layers: [pixel('top')], ...o }) as unknown as Doc;
    const docs: Doc[] = [
      base({}),
      base({ length: 6 }),
      // Frames on boards: generic names, one frame each.
      base({ activeArtboard: 'b1', artboards: [board('b1', 'Frame 1', 32, 32, 1, true), board('b2', 'Frame 2', 32, 32, 1), board('b3', 'Frame 3', 48, 24, 1)] }),
      base({ sprite: { way: 'boards' }, activeArtboard: 'b2', length: 3, artboards: [board('b1', 'Idle', 32, 32, 2), board('b2', 'Run 7  ', 40, 20, 3, true), board('b3', 'Jump', 16, 64, 1)] }),
      // Sprites on a sheet.
      base({ activeArtboard: 'b1', artboards: [board('b1', 'Hero', 32, 32, 1, true), board('b2', 'Goblin', 24, 24, 4), board('b3', 'Chest', 16, 16, 1)] }),
      // Editing a symbol: plain.
      base({ editing: [{ symbolId: 's', layers: [], length: 1 }], activeArtboard: 'b1', artboards: [board('b1', 'Frame 1', 32, 32, 1, true), board('b2', 'Frame 2', 32, 32, 1)] }),
      // A vector layer on top: not a pixel document.
      base({ layers: [{ id: 'v', kind: 'vector', name: 'v', visible: true, cels: [] }], activeArtboard: 'b1', artboards: [board('b1', 'Frame 1', 32, 32, 1, true), board('b2', 'Frame 2', 32, 32, 1)] }),
    ];
    const out = docs.map((doc) => {
      const slots = boardSlots(doc);
      const total = slotsLength(slots);
      const at: { frame: number; index: number; local: number }[] = [];
      for (let f = -1; f <= total + 1; f++) at.push({ frame: f, ...slotAt(slots, f) });
      const open = activeId(doc);
      const ids = [...slots.map((s) => s.id), 'nope'];
      const picks: unknown[] = [];
      for (const pinId of [null, ...ids]) {
        for (const docId of ['doc', 'other']) {
          previewPin.set({ docId, id: pinId });
          const pin = previewPin.get();
          const pinned = pinnedBoard(doc, pin);
          for (const pick of ids) {
            previewPin.set(pin);
            pickSprite(doc, open, pick);
            picks.push({ pin, pinned, pick, after: previewPin.get() });
          }
        }
      }
      return { doc: J(doc), kind: previewKind(doc), slots, total, at, open, box: boardsBox(doc), picks };
    });
    const fits: unknown[] = [];
    for (const scale of [0.5, 1, 2, 3, 4, 7])
      for (const [aw, ah] of [[16, 16], [32, 32], [64, 48], [200, 100]])
        for (const [sw, sh] of [[200, 120], [400, 200], [320, 240], [80, 80]]) fits.push({ scale, aw, ah, sw, sh, fits: quillFits(scale, aw, ah, sw, sh) });
    writeGz('preview-boards.json.gz', { docs: out, fits });
  });

  it.skipIf(!run)('a stamp from the selected shapes', () => {
    const pt = (x: number, y: number) => ({ x, y });
    const fillShape = (id: string, paths: unknown[]) => ({ id, type: 'fill', paths, color: '#336699', opacity: 1 }) as unknown as Shape;
    const rect = (x: number, y: number, w: number, h: number) => ({ points: [pt(x, y), pt(x + w, y), pt(x + w, y + h), pt(x, y + h)], closed: true });
    const circle = (cx: number, cy: number, r: number, n = 12) => ({
      points: Array.from({ length: n }, (_, i) => { const a = (i / n) * Math.PI * 2; return pt(cx + Math.cos(a) * r, cy + Math.sin(a) * r); }),
      closed: true,
    });
    // A wobbly blob with many points, which has to be simplified to fit.
    const blob = (n: number) => ({ points: Array.from({ length: n }, (_, i) => { const a = (i / n) * Math.PI * 2; const r = 40 + 6 * Math.sin(a * 7) + 3 * Math.cos(a * 13); return pt(100 + Math.cos(a) * r, 100 + Math.sin(a) * r * 0.7); }), closed: true });
    const pathShape = (id: string, paths: unknown[], stroke: unknown = null, fill: string | null = '#aa3300') => ({ id, type: 'path', paths, fill, stroke, opacity: 1 }) as unknown as Shape;
    const stroke = (id: string, pts: number[][], size = 10) =>
      ({ id, type: 'stroke', points: pts.map(([x, y]) => ({ x, y, p: 0.5 })), brush: { size, thinning: 0, smoothing: 0.5, streamline: 0.5, taperStart: 0, taperEnd: 0, capStart: true, capEnd: true }, color: '#112233', opacity: 1, realPressure: true }) as unknown as Shape;
    const text = { id: 't', type: 'text', text: 'hi', x: 0, y: 0, font: 'sans-serif', size: 12, weight: 400, align: 'left', color: '#000000', opacity: 1, transform: { x: 0, y: 0, rotation: 0, scaleX: 1, scaleY: 1, skew: 0 } } as unknown as Shape;
    const cases: Shape[][] = [
      [],
      [text],
      [fillShape('a', [rect(10, 10, 40, 20)])],
      [fillShape('a', [rect(10, 10, 40, 20)]), fillShape('b', [circle(60, 20, 12)])],
      [fillShape('a', [rect(0, 0, 100, 10)]), fillShape('b', [rect(0, 20, 100, 10)]), fillShape('c', [rect(0, 40, 100, 10)]), text],
      [fillShape('a', [blob(400)])],
      [fillShape('a', [rect(0, 0, 50, 50), { points: [pt(10, 10), pt(40, 10), pt(40, 40), pt(10, 40)], closed: true }])],
      [pathShape('p', [rect(0, 0, 30, 30)], { color: '#000', width: 4, join: 'round', cap: 'round' })],
      [pathShape('p', [circle(0, 0, 20, 30)], null, null)],
      [stroke('s', [[0, 0], [20, 5], [40, 0], [60, 10]])],
      [stroke('s', [[0, 0], [30, 30]], 6), fillShape('f', [circle(15, 15, 10)])],
      Array.from({ length: 12 }, (_, i) => fillShape(`m${i}`, [circle(i * 30, (i % 3) * 25, 9, 20)])),
      [fillShape('a', [rect(5, 5, 0, 10)])],
    ];
    const out = cases.flatMap((shapes) => [false, true].map((forTile) => ({ shapes: J(shapes), forTile, out: vectorStampFrom(shapes, forTile) })));
    writeGz('stamps.json.gz', out);
  });

  it.skipIf(!run)('Turn into pixels and Turn into shapes', () => {
    const b64 = (a: ArrayLike<number>): string => Buffer.from(Uint8Array.from(a as ArrayLike<number>)).toString('base64');
    const fromB64 = (t: string): Uint8ClampedArray => Uint8ClampedArray.from(Buffer.from(t, 'base64'));
    const counter = () => { let n = 0; setUidSource((p) => `${p}${++n}`); };
    // ------------------------------------------------ sizes
    const sizes = {
      clamp: [0, 1, 1.4, 1.5, 63.6, 64, 65, 1000, -3, Number.NaN].map((n) => ({ n, out: clampPixelSize(n, 3) })),
      grids: [[100, 80, 1], [100, 80, 3], [101, 79, 8], [7, 7, 64], [1000, 600, 16]].map(([w, h, ps]) => ({ w, h, ps, out: gridOf(w, h, ps) })),
      choices: [[64, 64], [32, 32], [200, 20], [800, 600], [5, 5]].map(([w, h]) => ({ w, h, out: sizeChoices(w, h) })),
      usual: [
        { layers: [] }, { layers: [{ kind: 'vector' }] }, { layers: [{ kind: 'pixel', pixelSize: 4 }, { kind: 'pixel', pixelSize: 2 }, { kind: 'pixel', pixelSize: 2 }] },
        { layers: [{ kind: 'pixel', pixelSize: 4 }, { kind: 'pixel', pixelSize: 8 }] }, { layers: [{ kind: 'pixel', pixelSize: 3 }, { kind: 'vector' }, { kind: 'pixel', pixelSize: 3 }] },
      ].map((d) => ({ doc: d, size: usualPixelSize(d as never), pixelArt: isPixelArtDoc(d as never), edges: ['follow', 'hard', 'smooth'].flatMap((pref) => [1, 2, 4].map((ps) => ({ pref, ps, out: edgesForPixels(d as never, ps, pref as never) }))) })),
      words: [0, 1, 1000, 1500, 1024 * 1024, 5 * 1024 * 1024 + 300000, 900 * 1024 * 1024, 3 * 1024 ** 3].map((n) => ({ n, out: bytesWords(n) })),
      bytes: [[10, 10, 1], [64, 64, 5]].map(([w, h, n]) => ({ w, h, n, out: gridBytes(w, h, n) })),
    };
    // ------------------------------------------------ which drawings a conversion reaches
    const cel = (id: string, start: number, length: number, drawingId: string, extra: Record<string, unknown> = {}) => ({ id, start, length, drawingId, ...extra });
    const layers = [
      { id: 'v1', kind: 'vector', name: 'Shapes', cels: [cel('c1', 0, 4, 'd1'), cel('c2', 4, 2, 'd2', { tween: { ease: 'linear' } }), cel('c3', 6, 3, 'd1', { offset: { x: 5, y: -2.5 } }), cel('c4', 9, 1, 'd3')] },
      { id: 'p1', kind: 'pixel', name: 'Pixels', pixelSize: 2, cels: [cel('c1', 0, 3, 'p1'), cel('c2', 3, 3, 'p2', { offset: { x: 1, y: 2 } }), cel('c3', 6, 4, 'p1')] },
      { id: 'e1', kind: 'vector', name: 'Empty', cels: [] },
    ];
    const clips = [{ id: 'k1', name: 'idle', start: 2, end: 5 }, { id: 'k2', name: 'run', start: 5, end: 8 }];
    const scopes: unknown[] = [];
    for (const layer of layers)
      for (const where of ['this', 'clip', 'all'] as const)
        for (const frame of [0, 3, 4, 5, 7, 9, 12]) for (const clip of [null, { start: 2, end: 5 }, { start: 5, end: 8 }]) {
          const bakes = bakesFor(layer as never, where, frame, clip);
          scopes.push({ layer: layer.id, where, frame, clip, bakes, count: pictureCount(bakes), covers: coversLayer(layer as never, bakes) });
        }
    const arounds = [0, 2, 5, 8, 9].flatMap((frame) => [null, 'k1', 'k2', 'zz'].map((clicked) => ({ frame, clicked, out: clipAround(clips as never, frame, clicked) })));
    const arts = [
      { layer: layers[0], doc: { drawings: { d1: { kind: 'vector', shapes: [{}] } } } },
      { layer: layers[0], doc: { drawings: { d1: { kind: 'vector', shapes: [] } } } },
      { layer: layers[1], doc: { drawings: { p1: { kind: 'pixel', width: 2, height: 2 } } } },
      { layer: layers[1], doc: { drawings: { p1: { kind: 'pixel', width: 0, height: 2 } } } },
      { layer: layers[2], doc: { drawings: {} } },
    ].map((a) => ({ ...a, out: hasArt(a.doc as never, a.layer as never) }));
    // ------------------------------------------------ colours and tracing
    const art = (w: number, h: number, seed: number, colours: number, holes = true): Uint8ClampedArray => {
      const rnd = seeded(seed);
      const px = new Uint8ClampedArray(w * h * 4);
      const pal = Array.from({ length: colours }, () => [Math.floor(rnd() * 256), Math.floor(rnd() * 256), Math.floor(rnd() * 256)]);
      const cx = rnd() * w;
      const cy = rnd() * h;
      for (let y = 0; y < h; y++)
        for (let x = 0; x < w; x++) {
          const d = Math.hypot(x - cx, y - cy);
          const inside = d < Math.min(w, h) * 0.45 && (!holes || d > 2);
          const speck = rnd() < 0.04;
          if (!inside && !speck) continue;
          const c = pal[Math.floor(((x + y * 2 + Math.floor(d / 3)) % (colours * 3)) / 3) % colours];
          const i = (y * w + x) * 4;
          px[i] = c[0]; px[i + 1] = c[1]; px[i + 2] = c[2]; px[i + 3] = rnd() < 0.05 ? 90 : 255;
        }
      return px;
    };
    const grids = [
      { name: 'tiny', w: 6, h: 6, px: art(6, 6, 1, 2, false) },
      { name: 'small', w: 16, h: 16, px: art(16, 16, 2, 4) },
      { name: 'flat', w: 24, h: 20, px: art(24, 20, 3, 3) },
      { name: 'many', w: 32, h: 32, px: art(32, 32, 4, 40) },
      { name: 'photo', w: 48, h: 40, px: Uint8ClampedArray.from({ length: 48 * 40 * 4 }, (_, i) => (i % 4 === 3 ? 255 : (Math.sin(i * 0.37) * 127 + 128) | 0)) },
      { name: 'clear', w: 8, h: 8, px: new Uint8ClampedArray(8 * 8 * 4) },
    ];
    const optionSets: TraceOptions[] = [
      DEFAULT_TRACE,
      { ...DEFAULT_TRACE, colours: 4 },
      { ...DEFAULT_TRACE, edges: 'smooth', smooth: 0.1 },
      { ...DEFAULT_TRACE, edges: 'smooth', smooth: 0.9, colours: 8 },
      { ...DEFAULT_TRACE, layering: 'pieces' },
      { ...DEFAULT_TRACE, split: 'blob' },
      { ...DEFAULT_TRACE, split: 'blob', layering: 'pieces', edges: 'smooth', speck: 6 },
      { ...DEFAULT_TRACE, speck: 20, colours: 64 },
    ];
    const traces: unknown[] = [];
    for (const g of grids) {
      const mask = Uint8Array.from({ length: g.w * g.h }, (_, i) => ((i % g.w) < g.w * 0.6 ? 1 : 0));
      // A photo makes thousands of shapes: it is only separated, not traced, to keep the file small.
      if (g.name === 'photo') continue;
      for (const [oi, o] of optionSets.entries())
        for (const scale of g.name === 'many' ? [1] : [1, 3]) for (const masked of g.name === 'many' ? [false] : [false, true]) {
          let n = 0;
          const r = pixelsToShapes(g.px, g.w, g.h, scale, o, () => `s${++n}`, masked ? mask : null);
          traces.push({ grid: g.name, opts: oi, scale, masked, out: r });
        }
    }
    const seps = grids.map((g) => ({ grid: g.name, max: 5, out: (({ colours, index, counts, exact, distinct, solid }) => ({ colours, index: Array.from(index), counts, exact, distinct, solid }))(separateColours(g.px, g.w, g.h, 5)) }));
    const suggests = [[1, 16, 16, 3], [4, 100, 100, 3], [1, 400, 300, 3], [1, 400, 300, 30], [1, 400, 300, 200], [1, 40, 40, 3000], [1, 32, 32, 70]].flatMap(([pixelSize, width, height, distinct]) => ['follow', 'hug', 'smooth'].map((pref) => ({ pixelSize, width, height, distinct, pref, out: suggestTrace({ pixelSize, width, height, distinct }, { edges: pref as never }) })));
    const advice = [[3000, true, 10, 5], [10, true, 40000, 5], [10, true, 100, 500], [200, false, 100, 5], [200, true, 100, 5], [30, false, 100, 5], [100, false, 31000, 1200]].map(([distinct, exact, points, shapes]) => ({ distinct, exact, points, shapes, out: traceAdvice({ distinct: distinct as number, exact: exact as boolean, points: points as number, shapes: new Array(shapes as number) as never }) }));
    // ------------------------------------------------ the pixel steps
    const hard = [0, 100, 127, 128, 200, 255].map((a) => { const px = Uint8ClampedArray.from([10, 20, 30, a, 1, 2, 3, a]); hardenEdges(px); return { a, out: Array.from(px) }; });
    const modes = [2, 3, 4].map((sub) => {
      const sw = 3 * sub;
      const sh = 2 * sub;
      const px = art(sw, sh, 9 + sub, 3, false);
      return { sub, sw, sh, px: b64(px), out: b64(modePixels(px, sw, sh, sub)) };
    });
    // ------------------------------------------------ putting it in the document
    const pic = (x: number, y: number, w: number, h: number, seed: number) => ({ x, y, width: w, height: h, pixels: b64(Array.from({ length: w * h * 4 }, (_, i) => (i * 7 + seed) % 256)) });
    const mkDoc = (): Record<string, unknown> => ({
      id: 'doc', width: 64, height: 48, length: 10, fps: 12, clips: [],
      layers: [
        { id: 'v1', kind: 'vector', name: 'Shapes', visible: true, locked: false, opacity: 0.5, blend: 'multiply', effects: [{ id: 'fx', kind: 'blur' }], cels: [cel('c1', 0, 4, 'd1'), cel('c2', 4, 2, 'd2', { tween: {} }), cel('c3', 6, 4, 'd1')] },
        { id: 'p1', kind: 'pixel', name: 'Pixels', pixelSize: 2, visible: true, locked: false, opacity: 1, folder: 'f1', cels: [cel('c4', 0, 5, 'pd1'), cel('c5', 5, 5, 'pd2', { offset: { x: 1, y: 1 } })] },
      ],
      drawings: {
        d1: { id: 'd1', kind: 'vector', shapes: [{ id: 'a', type: 'fill' }, { id: 'b', type: 'fill' }] },
        d2: { id: 'd2', kind: 'vector', shapes: [{ id: 'c', type: 'fill' }] },
        pd1: { id: 'pd1', kind: 'pixel', width: 2, height: 2, x: 3, pixels: fromB64(b64([1, 2, 3, 255, 0, 0, 0, 0, 5, 5, 5, 255, 9, 9, 9, 255])) },
        pd2: { id: 'pd2', kind: 'pixel', width: 1, height: 1, pixels: fromB64(b64([4, 4, 4, 255])) },
      },
    });
    // The document as text, with every picture's bytes as base64.
    const dump = (doc: unknown) => {
      const out = J(doc) as { drawings: Record<string, { kind: string; pixels: unknown }> };
      for (const d of Object.values(out.drawings)) if (d.kind === 'pixel' && typeof d.pixels !== 'string') d.pixels = b64(Object.values(d.pixels as Record<string, number>));
      return out;
    };
    const toPixels: unknown[] = [];
    for (const where of ['beside', 'replace'] as const)
      for (const frames of ['this', 'all'] as const)
        for (const ids of [[], ['a']] as string[][])
          for (const whole of [undefined, true, false]) {
            const doc = mkDoc() as never as { layers: never[]; drawings: Record<string, never> };
            const layer = (doc.layers as { id: string }[]).find((l) => l.id === 'v1')!;
            const bakes = bakesFor(layer as never, frames, 1, null);
            const pictures = new Map(bakes.map((b, i) => [b.key, { x: i, y: 0, width: 2, height: 1, pixels: fromB64(pic(i, 0, 2, 1, i).pixels) }]));
            counter();
            const applied = applyToPixels(doc as never, { layerId: 'v1', bakes, where, pixelSize: 2, pictures, shapeIds: ids, ...(whole === undefined ? {} : { whole }) });
            setUidSource(null);
            const outDoc = dump(doc);
            toPixels.push({
              where, frames, ids, whole: whole ?? null,
              pictures: bakes.map((b) => ({ key: b.key, ...(() => { const p = pictures.get(b.key)!; return { x: p.x, y: p.y, width: p.width, height: p.height, pixels: b64(p.pixels) }; })() })),
              bakes, applied, doc: outDoc, words: applied ? doneWords('pixels', applied) : null,
            });
          }
    const toShapes: unknown[] = [];
    for (const where of ['beside', 'replace'] as const)
      for (const frames of ['this', 'all'] as const)
        for (const masked of [false, true])
          for (const whole of [undefined, false]) {
            const doc = mkDoc() as never as { layers: never[]; drawings: Record<string, never> };
            const layer = (doc.layers as { id: string }[]).find((l) => l.id === 'p1')!;
            const bakes = bakesFor(layer as never, frames, 1, null);
            const traced = new Map(bakes.map((b, i) => [b.key, [{ id: `t${i}a`, type: 'fill', paths: [], color: '#112233', opacity: 1 }, { id: `t${i}b`, type: 'fill', paths: [], color: '#445566', opacity: 1 }]]));
            counter();
            const mask = masked ? { width: 4, height: 3, bits: Uint8Array.from({ length: 12 }, (_, i) => (i % 2)) } : null;
            const applied = applyToShapes(doc as never, { layerId: 'p1', bakes, where, traced: traced as never, mask: mask as never, ...(whole === undefined ? {} : { whole }) });
            setUidSource(null);
            const outDoc = dump(doc);
            // What each original drawing is when the marked pixels are cleared out of it, worked out on the untouched document.
            const cleared: Record<string, unknown> = {};
            if (mask) {
              const fresh = mkDoc() as never as { drawings: Record<string, never> };
              for (const id of new Set(bakes.map((b) => b.drawingId))) {
                const d = fresh.drawings[id] as { kind: string };
                if (d.kind !== 'pixel') continue;
                const grid = Uint8ClampedArray.from(gridPixels(d as never, 32, 24));
                for (let i = 0; i < mask.bits.length && i * 4 < grid.length; i++) if (mask.bits[i]) grid.fill(0, i * 4, i * 4 + 4);
                const t = trimPixels(grid, 32, 24);
                cleared[id] = { x: t.x, y: t.y, width: t.width, height: t.height, pixels: b64(t.pixels) };
              }
            }
            toShapes.push({ where, frames, masked, whole: whole ?? null, bakes, traced: Object.fromEntries(traced), cleared, applied, doc: outDoc, words: applied ? doneWords('shapes', applied) : null });
          }
    writeGz('convert.json.gz', { grids: grids.map((g) => ({ name: g.name, w: g.w, h: g.h, px: b64(g.px) })), optionSets, sizes, scopes, arounds, arts, seps, traces, suggests, advice, hard, modes, doc: dump(mkDoc()), toPixels, toShapes, layers, clips });
  });

  it.skipIf(!run)('the picture tip editor grid', () => {
    const b64 = (a: ArrayLike<number>): string => Buffer.from(Uint8Array.from(a as ArrayLike<number>)).toString('base64');
    const fromB64 = (t: string): Uint8ClampedArray => Uint8ClampedArray.from(Buffer.from(t, 'base64'));
    const dumpGrid = (g: TipGrid) => ({ w: g.w, h: g.h, rgba: b64(g.rgba) });
    const rnd = seeded(77);
    const sample = (w: number, h: number, colours: number, soft: boolean): TipGrid => {
      const g = newGrid(w, h);
      const pal: Cell[] = Array.from({ length: colours }, () => [Math.floor(rnd() * 256), Math.floor(rnd() * 256), Math.floor(rnd() * 256), 255]);
      for (let y = 0; y < g.h; y++) for (let x = 0; x < g.w; x++) if (rnd() < 0.55) { const c = pal[Math.floor(rnd() * colours)]; setCell(g, x, y, soft ? [c[0], c[1], c[2], 20 + Math.floor(rnd() * 236)] : c); }
      return g;
    };
    const grids = [sample(1, 1, 1, false), sample(5, 4, 2, false), sample(9, 9, 3, true), sample(16, 12, 1, false), sample(32, 32, 5, true), sample(7, 20, 1, true), newGrid(6, 6)];
    const ops = grids.map((g) => {
      const c: Cell = [200, 30, 90, 180];
      const painted = copyGrid(g);
      paintLine(painted, 0, 0, g.w - 1, g.h - 1, [1, 2, 3, 255]);
      paintLine(painted, g.w + 3, -2, 1.5, g.h / 2, [9, 9, 9, 255]);
      const filled = copyGrid(g);
      const n1 = fillFrom(filled, Math.floor(g.w / 2), Math.floor(g.h / 2), c);
      const filled2 = copyGrid(g);
      const n2 = fillFrom(filled2, 0, 0, [0, 0, 0, 0]);
      const n3 = fillFrom(copyGrid(g), -1, 3, c);
      return {
        grid: dumpGrid(g), empty: isEmpty(g), colours: colourCount(g),
        cells: [[0, 0], [g.w - 1, g.h - 1], [-1, 0], [g.w, 2]].map(([x, y]) => cellAt(g, x, y)),
        painted: dumpGrid(painted), filled: dumpGrid(filled), n1, filled2: dumpGrid(filled2), n2, n3,
        across: dumpGrid(flipAcross(g)), down: dumpGrid(flipDown(g)), turned: dumpGrid(turnRight(g)),
        shifts: [[1, 0], [-2, 1], [0, -3], [40, 40]].map(([dx, dy]) => dumpGrid(shift(g, dx, dy))),
        inverted: dumpGrid(invertShape(g, c)), hard: [128, 200, 1].map((l) => dumpGrid(harden(g, l))),
        sizes: [[1, 1], [8, 8], [33, 3], [g.w + 1, g.h + 2], [Math.max(1, g.w - 3), Math.max(1, g.h - 1)]].map(([w, h]) => dumpGrid(resizeGrid(g, w, h))),
        stamps: [false, true].map((colour) => { const t = stampFromGrid(g, colour); return t ? { stamp: t.stamp, size: t.size } : null; }),
      };
    });
    // From a stamp and back.
    const fromStamps = grids.slice(1, 5).flatMap((g) => [false, true].flatMap((colour) => { const t = stampFromGrid(g, colour); return t ? [{ stamp: t.stamp, back: dumpGrid(gridFromStamp(t.stamp)) }] : []; }));
    // From a picture.
    const pictures: unknown[] = [];
    for (const [w, h, alpha] of [[8, 8, false], [8, 8, true], [64, 64, false], [64, 40, true], [100, 33, false], [20, 70, true], [1, 1, false], [33, 33, false]] as [number, number, boolean][]) {
      const px = new Uint8ClampedArray(w * h * 4);
      for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) { const i = (y * w + x) * 4; const d = Math.hypot(x - w / 2, y - h / 2); px[i] = (x * 5) % 256; px[i + 1] = (y * 7) % 256; px[i + 2] = (d * 9) % 256; px[i + 3] = alpha ? (d < Math.min(w, h) * 0.4 ? (200 + (x % 56)) : 0) : 255; }
      for (const how of ['dark', 'light', 'colours'] as const) pictures.push({ w, h, hasClear: alpha, how, px: b64(px), out: dumpGrid(gridFromPicture(w, h, fromB64(b64(px)), how, alpha)) });
    }
    writeGz('tip-grid.json.gz', { ops, fromStamps, pictures });
  });
});
