/**
 * Pixel goldens for the native renderer (phase 3): today's renderer (src/core/render.ts, real Chromium Canvas2D) draws a set of
 * small focused documents, and the pictures go into native/goldens/render for native/crates/fl-render to be compared with.
 *
 * Only runs with NATIVE_GOLDENS=1, and needs a build first (the pictures come from the built app, in Electron under xvfb):
 *   npm run build
 *   NATIVE_GOLDENS=1 npx vitest run test/native/render.gen.test.ts
 *
 * This writes the documents (docs/*.frameling, saved by today's saveFile, so fl-format's reader opens them) and cases.json,
 * then runs scripts/native/render-goldens.cjs, which adds the <case>.png pictures and each case's size to cases.json.
 */
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, it } from 'vitest';
import { setUidSource } from '../../src/core/doc';
import { saveFile } from '../../src/io/file';
import { renderCases } from './renderCases';

const ROOT = join(__dirname, '../..');
const OUT = join(ROOT, 'native/goldens/render');
const run = process.env.NATIVE_GOLDENS === '1';

describe.skipIf(!run)('native render goldens', () => {
  it('writes the documents, cases.json and the pictures', () => {
    if (!existsSync(join(ROOT, 'dist/renderer/index.html'))) throw new Error('Build first: npm run build (the pictures are drawn by the built app).');
    // Steady ids and times, so the saved files only change when the cases do.
    let n = 0;
    setUidSource((prefix) => `${prefix}${(n++).toString(36)}`);
    const when = new Date(Date.UTC(2026, 10, 30));
    let built: ReturnType<typeof renderCases>;
    try {
      built = renderCases();
      rmSync(OUT, { recursive: true, force: true });
      mkdirSync(join(OUT, 'docs'), { recursive: true });
      const docs: Record<string, string> = {};
      for (const [key, doc] of Object.entries(built.docs)) {
        docs[key] = `docs/${key}.frameling`;
        writeFileSync(join(OUT, docs[key]), saveFile(doc, 'render-goldens', when));
      }
      const used = new Set(built.cases.map((c) => c.doc));
      const unused = Object.keys(docs).filter((k) => !used.has(k));
      if (unused.length) throw new Error(`documents no case draws: ${unused.join(', ')}`);
      const names = built.cases.map((c) => c.name);
      if (new Set(names).size !== names.length) throw new Error(`two cases share a name: ${names.filter((x, i) => names.indexOf(x) !== i).join(', ')}`);
      writeFileSync(
        join(OUT, 'cases.json'),
        JSON.stringify(
          {
            about: 'Pictures from today\'s renderer (Canvas2D in Chromium, software drawing). Each case: a saved document in docs/, a frame, a scale and render options; the picture is <name>.png.',
            // getImageData hands back straight (not premultiplied) RGBA, and that is what the PNGs hold.
            alpha: 'straight',
            colourSpace: 'sRGB',
            // Starting points for each case's tolerance (max channel difference, max share of pixels beyond it); phase 3 tunes them and says why.
            docs,
            cases: built.cases,
            skipped: built.skipped,
          },
          null,
          1,
        ) + '\n',
      );
    } finally {
      setUidSource(null);
    }
    execFileSync('xvfb-run', ['-a', '-s', '-screen 0 1600x1000x24', 'npx', 'electron', 'scripts/native/render-goldens.cjs', OUT], { cwd: ROOT, stdio: 'inherit', timeout: 300000 });
  }, 330000);
});
