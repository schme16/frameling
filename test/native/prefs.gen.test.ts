// @vitest-environment jsdom
/**
 * Reference runs for the native (Rust) preferences window, ported to native/crates/fl-app/src/app/prefs/ and
 * app/shell/prefs.rs. Written into native/goldens/prefs:
 *
 * - `prefs.json`: DEFAULT_PREFS, the ranges, and `migratePrefs` over a few hundred saved values: good ones, hand-damaged ones
 *   (wrong types, out of range, too long, from before themes existed) and seeded random mutations. Custom themes come back as
 *   id, name, mode and basedOn only (the native app keeps their tokens as saved; deriving a theme's tokens is the Themes
 *   page's job, which is a later job).
 * - `tables.json`: what the search index is made of that the registry does not hold: the fixed rows, the other names for
 *   choices and features, the switchable features (the native app has no feature host), the pages and their names.
 * - `rows.json`: every row there is (`allPrefRows()`), in order, so Rust builds the same list from the tables and the registry.
 * - `search.json`: `searchPrefs` over a few hundred queries (row id and score), and `foundSaid`.
 * - `light.json`: `findOnPage` over a page built from the row labels: which element a set of words lights.
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/prefs):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/prefs.gen.test.ts
 */
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, it } from 'vitest';
import { loadRealApp } from './realApp';

const OUT = join(__dirname, '../../native/goldens/prefs');
const run = process.env.NATIVE_GOLDENS === '1';

function write(name: string, data: unknown, gz = false): void {
  const text = JSON.stringify(data);
  if (gz) writeFileSync(join(OUT, `${name}.json.gz`), gzipSync(Buffer.from(text), { level: 9 }));
  else writeFileSync(join(OUT, `${name}.json`), text + '\n');
}

/** Seeded random numbers (mulberry32), so a list is the same every time. */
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

// ---------------------------------------------------------------- the prefs

type Json = unknown;

