// @vitest-environment jsdom
/**
 * Reference runs for the native (Rust) theme maker, ported to native/crates/fl-app/src/app/shell/theme_model/. Written into
 * native/goldens/themes/model.json.gz:
 *
 * - `derive`: `deriveTokens` over random colour sets, in both modes, with every token and with only some changed.
 * - `complete`: `completeTokens` over partial and damaged token objects (bad colours, missing ones, junk shadows).
 * - `starter`: `paletteFromColour` over a spread of seeds, good and bad.
 * - `check`: `checkContrast` (ratio, level, message) and `fixPair` over random sets.
 * - `names`: `uniqueName`, `themeFileName`, `switchSnapMode` and `themeToFile`.
 * - `imports`: `importThemeText` over good, damaged and odd files (the id is random, so it is left out).
 *
 * Only runs with NATIVE_GOLDENS=1:
 *   NATIVE_GOLDENS=1 npx vitest run test/native/themes.gen.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, it } from 'vitest';
import { BUILT_IN_THEMES, defaultThemeFor } from '../../src/ui/themes/builtIn';
import { CHECKS, checkContrast, fixPair } from '../../src/ui/themes/contrast';
import { completeTokens, importThemeText, themeFileName, themeToFile, uniqueName } from '../../src/ui/themes/model';
import { paletteFromColour } from '../../src/ui/themes/palette';
import { CORE_TOKENS, DERIVED_TOKENS, ALL_TOKENS, deriveTokens, switchSnapMode, type ThemeMode, type ThemeTokens } from '../../src/ui/themes/tokens';

const OUT = join(__dirname, '../../native/goldens/themes');
const run = process.env.NATIVE_GOLDENS === '1';

function rng(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
const hex = (r: () => number) => '#' + [0, 0, 0].map(() => Math.floor(r() * 256).toString(16).padStart(2, '0')).join('');
const modes: ThemeMode[] = ['dark', 'light'];

/** Every theme's colour, with a few random ones as well, so contrast and derived values get a spread. */
function sets(r: () => number): { mode: ThemeMode; tokens: ThemeTokens }[] {
  const out: { mode: ThemeMode; tokens: ThemeTokens }[] = BUILT_IN_THEMES.map((t) => ({ mode: t.mode, tokens: { ...t.tokens } }));
  for (let i = 0; i < 120; i++) {
    const mode = modes[i % 2];
    const tokens: ThemeTokens = { ...defaultThemeFor(mode).tokens };
    for (const n of CORE_TOKENS) if (r() < 0.7) tokens[n] = hex(r);
    out.push({ mode, tokens: deriveTokens(tokens, mode) });
  }
  return out;
}

