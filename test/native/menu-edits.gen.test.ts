// @vitest-environment jsdom
/**
 * Reference run for the native menu changes (`src/ui/menuEdits.ts` and `workspaceMenus.ts`), ported to
 * native/crates/fl-app/src/app/shell/menu_edits.rs. Written into native/goldens/shell/menu-edits.json.gz:
 *
 * - `sanitize`: damaged and odd saved changes, and what `sanitizeMenuEdits` makes of each.
 * - `scripts`: sequences of the editor's operations (move, take out, put back, rename, make menus of your own...) on the real menus,
 *   with the changes after every step, and the shape of the menus (what the bar and each list come to) after each.
 * - `lists`: `mergeList` over seeded lists, both ways of treating what is new.
 * - `drops`, `kinds`, `missing`: the small list helpers.
 * - `own`: `ownAfter`, `withMenuEntry` and `cleanBrought`.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/menu-edits.gen.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, it } from 'vitest';
import { seeded } from './geomShared';

const run = process.env.NATIVE_GOLDENS === '1';
const OUT = join(__dirname, '../../native/goldens/shell');

describe.skipIf(!run)('menu edits goldens', () => {
  it('writes them', async () => {
    const { loadApp } = await import('../findability/app');
    const me = await import('../../src/ui/menuEdits');
    const wm = await import('../../src/ui/workspaceMenus');
    const menus = await import('../../src/ui/menus');
    const reg = await import('../../src/core/registry');
    await loadApp();
    const r = seeded(91);
    const pick = <T,>(a: T[]): T => a[Math.floor(r() * a.length)];
    const contributed = (key: string) => menus.contributedFor(key);
    const shapeOf = (e: ReturnType<typeof me.sanitizeMenuEdits>, mode: 'add' | 'leave') => {
      const s = me.shapeMenus(menus.MENUS, menus.SUBMENUS, e, { newEntries: mode, contributed });
      return {
        menus: s.menus.map((m) => ({ label: m.label, title: m.title ?? null, items: m.items, fixed: !!m.fixed })),
        subs: Object.fromEntries(Object.entries(s.subs).map(([k, v]) => [k, { label: v.label, items: v.items, fixed: !!v.fixed }])),
        hidden: s.hidden,
        defaults: s.defaults,
        lists: s.lists,
      };
    };

    // What was saved, damaged in ways a hand edit or an older version might.
    const good = {
      v: 1,
      bar: { items: ['File', 'Edit', 'my-1'], seen: ['File', 'Edit', 'View'] },
      lists: { File: { items: ['file.new', '-', 'file.save'], seen: ['file.new', 'file.save'] }, 'sub:export': { items: ['export.gif'], seen: [] }, 'my-1': { items: ['edit.undo', 'sub:my-2'], seen: [] }, 'sub:my-2': { items: ['edit.redo'], seen: [] } },
      titles: { File: 'Drawing', 'sub:export': 'Share' },
      custom: { 'my-1': { title: 'Mine', kind: 'menu' }, 'my-2': { title: 'Inner', kind: 'sub' } },
    };
    const inputs: unknown[] = [
      undefined, null, 5, 'x', [], {}, { v: 2 }, good,
      { ...good, custom: { 'my-1': { title: '', kind: 'menu' }, 'bad id': { title: 'x', kind: 'menu' }, 'my-3': { title: 'y', kind: 'tree' }, 'my-4': 7 } },
      { ...good, bar: { items: ['File', 5, '', 'x'.repeat(200), 'my-9'], seen: 'nope' } },
      { ...good, lists: { File: 'no', Edit: { items: 'no' }, 'my-7': { items: ['a'] }, 'sub:my-8': { items: ['a'] }, ok: { items: ['a', 'sub:my-1', 'sub:my-2', 'sub:my-5'] } } },
      { ...good, titles: { File: '  ', Edit: 'x'.repeat(61), View: '  Looks  ', Tools: 5, '': 'a' } },
      { bar: { items: Array.from({ length: 500 }, (_, i) => `c${i}`), seen: Array.from({ length: 900 }, (_, i) => `s${i}`) } },
      { lists: Object.fromEntries(Array.from({ length: 260 }, (_, i) => [`k${i}`, { items: ['a'], seen: [] }])) },
      { custom: Object.fromEntries(Array.from({ length: 60 }, (_, i) => [`my-${i + 1}`, { title: `T${i}`, kind: i % 2 ? 'menu' : 'sub' }])) },
      { v: 1, bar: { items: ['a\u0001b', 'ok'], seen: [] } },
    ];
    const sanitize = inputs.map((raw) => ({ raw: raw === undefined ? '__undefined__' : raw, out: me.sanitizeMenuEdits(raw), unchanged: me.isUnchanged(me.sanitizeMenuEdits(raw)) }));

    // The editor's operations, replayed from a script.
    type Step = { op: string; [k: string]: unknown };
    const play = (steps: Step[]) => {
      let e = me.NO_EDITS as ReturnType<typeof me.sanitizeMenuEdits>;
      const out = [];
      for (const s of steps) {
        const sh = me.shapeMenus(menus.MENUS, menus.SUBMENUS, e, { newEntries: 'add', contributed });
        const key = s.key as string;
        const items = sh.lists[key] ?? [];
        const builtIn = sh.defaults[key] ?? [];
        let note: unknown = null;
        switch (s.op) {
          case 'move': e = me.setList(e, key, me.moveEntry(items, s.from as number, s.to as number), builtIn); break;
          case 'remove': e = me.setList(e, key, me.removeEntry(items, s.at as number), builtIn); break;
          case 'insert': e = me.setList(e, key, me.insertEntry(items, s.at as number, s.entry as string), builtIn); break;
          case 'putEntryBack': e = me.setList(e, key, me.putEntryBack(items, builtIn, s.entry as string), builtIn); break;
          case 'rename': e = me.renameKey(e, key, s.title as string, s.builtIn as string); break;
          case 'addMenu': { const x = me.addCustomMenu(e, s.title as string, sh.lists.bar, sh.defaults.bar); e = x.edits; note = x.id; break; }
          case 'addSub': { const x = me.addCustomSub(e, s.title as string, key, items, builtIn); e = x.edits; note = x.id; break; }
          case 'removeCustom': e = me.removeCustom(e, s.id as string); break;
          case 'putBack': e = me.putBack(e, key); break;
          case 'sanitizeAgain': e = me.sanitizeMenuEdits(JSON.parse(JSON.stringify(e))); break;
        }
        const after = me.shapeMenus(menus.MENUS, menus.SUBMENUS, e, { newEntries: 'add', contributed });
        out.push({ step: s, edits: e, note, changed: [...me.changedKeys(e)].sort(), takenOut: Object.fromEntries(Object.keys(after.lists).filter((k) => after.defaults[k]).map((k) => [k, me.takenOut(after.lists[k], after.defaults[k])]).filter(([, v]) => (v as string[]).length)), shape: shapeOf(e, 'add'), shapeLeave: shapeOf(e, 'leave') });
      }
      return { steps: out };
    };
    const fileKeys = ['File', 'Edit', 'View', 'Animation', 'Help'];
    const scripts = [
      play([
        { op: 'move', key: 'File', from: 0, to: 3 }, { op: 'remove', key: 'File', at: 2 }, { op: 'putEntryBack', key: 'File', entry: 'file.new' },
        { op: 'rename', key: 'File', title: 'Drawing', builtIn: 'File' }, { op: 'rename', key: 'File', title: '', builtIn: 'File' },
        { op: 'putBack', key: 'File' },
      ]),
      play([
        { op: 'move', key: 'bar', from: 0, to: 2 }, { op: 'remove', key: 'bar', at: 1 }, { op: 'addMenu', title: 'Tidy' }, { op: 'addMenu', title: '' },
        { op: 'insert', key: 'my-1', at: 0, entry: 'edit.undo' }, { op: 'insert', key: 'my-1', at: 1, entry: '-' }, { op: 'insert', key: 'my-1', at: 2, entry: 'heading:My things' },
        { op: 'addSub', key: 'my-1', title: 'Deeper' }, { op: 'insert', key: 'sub:my-3', at: 0, entry: 'edit.redo' },
        { op: 'rename', key: 'my-1', title: 'Quick', builtIn: '' }, { op: 'rename', key: 'sub:my-3', title: '', builtIn: '' },
        { op: 'removeCustom', id: 'my-3' }, { op: 'sanitizeAgain' }, { op: 'removeCustom', id: 'my-1' }, { op: 'putBack', key: 'bar' },
      ]),
      play([
        { op: 'remove', key: 'sub:export', at: 0 }, { op: 'rename', key: 'sub:export', title: 'Send', builtIn: 'Export' }, { op: 'addSub', key: 'sub:export', title: 'Mine' },
        { op: 'insert', key: 'File', at: 3, entry: 'group:tools' }, { op: 'move', key: 'File', from: 3, to: 0 }, { op: 'putBack', key: 'sub:export' },
      ]),
      ...fileKeys.map((k) => play([{ op: 'remove', key: k, at: 0 }, { op: 'remove', key: k, at: 0 }, { op: 'move', key: k, from: 1, to: 5 }, { op: 'insert', key: k, at: 2, entry: 'view.fit' }, { op: 'putBack', key: k }])),
      play([{ op: 'remove', key: 'bar', at: 0 }, { op: 'remove', key: 'bar', at: 0 }, { op: 'putEntryBack', key: 'bar', entry: 'File' }, { op: 'move', key: 'bar', from: 5, to: 0 }]),
    ];

    // mergeList over lists where some entries are new and some are gone.
    const lists = [];
    for (let i = 0; i < 300; i++) {
      const all = Array.from({ length: 4 + Math.floor(r() * 12) }, (_, j) => (r() < 0.18 ? '-' : `c${j}`));
      const defaults = all;
      const keep = all.filter(() => r() < 0.7);
      if (r() < 0.3) keep.reverse();
      if (r() < 0.3) keep.push('gone.command');
      const seen = all.filter(() => r() < 0.85);
      const edit = { items: keep, seen };
      const entry = pick(all.filter((e) => e !== '-')) ?? 'c0';
      lists.push({ defaults, edit, add: me.mergeList(defaults, edit, 'add'), leave: me.mergeList(defaults, edit, 'leave'), entry, back: me.putEntryBack(keep, defaults, entry) });
    }
    const drops = [];
    for (let i = 0; i < 300; i++) {
      const n = Math.floor(r() * 9);
      const middles = Array.from({ length: n }, (_, j) => 10 + j * 30 + Math.floor(r() * 5));
      const y = Math.floor(r() * 300) - 20;
      const gap = me.dropGap(middles, y);
      const from = Math.floor(r() * (n + 1)) - 1;
      const items = Array.from({ length: n }, (_, j) => `e${j}`);
      const to = Math.floor(r() * (n + 3)) - 1;
      const at = Math.floor(r() * (n + 4)) - 2;
      drops.push({ middles, y, gap, from, lands: me.landsAt(from, gap), items, to, at, moved: me.moveEntry(items, from, to), inserted: me.insertEntry(items, at, 'new'), removed: me.removeEntry(items, from) });
    }
    const kindSamples = ['-', 'heading:Hello', 'sub:export', 'group:tools', 'group:panels', 'group:workspaces', 'group:other', 'file.save', 'view.fit', ''];
    const kinds = kindSamples.map((e) => ({ e, kind: me.entryKind(e), words: e.startsWith('group:') ? me.groupWords(e) : null }));
    const ids = reg.allCommands().map((c) => c.id);
    const missingIn = ['file.save', 'nope.nothing', '-', 'heading:x', 'sub:export', 'group:tools', 'view.fit', 'plugin.gone', ids[3], 'also.missing'];
    const missing = { items: missingIn, has: ids.filter((id) => missingIn.includes(id)), out: me.missingCommands(missingIn, (id) => ids.includes(id)) };

    // The workspace side: what to keep as the person's own changes.
    const brought = me.sanitizeMenuEdits({ v: 1, lists: { File: { items: ['file.new'], seen: [] } } });
    const own = [
      { next: me.NO_EDITS, brought: null }, { next: me.NO_EDITS, brought }, { next: brought, brought }, { next: good, brought }, { next: good, brought: null }, { next: { v: 1, titles: { File: 'x' } }, brought },
    ].map((c) => ({ ...c, out: wm.ownAfter(c.next as never, (c.brought ?? undefined) as never) ?? null, clean: wm.cleanBrought(c.next) ?? null }));
    const withEntry = [
      { map: null, id: 'draw', own: good }, { map: { draw: good }, id: 'draw', own: null }, { map: { draw: good, pixel: good }, id: 'draw', own: null }, { map: { draw: good }, id: 'pixel', own: brought },
    ].map((c) => ({ ...c, out: wm.withMenuEntry((c.map ?? undefined) as never, c.id, (c.own ?? undefined) as never) ?? null }));
    const mapSan = [
      { raw: { draw: good, 'bad id!': good, pixel: 5, anim: [], x: { custom: 4 } } },
      { raw: null }, { raw: [] }, { raw: Object.fromEntries(Array.from({ length: 70 }, (_, i) => [`w${i}`, good])) },
    ].map((c) => ({ ...c, out: wm.sanitizeMenuMap(c.raw) }));

    mkdirSync(OUT, { recursive: true });
    const contributedAll = Object.fromEntries([...menus.MENUS.map((m) => m.label), ...Object.keys(menus.SUBMENUS).map((k) => `sub:${k}`)].map((k) => [k, contributed(k)]));
    const base = { contributed: contributedAll, menus: menus.MENUS.map((m) => ({ label: m.label, title: m.title ?? null, items: m.items, categories: m.categories })), subs: menus.SUBMENUS };
    writeFileSync(join(OUT, 'menu-edits.json.gz'), gzipSync(Buffer.from(JSON.stringify({ base, good, sanitize, scripts, lists, drops, kinds, missing, own, withEntry, mapSan, plain: shapeOf(me.NO_EDITS, 'add') })), { level: 9 }));
  });
});
