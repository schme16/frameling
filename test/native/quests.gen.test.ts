// @vitest-environment jsdom
/**
 * Reference files for native/crates/fl-app/src/app/quests: today's quest catalogue (every quest, step, word and group), every
 * step's check run on a set of scripted app states, the engine's progress through scripted events, the card's place on screen
 * and the Go live checks, so the native quests can be held to exactly what the Electron ones do.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/quests.gen.test.ts
 */
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { gzipSync } from 'node:zlib';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import '../../src/core/commands';
import '../../src/tools';
import '../../src/timeline';
import '../../src/export';
import '../../src/artboards';
import '../../src/pixel';
import '../../src/renderer/features';
import { rigFeature } from '../../src/rig';
import { tilesFeature } from '../../src/tiles';
import { cameraFeature } from '../../src/camera';
import { particlesFeature } from '../../src/particles';
import { textFeature } from '../../src/text';
import { registerFeatures } from '../../src/features/host';
import { newDoc, newPixelDrawing, newVectorDrawing, pixelGrid, setUidSource, uid } from '../../src/core/doc';
import type { Cel, Doc, Layer, PixelLayer, Shape } from '../../src/core/format';
import { resetStore, store, type State } from '../../src/core/store';
import { QUESTS } from '../../src/quests/library';
import { didWords } from '../../src/quests/did';
import { QUEST_GROUPS, questGroupOf } from '../../src/quests/groups';
import { QUEST_CATALOG } from '../../src/quests/catalog';
import { QuestEngine } from '../../src/quests/engine';
import { FRESH_PROGRESS, NO_PROBE, type Probe, type Quest, type QuestProgress, type StepCtx } from '../../src/quests/types';
import { placeCard, pointerNear, type PlaceIn } from '../../src/quests/place';
import { GO_LIVE_STEPS, stepDone, firstUndone, doneCount, type GoLiveSnapshot } from '../../src/golive/logic';
import { createStore } from '../../src/ui/mini';
import { addAnimationNow } from '../../src/animation/ops';
import { PRESETS, docFromPreset } from '../../src/ui/presets';
import { QUESTS_KEY, readSaved } from '../../src/quests/saved';
import { groupQuests } from '../../src/quests/groups';
import { setPixelSettings } from '../../src/pixel/settings';
import { notePreviewFrame, resetPreviewFramesPlayed } from '../../src/pixel/preview';
import { setTileUi } from '../../src/tiles/state';
import * as tileOps from '../../src/tiles/ops';
import { NO_TURN, setTurn } from '../../src/canvas/turn';
import { makeBouncingBall } from '../../src/templates/bouncing-ball';
import { makeArmScene } from '../../src/rig/quest';
import { makeLanternScene } from '../../src/effects/quest';
import { makeValleyScene } from '../../src/camera/quest';
import { newSpriteDoc } from '../../src/pixel/way';
import { artboardsOf, contentOf } from '../../src/artboards/model';
import { setViewSettings } from '../../src/canvas/viewSettings';
import { newParticles, presetById } from '../../src/particles/model';
import { DEFAULT_EASE } from '../../src/symbols/ops';
import { ring, stroke } from '../quests/helpers';

const GAP_ORDER = ['none', 'small', 'medium', 'large'];

registerFeatures([cameraFeature, particlesFeature, rigFeature, textFeature, tilesFeature]);

const OUT = join(__dirname, '../../native/goldens/quests');
const run = process.env.NATIVE_GOLDENS === '1';