async function prefs() {
  const P = await import('../../src/ui/prefs');
  const themes = await import('../../src/ui/themes/builtIn');
  const units = await import('../../src/core/units');
  const sets = await import('../../src/ui/keymapSets');
  const thick = await import('../../src/pixel/thick');
  const store = await import('../../src/core/store');
  const r = rng(77);
  const pick = <T,>(a: T[]): T => a[Math.floor(r() * a.length)];

  const builtIn = themes.BUILT_IN_THEMES;
  const goodTheme = (id: string, mode: 'dark' | 'light', extra: Record<string, Json> = {}) => ({ id, name: `Theme ${id}`, mode, tokens: { ...builtIn.find((t) => t.mode === mode)!.tokens }, ...extra });
  const customs: Json[] = [
    [],
    [goodTheme('my-one', 'dark')],
    [goodTheme('my-one', 'dark'), goodTheme('my-one', 'light'), goodTheme('my-two', 'light', { basedOn: builtIn[0].id })],
    [goodTheme(builtIn[1].id, 'dark'), goodTheme('ok-1', 'dark', { name: '  Spaced\tout\n name  ' })],
    [goodTheme('bad id', 'dark'), goodTheme('-lead', 'dark'), goodTheme('', 'dark'), goodTheme('x'.repeat(61), 'dark'), goodTheme('x'.repeat(62), 'dark')],
    [{ id: 'no-mode', name: 'x', tokens: {} }, { id: 'bad-mode', name: 'x', mode: 'sepia', tokens: {} }, { id: 'no-tokens', name: 'x', mode: 'dark' }, { id: 'arr-tokens', name: 'x', mode: 'dark', tokens: [] }, { id: 'null-tokens', name: 'x', mode: 'dark', tokens: null }],
    [null, 5, 'str', true, [], [[]], {}, goodTheme('fine', 'light', { basedOn: 'not-a-theme' }), goodTheme('fine2', 'light', { basedOn: 5, name: 7 })],
    [goodTheme('long-name', 'dark', { name: 'n'.repeat(80) }), goodTheme('empty-name', 'dark', { name: '   ' })],
    Array.from({ length: 60 }, (_, i) => goodTheme(`many-${i}`, i % 2 ? 'dark' : 'light')),
    'nope',
    { 0: goodTheme('obj', 'dark') },
    null,
  ];
  const good = (): Record<string, Json> => JSON.parse(JSON.stringify(P.DEFAULT_PREFS));
  const cases: Json[] = [];
  // Roots that are not saved prefs at all.
  for (const x of [null, undefined, 5, 'dark', true, [], [1, 2], {}, { theme: 'dark' }, { theme: 'light' }, { theme: 'sepia' }, { theme: 5 }]) cases.push(x);
  // Each field with each kind of wrong value.
  const wrong: Json[] = [null, 0, 1, -1, 1.5, 'x', '', true, false, [], {}, [1], { a: 1 }];
  for (const key of Object.keys(P.DEFAULT_PREFS)) for (const w of wrong) cases.push({ ...good(), [key]: w });
  // Numbers at and past their edges.
  for (const v of [0, 0.5, 0.74, 0.75, 0.76, 1, 1.234, 1.999, 2, 2.01, 5, -3, 1e9, -1e9]) cases.push({ uiScale: v });
  for (const v of [-5, 0, 19, 19.5, 20, 20.4, 20.5, 299.5, 300, 1999.5, 2000, 2001, 1e7, 55.5, 56.49999]) cases.push({ historySteps: v });
  for (const v of [-1, 0, 0.4, 0.5, 1, 1.5, 2.5, 3, 15.5, 16, 17, 99, 1e6]) cases.push({ pixelOutlineWidth: v });
  for (const v of [-1, 0, 0.4, 0.5, 0.6, 1, 1.5, 2.5, 8, 63.5, 64, 64.5, 65, 1e6]) cases.push({ newPixelSize: v });
  for (const v of [-0.5, 0, 0.3, 0.6, 1, 1.5, 2]) cases.push({ soundVolume: v });
  // Every real value of each choice field.
  for (const v of ['system', 'dark', 'light']) cases.push({ theme: v });
  for (const v of ['cosy', 'crisp']) cases.push({ look: v });
  for (const v of ['tabs', 'chip', 'off']) cases.push({ workspaceSwitcher: v });
  for (const v of ['inspector', 'rail', 'tabs']) cases.push({ rightSide: v });
  for (const v of ['two', 'stacked']) cases.push({ toolRail: v });
  for (const v of ['small', 'medium', 'large', 'huge']) cases.push({ toolSize: v });
  for (const v of ['hide', 'grey', 'show']) cases.push({ toolsOffLayer: v });
  for (const v of ['basic', 'advanced', 'other']) cases.push({ themePicking: v });
  for (const u of units.UNITS) cases.push({ units: u.id });
  cases.push({ units: 'PX' }, { units: 'furlong' });
  for (const s of sets.KEYMAP_SETS) cases.push({ keymapSet: s.id });
  cases.push({ keymapSet: 'nope' }, { keymapSet: 'FRAMELING' });
  // Picks of themes.
  for (const t of builtIn.slice(0, 12)) cases.push({ darkTheme: t.id, lightTheme: t.id });
  cases.push({ darkTheme: 'gone', lightTheme: 7 }, { darkTheme: 'my-one', lightTheme: 'my-two', customThemes: customs[2] }, { darkTheme: 'my-one', customThemes: customs[1] }, { lightTheme: 'my-one', customThemes: [] });
  for (const c of customs) cases.push({ customThemes: c });
  // Strings that get cut.
  cases.push({ mascot: 'q'.repeat(100) }, { mascot: 'quill' }, { mascot: '' }, { mascot: 'é'.repeat(50) });
  cases.push({ updateSkipped: '1.2.3' }, { updateSkipped: 'v'.repeat(60) }, { betaContact: 'a@b.c' }, { betaContact: 'c'.repeat(250) });
  cases.push({ obsAddress: '  ' }, { obsAddress: '' }, { obsAddress: 'host:1' }, { obsAddress: ' host:1 ' }, { obsAddress: 'h'.repeat(300) }, { obsAddress: ' ' }, { obsAddress: '﻿' }, { obsAddress: '\u0085' }, { obsAddress: ' x' });
  // The two that are worked out from others.
  cases.push({ onboarded: true }, { onboarded: true, firstDrawn: false }, { onboarded: false, firstDrawn: true }, { onboarded: 'yes' }, { firstDrawn: 'yes', onboarded: true });
  cases.push({ showExplanations: true }, { showExplanations: 'true' }, { showExplanations: false });
  // Keymaps.
  const keymaps: Json[] = [
    {},
    { 'edit.undo': ['Mod+Z', 'Mod+Y'], 'edit.redo': [] },
    { 'edit.undo': 'Mod+Z', 'edit.redo': ['Mod+Shift+Z', 5, null, 'x'] },
    { a: [], b: [''], c: [1, 2, 3], d: {}, e: null, f: ['Mod+K'] },
    [],
    [['a']],
    'edit.undo',
    null,
    { __proto__: ['x'], 'view.zoomIn': ['Mod+='] },
  ];
  for (const k of keymaps) cases.push({ keymap: k });
  // Seeded mutations of a fully filled in prefs.
  const full = (): Record<string, Json> => ({
    ...good(), theme: 'dark', darkTheme: builtIn[2].id, lightTheme: builtIn.find((t) => t.mode === 'light')!.id, look: 'crisp', sounds: false, soundVolume: 0.25, reduceMotion: true, showWelcome: false, showTips: false, showExplanations: true,
    workspaceSwitcher: 'chip', showTextures: false, showQuill: false, mascot: 'quill', betaReports: true, updateCheck: false, updateSkipped: '9.9.9', betaContact: 'me@x.y', betaMachine: false, rightSide: 'rail', toolRail: 'stacked', toolSize: 'large',
    toolNames: false, toolsOffLayer: 'grey', fadeTileCopies: true, units: 'cm', onboarded: true, firstDrawn: true, keymap: { 'edit.undo': ['Mod+Alt+Z'] }, keymapSet: sets.KEYMAP_SETS[1]?.id ?? 'frameling', cleanTimeline: true, pixelThickOutlines: true,
    pixelOutlineWidth: 7, newPixelSize: 16, historySteps: 500, uiScale: 1.25, themePicking: 'advanced', pluginDiagnostics: true, streamSafe: true, obsLink: true, obsAddress: 'obs.local:4456',
  });
  cases.push(full());
  const junk: Json[] = [null, 0, -1, 1e3, 0.5, 'x', '', true, false, [], {}, 'dark', 'crisp'];
  for (let i = 0; i < 160; i++) {
    const p = full();
    const keys = Object.keys(p);
    const n = 1 + Math.floor(r() * 4);
    for (let j = 0; j < n; j++) {
      const k = pick(keys);
      const m = r();
      if (m < 0.35) delete p[k];
      else if (m < 0.7) p[k] = pick(junk);
      else if (typeof p[k] === 'number') p[k] = (p[k] as number) * (r() * 4 - 1);
      else if (typeof p[k] === 'string') p[k] = (p[k] as string) + pick(['', ' ', 'x', 'é']);
      else p[k] = pick(junk);
    }
    cases.push(p);
  }
  const clean = (o: Json): Json => JSON.parse(JSON.stringify(o ?? null));
  const rounded = cases.map((c) => {
    const out = P.migratePrefs(c) as unknown as Record<string, Json>;
    return { in: clean(c), out: { ...out, customThemes: (out.customThemes as { id: string; name: string; mode: string; basedOn?: string }[]).map((t) => ({ id: t.id, name: t.name, mode: t.mode, basedOn: t.basedOn ?? null })) } };
  });
  void store;
  const defaults = { ...P.DEFAULT_PREFS } as Record<string, Json>;
  return {
    defaults,
    uiScale: P.UI_SCALE_RANGE,
    historySteps: { min: store.HISTORY_STEPS_RANGE.min, max: store.HISTORY_STEPS_RANGE.max, default: store.DEFAULT_HISTORY_STEPS },
    outline: { min: thick.MIN_OUTLINE, max: thick.MAX_OUTLINE, default: thick.DEFAULT_OUTLINE },
    units: units.UNITS.map((u) => ({ id: u.id, label: u.label })),
    defaultUnit: units.DEFAULT_UNIT,
    key: P.PREFS_KEY,
    toolSizes: P.TOOL_SIZES,
    cases: rounded,
  };
}

