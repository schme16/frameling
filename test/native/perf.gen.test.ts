// @vitest-environment jsdom
/**
 * Reference runs for the native Performance settings (src/gpu/settings.ts, describe.ts): how saved settings are repaired, the
 * pixel count a cache size means, when a capped playback shows a new frame, what a cap does to an animation in words, and the
 * byte text. Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/perf):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/perf.gen.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, it } from 'vitest';
import { bytesText } from '../../src/gpu/describe';
import { cachePixels, capEffect, cleanPerf, frameDue, isDefaultPerf } from '../../src/gpu/settings';

const OUT = join(__dirname, '../../native/goldens/perf');
const RUN = process.env.NATIVE_GOLDENS === '1';

describe.skipIf(!RUN)('perf goldens', () => {
  it('writes them', () => {
    const raws: unknown[] = [
      null, undefined, 5, 'x', [], {}, { cacheMb: 160, scrub: 'full', fpsCap: 0 }, { cacheMb: 320, scrub: 'quick', fpsCap: 24 },
      { cacheMb: 10 }, { cacheMb: 99999 }, { cacheMb: 40 }, { cacheMb: 2048 }, { cacheMb: 100.5 }, { cacheMb: 100.4 }, { cacheMb: '200' }, { cacheMb: NaN },
      { cacheMb: Infinity }, { scrub: 'quick' }, { scrub: 'Quick' }, { scrub: 3 }, { fpsCap: 0.4 }, { fpsCap: 0.5 }, { fpsCap: -3 }, { fpsCap: 1 },
      { fpsCap: 30.5 }, { fpsCap: 240 }, { fpsCap: 241 }, { fpsCap: 5000 }, { fpsCap: NaN }, { fpsCap: '12' }, { cacheMb: 640, scrub: 'quick', fpsCap: 12, extra: true },
    ];
    const clean = raws.map((raw) => {
      const out = cleanPerf(raw);
      return { raw: raw === undefined ? '__undefined' : typeof raw === 'number' && !Number.isFinite(raw) ? String(raw) : raw, out, isDefault: isDefaultPerf(out) };
    });
    const pixels = [0, 40, 80, 100.5, 160, 320, 640, 2048].map((mb) => ({ mb, out: cachePixels(mb) }));
    const due: { now: number; last: number; cap: number; out: boolean }[] = [];
    for (const cap of [0, 12, 15, 24, 30, 60, -1]) for (const gap of [0, 1, 8, 16, 16.7, 31, 33, 41.6, 42, 66, 80, 84, 1000]) due.push({ now: 5000 + gap, last: 5000, cap, out: frameDue(5000 + gap, 5000, cap) });
    const effects: { cap: number; fps: number; out: string }[] = [];
    for (const cap of [0, 12, 15, 24, 30]) for (const fps of [6, 8, 12, 15, 24, 25, 30, 48, 60]) effects.push({ cap, fps, out: capEffect(cap, fps) });
    const bytes = [0, 1, 1024, 1048576, 1500000, 52428800, 1073741824, 1610612736, 10737418240, 17179869184].map((b) => ({ b, out: bytesText(b) }));
    mkdirSync(OUT, { recursive: true });
    writeFileSync(join(OUT, 'perf.json.gz'), gzipSync(JSON.stringify({ clean, pixels, due, effects, bytes }) + '\n', { level: 9 }));
  });
});
