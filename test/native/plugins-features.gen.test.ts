// @vitest-environment jsdom
/**
 * Reference runs for the native feature switches (Preferences > Features), written into native/goldens/plugins/features.json: what each
 * switchable feature owns (its commands, panels and tools), and what switching them on and off does, step by step (the rules about what a
 * feature needs, and the words of a refusal). Only runs with NATIVE_GOLDENS=1.
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';

const run = process.env.NATIVE_GOLDENS === '1';

describe.skipIf(!run)('features', () => {
  it('writes what each switchable feature owns and what switching does', async () => {
    const { loadRealApp } = await import('./realApp');
    await loadRealApp();
    const host = await import('../../src/features/host');
    const list = host.switchableFeatures().map((f) => ({ id: f.id, name: f.name, about: f.about, requires: f.requires ?? [], commands: (f.commands ?? []).map((c) => c.id), panels: (f.panels ?? []).map((p) => p.id), tools: (f.tools ?? []).map((t) => t.id) }));
    const steps: [string, boolean][] = [];
    for (const f of list) steps.push([f.id, false], [f.id, true]);
    for (const f of list) if (f.requires.length) steps.push([f.requires[0], false], [f.id, false], [f.requires[0], false], [f.id, true], [f.requires[0], true]);
    steps.push(['nothere', false], ['lipsync', true], ['lipsync', true]);
    const out: unknown[] = [];
    for (const [id, on] of steps) {
      const r = host.setFeatureOn(id, on, { remember: false });
      out.push({ id, on, out: r, state: list.map((f) => host.isFeatureOn(f.id)) });
    }
    const dir = join(__dirname, '../../native/goldens/plugins');
    mkdirSync(dir, { recursive: true });
    writeFileSync(join(dir, 'features.json'), JSON.stringify({ list, steps: out }) + '\n');
    expect(list.length).toBeGreaterThan(5);
  });
});