// ---------------------------------------------------------------- the index and the search

function queries(rows: { label: string; hint?: string; also: string[]; group?: string }[]): string[] {
  const r = rng(21);
  const pick = <T,>(a: T[]): T => a[Math.floor(r() * a.length)];
  const typo = (w: string): string => {
    if (w.length < 4) return w;
    const i = 1 + Math.floor(r() * (w.length - 2));
    return w.slice(0, i) + w[i + 1] + w[i] + w.slice(i + 2);
  };
  const words = (s: string) => s.toLowerCase().replace(/[^a-z0-9 ]+/g, ' ').split(' ').filter(Boolean);
  const out = new Set<string>([
    'dark mode', 'light mode', 'theme', 'themes', 'look', 'cosy', 'cozy', 'crisp', 'colour', 'color', 'grey', 'gray', 'smoothing', 'stabilizer', 'stabiliser', 'hotkeys', 'shortcuts', 'keyboard', 'keys', 'undo', 'history', 'ui scale', 'scale', 'font size',
    'zoom', 'wheel', 'scroll', 'ctrl', 'space', 'pan', 'pen', 'tablet', 'pressure', 'wacom', 'tilt', 'snap', 'snapping', 'grid', 'gpu', 'performance', 'memory', 'sounds', 'mute', 'volume', 'motion', 'reduce motion', 'welcome', 'tips', 'quill',
    'mascot', 'obs', 'stream', 'streaming', 'twitch', 'plugins', 'features', 'lip sync', 'rig', 'particles', 'diagnostics', 'beta', 'report', 'updates', 'update check', 'units', 'mm', 'inches', 'pixels', 'workspace', 'menus', 'toolbar', 'tool rail',
    'general', 'behaviour', 'behavior', 'pen and tablet', 'canvas size', 'a', 'ab', 'xyzzy', 'nothing at all', 'dark', 'light', 'mod', 'ctrl+z', 'f', 'z', '  ', '', 'the', 'how do i',
  ]);
  for (let i = 0; i < 700; i++) {
    const row = pick(rows);
    const lw = words(row.label);
    const k = i % 10;
    if (k === 0) out.add(row.label);
    else if (k === 1 && lw.length) out.add(lw[0].slice(0, 1 + Math.floor(r() * 5)));
    else if (k === 2 && lw.length) out.add(lw.map(typo).join(' '));
    else if (k === 3 && lw.length) out.add(lw.slice(0, 2).join(' '));
    else if (k === 4 && row.also.length) out.add(pick(row.also));
    else if (k === 5 && row.also.length) out.add(typo(pick(row.also)));
    else if (k === 6 && row.hint) out.add(pick(words(row.hint)));
    else if (k === 7 && row.hint) out.add(words(row.hint).slice(0, 3).join(' '));
    else if (k === 8 && row.group) out.add(`${row.group} ${lw[0] ?? ''}`);
    else if (k === 9 && row.also.length) out.add(`${pick(row.also)} ${pick(words(row.hint ?? row.label).concat(['x']))}`);
  }
  return [...out].filter((q) => q.length < 80);
}

