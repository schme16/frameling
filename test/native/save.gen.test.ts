// @vitest-environment jsdom
/**
 * Reference runs for the native (Rust) file side: native/crates/fl-app/src/app/files/. What goes in the goldens is what
 * today's TypeScript does with plain inputs:
 *
 * - `paths.json`: the file-name helpers (`src/io/desktop.ts`, `src/main/paths.ts`) and the save dialog's name rules
 *   (`src/main/ipc.ts`), plus the window title (`src/io/autosave.ts`, `documentTitle`).
 * - `recent.json`: scripts run through the real recent list (`src/main/store.ts`, with Electron's `app` stood in for by a
 *   temporary folder): what the list holds after every step, and the `files.json` text.
 * - `recovery.json`: scripts run through the real autosave and kept copies (`src/main/store.ts`): what every call gave
 *   back and what the folder held after it, with the clock held still.
 * - `words.json`: the "Save changes?" question (`src/shared/saveQuestion.ts`), the recovery card's time words
 *   (`whenSaved`), file sizes in words and the names taken off a copy you send (`src/io/sendCopyPlan.ts`, `sendCopyNames.ts`).
 * - `new-docs.json`: the New drawing screen's documents (`src/ui/presets.ts`, `src/pixel/way.ts`), with steady ids.
 * - `templates.json.gz`: the example drawings the New drawing screen offers (`src/templates`), made with steady ids.
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/save):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/save.gen.test.ts
 */
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, utimesSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, it, vi } from 'vitest';

const OUT = join(__dirname, '../../native/goldens/save');
const run = process.env.NATIVE_GOLDENS === '1';

const userData = mkdtempSync(join(tmpdir(), 'frameling-save-gen-'));
vi.mock('electron', () => ({
  app: {
    getPath: (what: string) => (what === 'documents' ? join(userData, 'Documents') : userData),
    addRecentDocument: () => {},
    clearRecentDocuments: () => {},
  },
}));

/** A document as plain JSON: pixels as `{"$bytes": base64}`, tile cells as plain lists. Anything else made of bytes is a surprise. */
function plainDoc<T>(doc: T): T {
  return JSON.parse(
    JSON.stringify(doc, (_k, v) => {
      if (v instanceof Uint8ClampedArray) return { $bytes: Buffer.from(v).toString('base64') };
      if (v instanceof Uint32Array) return Array.from(v);
      if (ArrayBuffer.isView(v)) throw new Error('A typed array the file goldens do not know: ' + v.constructor.name);
      return v;
    }),
  );
}

function write(name: string, data: unknown, gz = false): void {
  const text = JSON.stringify(data);
  if (gz) writeFileSync(join(OUT, `${name}.json.gz`), gzipSync(Buffer.from(text), { level: 9 }));
  else writeFileSync(join(OUT, `${name}.json`), text + '\n');
}

/** Ids that come in a steady order, so a made document is the same every run. */
function steadyIds() {
  let n = 0;
  return (prefix: string) => `${prefix}${(++n).toString(36).padStart(4, '0')}`;
}

