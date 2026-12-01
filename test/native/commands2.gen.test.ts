/**
 * Reference runs for the native commands, second pass (`wip/native-commands-2`): the maths of the pixel turn and outline, and the pixel brush's
 * switches, from today's TypeScript. The Rust side (`fl-pixel/tests/commands2.rs`) is held to what is written here:
 *
 *   starters.json       the brushes that come with Frameling for vector layers (id, name, group, the brush), their groups, and which pair with a pixel starter.
 *   brush-library.json.gz the saved brushes' rules: names and groups made tidy, save, replace, rename, move, update, delete, step and the shared text.
 *   ui-memory.json.gz   what is read back of the remembered brush, colours, looping and onion skin, and how it is put into the UI.
 *   pixel-ops.json.gz   quarter turns, turning by any angle, outlines and the selection's versions of them on small pictures.
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/commands2):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/commands2.gen.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, expect, it } from 'vitest';
import { outline, rotateQuarter, rotateSmooth, type Img } from '../../src/pixel/transform';
import { applyInSelection } from '../../src/select/ops';
import { rectMask } from '../../src/select/mask';
import { STARTERS, STARTER_GROUPS } from '../../src/brushes/starters';
import { MERGED_PAIRS } from '../../src/brushes/pairs';
import { newDoc, DEFAULT_BRUSH } from '../../src/core/doc';
import { PIXEL_STARTERS } from '../../src/brushes/pixelStarters';
import { brushesToText, cleanName, deletePreset, movePreset, renamePreset, sameBrush, sanitizeList, savePreset, stepPreset, uniqueName, updatePreset } from '../../src/brushes/model';
import { cleanGroup as cleanGroupLib } from '../../src/brushes/library';
import { initialUi } from '../../src/core/store';
import { applyRemembered, readRemembered, rememberedOf } from '../../src/core/uiMemory';

const run = process.env.NATIVE_GOLDENS === '1';
const OUT = join(__dirname, '..', '..', 'native', 'goldens', 'commands2');

function writeGz(name: string, data: unknown): void {
  mkdirSync(OUT, { recursive: true });
  writeFileSync(join(OUT, name), gzipSync(Buffer.from(JSON.stringify(data)), { level: 9 }));
}

/** A little sprite: a lopsided blob with a few colours, so a turn or an outline shows. */
function sprite(w: number, h: number, seed: number): Img {
  const pixels = new Uint8ClampedArray(w * h * 4);
  let s = seed;
  const rnd = () => ((s = (s * 1664525 + 1013904223) >>> 0) / 4294967296);
  for (let y = 1; y < h - 1; y++) {
    for (let x = 1; x < w - 2; x++) {
      if ((x - w / 2) ** 2 + (y - h / 2) ** 2 > (Math.min(w, h) / 2.4) ** 2 || rnd() < 0.12) continue;
      const i = (y * w + x) * 4;
      const c = Math.floor(rnd() * 3);
      pixels.set([[200, 40, 40, 255], [40, 160, 220, 255], [250, 220, 60, 255]][c], i);
    }
  }
  return { width: w, height: h, pixels };
}

const hex = (p: Uint8ClampedArray | null) => (p ? Array.from(p) : null);

