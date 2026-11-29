// @vitest-environment jsdom
/**
 * Reference runs for the native (Rust) shortcut code: src/ui/keys.ts and src/ui/keymapSets.ts. Everything is called
 * through today's functions and the results written beside the inputs, so the Rust side
 * (native/crates/fl-doc/tests/keys.rs) can be held to them exactly:
 *
 *   sets.json          the shortcut sets as written.
 *   parse.json.gz      parseCombo, normaliseCombo and the labels over a big list of strings, both platforms.
 *   events.json.gz     comboFromEvent and matchEvent over generated events, with and without a Mac, with and without `code`.
 *   text.json.gz       platformKeysText over made-up lines and every help body, summary and command line in the app.
 *   commands.json.gz   the real commands: for every set, setBaseKeys, the layered overrides (alone and with personal
 *                      changes), effective keys, the keymap, every conflict, conflictsFor samples, the labels.
 *   sequences.json.gz  add / remove / set / reset runs against every set, with `take` on and off: the personal
 *                      overrides after each step.
 *
 * The prefs the functions read are set through the real setPrefs. The overrides live in prefs under `keymap`
 * (Record<string, string[]>, command id to shortcuts) beside `keymapSet` (the picked set's id).
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/keys):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/keys.gen.test.ts
 */
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, expect, it } from 'vitest';

const OUT = join(__dirname, '../../native/goldens/keys');
const run = process.env.NATIVE_GOLDENS === '1';

const write = (name: string, value: unknown) => {
  const text = JSON.stringify(value);
  if (name.endsWith('.gz')) writeFileSync(join(OUT, name), gzipSync(Buffer.from(text), { level: 9 }));
  else writeFileSync(join(OUT, name), text + '\n');
};

/** A small seeded random source, so the generated cases are the same every run. */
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

const sortedObject = <T,>(o: Record<string, T>): Record<string, T> => Object.fromEntries(Object.keys(o).sort().map((k) => [k, o[k]]));
const mapObject = <T,>(m: Map<string, T[]>, f: (x: T) => string): Record<string, string[]> => sortedObject(Object.fromEntries([...m].map(([k, v]) => [k, v.map(f)])));