describe('save goldens', () => {
  it.skipIf(!run)('paths, titles and the save dialog name rules', async () => {
    mkdirSync(OUT, { recursive: true });
    const { baseName, stripExt, dirName } = await import('../../src/io/desktop');
    const { safeFileName, pathKey } = await import('../../src/main/paths');
    const names = [
      'walk.frameling', 'My Drawing', 'a.b.c', '/home/me/art/cat.frameling', 'C:\\Art\\Walk.frameling', 'C:\\', '/', '', '.hidden', 'noext.', 'dir/', 'a/b/../c.png',
      'con', 'CON.txt', 'lpt1.png', 'com¹', 'walk.', 'walk ', '..', '.', 'bad<name>:x|y?z*"q"', 'tab\tname', '  spaced  ', 'a\\b\\c.frameling', 'x/y/z', 'Frame 1 of 3.frameling', 'ünïcode.frameling', '/a//b///c.frameling', 'trailing/slash/',
    ];
    const posixKeys = ['/home/me/art/cat.frameling', '/home/me/art/../art/cat.frameling', '/home/me/./art/Cat.frameling', '/a//b/c', '/a/b/', '/'];
    const dialog = ['Untitled', 'My cat', 'cat.frameling', 'CAT.FRAMELING', 'a/b/c', 'con', 'what?', ''];
    const target = ['/x/y/walk.frameling', '/x/y/walk', '/x/y/walk.FRAMELING', '/x/y/walk.png', '/x/y/walk.frameling.png'];
    // The window title, from the real store and the real documentTitle.
    const { store } = await import('../../src/core/store');
    const { documentTitle } = await import('../../src/io/document');
    const { newDoc } = await import('../../src/core/doc');
    const title = (docName: string, filePath: string | null, dirty: boolean) => {
      const doc = newDoc({ name: docName });
      store().load(doc, filePath);
      store().setUi({ dirty });
      const name = documentTitle();
      return { docName, filePath, dirty, name, title: `${dirty ? '● ' : ''}${name} - Frameling` };
    };
    write('paths', {
      names: names.map((n) => ({ in: n, baseName: baseName(n), stripExt: stripExt(n), dirName: dirName(n), safeFileName: safeFileName(n) })),
      keys: posixKeys.map((p) => ({ in: p, key: pathKey(p, 'linux') })),
      dialog: dialog.map((n) => ({ in: n, defaultName: safeFileName(n).replace(/\.frameling$/i, '') + '.frameling' })),
      target: target.map((p) => ({ in: p, out: /\.frameling$/i.test(p) ? p : p + '.frameling' })),
      titles: [
        title('Untitled', null, false),
        title('Untitled', null, true),
        title('My cat', null, true),
        title('', null, false),
        title('Named', '/home/me/art/walk.frameling', false),
        title('Named', '/home/me/art/walk.frameling', true),
        title('Named', 'C:\\Art\\Walk Cycle.frameling', true),
        title('Named', '/home/me/art/a.b.c.frameling', false),
      ],
    });
  });

  it.skipIf(!run)('the recent list', async () => {
    const s = await import('../../src/main/store');
    const files = join(userData, 'recent-files');
    mkdirSync(files, { recursive: true });
    const real = (n: string) => {
      const p = join(files, n);
      writeFileSync(p, 'x');
      return p;
    };
    const dataFile = join(userData, 'files.json');
    const clock = { t: 1_700_000_000_000 };
    vi.useFakeTimers();
    const state = () => ({ list: s.listRecent(), file: JSON.parse(readFileSync(dataFile, 'utf8')) });
    type Step = { do: 'add'; path: string } | { do: 'remove'; path: string } | { do: 'clear' } | { do: 'forget'; path: string } | { do: 'dir'; path: string } | { do: 'isRecent'; path: string };
    const script: Step[] = [];
    const paths: string[] = [];
    for (let i = 0; i < 14; i++) paths.push(real(`drawing ${i}.frameling`));
    for (const p of paths.slice(0, 5)) script.push({ do: 'add', path: p });
    script.push({ do: 'add', path: paths[2] }); // moves to the top, no repeat
    script.push({ do: 'add', path: paths[0] });
    script.push({ do: 'isRecent', path: paths[0] }, { do: 'isRecent', path: paths[9] });
    for (const p of paths.slice(5)) script.push({ do: 'add', path: p }); // past 12: the oldest fall off
    script.push({ do: 'isRecent', path: paths[0] }, { do: 'isRecent', path: paths[1] });
    script.push({ do: 'remove', path: paths[13] }, { do: 'remove', path: paths[13] }, { do: 'remove', path: join(files, 'never was.frameling') });
    script.push({ do: 'forget', path: paths[12] }); // the file goes, the entry stays, marked missing
    script.push({ do: 'add', path: join(files, 'gone.frameling') }); // a path that does not exist is still added
    script.push({ do: 'dir', path: join(files, 'x', 'y.frameling') });
    script.push({ do: 'add', path: join(files, '..', 'recent-files', 'drawing 4.frameling') }); // another spelling of the same file
    script.push({ do: 'clear' });
    script.push({ do: 'add', path: paths[1] });
    const results: unknown[] = [];
    for (const step of script) {
      clock.t += 61_000;
      vi.setSystemTime(clock.t);
      let note: unknown = null;
      if (step.do === 'add') s.addRecent(step.path);
      else if (step.do === 'remove') s.removeRecent(step.path);
      else if (step.do === 'clear') s.clearRecent();
      else if (step.do === 'forget') rmSync(step.path);
      else if (step.do === 'dir') {
        s.rememberDir(step.path);
        note = s.lastDir();
      } else note = s.isRecent(step.path);
      results.push({ step: { ...step, path: 'path' in step ? step.path.replace(files, '$FILES') : undefined }, note: typeof note === 'string' ? note.replace(files, '$FILES').replace(userData, '$DATA') : note, ...JSON.parse(JSON.stringify(state()).split(files).join('$FILES')) });
    }
    vi.useRealTimers();
    write('recent', { files: paths.map((p) => p.replace(files, '$FILES')), script: results });
  });

  it.skipIf(!run)('the autosave and the kept copies', async () => {
    const s = await import('../../src/main/store');
    const dir = join(userData, 'autosave');
    rmSync(dir, { recursive: true, force: true });
    vi.useFakeTimers();
    const DAY = 24 * 3600 * 1000;
    const t0 = 1_700_000_000_000;
    const snapshot = () => {
      const out: Record<string, unknown> = {};
      const walk = (d: string, prefix: string) => {
        let names: string[] = [];
        try {
          names = readdirSync(d).sort();
        } catch {
          return;
        }
        for (const n of names) {
          const p = join(d, n);
          if (statSync(p).isDirectory()) walk(p, `${prefix}${n}/`);
          else out[`${prefix}${n}`] = n.endsWith('.json') ? JSON.parse(readFileSync(p, 'utf8')) : readFileSync(p).toString('latin1');
        }
      };
      walk(dir, '');
      return out;
    };
    const bytes = (text: string) => new Uint8Array(Buffer.from(text, 'latin1'));
    const meta = (name: string, docId: string, filePath: string | null = null) => ({ name, filePath, docId });
    type Step =
      | { do: 'write'; at: number; bytes: string; meta: ReturnType<typeof meta> }
      | { do: 'read'; at: number }
      | { do: 'clear'; at: number }
      | { do: 'keep'; at: number; thumb?: string }
      | { do: 'list'; at: number }
      | { do: 'readKept'; at: number; id: string }
      | { do: 'removeKept'; at: number; id: string }
      | { do: 'prune'; at: number };
    const thumb = 'data:image/png;base64,iVBORw0KGgo=';
    const script: Step[] = [
      { do: 'read', at: t0 },
      { do: 'keep', at: t0 + 1000 },
      { do: 'list', at: t0 + 2000 },
      { do: 'write', at: t0 + 3000, bytes: 'first copy', meta: meta('Cat walk', 'd_abc123') },
      { do: 'read', at: t0 + 4000 },
      { do: 'keep', at: t0 + 5000, thumb },
      { do: 'list', at: t0 + 6000 },
      { do: 'keep', at: t0 + 7000 }, // the same copy again: the clock stays, the thumbnail stays
      { do: 'write', at: t0 + 8000, bytes: 'second copy', meta: meta('Cat walk', 'd_abc123', '/home/me/cat.frameling') },
      { do: 'keep', at: t0 + 9000 }, // one kept copy a drawing: the newest wins
      { do: 'list', at: t0 + 10_000 },
      { do: 'write', at: t0 + 11_000, bytes: 'other drawing', meta: meta('Bird', 'd/odd id!') },
      { do: 'keep', at: t0 + 12_000, thumb: 'not an image' },
      { do: 'write', at: t0 + 13_000, bytes: 'a third', meta: meta('Fish', 'x'.repeat(100)) },
      { do: 'keep', at: t0 + 14_000 },
      { do: 'list', at: t0 + 15_000 },
      { do: 'readKept', at: t0 + 16_000, id: 'd_abc123' },
      { do: 'readKept', at: t0 + 16_500, id: 'd/odd id!' },
      { do: 'readKept', at: t0 + 17_000, id: 'nothing' },
      { do: 'clear', at: t0 + 18_000 },
      { do: 'read', at: t0 + 19_000 },
      { do: 'list', at: t0 + 3 * DAY },
      { do: 'list', at: t0 + 6 * DAY },
      { do: 'write', at: t0 + 6 * DAY + 1000, bytes: 'a late one', meta: meta('Late', 'd_late') },
      { do: 'keep', at: t0 + 6 * DAY + 2000 },
      { do: 'list', at: t0 + 7 * DAY + 13_001 }, // the first three are a week old
      { do: 'list', at: t0 + 7 * DAY + 20_000 },
      { do: 'removeKept', at: t0 + 7 * DAY + 21_000, id: 'd_late' },
      { do: 'removeKept', at: t0 + 7 * DAY + 22_000, id: 'd_late' },
      { do: 'prune', at: t0 + 30 * DAY },
    ];
    const results: unknown[] = [];
    for (const step of script) {
      vi.setSystemTime(step.at);
      let got: unknown = null;
      if (step.do === 'write') s.writeAutosave(bytes(step.bytes), step.meta);
      else if (step.do === 'read') {
        const r = s.readAutosave();
        got = r && { bytes: Buffer.from(r.bytes).toString('latin1'), meta: r.meta, savedAt: r.savedAt, fileModifiedAt: r.fileModifiedAt };
      } else if (step.do === 'clear') s.clearAutosave();
      else if (step.do === 'keep') got = s.keepAutosave(step.thumb, step.at);
      else if (step.do === 'list') got = s.listKept();
      else if (step.do === 'readKept') {
        const r = s.readKept(step.id);
        got = r && { bytes: Buffer.from(r.bytes).toString('latin1'), meta: r.meta };
      } else if (step.do === 'removeKept') s.removeKept(step.id);
      else s.pruneKept(step.at);
      results.push({ step, got, folder: snapshot() });
    }
    vi.useRealTimers();
    write('recovery', { keepDays: s.KEEP_DAYS, script: results });
    void utimesSync;
  });

  it.skipIf(!run)('the words', async () => {
    const { saveChangesQuestion, choiceAt, asSaveChoice, SAVE_ANSWERS } = await import('../../src/shared/saveQuestion');
    const { whenSaved } = await import('../../src/io/recovery');
    const { sizeWords, extraBytes, packCopy } = await import('../../src/io/sendCopyPlan');
    const { withNamesOff, hasNames } = await import('../../src/io/sendCopyNames');
    const { handoverFits } = await import('../../src/shared/handover');
    void packCopy;
    const questions = [
      ['Cat walk', false], ['Cat walk', true], ['', true], ['x'.repeat(200), false], ['Quote "me"', true],
    ].map(([name, never]) => ({ name, never, q: saveChangesQuestion(name as string, never as boolean) }));
    // The recovery card's words, in a clock the same everywhere: TZ is UTC and the language is English (US).
    const now = Date.UTC(2026, 10, 13, 15, 30);
    const times = [
      Date.UTC(2026, 10, 13, 22, 50) - 7 * 3600_000, Date.UTC(2026, 10, 13, 9, 5), Date.UTC(2026, 10, 12, 9, 5), Date.UTC(2026, 10, 12, 23, 59), Date.UTC(2026, 10, 3, 22, 50), Date.UTC(2026, 0, 1, 0, 0), Date.UTC(2026, 10, 13, 0, 0), Date.UTC(2026, 10, 13, 12, 0), Date.UTC(2026, 10, 13, 13, 7),
    ];
    const sizes = [0, 1, 500, 1023, 1024, 1536, 850 * 1024, 1024 * 1024 - 1, 1024 * 1024, 3.4 * 1024 * 1024, 9.96 * 1024 * 1024, 10 * 1024 * 1024, 123 * 1024 * 1024];
    const noted: any = {
      format: 'frameling', version: 3, id: 'd1', name: 'N', width: 10, height: 10, fps: 12, length: 1, background: '#fff', layers: [], drawings: {}, clips: [], markers: [], swatches: [],
      notes: [{ id: 'n1', x: 1, y: 2, text: 'hi', by: 'Sam', at: 123, replies: [{ id: 'r1', text: 'yo', by: 'Al', at: 5 }, { id: 'r2', text: 'plain' }] }, { id: 'n2', x: 0, y: 0, text: 'bare' }],
      marks: [{ id: 'm1', by: 'Bo', at: 9 }, { id: 'm2' }],
    };
    const plain: any = { ...noted, notes: undefined, marks: undefined };
    const onlyMarks: any = { ...plain, marks: [{ id: 'm1', by: 'Bo' }] };
    const onlyUnstamped: any = { ...plain, notes: [{ id: 'n', x: 0, y: 0, text: 't' }], marks: [{ id: 'm' }] };
    write('words', {
      questions,
      choiceAt: [0, 1, 2, 3, -1, 1.5].map((i) => ({ i, out: choiceAt(i) })),
      asSaveChoice: ['save', 'discard', 'cancel', 'Save', '', null, 3].map((v) => ({ in: v, out: asSaveChoice(v) })),
      answers: SAVE_ANSWERS,
      whenSaved: { now, cases: times.map((t) => ({ at: t, text: whenSaved(t, now) })) },
      sizes: sizes.map((b) => ({ bytes: b, words: sizeWords(b) })),
      extra: [[100, 150], [150, 100], [100, 100], [0, 5]].map(([plain, full]) => ({ plain, full, extra: extraBytes({ plain, full }) })),
      names: [noted, plain, onlyMarks, onlyUnstamped].map((d) => ({ doc: d, has: hasNames(d), off: withNamesOff(d) })),
      handover: [0, -1, 1, 400 * 1024 * 1024, 400 * 1024 * 1024 + 1, Number.NaN].map((b) => ({ bytes: Number.isNaN(b) ? 'NaN' : b, fits: handoverFits(b) })),
    });
  });

  it.skipIf(!run)('the new drawing documents', async () => {
    const { setUidSource } = await import('../../src/core/doc');
    const { PRESETS, DEFAULT_CUSTOM, cleanSpec, startingSpec, setPixelMode, rememberable, docFromPreset, docFromCustom, isBlankDoc, sizeLabel, startLength, clampInt } = await import('../../src/ui/presets');
    const { newSpriteDoc, pixelSizeFor, SIZE_CHOICES, WAYS } = await import('../../src/pixel/way');
    const fresh = <T>(f: () => T): T => {
      setUidSource(steadyIds());
      try {
        return f();
      } finally {
        setUidSource(null);
      }
    };
    const specs: any[] = [
      DEFAULT_CUSTOM,
      { ...DEFAULT_CUSTOM, name: '  Spaced out  ' },
      { ...DEFAULT_CUSTOM, name: '   ' },
      { ...DEFAULT_CUSTOM, animate: true, fps: 24 },
      { ...DEFAULT_CUSTOM, animate: true, fps: 0 },
      { ...DEFAULT_CUSTOM, animate: true, fps: 999 },
      { ...DEFAULT_CUSTOM, animate: false, fps: 30 },
      { ...DEFAULT_CUSTOM, width: 0, height: 99999 },
      { ...DEFAULT_CUSTOM, width: 100.6, height: 50.4 },
      { ...DEFAULT_CUSTOM, dpi: 300 },
      { ...DEFAULT_CUSTOM, dpi: 96 },
      { ...DEFAULT_CUSTOM, pixel: true, width: 32, height: 16, pixelSize: 4, animate: false },
      { ...DEFAULT_CUSTOM, pixel: true, width: 32, height: 16, pixelSize: 4, animate: true, fps: 8 },
      { ...DEFAULT_CUSTOM, pixel: true, width: 600, height: 0, pixelSize: 100 },
      { name: 'Old', width: 800, height: 600, fps: 12, pixel: false, pixelSize: 8 },
      { name: 'Old px', width: 64, height: 64, fps: 12, pixel: true, pixelSize: 8 },
    ];
    const rawSpecs: unknown[] = [null, undefined, 5, {}, { pixel: true }, { width: 'x', height: -3, fps: 500, pixelSize: 0, animate: 'yes' }, { width: 1000, height: 1000, pixel: true, away: { width: 5000, height: 7 } }, { dpi: 300 }, { dpi: 96 }, { dpi: 99999 }, { dpi: 0 }];
    const modes = [DEFAULT_CUSTOM, { ...DEFAULT_CUSTOM, width: 123, height: 45 }, { ...DEFAULT_CUSTOM, pixel: true, width: 20, height: 20, away: { width: 123, height: 45 } }].map((s: any) => ({
      in: s, toPixel: setPixelMode(s, true), toVector: setPixelMode(s, false), back: setPixelMode(setPixelMode(s, !s.pixel), s.pixel),
    }));
    write('new-docs', {
      presets: PRESETS,
      defaultCustom: DEFAULT_CUSTOM,
      presetDocs: PRESETS.map((p) => plainDoc(fresh(() => docFromPreset(p)))),
      customDocs: specs.map((s) => ({ spec: s, doc: plainDoc(fresh(() => docFromCustom(s))), startLength: startLength(s) })),
      cleanSpec: rawSpecs.map((r) => ({ in: r === undefined ? 'undefined' : r, out: cleanSpec(r), starting: startingSpec(r) })),
      pixelMode: modes,
      rememberable: specs.map((s) => ({ in: s, out: rememberable(s) })),
      clampInt: [[5.5, 1, 10, 3], [Number.NaN, 1, 10, 3], [Infinity, 1, 10, 3], [-4, 1, 10, 3], [99, 1, 10, 3], [2.5, 1, 10, 3], [3.5, 1, 10, 3]].map(([n, lo, hi, fb]) => ({ n: Number.isNaN(n) ? 'NaN' : n === Infinity ? 'Infinity' : n, lo, hi, fb, out: clampInt(n, lo, hi, fb) })),
      ways: WAYS,
      sizeChoices: SIZE_CHOICES,
      pixelSizeFor: [[1, 1], [16, 16], [24, 24], [32, 32], [48, 48], [64, 64], [512, 512], [600, 20], [3, 700], [0, 0]].map(([w, h]) => ({ w, h, ps: pixelSizeFor(w, h) })),
      sprites: (['picture', 'animation', 'boards', 'sheet'] as const).flatMap((way) => [[16, 16], [32, 32], [64, 48], [512, 512], [7, 300]].map(([width, height]) => ({ way, width, height, doc: plainDoc(fresh(() => newSpriteDoc({ way, width, height }))) }))),
      blank: PRESETS.map((p) => { const d = fresh(() => docFromPreset(p)); return { id: p.id, blank: isBlankDoc(d), label: sizeLabel(d) }; }),
    });
  });

  it.skipIf(!run)('the example drawings', async () => {
    const { setUidSource } = await import('../../src/core/doc');
    const { isBlankDoc, sizeLabel } = await import('../../src/ui/presets');
    const { TEMPLATES } = (await import('../../src/templates')) as { TEMPLATES: any[] };
    const out: unknown[] = [];
    for (const t of TEMPLATES) {
      setUidSource(steadyIds());
      let doc: any = null;
      try {
        doc = t.make();
      } catch {
        doc = null;
      } finally {
        setUidSource(null);
      }
      if (!doc) continue;
      out.push({ id: t.id, name: t.name, blurb: t.blurb, kind: t.kind, tags: t.tags ?? [], thumbnail: t.thumbnail?.() ?? 0, blank: isBlankDoc(doc), size: sizeLabel(doc), fps: doc.fps, aspect: doc.width / doc.height, doc: plainDoc(doc) });
    }
    write('templates', out, true);
  });
});