/** A seeded stand-in for Math.random, so ids come out the same on every run and the files don't churn. */
function seeded(seed: number): () => number {
  let s = seed >>> 0;
  return () => {
    s = (s + 0x6d2b79f5) >>> 0;
    let t = s;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const b64 = (u: Uint8Array | Uint8ClampedArray): string => Buffer.from(u.buffer, u.byteOffset, u.byteLength).toString('base64');

/** The value as plain JSON: byte arrays become { "$bytes": base64 }, the way the template goldens hold them. */
function plain<T>(v: T): T {
  return JSON.parse(
    JSON.stringify(v, (_k, x) => {
      // Not `instanceof`: under jsdom the typed arrays can come from the other side of the window.
      if (ArrayBuffer.isView(x) && !(x instanceof DataView)) {
        const kind = x.constructor.name;
        return kind === 'Uint8Array' || kind === 'Uint8ClampedArray' ? { $bytes: b64(x as Uint8Array) } : Array.from(x as unknown as ArrayLike<number>);
      }
      return x;
    }),
  );
}

function write(name: string, v: unknown): void {
  mkdirSync(OUT, { recursive: true });
  const text = JSON.stringify(v) + '\n';
  writeFileSync(join(OUT, name), name.endsWith('.gz') ? gzipSync(text, { level: 9 }) : text);
}

// ---------------------------------------------------------------- the catalogue

function targetOf(t: unknown): { sel: string[] } | { fn: true } | null {
  if (!t) return null;
  if (typeof t === 'string') return { sel: [t] };
  if (Array.isArray(t)) return { sel: t as string[] };
  return { fn: true };
}

function catalogue() {
  return {
    groups: QUEST_GROUPS.map((g) => ({ id: g.id, title: g.title })),
    quests: QUESTS.map((q) => {
      const info = QUEST_CATALOG.find((c) => c.id === q.id)!;
      return {
        id: q.id,
        title: q.title,
        summary: q.summary,
        minutes: q.minutes,
        icon: q.icon,
        group: questGroupOf(q),
        ...(q.badge ? { badge: q.badge } : {}),
        ...(q.requires ? { requires: q.requires } : {}),
        ...(q.features ? { features: q.features } : {}),
        ...(q.asks ? { asks: q.asks } : {}),
        ...(q.finish ? { finish: q.finish } : {}),
        catalogueSame: JSON.stringify([info.title, info.summary, info.minutes, info.icon, info.badge, info.requires, info.features, info.asks]) === JSON.stringify([q.title, q.summary, q.minutes, q.icon, q.badge, q.requires, q.features, q.asks]),
        steps: q.steps.map((s) => ({
          id: s.id,
          say: s.say,
          ...(s.why ? { why: s.why } : {}),
          ...(s.hint ? { hint: s.hint } : {}),
          ...(s.hintAfter ? { hintAfter: s.hintAfter } : {}),
          ...(s.help ? { help: s.help } : {}),
          ...((s.did ?? didWords(q.id, s.id)) ? { did: s.did ?? didWords(q.id, s.id) } : {}),
          target: targetOf(s.target),
          show: typeof s.show === 'string' ? { command: s.show } : s.show ? { fn: true } : null,
          hasDone: !!s.done,
          hasEnter: !!s.enter,
        })),
      };
    }),
  };
}

// ---------------------------------------------------------------- scripted states

interface Extras {
  /** The pixel mirror setting (`off`, `h`, `v`, `both`). */
  symmetry: string;
  /** How many frames the pixel preview has played. */
  previewFrames: number;
  /** A tile is open for drawing. */
  editingTile: boolean;
  /** Tile mode is on. */
  tileMode: boolean;
  /** The view is turned or flipped. */
  turned: boolean;
  /** The canvas is looking through the camera. */
  looking: boolean;
  /** Paint on the open tile: across its edge or not. */
  tilePaint: '' | 'wrap' | 'flat';
}
const NO_EXTRAS: Extras = { symmetry: 'off', previewFrames: 0, editingTile: false, tileMode: false, turned: false, looking: false, tilePaint: '' };

interface Scn {
  name: string;
  doc: Doc;
  /** The open document's root, when a tile is open in a small one. */
  root?: Doc;
  ui?: Partial<State['ui']>;
  entryDoc?: Doc;
  entryUi?: Partial<State['ui']>;
  probe?: Partial<Probe>;
  entryProbe?: Partial<Probe>;
  ran?: string[];
  edits?: string[];
  frames?: number[];
  extras?: Partial<Extras>;
}

const layerOf = (doc: Doc, i = 0): Layer => doc.layers[i];

function withRing(doc: Doc, frame = 0, dx = 0, closed = true): Doc {
  const l = layerOf(doc);
  const d = newVectorDrawing();
  d.shapes = [stroke(ring(200 + dx, 150, 60, closed))];
  doc.drawings[d.id] = d;
  l.cels.push({ id: uid('c'), start: frame, length: 1, drawingId: d.id });
  l.cels.sort((a, b) => a.start - b.start);
  return doc;
}

function paintPixels(doc: Doc, layer: Layer, start: number, n: number, rgb: [number, number, number] = [20, 20, 20], extra: [number, number, number][] = []): string {
  if (layer.kind !== 'pixel') throw new Error('pixel layer');
  const g = pixelGrid(doc, layer);
  const d = newPixelDrawing(g.width, g.height);
  for (let i = 0; i < n; i++) {
    const p = i * 4;
    d.pixels[p] = rgb[0];
    d.pixels[p + 1] = rgb[1];
    d.pixels[p + 2] = rgb[2];
    d.pixels[p + 3] = 255;
  }
  extra.forEach((c, k) => {
    const p = (n + k) * 4;
    d.pixels[p] = c[0];
    d.pixels[p + 1] = c[1];
    d.pixels[p + 2] = c[2];
    d.pixels[p + 3] = 255;
  });
  doc.drawings[d.id] = d;
  layer.cels.push({ id: uid('c'), start, length: 1, drawingId: d.id });
  layer.cels.sort((a, b) => a.start - b.start);
  return d.id;
}

const clone = <T,>(v: T): T => structuredClone(v);

function bareVector(over: Partial<Parameters<typeof newDoc>[0]> = {}): Doc {
  return newDoc({ width: 400, height: 300, ...over });
}
function barePixel(): Doc {
  return newDoc({ width: 128, height: 128, pixel: { pixelSize: 8 } });
}

function spriteWithBoards(way: 'boards' | 'sheet', inked: number): Doc {
  const doc = newSpriteDoc({ way, width: 32, height: 32 });
  const boards = artboardsOf(doc);
  for (let i = 0; i < Math.min(inked, boards.length); i++) {
    const c = contentOf(doc, boards[i].id)!;
    const layer = c.layers[0];
    const cel = layer.cels[0] ?? c.cels?.[layer.id]?.[0];
    const d = doc.drawings[cel.drawingId];
    if (d.kind === 'pixel') {
      // A blank drawing holds nothing, so give it the whole grid to paint on.
      const g = pixelGrid(doc, layer as PixelLayer);
      Object.assign(d, { x: 0, y: 0, width: g.width, height: g.height });
      d.pixels = new Uint8ClampedArray(g.width * g.height * 4);
      d.pixels[0] = 10;
      d.pixels[3] = 255;
    }
  }
  return doc;
}

function tweenDoc(move: boolean, ease?: string): Doc {
  const doc = bareVector();
  const l = layerOf(doc);
  const mk = (x: number, rot = 0, sx = 1): string => {
    const d = newVectorDrawing();
    d.shapes = [{ id: uid('s'), type: 'instance', symbolId: 'sym1', transform: { x, y: 100, scaleX: sx, scaleY: 1, rotation: rot, skew: 0 }, opacity: 1 } as unknown as Shape];
    doc.drawings[d.id] = d;
    return d.id;
  };
  const a = mk(100);
  const b = mk(move ? 460 : 101);
  l.cels.push({ id: uid('c'), start: 0, length: 8, drawingId: a, tween: { ease: ease ?? DEFAULT_EASE } } as Cel, { id: uid('c'), start: 8, length: 1, drawingId: b });
  return doc;
}

function withEmitter(doc: Doc, tweak: 'none' | 'motion' | 'colour'): Doc {
  const l = layerOf(doc);
  const s = newParticles(uid('s'), 'confetti', { x: 200, y: 150 }, { width: 400, height: 300 }, 7);
  if (tweak === 'motion') s.gravity += 260;
  if (tweak === 'colour') s.colorStart = '#4fd1a5';
  const d = newVectorDrawing();
  d.shapes = [s];
  doc.drawings[d.id] = d;
  l.cels.push({ id: uid('c'), start: 0, length: 12, drawingId: d.id });
  return doc;
}

function withText(doc: Doc, animators: { kind: string }[]): Doc {
  const l = layerOf(doc);
  const d = newVectorDrawing();
  d.shapes = [
    {
      id: uid('t'),
      type: 'text',
      text: 'Hello!',
      font: 'Fredoka',
      size: 60,
      weight: 600,
      color: '#000000',
      align: 'center',
      opacity: 1,
      transform: { x: 200, y: 150, scaleX: 1, scaleY: 1, rotation: 0, skew: 0 },
      ...(animators.length ? { animators } : {}),
    } as unknown as Shape,
  ];
  doc.drawings[d.id] = d;
  l.cels.push({ id: uid('c'), start: 0, length: 12, drawingId: d.id });
  return doc;
}

function withGlow(doc: Doc, size: number, keys = false): Doc {
  const lantern = doc.layers.find((l) => l.name === 'Lantern')!;
  const values = { size, strength: 1, colour: '#ffd36a' } as Record<string, unknown>;
  lantern.effects = [{ id: uid('fx'), kind: 'glow', on: true, values, ...(keys ? { keys: [{ frame: 0, values: { ...values } }, { frame: 6, values: { ...values, strength: 2.4 } }] } : {}) } as never];
  return doc;
}

function withBones(doc: Doc, bones: number, attach: boolean, poseLater: boolean): Doc {
  const upper = doc.layers.find((l) => l.name === 'Upper arm')!;
  const fore = doc.layers.find((l) => l.name === 'Forearm')!;
  if (bones > 0) {
    const list = Array.from({ length: bones }, (_, i) => ({ id: uid('b'), name: `Bone ${i + 1}`, parent: i ? 'x' : null, x: 260 + i * 170, y: 300, length: 170, rotation: 0 }));
    (upper as unknown as { rig: unknown }).rig = { bones: list };
    if (attach) {
      (upper as unknown as { bind: unknown }).bind = { bone: list[0].id };
      (fore as unknown as { bind: unknown }).bind = { bone: list[bones - 1].id };
    }
    if (poseLater) {
      const d = newVectorDrawing();
      (d as unknown as { pose: unknown }).pose = { [list[0].id]: { r: -50 } };
      doc.drawings[d.id] = d;
      upper.cels.push({ id: uid('c'), start: 12, length: 12, drawingId: d.id });
    }
  }
  return doc;
}

function withCamera(doc: Doc, keys: number, tween: boolean): Doc {
  const cam: Record<string, unknown> = { id: uid('l'), name: 'Camera', kind: 'camera', visible: true, locked: false, opacity: 1, cels: [] };
  for (let i = 0; i < keys; i++) {
    const d = { id: uid('d'), kind: 'camera', view: { x: 100 + i * 500, y: 260, zoom: 1, rotation: 0 } };
    doc.drawings[d.id] = d as never;
    (cam.cels as Cel[]).push({ id: uid('c'), start: i * 12, length: 12, drawingId: d.id, ...(tween && i === 0 ? { tween: { ease: 'easeInOut' } } : {}) } as Cel);
  }
  doc.layers.push(cam as never);
  return doc;
}

function withTiles(doc: Doc, tiles: number, stamped: number): Doc {
  if (tiles) (doc as unknown as { tileset: unknown }).tileset = { tileWidth: 16, tileHeight: 16, nextKey: tiles + 1, tiles: Array.from({ length: tiles }, (_, i) => ({ key: i + 1, name: `Tile ${i + 1}`, drawingId: 'x' })) };
  if (stamped >= 0) {
    const layer = { id: uid('l'), name: 'Level', kind: 'tilemap', pixelSize: 8, visible: true, locked: false, opacity: 1, cels: [] } as unknown as Layer;
    const d = { id: uid('d'), kind: 'tilemap', columns: 8, rows: 6, cells: new Uint32Array(48) } as never as Doc['drawings'][string];
    for (let i = 0; i < stamped; i++) (d as unknown as { cells: Uint32Array }).cells[i] = 1;
    doc.drawings[d.id] = d;
    layer.cels.push({ id: uid('c'), start: 0, length: 1, drawingId: d.id });
    doc.layers.push(layer);
  }
  return doc;
}

function scenarios(): Scn[] {
  const out: Scn[] = [];
  const add = (s: Scn) => out.push(s);

  // Plain vector pages.
  const empty = bareVector();
  add({ name: 'vector page, empty', doc: empty });
  add({ name: 'vector page, empty, playing', doc: clone(empty), ui: { playing: true } });
  add({ name: 'vector page, empty, fill tool', doc: clone(empty), ui: { tool: 'fill' } });
  add({ name: 'vector page, empty, other tool', doc: clone(empty), ui: { tool: 'pencil' } });
  const ink = withRing(bareVector());
  add({ name: 'one closed ring at frame 0', doc: ink });
  add({ name: 'one closed ring, frame 3', doc: clone(ink), ui: { frame: 3 } });
  add({ name: 'one closed ring, fill edits', doc: clone(ink), edits: ['Draw stroke', 'Fill'], ran: ['tools.fill'] });
  add({ name: 'one closed ring, recolour edit', doc: clone(ink), edits: ['Recolour fill'] });
  add({ name: 'open squiggle', doc: withRing(bareVector(), 0, 0, false) });
  const two = withRing(withRing(bareVector()), 1);
  add({ name: 'two identical rings on frames 0, 1', doc: two, ui: { frame: 1 } });
  add({ name: 'two identical rings, ran duplicate', doc: clone(two), ran: ['timeline.duplicateKey'], ui: { frame: 1 } });
  add({ name: 'two rings, second moved', doc: withRing(withRing(bareVector()), 1, 90), ui: { frame: 1 } });
  const held = withRing(bareVector());
  held.layers[0].cels[0].length = 2;
  add({ name: 'ring held for two frames', doc: held, entryDoc: withRing(bareVector()) });
  add({ name: 'ring, same hold as entry', doc: clone(ink), entryDoc: clone(ink) });
  add({ name: 'frames visited 0 to 3', doc: clone(ink), frames: [0, 1, 2, 3] });
  add({ name: 'frames visited 0 to 2', doc: clone(ink), frames: [0, 1, 2] });
  add({ name: 'ran the hold command', doc: clone(ink), ran: ['timeline.hold2'] });

  // The bouncing ball example.
  const ball = makeBouncingBall();
  add({ name: 'bouncing ball, frame 0', doc: ball });
  const squash = ball.markers.find((m) => m.name === 'contact')?.frame ?? 8;
  add({ name: 'bouncing ball, on the squash frame', doc: clone(ball), ui: { frame: squash } });
  add({ name: 'bouncing ball, off the squash frame', doc: clone(ball), ui: { frame: squash + 1 } });
  const bouncedHeld = clone(ball);
  bouncedHeld.layers[0].cels[0].length += 1;
  add({ name: 'bouncing ball, holds changed since entry', doc: bouncedHeld, entryDoc: clone(ball) });
  add({ name: 'bouncing ball, playing', doc: clone(ball), ui: { playing: true } });
  const renamedBall = clone(ball);
  renamedBall.name = 'My ball';
  add({ name: 'ball scene renamed', doc: renamedBall });

  // Pixel pages.
  const px = barePixel();
  add({ name: 'pixel page, empty', doc: px });
  const px5 = barePixel();
  paintPixels(px5, px5.layers[0], 0, 5);
  add({ name: 'pixel page, 5 pixels', doc: px5 });
  const px8 = barePixel();
  paintPixels(px8, px8.layers[0], 0, 8);
  add({ name: 'pixel page, 8 pixels', doc: px8 });
  const px12 = barePixel();
  paintPixels(px12, px12.layers[0], 0, 12);
  add({ name: 'pixel page, 12 pixels, fill edit', doc: px12, edits: ['Fill'] });
  add({ name: 'pixel page, 12 pixels, shade edit', doc: clone(px12), edits: ['Shade pixels'] });
  add({ name: 'pixel page, 12 pixels, outline edit', doc: clone(px12), edits: ['Add outline'], ran: ['pixel.outline'] });
  const pxTwoColours = barePixel();
  paintPixels(pxTwoColours, pxTwoColours.layers[0], 0, 9, [10, 10, 10], [[200, 20, 20]]);
  add({ name: 'pixel page, two colours', doc: pxTwoColours });
  add({ name: 'pixel page, colours swapped', doc: clone(px12), ui: { color: '#ffc94a', fillColor: '#1d1b26' }, entryUi: { color: '#1d1b26', fillColor: '#ffc94a' } });
  add({ name: 'pixel page, colours the same as entry', doc: clone(px12), ui: { color: '#1d1b26', fillColor: '#ffc94a' }, entryUi: { color: '#1d1b26', fillColor: '#ffc94a' } });
  add({ name: 'pixel page, colours same as each other', doc: clone(px12), ui: { color: '#ff0000', fillColor: '#ff0000' }, entryUi: { color: '#ff0000', fillColor: '#ff0000' } });
  const pxCopy = barePixel();
  paintPixels(pxCopy, pxCopy.layers[0], 0, 8);
  paintPixels(pxCopy, pxCopy.layers[0], 1, 8);
  add({ name: 'pixel pages 0 and 1 the same', doc: pxCopy, ui: { frame: 1 } });
  const pxChanged = barePixel();
  paintPixels(pxChanged, pxChanged.layers[0], 0, 8);
  paintPixels(pxChanged, pxChanged.layers[0], 1, 5);
  add({ name: 'pixel pages 0 and 1 differ', doc: pxChanged, ui: { frame: 1 } });
  add({ name: 'pixel mirror on', doc: clone(px), extras: { symmetry: 'h' } });
  add({ name: 'pixel mirror command ran', doc: clone(px), ran: ['pixel.mirror'] });
  add({ name: 'pixel preview watched', doc: clone(px), extras: { previewFrames: 24 } });
  add({ name: 'pixel preview barely watched', doc: clone(px), extras: { previewFrames: 10 } });
  add({ name: 'pixel preview size command', doc: clone(px), ran: ['pixel.previewSize'] });
  add({ name: 'pixel preview play command', doc: clone(px), ran: ['pixel.previewPlay'] });

  // Ways of building a sprite.
  for (const way of ['boards', 'sheet'] as const)
    for (const n of [0, 1, 2, 3]) add({ name: `${way}, ${n} inked`, doc: spriteWithBoards(way, n) });
  add({ name: 'boards, play all ran', doc: spriteWithBoards('boards', 3), ran: ['artboards.playAll'] });

  // Export.
  add({ name: 'export open, gif card', doc: clone(empty), probe: { exportOpen: true, exportFormat: 'gif' } });
  add({ name: 'export open, png card', doc: clone(empty), probe: { exportOpen: true, exportFormat: 'png' } });
  add({ name: 'export open, sheet card', doc: clone(empty), probe: { exportOpen: true, exportFormat: 'sheet' } });
  add({ name: 'export open, no card', doc: clone(empty), probe: { exportOpen: true, exportFormat: null } });
  add({ name: 'export shut, gif', doc: clone(empty), probe: { exportOpen: false, exportFormat: 'gif' } });

  // The bucket's gap.
  for (const g of GAP_ORDER) add({ name: `gap ${g}, entry none`, doc: clone(empty), probe: { fillGap: g }, entryProbe: { fillGap: 'none' } });
  add({ name: 'gap unknown', doc: clone(empty), probe: { fillGap: null }, entryProbe: { fillGap: null } });

  // Symbols and tweens.
  add({ name: 'tween, not moved', doc: tweenDoc(false) });
  add({ name: 'tween, moved', doc: tweenDoc(true) });
  add({ name: 'tween, moved, bounce ease', doc: tweenDoc(true, 'bounceOut') });
  add({ name: 'tween, default ease', doc: tweenDoc(false, DEFAULT_EASE as string) });

  // Particles.
  add({ name: 'emitter, as the preset', doc: withEmitter(bareVector(), 'none') });
  add({ name: 'emitter, motion changed', doc: withEmitter(bareVector(), 'motion') });
  add({ name: 'emitter, colour changed', doc: withEmitter(bareVector(), 'colour') });
  const shuffled = withEmitter(bareVector(), 'none');
  const entryEmitter = clone(shuffled);
  for (const d of Object.values(shuffled.drawings)) for (const s of (d as { shapes: { seed?: number }[] }).shapes) if (s.seed !== undefined) s.seed = 99;
  add({ name: 'emitter, reshuffled since entry', doc: shuffled, entryDoc: entryEmitter });
  add({ name: 'emitter, same seed as entry', doc: clone(entryEmitter), entryDoc: clone(entryEmitter) });

  // Text.
  add({ name: 'text, typed', doc: withText(bareVector(), []) });
  add({ name: 'text, one animator', doc: withText(bareVector(), [{ kind: 'scale' }]) });
  add({ name: 'text, two animators', doc: withText(bareVector(), [{ kind: 'scale' }, { kind: 'fade' }]) });
  add({ name: 'text, a wave', doc: withText(bareVector(), [{ kind: 'wave' }]) });

  // Effects.
  const lantern = makeLanternScene();
  add({ name: 'lantern scene', doc: lantern });
  add({ name: 'lantern, small glow', doc: withGlow(makeLanternScene(), 12) });
  add({ name: 'lantern, big glow', doc: withGlow(makeLanternScene(), 32) });
  add({ name: 'lantern, glow that flickers', doc: withGlow(makeLanternScene(), 12, true) });
  const lit = makeLanternScene();
  lit.layers.find((l) => l.name === 'Light')!.blend = 'add';
  add({ name: 'lantern, light layer added', doc: lit });
  const dodge = makeLanternScene();
  dodge.layers[0].blend = 'color-dodge';
  add({ name: 'lantern, ground dodges', doc: dodge });

  // Rig.
  const arm = makeArmScene();
  add({ name: 'arm scene', doc: arm });
  add({ name: 'arm, one bone', doc: withBones(makeArmScene(), 1, false, false) });
  add({ name: 'arm, two bones', doc: withBones(makeArmScene(), 2, false, false) });
  add({ name: 'arm, attached', doc: withBones(makeArmScene(), 2, true, false) });
  add({ name: 'arm, posed later', doc: withBones(makeArmScene(), 2, true, true) });

  // Camera.
  const valley = makeValleyScene();
  add({ name: 'valley scene', doc: valley });
  add({ name: 'valley, a camera', doc: withCamera(makeValleyScene(), 1, false) });
  add({ name: 'valley, camera moves', doc: withCamera(makeValleyScene(), 2, false) });
  add({ name: 'valley, camera glides', doc: withCamera(makeValleyScene(), 2, true) });
  const deep = withCamera(makeValleyScene(), 2, true);
  deep.layers.find((l) => l.name === 'Far hills')!.depth = 3;
  add({ name: 'valley, far hills pushed back', doc: deep });
  add({ name: 'valley, looking through the camera', doc: clone(deep), extras: { looking: true } });

  // Tiles.
  add({ name: 'tiles, none', doc: withTiles(barePixel(), 0, -1) });
  add({ name: 'tiles, one made', doc: withTiles(barePixel(), 1, -1), entryDoc: withTiles(barePixel(), 0, -1) });
  add({ name: 'tiles, one made and entry had one', doc: withTiles(barePixel(), 1, -1), entryDoc: withTiles(barePixel(), 1, -1) });
  add({ name: 'tiles, ran new', doc: withTiles(barePixel(), 0, -1), ran: ['tiles.new'] });
  add({ name: 'tiles, ran newAndDraw', doc: withTiles(barePixel(), 0, -1), ran: ['tiles.newAndDraw'] });
  add({ name: 'tiles, ran done', doc: withTiles(barePixel(), 0, -1), ran: ['tiles.done'] });
  add({ name: 'tiles, a tilemap layer', doc: withTiles(barePixel(), 1, 0) });
  add({ name: 'tiles, two stamped', doc: withTiles(barePixel(), 1, 2) });
  add({ name: 'tiles, four stamped', doc: withTiles(barePixel(), 1, 4) });
  add({ name: 'tiles, four stamped, other layer active', doc: withTiles(barePixel(), 1, 4), ui: { activeLayerId: 'nope' } });
  add({ name: 'tiles, tile open, tile mode on', doc: withTiles(barePixel(), 1, -1), extras: { editingTile: true, tileMode: true } });
  add({ name: 'tiles, tile open, tile mode off', doc: withTiles(barePixel(), 1, -1), extras: { editingTile: true, tileMode: false } });
  add({ name: 'tiles, tile open, wrapped paint', doc: withTiles(barePixel(), 1, -1), edits: ['Draw pixels'], extras: { editingTile: true, tileMode: true, tilePaint: 'wrap' } });
  add({ name: 'tiles, tile open, wrapped paint, no edits', doc: withTiles(barePixel(), 1, -1), extras: { editingTile: true, tileMode: true, tilePaint: 'wrap' } });
  add({ name: 'tiles, tile open, flat paint', doc: withTiles(barePixel(), 1, -1), edits: ['Draw pixels'], extras: { editingTile: true, tileMode: true, tilePaint: 'flat' } });
  add({ name: 'tiles, none open, tile mode on', doc: withTiles(barePixel(), 1, -1), extras: { editingTile: false, tileMode: true } });

  // The view.
  add({ name: 'view turned', doc: clone(empty), extras: { turned: true } });
  add({ name: 'view straight', doc: clone(empty), extras: { turned: false } });

  return out;
}

/** A tile that wraps: the pixels run off one edge and come back on the other. */
function tileWrapDoc(wrap: boolean): Doc {
  const doc = newDoc({ width: 128, height: 128, pixel: { pixelSize: 8 } });
  const g = pixelGrid(doc, doc.layers[0] as PixelLayer);
  const d = newPixelDrawing(g.width, g.height);
  const set = (x: number, y: number) => {
    const i = (y * g.width + x) * 4;
    d.pixels[i + 3] = 255;
  };
  if (wrap) {
    set(0, 5);
    set(g.width - 1, 5);
  } else {
    set(4, 5);
    set(5, 5);
  }
  doc.drawings[d.id] = d;
  doc.layers[0].cels.push({ id: uid('c'), start: 0, length: 1, drawingId: d.id });
  return doc;
}

function stepsWithChecks(): { quest: Quest; i: number }[] {
  return QUESTS.filter((q) => q.id !== 'go-live').flatMap((quest) => quest.steps.map((s, i) => ({ s, quest, i })).filter((x) => x.s.done).map((x) => ({ quest, i: x.i })));
}

/** Runs every step's check on the scenario, with the module state the scenario asks for. */
function evaluate(s: Scn): { results: string[]; doc: Doc; root: Doc; entryDoc: Doc } {
  const extras = { ...NO_EXTRAS, ...s.extras };
  let doc = s.doc;
  const root = s.root ?? s.doc;
  resetStore(root);
  if (extras.editingTile) {
    // A real tile open for drawing, so the check that reads the store sees it.
    const key = tileOps.newTile();
    tileOps.editTile(key);
    if (extras.tilePaint) {
      const open = store().get().doc;
      const d = Object.values(open.drawings)[0];
      store().update('Draw pixels', (draft) => {
        const px = (draft.drawings[d.id] as { pixels: Uint8ClampedArray; width: number }).pixels;
        const w = (draft.drawings[d.id] as { width: number }).width;
        const set = (x: number, y: number) => void (px[(y * w + x) * 4 + 3] = 255);
        if (extras.tilePaint === 'wrap') (set(0, 5), set(w - 1, 5));
        else (set(4, 5), set(5, 5));
      });
    }
    doc = store().get().doc;
  } else {
    store().load(doc);
  }
  resetPreviewFramesPlayed();
  for (let i = 0; i < extras.previewFrames; i++) notePreviewFrame();
  setPixelSettings({ symmetry: extras.symmetry as never });
  setTileUi({ tileMode: extras.tileMode });
  setViewSettings({ throughCamera: extras.looking, throughBy: {} });
  setTurn(extras.turned ? { angle: 90, flip: false } : NO_TURN);
  const ui = { ...store().get().ui, ...(s.ui ?? {}) };
  const state: State = { doc: store().get().doc, ui };
  const entryState: State = { doc: s.entryDoc ?? state.doc, ui: { ...ui, ...(s.entryUi ?? {}) } };
  const probe: Probe = { ...NO_PROBE, ...(s.probe ?? {}) };
  const ctx: StepCtx = {
    state,
    prev: state,
    entry: { state: entryState, probe: { ...NO_PROBE, ...(s.entryProbe ?? {}) } },
    probe,
    ran: new Set(s.ran ?? []),
    edits: s.edits ?? [],
    frames: new Set(s.frames ?? [ui.frame]),
    elapsed: 0,
  };
  const yes: string[] = [];
  for (const { quest, i } of stepsWithChecks()) {
    let ok = false;
    try {
      ok = !!quest.steps[i].done!(ctx);
    } catch {
      ok = false;
    }
    yes.push(`${quest.id}/${quest.steps[i].id}:${ok ? 1 : 0}`);
  }
  return { results: yes, doc: state.doc, root: store().rootDoc(), entryDoc: entryState.doc };
}


// ---------------------------------------------------------------- the engine

interface Op {
  op: string;
  [k: string]: unknown;
}

interface Script {
  name: string;
  /** Indexes into the scenario list: the states the app passes through. */
  states: number[];
  storage?: string;
  probes?: Partial<Probe>[];
  ops: Op[];
}

function memoryStorage(initial: Record<string, string> = {}) {
  const data = new Map(Object.entries(initial));
  return { getItem: (k: string) => data.get(k) ?? null, setItem: (k: string, v: string) => void data.set(k, v), data };
}

function runScript(script: Script, pool: Scn[]) {
  const states: State[] = script.states.map((i) => {
    const scn = pool[i];
    resetStore(scn.doc);
    return { doc: scn.doc, ui: { ...store().get().ui, ...(scn.ui ?? {}) } };
  });
  const labels = script.states.map((i) => pool[i].edits?.[pool[i].edits!.length - 1] ?? null);
  let cur = 0;
  let canRedo = false;
  let view = false;
  const listeners = new Set<() => void>();
  const source = {
    get: () => states[cur],
    subscribe: (fn: () => void) => (listeners.add(fn), () => void listeners.delete(fn)),
    undoLabel: () => labels[cur],
    canRedo: () => canRedo,
    lastChangeWasView: () => view,
  };
  const storage = memoryStorage(script.storage ? { [QUESTS_KEY]: script.storage } : {});
  const progress = createStore<QuestProgress>({ ...FRESH_PROGRESS });
  const clock = { t: 1000 };
  let probe: Probe = { ...NO_PROBE };
  const ranCommands: string[] = [];
  const engine = new QuestEngine({
    source,
    progress,
    getQuest: (id) => QUESTS.find((q) => q.id === id),
    runCommand: (id) => void ranCommands.push(id),
    probe: () => probe,
    storage,
    now: () => clock.t,
  });
  const events: unknown[] = [];
  engine.on((e) => {
    events.push({ kind: e.kind, quest: e.quest.id, ...(e.kind === 'step' ? { step: e.step.id, index: e.index, skipped: e.skipped } : {}), ...(e.kind === 'finish' ? { badge: e.badge?.id ?? null } : {}) });
  });
  const log: unknown[] = [];
  const snap = (label: string, result?: unknown) => {
    const c = engine.current();
    log.push({
      op: label,
      ...(result === undefined ? {} : { result }),
      progress: progress.get(),
      current: c ? { quest: c.quest.id, step: c.step.id, index: c.index } : null,
      events: events.splice(0),
      saved: storage.data.get(QUESTS_KEY) ?? null,
      ran: ranCommands.splice(0),
    });
  };
  snap('new');
  for (const o of script.ops) {
    let result: unknown;
    switch (o.op) {
      case 'state':
        cur = o.n as number;
        canRedo = !!o.canRedo;
        view = !!o.view;
        // The change is a new edit only when the document differs.
        for (const fn of [...listeners]) fn();
        break;
      case 'probe':
        probe = { ...NO_PROBE, ...(o.value as Partial<Probe>) };
        break;
      case 'advance':
        clock.t += o.ms as number;
        break;
      case 'start':
        result = engine.start(o.id as string, o.step === undefined ? {} : { step: o.step as number });
        break;
      case 'stop':
        engine.stop();
        break;
      case 'resume':
        result = engine.resume();
        break;
      case 'skip':
        engine.skip();
        break;
      case 'back':
        result = engine.back();
        break;
      case 'next':
        engine.next();
        break;
      case 'command':
        engine.noteCommand(o.id as string);
        break;
      case 'tick':
        engine.tick();
        break;
      case 'reset':
        engine.resetAll();
        break;
      default:
        throw new Error(`no op ${o.op}`);
    }
    snap(JSON.stringify(o), result);
  }
  return { name: script.name, storage: script.storage ?? null, states: script.states, labels, ops: script.ops, probes: script.probes ?? [], log };
}

function engineScripts(pool: Scn[]): Script[] {
  const at = (name: string) => {
    const i = pool.findIndex((s) => s.name === name);
    if (i < 0) throw new Error(`no scenario ${name}`);
    return i;
  };
  const E = at('vector page, empty');
  const R = at('one closed ring at frame 0');
  const R2 = at('two identical rings on frames 0, 1');
  const R2c = at('two rings, second moved');
  const RF = at('one closed ring, fill edits');
  const PLAY = at('vector page, empty, playing');
  const BALL = at('bouncing ball, frame 0');
  const BALLSQ = at('bouncing ball, on the squash frame');
  const PX0 = at('pixel page, empty');
  const PX8 = at('pixel page, 8 pixels');
  const PX12 = at('pixel page, 12 pixels, fill edit');
  const PXC = at('pixel pages 0 and 1 the same');
  const PXD = at('pixel pages 0 and 1 differ');
  return [
    {
      name: 'first animation, step by step',
      states: [E, R, R2, R2c, R2c],
      ops: [
        { op: 'start', id: 'first-animation' },
        { op: 'state', n: 1 },
        { op: 'state', n: 2 },
        { op: 'state', n: 3 },
        { op: 'state', n: 4 },
        { op: 'command', id: 'timeline.play' },
      ],
    },
    {
      name: 'first animation, starting where the first steps are done already',
      states: [R2c],
      ops: [{ op: 'start', id: 'first-animation' }, { op: 'tick' }],
    },
    {
      name: 'first animation, put down, picked up, stepped back and skipped',
      states: [E, R, R2, R2c],
      ops: [
        { op: 'start', id: 'first-animation' },
        { op: 'state', n: 1 },
        { op: 'stop' },
        { op: 'resume' },
        { op: 'state', n: 2 },
        { op: 'back' },
        { op: 'state', n: 3 },
        { op: 'back' },
        { op: 'back' },
        { op: 'back' },
        { op: 'skip' },
        { op: 'skip' },
        { op: 'skip' },
        { op: 'skip' },
        { op: 'skip' },
      ],
    },
    {
      name: 'first animation, the last step ends without a badge when skipped, and the badge when done',
      states: [R2c, PLAY],
      ops: [{ op: 'start', id: 'first-animation', step: 3 }, { op: 'skip' }, { op: 'start', id: 'first-animation', step: 3 }, { op: 'command', id: 'x' }, { op: 'state', n: 1 }, { op: 'start', id: 'bouncing-ball' }, { op: 'reset' }],
    },
    {
      name: 'the quiet hint',
      states: [E, E],
      ops: [
        { op: 'start', id: 'first-animation' },
        { op: 'advance', ms: 19000 },
        { op: 'tick' },
        { op: 'advance', ms: 2000 },
        { op: 'tick' },
        { op: 'state', n: 1 },
        { op: 'tick' },
        { op: 'advance', ms: 25000 },
        { op: 'tick' },
        { op: 'command', id: 'anything' },
        { op: 'tick' },
      ],
    },
    {
      name: 'bouncing ball and the frames visited',
      states: [BALL, BALL, BALLSQ, BALLSQ],
      ops: [
        { op: 'start', id: 'bouncing-ball', step: 1 },
        { op: 'state', n: 1 },
        { op: 'state', n: 2 },
        { op: 'state', n: 3 },
        { op: 'next' },
        { op: 'next' },
      ],
    },
    {
      name: 'a step that needs a command',
      states: [E, E],
      ops: [{ op: 'start', id: 'turn-the-page' }, { op: 'command', id: 'view.turnRight' }, { op: 'next' }],
    },
    {
      name: 'share it and the export card',
      states: [E, E, E],
      ops: [
        { op: 'start', id: 'share-it' },
        { op: 'probe', value: { exportOpen: true, exportFormat: 'png' } },
        { op: 'tick' },
        { op: 'probe', value: { exportOpen: true, exportFormat: 'gif' } },
        { op: 'tick' },
        { op: 'start', id: 'nothing-like-this' },
      ],
    },
    {
      name: 'the bucket and the gap',
      states: [R, RF, RF],
      ops: [
        { op: 'start', id: 'fill-it-in', step: 1 },
        { op: 'state', n: 1 },
        { op: 'start', id: 'fill-it-in', step: 2 },
        { op: 'state', n: 1 },
        { op: 'probe', value: { fillGap: 'small' } },
        { op: 'tick' },
        { op: 'state', n: 2 },
      ],
    },
    {
      name: 'pixel pal, undo is not an edit',
      states: [PX0, PX8, PX12, PXC, PXD],
      ops: [
        { op: 'start', id: 'pixel-pal' },
        { op: 'state', n: 1 },
        { op: 'state', n: 2, canRedo: true },
        { op: 'state', n: 3, view: true },
        { op: 'state', n: 4 },
      ],
    },
    {
      name: 'saved progress is read back',
      storage: JSON.stringify({ v: 1, completed: ['first-animation', 7, 'tiles'], badges: ['flipbooker'], paused: { id: 'bouncing-ball', step: 2 } }),
      states: [BALL, BALL],
      ops: [{ op: 'resume' }, { op: 'tick' }, { op: 'stop' }],
    },
    {
      name: 'saved progress that is damaged',
      storage: JSON.stringify({ v: 1, completed: 'nope', badges: [1], paused: { id: 'x', step: 1.5 } }),
      states: [E],
      ops: [{ op: 'resume' }, { op: 'start', id: 'turn-the-page' }, { op: 'stop' }],
    },
  ];
}

// ---------------------------------------------------------------- the card's place

function placeCases() {
  const r = seeded(33);
  const int = (a: number, b: number) => Math.floor(a + r() * (b - a));
  const cases: { in: PlaceIn; out: unknown }[] = [];
  const box = (maxw: number, maxh: number, view: { w: number; h: number }) => {
    const left = int(0, view.w - 20);
    const top = int(0, view.h - 20);
    return { left, top, right: Math.min(view.w, left + int(10, maxw)), bottom: Math.min(view.h, top + int(10, maxh)) };
  };
  for (let n = 0; n < 400; n++) {
    const view = n % 5 === 0 ? { w: int(520, 700), h: int(380, 520) } : { w: int(900, 1800), h: int(600, 1000) };
    const insets = { top: int(30, 60), bottom: int(20, 40) };
    const wide = Math.min(420, view.w - 24);
    const sizes = wide > 320 ? [{ w: wide, h: int(150, 300) }, { w: 320, h: int(200, 380) }] : [{ w: wide, h: int(150, 300) }];
    const input: PlaceIn = {
      view,
      insets,
      sizes,
      bar: { w: 270, h: 40 },
      target: n % 7 === 0 ? null : box(200, 120, view),
      avoid: n % 3 === 0 ? [] : [box(view.w * 0.8, view.h * 0.8, view)],
    };
    if (n % 4 === 1) input.tucked = true;
    if (n % 9 === 2) input.peek = true;
    if (n % 6 === 3) input.pinned = { left: int(0, view.w), top: int(0, view.h) };
    if (n % 8 === 4) input.current = placeCard({ ...input, current: null, pinned: null });
    if (n % 8 === 5 && input.target) {
      const first = placeCard({ ...input, current: null, pinned: null });
      input.target = { left: input.target.left + 1, top: input.target.top, right: input.target.right + 1, bottom: input.target.bottom };
      input.current = first;
    }
    cases.push({ in: input, out: placeCard(input) });
  }
  const near = [] as unknown[];
  for (let n = 0; n < 60; n++) {
    const b = n % 10 === 0 ? null : { left: int(0, 500), top: int(0, 400), right: int(500, 900), bottom: int(400, 700) };
    const pt = n % 11 === 0 ? null : { left: int(0, 900), top: int(0, 700) };
    const pad = n % 2 ? 24 : 40;
    near.push({ box: b, p: pt, pad, out: pointerNear(b, pt, pad) });
  }
  return { cases, near };
}

function goLiveCases() {
  const keys: (keyof GoLiveSnapshot)[] = ['audienceOn', 'setupFileSaved', 'doorAddressCopied', 'obsConnected', 'streamSafeOn', 'twitchSignedIn', 'overlayAddressCopied', 'overlayTested'];
  const cases = [];
  for (let m = 0; m < 1 << keys.length; m++) {
    const snap = Object.fromEntries(keys.map((k, i) => [k, !!(m & (1 << i))])) as unknown as GoLiveSnapshot;
    cases.push({ snap, steps: GO_LIVE_STEPS.map((st) => stepDone(st, snap)), first: firstUndone(snap), count: doneCount(snap) });
  }
  return { steps: GO_LIVE_STEPS, cases };
}

function savedCases() {
  const raws: (string | null)[] = [
    null,
    '',
    'not json',
    '{}',
    '{"v":1}',
    JSON.stringify({ v: 1, completed: ['a', 1, 'b'], badges: ['x'], paused: { id: 'p', step: 2 } }),
    JSON.stringify({ v: 1, completed: 'nope', badges: {}, paused: { id: 'p', step: 2.5 } }),
    JSON.stringify({ v: 1, completed: [], badges: [], paused: { id: 'p', step: -3 } }),
    JSON.stringify({ v: 1, completed: [], badges: [], paused: { id: 4, step: 1 } }),
    JSON.stringify({ v: 1, completed: [], badges: [], paused: null }),
    '[1,2]',
    '5',
  ];
  return raws.map((raw) => ({ raw, out: readSaved({ getItem: () => raw }) }));
}

function groupCases() {
  const info = QUESTS.map((q) => ({ ...q, steps: undefined })) as never[];
  const sets = [[], ['first-animation'], ['first-animation', 'bouncing-ball', 'pixel-pal', 'tiles', 'go-live'], QUESTS.map((q) => q.id)];
  return sets.map((completed) => ({ completed, out: groupQuests(info, { completed }).map((g) => ({ id: g.id, title: g.title, done: g.done, quests: g.quests.map((q) => q.id) })) }));
}


describe.skipIf(!run)('quest goldens', () => {
  it('the catalogue', () => {
    setUidSource(((r) => (p: string) => `${p}${Math.floor(r() * 1e9).toString(36)}`)(seeded(1)));
    const c = catalogue();
    expect(c.quests.every((q) => q.catalogueSame)).toBe(true);
    write('catalogue.json', c);
  });

  it('every step check on the scripted states', () => {
    setUidSource(((r) => (p: string) => `${p}${Math.floor(r() * 1e9).toString(36)}`)(seeded(2)));
    const list = scenarios();
    const cases = list.map((s) => {
      const { results, doc, root, entryDoc } = evaluate(s);
      return { name: s.name, doc: plain(doc), root: plain(root), ui: s.ui ?? {}, entryDoc: plain(entryDoc), entryUi: s.entryUi ?? {}, probe: s.probe ?? {}, entryProbe: s.entryProbe ?? {}, ran: s.ran ?? [], edits: s.edits ?? [], frames: s.frames ?? null, extras: s.extras ?? {}, results };
    });
    // Every check is true on some state and false on another, or the golden says nothing about it.
    const seen = new Map<string, Set<string>>();
    for (const c of cases) for (const r of c.results) {
      const [k, v] = r.split(':');
      (seen.get(k) ?? seen.set(k, new Set()).get(k)!).add(v);
    }
    const missing = [...seen].filter(([, v]) => v.size < 2).map(([k, v]) => `${k} only ${[...v][0]}`);
    // eslint-disable-next-line no-console
    if (missing.length) console.log('checks that never flip:', missing.join(', '));
    write('checks.json.gz', { cases });
  });

  it('the engine, event by event', () => {
    setUidSource(((r) => (p: string) => `${p}${Math.floor(r() * 1e9).toString(36)}`)(seeded(2)));
    const pool = scenarios();
    const scripts = engineScripts(pool);
    const runs = scripts.map((sc) => runScript(sc, pool));
    const used = [...new Set(scripts.flatMap((sc) => sc.states))].sort((a, b) => a - b);
    write('engine.json', { states: Object.fromEntries(used.map((i) => [i, { doc: plain(pool[i].doc), ui: pool[i].ui ?? {}, label: pool[i].edits?.[pool[i].edits!.length - 1] ?? null }])), runs });
  });

  it('the pages a quest starts on', () => {
    setUidSource(((r) => (p: string) => `${p}${Math.floor(r() * 1e9).toString(36)}`)(seeded(9)));
    const preset = (id: string) => docFromPreset(PRESETS.find((p) => p.id === id)!);
    const animated = (doc: Doc): Doc => {
      resetStore(doc);
      addAnimationNow();
      return store().get().doc;
    };
    write('scenes.json.gz', {
      'doodle-animated': plain(animated(preset('doodle'))),
      'tiny-sprite-animated': plain(animated(preset('tiny-sprite'))),
      arm: plain(makeArmScene()),
      lantern: plain(makeLanternScene()),
      valley: plain(makeValleyScene()),
      'way-picture': plain(newSpriteDoc({ way: 'picture', width: 16, height: 16 })),
      'way-boards': plain(newSpriteDoc({ way: 'boards', width: 32, height: 32 })),
      'way-sheet': plain(newSpriteDoc({ way: 'sheet', width: 32, height: 32 })),
    });
  });

  it('the card place, the go live checks, saved progress and the groups', () => {
    setUidSource(((r) => (p: string) => `${p}${Math.floor(r() * 1e9).toString(36)}`)(seeded(3)));
    write('place.json', placeCases());
    write('golive.json', goLiveCases());
    write('saved.json', { key: QUESTS_KEY, cases: savedCases() });
    write('groups.json', { cases: groupCases() });
  });
});

// Not gated: the native app reads its quests, their words and their order from the catalogue file, so a quest or a word that changed here
// and not there fails this until `NATIVE_GOLDENS=1 npx vitest run test/native/quests.gen.test.ts` writes it again.
describe('the quest catalogue the native app reads', () => {
  it('is what the library says now', () => {
    const written = JSON.parse(readFileSync(join(OUT, 'catalogue.json'), 'utf8'));
    expect(JSON.parse(JSON.stringify(catalogue()))).toEqual(written);
  });
});