describe.skipIf(!run)('native keys goldens', () => {
  it('writes them', async () => {
    rmSync(OUT, { recursive: true, force: true });
    mkdirSync(OUT, { recursive: true });

    const { loadApp } = await import('../findability/app');
    await loadApp();
    const reg = await import('../../src/core/registry');
    const keys = await import('../../src/ui/keys');
    const sets = await import('../../src/ui/keymapSets');
    const prefs = await import('../../src/ui/prefs');
    const { allCommands } = reg;
    const cmds = allCommands();
    const cmdView = (c: (typeof cmds)[number]) => ({ id: c.id, keys: c.keys ?? null, layers: c.layers ?? null });
    const setIds = sets.KEYMAP_SETS.map((s) => s.id);
    const R = rng(20260101);
    const pick = <T,>(xs: T[]): T => xs[Math.floor(R() * xs.length)];

    write('sets.json', { default: sets.DEFAULT_KEYMAP_SET, sets: sets.KEYMAP_SETS, isKeymapSet: ['frameling', 'flash', 'pixel', 'nope', '', 'Flash'].map((id) => [id, sets.isKeymapSet(id)]), lookups: ['frameling', 'flash', 'pixel', 'nope', '', undefined].map((id) => [id ?? null, sets.keymapSet(id).id]) });

    // ------------------------------------------------------------ strings
    const everyCommandKey = [...new Set([...cmds.flatMap((c) => c.keys ?? []), ...sets.KEYMAP_SETS.flatMap((s) => Object.values(s.keys).flat())])];
    const aliasWords = ['space', 'spacebar', 'esc', 'escape', 'enter', 'return', 'tab', 'del', 'delete', 'backspace', 'up', 'down', 'left', 'right', 'arrowup', 'arrowdown', 'arrowleft', 'arrowright', 'home', 'end', 'pageup', 'pagedown', 'plus', 'comma', 'minus', 'period', 'insert', 'capslock', 'numpad1', 'contextmenu'];
    const variants = (w: string) => [w, w.toUpperCase(), w[0].toUpperCase() + w.slice(1), w.slice(0, -1) + w.slice(-1).toUpperCase()];
    const printable = Array.from({ length: 95 }, (_, i) => String.fromCharCode(32 + i));
    const prefixes = ['', 'Mod+', 'Alt+', 'Shift+', 'Mod+Shift+', 'Mod+Alt+', 'Alt+Shift+', 'Mod+Alt+Shift+', 'Shift+Alt+Mod+', 'ctrl+', 'Ctrl+Shift+', 'cmd+', 'META+', 'control+', 'Command+Option+', 'option+', 'opt+shift+', 'Shift+Shift+', 'Mod+Mod+', 'CTRL+ALT+'];
    const strings = new Set<string>();
    for (const k of everyCommandKey) strings.add(k);
    for (const w of aliasWords) for (const v of variants(w)) for (const p of ['', 'Mod+', 'Shift+', 'Mod+Alt+Shift+', 'ctrl+']) strings.add(p + v);
    for (const ch of printable) for (const p of prefixes) strings.add(p + ch);
    for (let n = 0; n <= 25; n++) for (const f of ['F', 'f']) for (const p of ['', 'Mod+', 'Shift+', 'Mod+Shift+', 'Alt+']) strings.add(`${p}${f}${n}`);
    for (const s of ['F100', 'F123', 'F1x', 'Fx', 'f', 'F', 'F-1', 'F 1', 'F01', 'f001', 'Shift+F5', 'shift+f6']) strings.add(s);
    const rubbish = ['', ' ', '  ', '\t', '\n', '+', '++', '+++', '++++', 'Mod+', 'Mod++', 'Mod+Shift++', 'Mod+Shift+', 'Shift++', 'Alt++', '+Mod', '+a', 'a+', 'Mod+ +', 'Mod + Z', 'Mod+ Z', 'Mod +Z', ' Mod+Z ', '\tmod+z\n', 'Hyper+A', 'Mod+Hyper+A', 'a+b', 'Mod+a+b', 'Ctrl+Alt+Del', 'Mod+Mod', 'Shift', 'Mod', 'Alt', 'Control', 'Mod+Control', 'mod+z+', 'MOD+Z', 'mOd+z', 'Mod+Plus', 'Shift+plus', 'Mod+comma', 'Shift+comma', 'Shift+Comma', 'Mod+Space', 'Space+Space', 'Shift+Space', 'Alt+ ', 'Mod+ ', ' ', ' a', 'a ', 'Mod+Shift+ArrowUp', 'mod+shift+arrowup', 'Mod+Shift+UP', 'Mod+Esc', 'Esc', 'ESCAPE', 'Mod+Return', 'Shift+Tab', 'shift+tab', 'Mod+Delete', 'Mod+Del', 'Mod+Backspace', 'Mod+PageUp', 'Mod+pagedown', 'Mod+Home', 'Mod+End', 'Shift+<', 'Shift+>', 'Shift+?', 'Shift+/', 'Shift+,', 'Shift+.', 'Shift+;', 'Shift+:', "Shift+'", 'Shift+"', 'Shift+[', 'Shift+{', 'Shift+]', 'Shift+}', 'Shift+\\', 'Shift+|', 'Shift+-', 'Shift+_', 'Shift+=', 'Shift++', 'Shift+`', 'Shift+~', 'Shift+1', 'Shift+!', 'Shift+A', 'Alt+Shift+,', 'Mod+Shift+.', 'Mod+<', 'Mod+?', 'Mod+_', 'Mod++', 'Mod+=', 'Alt+~', 'Alt+|', 'Alt+"', 'Mod+Alt+{'];
    for (const s of rubbish) strings.add(s);
    // Unicode and the odd whitespace: JavaScript's trim and lower-casing are the reference.
    for (const s of ['é', 'É', 'Mod+É', 'Shift+é', 'ß', 'ẞ', 'İ', 'Mod+İ', 'ı', 'Σ', 'ς', 'Ω', 'Å', 'ǅ', 'ŉ', 'ﬃ', 'Ａ', '😀', 'Mod+😀', 'Shift+😀', '日', 'Mod+日', 'ÀÉ', 'ΑΣ', 'Mod+ΑΣ', ' a', 'a ', '\u0085a', 'a\u0085', '﻿a', 'a﻿', ' Mod+z', 'Mod+\u0085', 'Mod+ ', ' a', '᠎a', '​a', '　a', 'Mod+Shift+　', 'Mod +z']) strings.add(s);
    const strList = [...strings];
    const parseOut = strList.map((s) => {
      const c = keys.parseCombo(s);
      return {
        s,
        parse: c ? [c.mod, c.alt, c.shift, c.key] : null,
        norm: keys.normaliseCombo(s),
        parts: [keys.comboParts(s, false), keys.comboParts(s, true)],
        label: [keys.comboLabel(s, false), keys.comboLabel(s, true)],
      };
    });
    // comboToString straight from combo objects too, including a key the parser would never make.
    const comboCases = [];
    for (const m of [false, true]) for (const a of [false, true]) for (const sh of [false, true]) for (const k of [' ', 'a', 'Z', 'Enter', '+', '<', '', 'F5', 'ArrowUp']) comboCases.push({ combo: [m, a, sh, k], str: keys.comboToString({ mod: m, alt: a, shift: sh, key: k }) });
    write('parse.json.gz', { cases: parseOut, comboCases });

    // ------------------------------------------------------------ events
    const evKeys = ['a', 'A', 'z', 'Z', 'b', '1', '0', '!', '@', ' ', 'Enter', 'Escape', 'Tab', 'Backspace', 'Delete', 'ArrowUp', 'ArrowLeft', 'PageUp', 'Home', 'F5', 'f5', 'F12', '<', '>', '?', '/', ',', '.', ';', ':', "'", '"', '[', ']', '{', '}', '\\', '|', '-', '_', '=', '+', '`', '~', 'Control', 'Shift', 'Alt', 'Meta', 'AltGraph', 'Dead', 'Unidentified', 'Process', 'Clear', 'é', 'Ω', 'Å', '≈', 'ß', 'İ', 'Mod', 'Space', 'Esc'];
    const evCodes = ['', 'KeyA', 'KeyZ', 'KeyB', 'Digit1', 'Digit0', 'Digit9', 'Comma', 'Period', 'Slash', 'Semicolon', 'Quote', 'BracketLeft', 'BracketRight', 'Backslash', 'Minus', 'Equal', 'Backquote', 'Space', 'ArrowUp', 'F5', 'Numpad1', 'Enter', 'Key', 'Keya', 'KeyAB', 'Digit', 'Digit12', 'IntlBackslash'];
    const events: [string, string, number][] = [];
    for (const k of evKeys) for (const c of evCodes) for (let f = 0; f < 16; f++) events.push([k, c, f]);
    const asEvent = ([key, code, f]: [string, string, number]) => ({ key, code, ctrlKey: !!(f & 1), metaKey: !!(f & 2), altKey: !!(f & 4), shiftKey: !!(f & 8) });
    const pool = ['a', 'A', 'z', 'b', '1', '0', '9', ' ', 'Space', 'Mod+a', 'Mod+z', 'Mod+Z', 'Mod+Shift+z', 'Mod+Shift+Z', 'Alt+z', 'Alt+a', 'Alt+Shift+z', 'Alt+1', 'Alt+0', 'Shift+1', 'Shift+a', 'Shift+A', 'Mod+Alt+a', 'Mod+Alt+Shift+a', 'Enter', 'Mod+Enter', 'Escape', 'Esc', 'Tab', 'Shift+Tab', 'Backspace', 'Delete', 'ArrowUp', 'Shift+ArrowUp', 'Mod+ArrowUp', 'Alt+ArrowLeft', 'PageUp', 'Home', 'F5', 'Shift+F5', 'Mod+F5', 'F12', '<', '>', '?', 'Shift+/', 'Shift+,', 'Shift+.', 'Mod+?', 'Mod+<', 'Alt+,', ',', '.', '/', ';', ':', "'", '"', '[', ']', '{', '}', '\\', '|', '-', '_', '=', '+', 'Mod++', 'Mod+=', '`', '~', 'Mod+[', 'Mod+Shift+[', 'é', 'Ω', 'ß', '', 'Mod+', 'bogus', 'Hyper+a'];
    const evOut = (mac: boolean) => events.map((e) => {
      const ev = asEvent(e);
      const c = keys.comboFromEvent(ev, mac);
      const matched: number[] = [];
      pool.forEach((p, i) => { if (keys.matchEvent(ev, p, mac)) matched.push(i); });
      // The event's own combo string must match itself, unless it is a combo the parser reads another way.
      return [c ? [c.mod, c.alt, c.shift, c.key] : null, matched];
    });
    write('events.json.gz', { events, pool, pc: evOut(false), mac: evOut(true) });

    // ------------------------------------------------------------ text
    const texts: string[] = [];
    const bits = ['Press **Ctrl+S** to save (**Cmd+S** on a Mac).', 'Hold Ctrl and drag.', 'hold Alt', 'Holding **Ctrl** and clicking', 'press Ctrl', 'Press **Alt**', 'pressing  Ctrl', 'Hold\nCtrl', 'Alt+drag to copy', 'Ctrl+click adds, Shift+Ctrl+click removes', 'Shift+wheel scrolls sideways', 'Ctrl+Alt+Shift+wheel', 'Ctrl+scrolling', 'Alt+dragging it', 'Ctrl+Shift+T', 'Ctrl+Alt+Del', 'Ctrl+Z, Ctrl+Y', 'Ctrl+Shift+Z or Ctrl+Y', 'Alt+ArrowLeft', 'Alt+Enter', 'Ctrl+Esc', 'Ctrl+Escape', 'Ctrl+Space', 'Ctrl+Tab', 'Ctrl+Delete', 'Ctrl+Backspace', 'Ctrl+Home and Ctrl+End', 'Ctrl+F5', 'Ctrl+F12 and Alt+F4', 'Ctrl+F123', 'Ctrl++', 'Ctrl+=', 'Ctrl+-', 'Ctrl+,', 'Ctrl+.', 'Ctrl+[ and Ctrl+]', 'Ctrl+/', 'Ctrl+;', "Ctrl+'", 'Ctrl+`', 'Ctrl+<', 'Ctrl+>', 'Ctrl+Shift+,', 'Alt+Shift+.', 'Shift+Ctrl+Alt+K', 'Alt+Ctrl+k', 'Ctrl+Shift+Alt+9', 'Ctrl+Sx', 'Ctrl+Spaces', 'Ctrl+Entering', 'ACtrl+S', 'Ctrl+S1', 'Ctrl+S.', 'Ctrl+S+', '(Ctrl+S)', '**Ctrl+S**', '`Ctrl+Shift+S`', 'Shift+S', 'Shift+click', 'Cmd+S', '(Cmd+S)', '(**Cmd+S**)', ' (**Cmd+O**)', 'Open it (Cmd+O) now', 'Save (**Cmd+S** on a Mac) or', 'x  (Cmd+S on a Mac)y', 'x\n (Cmd+Shift+S)y', '(Cmd+', '(Cmd+S', 'Cmd+S) alone', '(**Cmd+S** on a Mac', '(Cmd+*)', 'Ctrl', 'Alt', 'Ctrl Alt Cmd', 'hold Cmd', 'Alt and Ctrl', 'Alt+', 'Ctrl+', 'Ctrl+Alt+', '', 'plain text', 'Ctrl+é', 'éCtrl+S', 'Ctrl+S é', 'Ctrl+Ω', '_Ctrl+S', 'Ctrl+S_', 'Ctrl+1 to Ctrl+9', 'Ctrl+Alt+Shift+Z.', 'Ctrl+Alt+Alt+Z', 'Ctrl+Ctrl+Z', 'Shift+Alt+Z', 'Alt+Shift+Z', 'Alt+Shift+click', 'Shift+Alt+drag', 'Ctrl+Click', 'Ctrl+drag, Alt+drag, Shift+drag', 'Ctrl+drags', 'Ctrl+draggingly', 'Ctrl+wheels', 'Ctrl+scroll', 'Ctrl+scrolls', 'Hold Ctrl+Alt', 'hold **Ctrl**+click', 'press **Ctrl**+**S**', 'Press Ctrl+S', 'Alt+Ctrl+Tab'];
    texts.push(...bits);
    for (const k of everyCommandKey) {
      const pc = keys.comboLabel(k, false);
      texts.push(`Press **${pc}** now`, pc, `(${pc})`, `${pc}.`);
    }
    for (const t of reg.allHelp()) {
      texts.push(t.title, t.summary, reg.helpBody(t));
    }
    for (const c of cmds) texts.push(c.label, c.description ?? '');
    const uniqueTexts = [...new Set(texts)];
    const textOut = uniqueTexts.map((t) => {
      const m = keys.platformKeysText(t, true);
      // Anywhere but a Mac the text is left alone; the Rust side asserts that too.
      expect(keys.platformKeysText(t, false)).toBe(t);
      return m === t ? [t] : [t, m];
    });
    write('text.json.gz', { cases: textOut });

    // ------------------------------------------------------------ the real commands
    const withKeys = cmds.filter((c) => c.keys?.length);
    const ids = cmds.map((c) => c.id);
    /** A few personal change sets, built from the real commands so they touch things that exist. */
    const personals: Record<string, string[]>[] = [{}];
    personals.push({ [withKeys[0].id]: [], [withKeys[1].id]: ['Mod+Q', 'q', 'Mod+q'], [withKeys[2].id]: ['Space', 'Space'], 'not.a.command': ['a'] });
    personals.push({ [withKeys[3].id]: [withKeys[4].keys![0]], [withKeys[5].id]: [withKeys[6].keys![0], 'ctrl+' + withKeys[7].keys![0]], [ids[10]]: ['F9'], [ids[11]]: ['Mod+Shift+F9', 'Alt+,'] });
    for (let n = 0; n < 4; n++) {
      const p: Record<string, string[]> = {};
      for (let i = 0; i < 12; i++) {
        const c = pick(cmds);
        const list: string[] = [];
        for (let j = Math.floor(R() * 3); j > 0; j--) list.push(R() < 0.7 ? pick(everyCommandKey) : pick(rubbish));
        p[c.id] = list;
      }
      personals.push(p);
    }
    // Every set's own entries as personal changes put back on top: must change nothing.
    const sample = [...new Set([...withKeys.slice(0, 40).map((c) => c.id), ...withKeys.slice(-40).map((c) => c.id), ...ids.filter((_, i) => i % 23 === 0)])];
    const shortcutSample = [...new Set([...everyCommandKey.filter((_, i) => i % 7 === 0), 'Mod+z', 'b', 'Space', '', 'bogus+', 'Mod+Shift+Z', 'F5', 'Tab', 'Escape', '=', '-'])];

    const perSet: unknown[] = [];
    for (const setId of setIds) {
      prefs.setPrefs({ keymapSet: setId, keymap: {} });
      const base = keys.setBaseKeys(setId, cmds);
      const entry: Record<string, unknown> = { set: setId, setBaseKeys: sortedObject(base) };
      entry.baseKeys = Object.fromEntries(cmds.map((c) => [c.id, keys.baseKeys(c)]));
      entry.labels = Object.fromEntries(cmds.map((c) => [c.id, [keys.shortcutLabel(c, false), keys.shortcutLabel(c, true)]]));
      const cases = personals.map((personal) => {
        prefs.setPrefs({ keymapSet: setId, keymap: personal });
        const layered = keys.layeredOverrides(setId, cmds, personal);
        const active = keys.activeOverrides();
        expect(active).toEqual(layered);
        const km = keys.buildKeymap(cmds, layered);
        const conflicts = keys.allConflicts(cmds, layered);
        return {
          personal,
          layered: sortedObject(layered),
          effective: Object.fromEntries(cmds.map((c) => [c.id, keys.effectiveKeys(c, layered)])),
          keymap: mapObject(km, (c) => c.id),
          // The order the shortcuts first appear in.
          keymapOrder: [...km.keys()],
          conflicts: mapObject(conflicts, (c) => c.id),
          conflictsFor: sample.flatMap((id) => shortcutSample.map((s) => [id, s, keys.conflictsFor(s, id, cmds, layered).map((c) => c.id)])).filter((r) => (r[2] as string[]).length || Math.abs(hash(r[0] + '|' + r[1])) % 11 === 0),
          labels: Object.fromEntries(cmds.map((c) => [c.id, keys.shortcutLabel(c, false)])),
          labelsMac: Object.fromEntries(cmds.map((c) => [c.id, keys.shortcutLabel(c, true)])),
        };
      });
      entry.cases = cases;
      perSet.push(entry);
    }
    prefs.setPrefs({ keymapSet: 'frameling', keymap: {} });
    const sameCtx: [string[] | null, string[] | null, boolean][] = [];
    const layerKinds = [null, [], ['vector'], ['pixel'], ['vector', 'pixel'], ['tile']];
    for (const a of layerKinds) for (const b of layerKinds) sameCtx.push([a, b, keys.sameContext({ layers: (a ?? undefined) as never }, { layers: (b ?? undefined) as never })]);
    write('commands.json.gz', { commands: cmds.map(cmdView), sets: perSet, sameContext: sameCtx, shortcutSample, sample });

    // ------------------------------------------------------------ changing the keymap
    type Op = { op: 'add'; id: string; shortcut: string; take: boolean } | { op: 'remove'; id: string; shortcut: string } | { op: 'set'; id: string; keys: string[] } | { op: 'reset'; id: string | null };
    const byId = new Map(cmds.map((c) => [c.id, c]));
    const sequences: unknown[] = [];
    let seed = 1;
    for (const setId of setIds) for (const take of [false, true]) for (let rep = 0; rep < 3; rep++) {
      const Rs = rng(seed++ * 7919);
      const p = <T,>(xs: T[]): T => xs[Math.floor(Rs() * xs.length)];
      prefs.setPrefs({ keymapSet: setId, keymap: {} });
      const steps: unknown[] = [];
      for (let i = 0; i < 90; i++) {
        const c = Rs() < 0.8 ? p(withKeys) : p(cmds);
        const eff = keys.effectiveKeys(c);
        const spell = (k: string) => (Rs() < 0.2 ? k.toLowerCase() : Rs() < 0.1 ? k.replace('Mod', 'ctrl') : k);
        const r = Rs();
        let op: Op;
        if (r < 0.5) op = { op: 'add', id: c.id, shortcut: Rs() < 0.8 ? spell(p(everyCommandKey)) : p(rubbish), take };
        else if (r < 0.7) op = { op: 'remove', id: c.id, shortcut: eff.length && Rs() < 0.8 ? p(eff) : spell(p(everyCommandKey)) };
        else if (r < 0.92) op = { op: 'set', id: c.id, keys: Array.from({ length: Math.floor(Rs() * 4) }, () => spell(p(everyCommandKey))).concat(Rs() < 0.3 ? c.keys ?? [] : []) };
        else op = { op: 'reset', id: Rs() < 0.85 ? c.id : null };
        const cmd = byId.get(op.op === 'reset' ? op.id ?? '' : op.id)!;
        if (op.op === 'add') keys.addBinding(cmd, op.shortcut, cmds, op.take);
        else if (op.op === 'remove') keys.removeBinding(cmd, op.shortcut);
        else if (op.op === 'set') keys.setBindings(cmd, op.keys);
        else keys.resetBindings(op.id ?? undefined);
        const now = prefs.getPrefs().keymap;
        steps.push({ ...op, keymap: sortedObject(now), conflictKeys: [...keys.allConflicts(cmds).keys()].sort() });
      }
      sequences.push({ set: setId, take, steps });
    }
    prefs.setPrefs({ keymapSet: 'frameling', keymap: {} });
    write('sequences.json.gz', { sequences });
  }, 600_000);
});

function hash(s: string): number {
  let h = 0;
  for (let i = 0; i < s.length; i++) h = (Math.imul(h, 31) + s.charCodeAt(i)) | 0;
  return h;
}