async function index() {
  await loadRealApp();
  const { loadApp } = await import('../findability/app');
  await loadApp();
  const dyn = await import('../../src/ui/dynamic');
  dyn.syncDynamicCommands();
  const idx = await import('../../src/ui/prefsIndex');
  const search = await import('../../src/ui/prefsSearch');
  const host = await import('../../src/features/host');
  const ids = await import('../../src/features/streamIds');
  const mod = await import('../../src/ui/PrefsModal');
  const rows = idx.allPrefRows();
  const feats = host.switchableFeatures().map((f) => ({ id: f.id, name: f.name, about: f.about, streaming: ids.STREAM_FEATURES.includes(f.id) }));
  const tables = {
    settingRows: idx.SETTING_ROWS,
    choiceAlso: idx.CHOICE_ALSO,
    featureAlso: idx.FEATURE_ALSO,
    features: feats,
    pageNames: search.PAGE_NAMES,
    pages: mod.PAGES,
    streamChoiceGroups: ids.STREAM_CHOICE_GROUPS,
    streamFeatures: ids.STREAM_FEATURES,
    constants: { maxCommands: 5, limit: 40 },
  };
  const qs = queries(rows);
  const results = qs.map((q) => ({ q, hits: search.searchPrefs(q, rows).map((h) => [h.row.id, h.score]) }));
  // A few with a smaller limit, and on a short list, to hold the limit and the grouping.
  const small = qs.slice(0, 60).map((q) => ({ q, limit: 7, hits: search.searchPrefs(q, rows, 7).map((h) => [h.row.id, h.score]) }));
  const said = ['', '  ', 'x', 'dark mode'].flatMap((q) => [0, 1, 2, 9].map((n) => ({ q, n, out: search.foundSaid(n, q) })));
  return { tables, rows, search: { results, small, said, pageOrder: Object.keys(search.PAGE_NAMES) } };
}

