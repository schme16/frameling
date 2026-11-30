// @vitest-environment jsdom
/**
 * Reference runs for the native (Rust) shell: the themes, the fuzzy matcher, the command palette's ranking and the menu
 * bar, ported to native/crates/fl-app/src/app/shell/. Written into native/goldens/shell:
 *
 * - `themes.json`: every built-in theme's full token table (the derived tokens worked out), and the two defaults.
 * - `match.json`: `wordsOf`, `editDistance`, `inOrder`, `scoreWord` and `sameSpelling` over seeded inputs drawn from the app's own words.
 * - `palette.json`: for two drawings (animated and still), the palette's items, which commands are enabled, and the ranked results
 *   (id, kind, score) for a few hundred queries and a few lists of recent commands. Also what localeCompare puts first, for the
 *   order the palette lists things when nothing is typed.
 * - `menus.json`: MENUS, SUBMENUS and MENU_HOMES as data, what features added to each, the commands the menus leave out on purpose,
 *   and the resolved menus (a tree of ids) for the same two drawings.
 * - `icons.json`: every icon as the SVG the app draws it with.
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/shell):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/shell.gen.test.ts
 */
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, it } from 'vitest';

const OUT = join(__dirname, '../../native/goldens/shell');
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

// ---------------------------------------------------------------- themes

async function themes() {
  const t = await import('../../src/ui/themes/builtIn');
  return {
    defaultDark: t.DEFAULT_DARK,
    defaultLight: t.DEFAULT_LIGHT,
    themes: t.BUILT_IN_THEMES.map((x) => ({ id: x.id, name: x.name, mode: x.mode, description: x.description, tokens: x.tokens })),
  };
}

// ---------------------------------------------------------------- the matcher

async function matcher(words: string[], texts: string[]) {
  const m = await import('../../src/ui/match');
  const r = rng(11);
  const pick = <T,>(a: T[]): T => a[Math.floor(r() * a.length)];
  const typo = (w: string): string => {
    if (w.length < 2) return w;
    const i = Math.floor(r() * (w.length - 1));
    const k = r();
    if (k < 0.3) return w.slice(0, i) + w[i + 1] + w[i] + w.slice(i + 2);
    if (k < 0.55) return w.slice(0, i) + w.slice(i + 1);
    if (k < 0.8) return w.slice(0, i) + 'x' + w.slice(i);
    return w.slice(0, i) + 'q' + w.slice(i + 1);
  };
  const wordsOf = [...texts.slice(0, 400), 'Colour  CHOOSER!', 'on-ion skin', "it's 100% über café", '   ', '', 'a_b.c/d'].map((text) => ({ text, out: m.wordsOf(text) }));
  const editDistance = [];
  for (let i = 0; i < 900; i++) {
    const a = pick(words);
    const b = i % 3 === 0 ? typo(a) : i % 3 === 1 ? pick(words) : a;
    const max = [0, 1, 2, 3][i % 4];
    editDistance.push({ a, b, max, out: m.editDistance(a, b, max) });
  }
  const inOrder = [];
  for (let i = 0; i < 400; i++) {
    const b = pick(words);
    const a = i % 2 ? b.split('').filter(() => r() < 0.6).join('') : pick(words);
    inOrder.push({ needle: a, hay: b, out: m.inOrder(a, b) });
  }
  const scoreWord = [];
  for (let i = 0; i < 1500; i++) {
    const list = [pick(words), pick(words), pick(words)].slice(0, 1 + (i % 3));
    const w = pick(list);
    const q = [w, w.slice(0, 2 + Math.floor(r() * 4)), typo(w), w.slice(1), pick(words), typo(w.slice(0, 5))][i % 6];
    scoreWord.push({ q, words: list, out: m.scoreWord(q, list) });
  }
  const sameSpelling = [...new Set([...words, 'colour', 'colours', 'coloured', 'grey', 'greys', 'organise', 'organised', 'analyse', 'centre', 'metres', 'theatre', 'catalogue', 'programme', 'cosy', 'cosier', 'glass', 'class', 'bus', 'is', 'us', 'ours', 'our', 'favourite', 'neighbourhood', 'stabiliser', 'stabilizers', 'shortcuts', 'sunless'])].map((w) => ({ w, out: m.sameSpelling(w) }));
  return { wordsOf, editDistance, inOrder, scoreWord, sameSpelling, typoBudget: [0, 1, 2, 3, 4, 5, 6, 9].map((n) => [n, m.typoBudget(n)]) };
}

// ---------------------------------------------------------------- the palette