describe('native commands pass 2 goldens', () => {
  it.skipIf(!run)('pixel turns and outlines', () => {
    const cases: unknown[] = [];
    for (const [w, h, seed] of [[12, 9, 1], [11, 11, 2], [16, 10, 3]] as const) {
      const img = sprite(w, h, seed);
      const sel = rectMask(w, h, 2, 2, w - 4, h - 3);
      const base = { w, h, pixels: hex(img.pixels) };
      for (const t of [1, 2, 3]) {
        cases.push({ ...base, op: 'quarter', turns: t, out: hex(rotateQuarter(img, t)) });
        const a = applyInSelection(img, sel, 'transform', (i, box) => rotateQuarter(i, t, box));
        cases.push({ ...base, op: 'quarter-in-selection', turns: t, sel: [2, 2, w - 4, h - 3], out: hex(a?.pixels ?? null), mask: a ? Array.from(a.mask.bits) : null });
      }
      for (const deg of [15, -15, 45, 100, 180, 33]) {
        cases.push({ ...base, op: 'smooth', degrees: deg, out: hex(rotateSmooth(img, deg)) });
      }
      const a = applyInSelection(img, sel, 'transform', (i, box) => rotateSmooth(i, 30, box));
      cases.push({ ...base, op: 'smooth-in-selection', degrees: 30, sel: [2, 2, w - 4, h - 3], out: hex(a?.pixels ?? null), mask: a ? Array.from(a.mask.bits) : null });
      for (const where of ['outside', 'inside'] as const) {
        for (const corners of [false, true]) {
          const r = outline(img, [29, 27, 38, 255], where, corners);
          cases.push({ ...base, op: 'outline', where, corners, out: hex(r.pixels), changed: r.changed });
        }
        const o = applyInSelection(img, sel, 'outline', (i) => {
          const r = outline(i, [29, 27, 38, 255], where, false);
          return r.changed ? r.pixels : null;
        });
        cases.push({ ...base, op: 'outline-in-selection', where, sel: [2, 2, w - 4, h - 3], out: hex(o?.pixels ?? null) });
      }
    }
    writeGz('pixel-ops.json.gz', { cases });
    expect(cases.length).toBeGreaterThan(50);
  });

  it.skipIf(!run)('what is remembered between launches', () => {
    const base = initialUi(newDoc());
    const raws: unknown[] = [
      null,
      'nonsense',
      {},
      { color: '#ff0000', fillColor: null, strokeOn: false, loopPlayback: false, pingPong: true },
      { color: 'red', fillColor: 'blue', strokeOn: 'yes', loopPlayback: 1 },
      { brush: { size: 12, thinning: 0.2, smoothing: 2, streamline: -1, taperStart: 500, taperEnd: 10, capStart: false, capEnd: true } },
      { brush: { size: 'big', thinning: null } },
      { brush: { size: 20, tip: { kind: 'chalk', strength: 0.5 } } },
      { brush: { size: 20, tip: { kind: 'nonsense' } } },
      { brush: { size: 20, tip: { kind: 'stamp', shape: 'star', spacing: 0.4, scatter: 0.2 } } },
      { onion: { enabled: true, before: 20, after: 2.6, opacity: 0.5, beforeColor: '#00ff00', afterColor: 'nope', tint: false, keysOnly: true, boards: false } },
      { onion: 5 },
      { color: '#abc', fillColor: '#12345678', brush: { size: 3 }, onion: { enabled: true } },
    ];
    const cases = raws.map((raw) => {
      const read = readRemembered(raw, rememberedOf(base));
      return { raw, read, kept: rememberedOf(applyRemembered(base, read, true)), freshOnion: rememberedOf(applyRemembered(base, read, false)), start: rememberedOf(base) };
    });
    writeGz('ui-memory.json.gz', { cases });
    expect(cases.length).toBe(raws.length);
  });

  it.skipIf(!run)('the vector brush starters', () => {
    mkdirSync(OUT, { recursive: true });
    const starters = STARTERS.map((p) => ({ id: p.id, name: p.name, group: p.group ?? null, brush: p.brush }));
    writeFileSync(join(OUT, 'starters.json'), JSON.stringify({ groups: STARTER_GROUPS, pairs: MERGED_PAIRS, starters }));
    expect(starters.length).toBeGreaterThan(60);
  });

  it.skipIf(!run)('the saved brushes rules', () => {
    const starterNames = [...STARTERS, ...PIXEL_STARTERS].map((p) => p.name);
    const names = ['  Wobbly   line  ', '', 'x'.repeat(60), 'Ink', 'ink', 'Pencil 2', 'Ünï cödé', '   '];
    const nameOut = names.map((n) => ({ n, clean: cleanName(n), unique: uniqueName(n, ['Wobbly line', 'Ink', 'Ink 2', 'x'.repeat(40)]) }));
    const groups = ['  Fun  stuff ', 'My brushes', 'my BRUSHES', 'Starters', 'Favourites', 'recent', 'All brushes', '', 'y'.repeat(60), 7, null];
    const groupOut = groups.map((g) => ({ g, out: cleanGroupLib(g) ?? null }));
    const b1 = { ...DEFAULT_BRUSH, size: 14, thinning: 0.3 };
    const b2 = { ...DEFAULT_BRUSH, size: 30, tip: { kind: 'chalk', amount: 0.4 } } as typeof DEFAULT_BRUSH;
    const steps: unknown[] = [];
    let list: ReturnType<typeof sanitizeList> = [];
    const rec = (what: string, extra?: unknown) => steps.push({ what, list: JSON.parse(JSON.stringify(list)), extra });
    let r = savePreset(list, 'Wobbly', b1, 'b1', 'Fun');
    list = r!.list;
    rec('save Wobbly in Fun', { replaced: r!.replaced, id: r!.preset.id });
    r = savePreset(list, 'wobbly', b2, 'b2');
    list = r!.list;
    rec('save wobbly again replaces', { replaced: r!.replaced, id: r!.preset.id });
    r = savePreset(list, 'Ink', b1, 'b3');
    list = r!.list;
    rec('save Ink takes a number', { replaced: r!.replaced, name: r!.preset.name });
    r = savePreset(list, '   ', b1, 'b4');
    rec('save with no name is refused', { refused: r === null });
    list = renamePreset(list, 'b3', 'Wobbly');
    rec('rename b3 to Wobbly (taken)');
    list = renamePreset(list, 'b3', 'Pencil');
    rec('rename b3 to Pencil (a starter has it)');
    list = movePreset(list, 'b3', ' Pals ');
    rec('move b3 to Pals');
    list = movePreset(list, 'b3', 'My brushes');
    rec('move b3 back');
    list = updatePreset(list, 'b1', b1);
    rec('update b1');
    list = deletePreset(list, 'b3');
    rec('delete b3');
    const text = brushesToText(list);
    const ids = ['starter:pencil', 'b1', 'starter:ink'];
    const stepOut = [
      [null, 1], [null, -1], ['b1', 1], ['b1', -1], ['starter:ink', 1], ['starter:pencil', -1], ['nope', 1],
    ].map(([a, by]) => ({ a, by, at: stepPreset(ids.map((id) => ({ id }) as never), a as string | null, by as 1 | -1)?.id ?? null }));
    const sanitized = sanitizeList(
      [
        { id: 'a', name: 'Fine', tool: 'brush', brush: { size: 9, thinning: 5, tip: { kind: 'chalk' } }, group: ' G ' },
        { id: 'a', name: 'Fine', brush: { size: 2 } },
        { id: 'starter:pencil', name: 'Pencil', brush: { size: 2 } },
        { name: '', brush: { size: 2 } },
        { name: 'No brush' },
        { name: 'Bad tool', tool: 'x', brush: { size: 1 } },
        { name: 'Pixel one', tool: 'pixel', pixel: { kind: 'dab', dab: { size: 4 } } },
        { name: 'Pixel none', tool: 'pixel' },
        'junk',
        null,
      ],
    );
    const same = [[b1, b1], [b1, { ...b1, size: b1.size + 1e-8 }], [b1, { ...b1, size: 15 }], [b2, b2], [b1, b2]].map(([a, b]) => sameBrush(a, b));
    writeGz('brush-library.json.gz', { nameOut, groupOut, steps, text, stepOut, sanitized, same, starterNames });
    expect(steps.length).toBe(10);
  });
});
