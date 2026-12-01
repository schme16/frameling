/**
 * Reference Photoshop files for the native exporter (native/crates/fl-export/src/psd.rs). Two parts, written into native/goldens/psd:
 *
 *   writer.json     today's `writePsd` bytes over records and pictures made here (no canvas needed), so the writer is held byte for byte
 *   files.json.gz   today's whole PSD of every render-goldens document, written in Chromium (the built app, in Electron under xvfb), so the
 *                   layers, names, blend modes, flags and groups are held to today's and the pictures to the render tolerance
 *
 * Only runs with NATIVE_GOLDENS=1:
 *   npm run build && NATIVE_GOLDENS=1 npx vitest run test/native/psd.gen.test.ts
 */
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { writePsd, type PsdLayer } from '../../src/export/psd';
import type { RawImage } from '../../src/io/png';

const ROOT = join(__dirname, '../..');
const OUT = join(ROOT, 'native/goldens/psd');
const run = process.env.NATIVE_GOLDENS === '1';

const b64 = (b: Uint8Array | Uint8ClampedArray) => Buffer.from(b.buffer, b.byteOffset, b.byteLength).toString('base64');

/** A picture of plain colour blocks with soft edges, so the runs and the literals both come up. `seed` moves things about. */
function picture(w: number, h: number, seed: number, clear = false): RawImage {
  const pixels = new Uint8ClampedArray(w * h * 4);
  if (!clear)
    for (let y = 0; y < h; y++)
      for (let x = 0; x < w; x++) {
        const o = (y * w + x) * 4;
        const inside = x >= 1 + (seed % 3) && x < w - 1 - (seed % 2) && y >= 1 && y < h - 2;
        if (!inside) continue;
        const band = Math.floor((x + seed) / 3) % 3;
        pixels[o] = band === 0 ? 255 : (x * 37 + seed * 11) & 255;
        pixels[o + 1] = band === 1 ? 200 : (y * 53 + seed * 7) & 255;
        pixels[o + 2] = band === 2 ? 90 : (x * y + seed) & 255;
        pixels[o + 3] = y === 1 ? 128 : x === 1 + (seed % 3) ? 40 : 255;
      }
  return { width: w, height: h, pixels };
}

function maskOf(w: number, h: number, seed: number): Uint8Array {
  const m = new Uint8Array(w * h);
  for (let i = 0; i < m.length; i++) m[i] = (i + seed) % 7 < 3 ? 255 : (i * 29) & 255;
  return m;
}

describe.skipIf(!run)('native PSD goldens', () => {
  it('writes the writer cases', () => {
    const W = 13;
    const H = 9;
    const blends = ['normal', 'multiply', 'screen', 'overlay', 'darken', 'lighten', 'color-dodge', 'color-burn', 'hard-light', 'soft-light', 'difference', 'exclusion', 'hue', 'saturation', 'color', 'luminosity', 'add', 'linear-dodge', 'subtract', 'divide', 'pass', 'nonsense'];
    const L = (name: string, seed: number, extra: Partial<PsdLayer> = {}): PsdLayer => ({ name, image: picture(W, H, seed), opacity: 1, blend: 'normal', ...extra });
    const cases: { name: string; layers: PsdLayer[]; merged: RawImage; width?: number; height?: number }[] = [
      { name: 'one-layer', layers: [L('Layer 1', 1)], merged: picture(W, H, 1) },
      { name: 'empty', layers: [], merged: picture(W, H, 9, true) },
      { name: 'blank-layer', layers: [{ name: 'Nothing', image: picture(W, H, 0, true), opacity: 0.5, blend: 'normal' }], merged: picture(W, H, 3) },
      { name: 'blends', layers: blends.map((b, i) => L(`Blend ${b}`, i, { blend: b as never, opacity: (i % 5) / 4 })), merged: picture(W, H, 2) },
      { name: 'opacity-rounding', layers: [0, 0.001, 0.002, 0.5, 0.498, 0.502, 0.999, 1, 1.5, -1].map((o, i) => L(`o${i}`, i, { opacity: o })), merged: picture(W, H, 4) },
      { name: 'flags', layers: [L('Hidden', 1, { hidden: true }), L('Clipped', 2, { clipping: true }), L('Both', 3, { hidden: true, clipping: true })], merged: picture(W, H, 5) },
      {
        name: 'group',
        layers: [
          L('Under', 1),
          { name: 'Folder', opacity: 1, blend: 'pass', group: 'end' },
          L('Inside', 2),
          { name: 'Folder', opacity: 0.6, blend: 'multiply', group: 'open' },
          { name: 'Closed', opacity: 1, blend: 'pass', group: 'end' },
          L('Deep', 3, { hidden: true }),
          { name: 'Closed', opacity: 1, blend: 'pass', group: 'closed', hidden: true },
          { name: 'Passing', opacity: 1, blend: 'pass', group: 'end' },
          { name: 'Passing', opacity: 1, blend: 'pass', group: 'open' },
        ],
        merged: picture(W, H, 6),
      },
      {
        name: 'group-mask',
        layers: [{ name: 'Masked by Shape', opacity: 1, blend: 'pass', group: 'end' }, L('Under', 4), { name: 'Masked by Shape', opacity: 1, blend: 'normal', group: 'open', mask: maskOf(W, H, 2) }, L('Shape (mask)', 5, { hidden: true })],
        merged: picture(W, H, 7),
      },
      {
        name: 'names',
        layers: [L('', 1), L('Tidy name', 2), L('Café éclair ☃', 3), L('Emoji \u{1F600} face', 4), L('x'.repeat(300), 5), L('ab', 6), L('abc', 7), L('abcd', 8)],
        merged: picture(W, H, 8),
      },
      { name: 'see-through-merged', layers: [L('A', 1)], merged: { width: W, height: H, pixels: new Uint8ClampedArray(W * H * 4).map((_, i) => (i % 4 === 3 ? (i * 5) & 255 : (i * 13) & 255)) } },
      { name: 'wide', layers: [{ name: 'Wide', image: picture(300, 4, 2), opacity: 1, blend: 'normal' }], merged: picture(300, 4, 2), width: 300, height: 4 },
    ];
    const out = cases.map((c) => {
      const width = c.width ?? W;
      const height = c.height ?? H;
      const bytes = writePsd(width, height, c.layers, c.merged);
      return {
        name: c.name,
        width,
        height,
        layers: c.layers.map((l) => ({ name: l.name, image: l.image ? b64(l.image.pixels) : null, opacity: l.opacity, blend: l.blend, hidden: !!l.hidden, clipping: !!l.clipping, group: l.group ?? null, mask: l.mask ? b64(l.mask) : null })),
        merged: b64(c.merged.pixels),
        psd: b64(bytes),
      };
    });
    mkdirSync(OUT, { recursive: true });
    writeFileSync(join(OUT, 'writer.json'), JSON.stringify({ cases: out }));
    expect(out.length).toBe(cases.length);
  });

  it('writes today\'s PSD of every document, in Chromium', () => {
    if (!existsSync(join(ROOT, 'dist/renderer/index.html'))) throw new Error('Build first: npm run build (the pictures come from the built app).');
    execFileSync('xvfb-run', ['-a', '-s', '-screen 0 1600x1000x24', 'npx', 'electron', join(ROOT, 'scripts/native/psd-goldens.cjs'), OUT], { cwd: ROOT, stdio: 'inherit', timeout: 1_000_000 });
    expect(existsSync(join(OUT, 'files.json.gz'))).toBe(true);
  }, 1_100_000);
});