function queries(labels: string[], keywords: string[]): string[] {
  const r = rng(5);
  const pick = <T,>(a: T[]): T => a[Math.floor(r() * a.length)];
  const typo = (w: string): string => {
    if (w.length < 4) return w;
    const i = 1 + Math.floor(r() * (w.length - 2));
    return w.slice(0, i) + w[i + 1] + w[i] + w.slice(i + 2);
  };
  const out = new Set<string>([
    'undo', 'redo', 'save', 'open', 'new', 'export', 'zoom', 'onion', 'theme', 'dark mode', 'light mode', 'rub out', 'fill in', 'add layer', 'draw a square', 'import a picture',
    'how do I make it loop', 'make it loop', 'rename my drawing', 'animate', 'animation', 'frames', 'timeline', 'flipbook', 'fps', 'play', 'stop', 'settings', 'test', 'stream', 'obs',
    'twitch', 'notes', 'note', 'mark', 'circle', 'erase', 'brush', 'pen', 'eraser', 'colour', 'color', 'colours', 'grey', 'gray', 'centre', 'center', 'shortcut', 'shortcuts', 'keys',
    'help', 'about', 'quit', 'close', 'copy', 'paste', 'cut', 'delete', 'select all', 'deselect', 'flip', 'rotate', 'turn', 'mirror', 'symmetry', 'grid', 'guides', 'rulers', 'snap',
    'preferences', 'prefs', 'palette', 'command palette', 'what is this', 'where is', 'i want to', 'go to the next frame', 'open a file', 'o', 'a', 'ab', 'sk', 'onsk', 'oni', 'lyr', 'tween',
    'smoothing', 'pixel', 'pixels', 'sprite', 'sprite sheet', 'gif', 'png', 'svg', 'pdf', 'video', 'sound', 'audio', 'lip sync', 'rig', 'bone', 'camera', 'tile', 'tiles', 'text', 'font',
    'effects', 'blur', 'glow', 'shadow', 'particles', 'confetti', 'workspace', 'workspaces', 'panels', 'tools', 'tool', 'select', 'lasso', 'move', 'nudge', 'align', 'group', 'ungroup',
    'combine', 'join', 'punch', 'cut out', 'trace', 'reference', 'light table', 'ghost', 'blank', 'empty', 'keyframe', 'key', 'hold', 'in between', 'easing', 'bounce', 'wobble',
    'turn on streaming', 'turn on lip sync', 'features', 'feature',
  ]);
  for (let i = 0; i < 260; i++) {
    const l = pick(labels);
    const ws = l.toLowerCase().replace(/[^a-z0-9 ]+/g, ' ').split(' ').filter(Boolean);
    if (!ws.length) continue;
    const k = i % 6;
    if (k === 0) out.add(l);
    else if (k === 1) out.add(ws[0].slice(0, 1 + Math.floor(r() * 4)));
    else if (k === 2) out.add(ws.map(typo).join(' '));
    else if (k === 3) out.add(ws.slice(0, 2).join(' '));
    else if (k === 4) out.add(pick(keywords));
    else out.add(`how do I ${ws.join(' ')}`);
  }
  return [...out].filter((q) => q.trim().length > 0).concat(['', '   ']);
}

async function palette() {
  const { loadApp, SITUATIONS, STILL_SITUATION } = await import('../findability/app');
  const reg = await import('../../src/core/registry');
  const pal = await import('../../src/ui/palette');
  const dyn = await import('../../src/ui/dynamic');
  const anim = await import('../../src/core/animation');
  const { store } = await import('../../src/core/store');
  await loadApp();
  const out: Record<string, unknown> = {};
  const cases = [SITUATIONS.find((s) => s.id === 'blank')!, STILL_SITUATION];
  let labels: string[] = [];
  let keywords: string[] = [];
  const recents = [[], ['file.save', 'edit.undo'], ['file.new', 'file.open', 'file.save', 'file.export', 'edit.undo'], ['nope.nothing', 'edit.undo', 'file.save']];
  const situations = [];
  for (const sit of cases) {
    sit.set();
    dyn.syncDynamicCommands();
    const items = pal.paletteItems();
    labels = reg.allCommands().map((c) => c.label);
    keywords = reg.allCommands().flatMap((c) => c.keywords ?? []);
    const qs = queries(labels, keywords);
    const ranked = qs.map((q) => ({ q, hits: pal.rankPalette(q, items, ['file.save']).map((h) => [h.item.kind, h.item.id, h.score, h.group ?? null]) }));
    const empty = recents.map((recent) => ({ recent, hits: pal.rankPalette('', items, recent).map((h) => [h.item.kind, h.item.id, h.score, h.group ?? null]) }));
    const enabled = reg.allCommands().filter((c) => pal.commandEnabled(c)).map((c) => c.id);
    const toolEnabled = Object.fromEntries(reg.allTools().map((t) => [t.id, dyn.toolEnabled(t.layers)]));
    situations.push({
      id: sit.id,
      animated: anim.isAnimated(store().get().doc),
      items: items.map((i) => [i.kind, i.id]),
      enabled,
      toolEnabled,
      ranked,
      empty,
    });
  }
  const turnOn = pal.turnOnCommands().map((c) => ({ id: c.id, label: c.label, category: c.category, description: c.description, keywords: c.keywords }));
  const allLabels = [...new Set([...labels, ...reg.allHelp().map((h) => h.title), ...reg.allCommands().map((c) => c.category)])];
  // The order localeCompare gives, which the palette lists things in when nothing is typed.
  const r = rng(3);
  const compare = [];
  for (let i = 0; i < 1500; i++) {
    const a = allLabels[Math.floor(r() * allLabels.length)];
    const b = i % 4 === 0 ? a.toLowerCase() : allLabels[Math.floor(r() * allLabels.length)];
    compare.push({ a, b, out: Math.sign(a.localeCompare(b)) });
  }
  const sortedLabels = [...allLabels].sort((a, b) => a.localeCompare(b));
  out.situations = situations;
  out.turnOn = turnOn;
  out.compare = compare;
  out.sortedLabels = sortedLabels;
  out.constants = { quietKeeps: pal.QUIET_KEEPS, commandEdge: pal.COMMAND_EDGE, namedBoost: pal.NAMED_BOOST, homeBoost: pal.HOME_BOOST, doorBoost: pal.DOOR_BOOST, starters: pal.STARTER_COMMANDS, startersUntilRecent: pal.STARTERS_UNTIL_RECENT, turnOnPrefix: pal.TURN_ON_PREFIX };
  return { out, words: [...new Set(allLabels.flatMap((l) => l.toLowerCase().replace(/[^a-z0-9]+/g, ' ').split(' ')).filter(Boolean))], texts: allLabels };
}

