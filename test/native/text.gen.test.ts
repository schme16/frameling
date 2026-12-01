/**
 * Goldens for the native text code (native/crates/fl-text): today's text layout, animation looks and SVG, and pictures of text
 * drawn by today's renderer, all in real Chromium (the built app, in Electron under xvfb).
 *
 *   npm run build
 *   NATIVE_GOLDENS=1 npx vitest run test/native/text.gen.test.ts
 *
 * Writes docs/*.frameling (saved by today's saveFile), shapes.json (the text shapes of each) and cases.json, then runs
 * scripts/native/text-goldens.cjs, which adds the pictures and, for every shape, the layout Chromium measured.
 */
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, it } from 'vitest';
import { setUidSource } from '../../src/core/doc';
import { saveFile } from '../../src/io/file';
import { textCases } from './textCases';

const ROOT = join(__dirname, '../..');
const OUT = join(ROOT, 'native/goldens/text');
const run = process.env.NATIVE_GOLDENS === '1';

describe.skipIf(!run)('native text goldens', () => {
  it('writes the documents, cases.json and the pictures', () => {
    if (!existsSync(join(ROOT, 'dist/renderer/index.html'))) throw new Error('Build first: npm run build (the layouts and pictures come from the built app).');
    let n = 0;
    setUidSource((prefix) => `${prefix}${(n++).toString(36)}`);
    const when = new Date(Date.UTC(2026, 10, 30));
    try {
      const built = textCases();
      rmSync(OUT, { recursive: true, force: true });
      mkdirSync(join(OUT, 'docs'), { recursive: true });
      const docs: Record<string, string> = {};
      const shapes: { doc: string; shape: unknown }[] = [];
      for (const [key, doc] of Object.entries(built.docs)) {
        docs[key] = `docs/${key}.frameling`;
        writeFileSync(join(OUT, docs[key]), saveFile(doc, 'text-goldens', when));
        for (const d of Object.values(doc.drawings)) if (d.kind === 'vector') for (const s of d.shapes) if (s.type === 'text') shapes.push({ doc: key, shape: s });
      }
      writeFileSync(
        join(OUT, 'cases.json'),
        JSON.stringify({ about: 'Text from today\'s code in Chromium: pictures (straight RGBA PNGs) and, per shape, its layout.', alpha: 'straight', docs, cases: built.cases, shapes }, null, 1) + '\n',
      );
    } finally {
      setUidSource(null);
    }
    execFileSync('xvfb-run', ['-a', '-s', '-screen 0 1600x1000x24', 'npx', 'electron', 'scripts/native/text-goldens.cjs', OUT], { cwd: ROOT, stdio: 'inherit', timeout: 300000 });
  }, 330000);
});