describe('native themes goldens', () => {
  it.runIf(run)('writes them', () => {
    mkdirSync(OUT, { recursive: true });
    const r = rng(20261203);
    const all = sets(r);

    const derive = all.slice(0, 80).flatMap(({ mode, tokens }) => {
      const some = CORE_TOKENS.filter(() => r() < 0.3);
      const edited = { ...tokens };
      for (const n of some) edited[n] = hex(r);
      return [
        { mode, tokens: edited, changed: null, out: deriveTokens(edited, mode) },
        { mode, tokens: edited, changed: some, out: deriveTokens(edited, mode, some) },
      ];
    });

    const junkShadows = ['0 8px 28px rgb(0 0 0 / 35%)', 'url(x)', '0 1px var(--x)', '', 'red; evil', '0 2px 4px #000', 'x'.repeat(130), 'expression(1)', 5, null];
    const complete: unknown[] = [];
    for (let i = 0; i < 200; i++) {
      const mode = modes[i % 2];
      const partial: Record<string, unknown> = {};
      for (const n of ALL_TOKENS) {
        const q = r();
        if (q < 0.45) continue;
        if (q < 0.55) partial[n] = ['red', '#12', '#12345', 123, null, '#GGGGGG', ' #AbCdEf ', '#abc'][Math.floor(r() * 8)];
        else if ((DERIVED_TOKENS as readonly string[]).includes(n) && /shadow/.test(n)) partial[n] = junkShadows[Math.floor(r() * junkShadows.length)];
        else partial[n] = r() < 0.2 ? hex(r).toUpperCase() : hex(r);
      }
      complete.push({ mode, partial, out: completeTokens(partial, mode) });
    }

    const seeds = ['#6c8cff', '#ff0000', '#00ff00', '#0000ff', '#ffffff', '#000000', '#808080', '#ffc94a', '#9b7bff', '#123', '#ABCDEF', 'nope', '', '#12345g', ' #336699 '];
    for (let i = 0; i < 60; i++) seeds.push(hex(r));
    const starter = seeds.flatMap((seed) => modes.map((mode) => ({ seed, mode, out: paletteFromColour(seed, mode) })));

    const check = all.map(({ mode, tokens }) => {
      const results = checkContrast(tokens);
      return {
        mode,
        tokens,
        results: results.map((x) => ({ id: x.id, ratio: x.ratio, level: x.level, message: x.message })),
        fixes: results.filter((x) => x.level !== 'good').map((x) => ({ id: x.id, value: fixPair(tokens, x) })),
      };
    });
    const checkIds = CHECKS.map((c) => c.id);

    const names = ['Midnight Sketchbook', 'My theme', 'Name copy', 'Name copy 2', 'x'.repeat(40), 'Café', ' copy', 'a copy 12 copy 3', 'Copy'];
    const uniq = names.map((n) => ({ name: n, taken: [] as string[], out: uniqueName(n, []) }));
    for (const n of names) {
      const taken = [n, `${n} copy`, `${n} copy 2`, `${n} Copy 3`].map((x) => x);
      uniq.push({ name: n, taken, out: uniqueName(n, taken.map((name) => ({ name })) as never) });
    }
    const files = ['Midnight Sketchbook', 'a/b c', '***', 'Café Crème', ' Dots...'].map((name) => ({ name, out: themeFileName({ name } as never) }));
    const snaps = all.slice(0, 40).map(({ mode, tokens }) => ({ from: mode, tokens, out: switchSnapMode(tokens, mode, mode === 'dark' ? 'light' : 'dark') }));
    const sample = { id: 'my-x', name: 'Sample', mode: 'dark' as const, builtIn: false, tokens: all[0].tokens };
    const toFile = themeToFile(sample);

    const good = (over: Record<string, unknown> = {}) => JSON.stringify({ kind: 'frameling-theme', version: 1, name: 'Mine', mode: 'dark', tokens: all[3].tokens, ...over });
    const texts: string[] = [
      good(), good({ name: 'Midnight Sketchbook' }), good({ name: '  ' }), good({ name: 5 }), good({ mode: 'light' }), good({ mode: 'x' }), good({ version: 2 }), good({ version: 'a' }),
      good({ kind: 'other' }), good({ tokens: null }), good({ tokens: [] }), good({ tokens: { bg: '#000000', text: '#ffffff' } }),
      good({ tokens: Object.fromEntries(CORE_TOKENS.slice(0, 6).map((n) => [n, hex(r)])) }), good({ tokens: Object.fromEntries(CORE_TOKENS.slice(0, 5).map((n) => [n, hex(r)])) }),
      'not json', '[]', 'null', '', ' '.repeat(10), good({ name: 'x'.repeat(100) }), good({ tokens: { ...all[5].tokens, shadow: 'url(x)' } }), 'x'.repeat(20001),
    ];
    const imports = texts.map((text) => {
      const res = importThemeText(text, []);
      return res.ok ? { ok: true, name: res.theme.name, mode: res.theme.mode, tokens: res.theme.tokens, basedOn: res.theme.basedOn ?? null } : { ok: false, error: res.error };
    });
    const builtInNames = BUILT_IN_THEMES.map((t) => t.name);

    const data = { derive, complete, starter, check, checkIds, uniq, files, snaps, toFile, texts, imports, builtInNames, defaults: { dark: defaultThemeFor('dark').tokens, light: defaultThemeFor('light').tokens } };
    writeFileSync(join(OUT, 'model.json.gz'), gzipSync(Buffer.from(JSON.stringify(data)), { level: 9 }));
  });
});
