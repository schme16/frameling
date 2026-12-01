/**
 * Today's ProRes settings for the native exporter (native/crates/fl-export/src/video.rs, `prores_args`): the FFmpeg arguments
 * `proresArgs` (src/main/video.ts) gives for a few sizes and frame rates, with and without a see-through background.
 *
 *   native/goldens/export/prores.json
 *
 * Only runs with NATIVE_GOLDENS=1:
 *   NATIVE_GOLDENS=1 npx vitest run test/native/prores.gen.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { proresArgs } from '../../src/main/video';

const OUT = join(__dirname, '../../native/goldens/export');
const run = process.env.NATIVE_GOLDENS === '1';

describe.skipIf(!run)('native ProRes goldens', () => {
  it('writes the FFmpeg arguments', () => {
    const cases = [
      { width: 320, height: 192, fps: 12, alpha: true, out: '/tmp/a.mov' },
      { width: 320, height: 192, fps: 12, alpha: false, out: '/tmp/a.mov' },
      { width: 1920, height: 1080, fps: 24, alpha: true, out: 'C:\\clips\\my film.mov' },
      { width: 64, height: 64, fps: 23.976, alpha: false, out: 'x.mov' },
      { width: 2, height: 2, fps: 30, alpha: true, out: 'x.mov' },
    ].map((o) => ({ ...o, args: proresArgs(o) }));
    mkdirSync(OUT, { recursive: true });
    writeFileSync(join(OUT, 'prores.json'), JSON.stringify({ cases }, null, 1));
    expect(cases.length).toBe(5);
  });
});