// ---------------------------------------------------------------- the menus

async function menus() {
  const { SITUATIONS, STILL_SITUATION } = await import('../findability/app');
  const m = await import('../../src/ui/menus');
  const dyn = await import('../../src/ui/dynamic');
  const pf = await import('../../src/ui/paletteFirst');
  const reg = await import('../../src/core/registry');
  const anim = await import('../../src/core/animation');
  const gate = await import('../../src/core/animationGate');
  const only = await import('../../src/core/animationOnly');
  const { store } = await import('../../src/core/store');
  const tree = (items: ReturnType<typeof m.resolveMenu>): unknown[] => items.map((it) => (it.kind === 'command' ? it.command.id : it.kind === 'separator' ? '-' : it.kind === 'heading' ? `heading:${it.label}` : { sub: it.label, items: tree(it.items) }));
  const situations = [];
  for (const sit of [SITUATIONS.find((s) => s.id === 'blank')!, STILL_SITUATION]) {
    sit.set();
    dyn.syncDynamicCommands();
    const resolved = m.resolveMenus().map((x) => ({ label: x.menu.label, title: m.menuTitle(x.menu), items: tree(x.items) }));
    // The same menus before the still drawing leaves the animation entries out.
    const shape = m.currentShape();
    const hidden = new Set(shape.hidden.flatMap((e) => m.expand(e)));
    const named = m.listedIds(shape.menus, shape.subs, hidden);
    const every = reg.allCommands();
    const full = shape.menus.map((menu) => ({ label: menu.label, items: tree(m.resolveMenu(menu, shape.menus, reg.getCommand, () => every, shape.subs, hidden, named)) })).filter((x) => x.items.length || x.label.startsWith('my-'));
    situations.push({
      id: sit.id,
      animated: anim.isAnimated(store().get().doc),
      resolved,
      full,
      toolEnabled: Object.fromEntries(reg.allTools().map((t) => [t.id, dyn.toolEnabled(t.layers)])),
      workspaces: (await import('../../src/ui/dock')).listWorkspaces().map((w) => w.id),
      dynamic: every.filter((c) => dyn.isDynamicCommand(c.id)).map((c) => c.id),
      animationKinds: Object.fromEntries(every.map((c) => [c.id, gate.animationKind(c)])),
      menuAnimationOnly: shape.menus.filter((x) => only.isAnimationOnly('menu', x.label)).map((x) => x.label),
    });
  }
  const contributed: Record<string, string[]> = {};
  for (const k of [...m.MENUS.map((x) => x.label), ...Object.keys(m.SUBMENUS).map((x) => `sub:${x}`)]) {
    const c = m.contributedFor(k);
    if (c.length) contributed[k] = c;
  }
  return {
    menus: m.MENUS,
    submenus: m.SUBMENUS,
    homes: m.MENU_HOMES,
    contributed,
    leftOut: Object.keys(pf.LEFT_OUT_OF_MENUS),
    animationOnly: [...only.ANIMATION_ONLY],
    gate: { categories: gate.ANIMATION_CATEGORIES, doors: gate.ANIMATION_DOORS, only: gate.ANIMATION_ONLY, makes: gate.MAKES_FRAMES },
    situations,
  };
}

// ---------------------------------------------------------------- icons

async function icons() {
  const { Icon, ICON_NAMES } = await import('../../src/ui/icons');
  const out: Record<string, string> = {};
  for (const name of ICON_NAMES) out[name] = renderToStaticMarkup(createElement(Icon, { name, size: 24 }));
  out['__fallback'] = renderToStaticMarkup(createElement(Icon, { name: '__fallback', size: 24 }));
  return out;
}

// ---------------------------------------------------------------- run

describe.skipIf(!run)('shell goldens', () => {
  it('writes them', async () => {
    rmSync(OUT, { recursive: true, force: true });
    mkdirSync(OUT, { recursive: true });
    write('themes', await themes());
    const p = await palette();
    write('palette', p.out, true);
    write('match', await matcher(p.words, p.texts), true);
    write('menus', await menus());
    write('icons', await icons());
  }, 900_000);
});
