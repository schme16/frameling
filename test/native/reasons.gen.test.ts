// @vitest-environment jsdom
/**
 * Reference run for the native shell's "why is this greyed" sentences (`src/core/commandReasons.ts`), ported to
 * native/crates/fl-app/src/app/shell/reasons.rs. Written into native/goldens/shell/reasons.json.gz: a list of states (a still or an
 * animation, inside a symbol or not, sharing layers or not, how many shapes are picked, what the picked layer is, a half made
 * shape) and for each the sentence `reasonFor` gives every command (only the commands that have one are listed).
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/reasons.gen.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, it } from 'vitest';

const OUT = join(__dirname, '../../native/goldens/shell');
const run = process.env.NATIVE_GOLDENS === '1';

describe.skipIf(!run)('reasons goldens', () => {
  it('writes them', async () => {
    const { loadApp } = await import('../findability/app');
    const reg = await import('../../src/core/registry');
    const cr = await import('../../src/core/commandReasons');
    const pu = await import('../../src/core/pointUndo');
    await loadApp();
    let points = false;
    pu.registerPointGesture({ open: () => points, back: () => {} });
    const cmds = reg.allCommands().map((c) => ({ id: c.id, category: c.category }));
    const layerOf = (k: string) => (k === 'none' ? [] : [{ id: 'L', kind: k === 'mask' ? 'vector' : k, ...(k === 'mask' ? { mask: { on: true } } : {}) }]);
    const states: unknown[] = [];
    const cases: { animated: boolean; editing: boolean; shared: boolean; selection: number; layer: string; points: boolean }[] = [];
    for (const animated of [true, false]) for (const editing of [false, true]) for (const shared of [false, true]) for (const selection of [0, 1, 2]) for (const layer of ['none', 'vector', 'pixel', 'camera', 'mask']) cases.push({ animated, editing, shared, selection, layer, points: false });
    cases.push({ animated: true, editing: false, shared: false, selection: 1, layer: 'vector', points: true }, { animated: true, editing: true, shared: false, selection: 0, layer: 'none', points: true });
    for (const k of cases) {
      points = k.points;
      const s = {
        doc: { animated: k.animated, length: k.animated ? 24 : 1, editing: k.editing ? [{ length: 24 }] : undefined, sharedLayers: k.shared ? true : undefined, layers: layerOf(k.layer) },
        ui: { selection: Array.from({ length: k.selection }, (_, i) => `s${i}`), activeLayerId: k.layer === 'none' ? null : 'L' },
      };
      const out: Record<string, string> = {};
      for (const c of cmds) {
        const r = cr.reasonFor(c, s as never);
        if (r) out[c.id] = r;
      }
      states.push({ ...k, out });
    }
    const table = Object.keys(cr.COMMAND_REASONS).sort();
    mkdirSync(OUT, { recursive: true });
    writeFileSync(join(OUT, 'reasons.json.gz'), gzipSync(Buffer.from(JSON.stringify({ commands: cmds, table, states })), { level: 9 }));
  });
});