// ---------------------------------------------------------------- settings in the palette

async function paletteSettings(rows: { label: string; hint?: string; also: string[]; group?: string; kind: string }[]) {
  const { STILL_SITUATION } = await import('../findability/app');
  const pal = await import('../../src/ui/palette');
  const dyn = await import('../../src/ui/dynamic');
  const reg = await import('../../src/core/registry');
  await pal.loadSettingRows();
  // A still drawing, which is what the app opens to (and what the native palette assumes: no animation yet).
  STILL_SITUATION.set();
  dyn.syncDynamicCommands();
  const items = pal.paletteItems();
  const enabled = reg.allCommands().filter((c) => pal.commandEnabled(c)).map((c) => c.id);
  const qs = queries(rows.filter((r) => r.kind !== 'command')).slice(0, 220);
  const results = qs.map((q) => ({ q, shown: pal.withSettings(pal.rankPalette(q, items, ['file.save']), q).map((h) => [h.item.kind, h.item.id, h.score]) }));
  return { enabled, items: items.map((i) => [i.kind, i.id]), results };
}

// ---------------------------------------------------------------- lighting a row

async function light(rows: { label: string; page: string; find?: string; kind: string }[]) {
  const L = await import('../../src/ui/prefsLight');
  const r = rng(9);
  const pick = <T,>(a: T[]): T => a[Math.floor(r() * a.length)];
  const root = document.createElement('div');
  const labels = [...new Set(rows.filter((x) => x.kind !== 'command').map((x) => x.label))].slice(0, 120);
  // A page: some rows with their name in a strong, some headings, some buttons, some with an aria-label, some in a table.
  const made: { kind: string; said: string }[] = [];
  labels.forEach((l, i) => {
    const m = i % 6;
    let el: HTMLElement;
    if (m === 0 || m === 1) {
      el = document.createElement('div');
      el.className = 'ui-pref-row';
      el.innerHTML = '<div class="ui-pref-text"><strong></strong></div>';
      el.querySelector('strong')!.textContent = l;
    } else if (m === 2) {
      el = document.createElement('h4');
      el.textContent = `${l}${i % 12 === 2 ? '...' : ':'}`;
    } else if (m === 3) {
      el = document.createElement('div');
      el.className = 'ui-keyrow';
      el.innerHTML = '<div class="ui-keyrow-name"><span></span></div>';
      el.querySelector('span')!.textContent = `  ${l.toUpperCase()}  `;
    } else if (m === 4) {
      el = document.createElement('div');
      el.className = 'plugin-page-actions';
      el.innerHTML = '<button></button>';
      el.querySelector('button')!.setAttribute('aria-label', l);
      el.querySelector('button')!.textContent = 'x';
    } else {
      el = document.createElement('h3');
      el.textContent = l;
    }
    root.appendChild(el);
    made.push({ kind: ['row', 'row', 'h4', 'keyrow', 'aria', 'h3'][m], said: m === 2 ? el.textContent! : m === 3 ? el.textContent! : l });
  });
  const texts = [...labels, ...labels.map((l) => l.toLowerCase()), ...labels.map((l) => l.slice(0, Math.max(2, Math.floor(l.length / 2)))), ...labels.map((l) => `${l}...`), ...labels.map((l) => `${l}:`), 'xyzzy', '', '   ', 'a', 'unit', 'Mode', 'mode', 'Theme', 'theme', 'look'];
  const found = texts.map((text) => {
    const el = L.findOnPage(root, text);
    if (!el) return { text, at: -1, tag: '' };
    // Which child of the page it is, or the row it sits in.
    let n: HTMLElement | null = el;
    while (n && n.parentElement !== root) n = n.parentElement;
    return { text, at: n ? [...root.children].indexOf(n) : -2, tag: el.tagName.toLowerCase() };
  });
  void pick;
  return { page: made, found };
}

// ---------------------------------------------------------------- run

describe.skipIf(!run)('prefs goldens', () => {
  it('writes them', async () => {
    rmSync(OUT, { recursive: true, force: true });
    mkdirSync(OUT, { recursive: true });
    write('prefs', await prefs(), true);
    const i = await index();
    write('tables', i.tables);
    write('rows', i.rows);
    write('search', i.search, true);
    write('palette', await paletteSettings(i.rows as never), true);
    write('light', await light(i.rows as { label: string; page: string; kind: string }[]));
  }, 900_000);
});
