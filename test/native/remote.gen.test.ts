/**
 * Reference runs for the native remote door (src/remotedoor/rules.ts, src/plugins/appRules.ts, src/main/remoteHandler.ts and the checks in
 * src/main/doorHandler.ts): what a request may say, what it may press, when the app is too busy, the summary of a drawing, and the
 * answer to a request, over many requests with a stand-in for the page. Only runs with NATIVE_GOLDENS=1 (it writes native/goldens/remote):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/remote.gen.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, it } from 'vitest';
import { cleanAppSet, isRunnable } from '../../src/plugins/appRules';
import { busyReason, cleanLabel, cleanRun, cleanScript, describeRun, summarize, type DocLike, type RunStep } from '../../src/remotedoor/rules';
import { handleRemoteRequest } from '../../src/main/remoteHandler';
import { createDriver, type ScriptResult } from '../../src/remotedoor/driver';
import { clearLog, remoteLog } from '../../src/remotedoor/log';

const OUT = join(__dirname, '../../native/goldens/remote');
const RUN = process.env.NATIVE_GOLDENS === '1';
const KEY = 'frd_abcdefghijklmnopqrstuvwxyz0123456789';

const tryClean = (f: () => unknown): unknown => {
  try {
    return { ok: f() };
  } catch (e) {
    return { err: e instanceof Error ? e.message : String(e) };
  }
};

describe.skipIf(!RUN)('remote door goldens', () => {
  it('writes them', async () => {
    const labels = ['', 'Make a row', '  spaced   out \n\t text ', 'a\u0000b​c‮d', 'x'.repeat(100), 'tab\tand line', 5, null, undefined, { a: 1 }, ['x'], 'é ünï cödé', '⁦hidden⁩'].map((raw) => ({ raw: raw === undefined ? '__undefined' : raw, out: cleanLabel(raw), short: cleanLabel(raw, 10) }));

    const ids = ['edit.duplicate', 'file.save', 'file', 'app.restart', 'plugins.manage', 'plugin.run', 'script.abc', 'scripts.open', 'audience.show', 'stream', 'streaming.on', 'streamSafe', 'twitch.connect', 'votes.open', 'guess.start', 'promptjar.open', 'dares.go', 'review.start', 'popout.open', 'beta.send', 'update.check', 'settings.open', 'help.open', 'perf.quickScrub', 'keys.set', 'features.list', 'view.streamSafe', 'view.streamSafeOn', 'remote.toggle', 'remote.log', 'quests.open', 'pixel.new', 'pixel.newSprite', 'pixel.fill', 'view.preferences', 'view.preferencesX', 'view.commandPalette', 'edit.undo', 'edit.redo', 'edit.undoAll', 'history.back', 'golive.start', 'capture.start', 'timelapse.on', 'view.fit', 'tween.make', 'symbols.make', '', 'a'.repeat(80), 'a'.repeat(81), '.hidden', 'a b', 'a/b', 'a:b', 'Edit.Duplicate', 'filesystem', 'fileX', 'apple', 'appx.run', 'pluginsX', 'scriptsX', 'streaming', 'streams'];
    const runnable = ids.map((id) => ({ id, out: isRunnable(id) }));

    const sets: unknown[] = [
      {}, { frame: 3 }, { frame: 3.5 }, { frame: 2.5 }, { frame: -1 }, { frame: '3' }, { frame: NaN }, { frame: 0 }, { layerId: 'l1' }, { layerId: '' }, { layerId: 4 }, { layerId: 'x'.repeat(81) },
      { selection: ['a', 'b', 'a'] }, { selection: [] }, { selection: 'a' }, { selection: ['a', ''] }, { selection: [1] }, { selection: ['x'.repeat(81)] },
      { color: '#ffcc00' }, { color: '#FFCC00' }, { color: '#ffcc00aa' }, { color: 'red' }, { color: '#fc0' }, { color: 5 },
      { fillColor: '#ffcc00' }, { fillColor: null }, { fillColor: 'nope' }, { fillColor: undefined }, { frame: 1, layerId: 'l', color: '#000000', fillColor: null, selection: ['q'], extra: true },
    ];
    const setCases = sets.map((raw) => ({ raw, out: tryClean(() => cleanAppSet(raw as Record<string, unknown>)) }));

    const steps = (n: number) => Array.from({ length: n }, () => ({ command: 'view.fit' }));
    const runs: unknown[] = [
      null, 'x', [], {}, { steps: [] }, { steps: 'a' }, { steps: [{ command: 'view.fit' }] }, { steps: [{ command: 'view.fit' }], label: ' Make   a row ' }, { steps: steps(200) }, { steps: steps(201) },
      { steps: [5] }, { steps: [null] }, { steps: [{}] }, { steps: [{ command: 'a', set: {} }] }, { steps: [{ command: '' }] }, { steps: [{ command: 5 }] }, { steps: [{ command: 'x'.repeat(81) }] },
      { steps: [{ command: 'file.save' }] }, { steps: [{ command: 'view.fit' }, { command: 'edit.undo' }] }, { steps: [{ command: 'bad id' }] },
      { steps: [{ set: { frame: 2 } }] }, { steps: [{ set: 5 }] }, { steps: [{ set: [] }] }, { steps: [{ set: { frame: -2 } }] }, { steps: [{ set: { color: 'x' } }] }, { steps: [{ set: {} }, { command: 'view.fit' }, { set: { selection: ['a'] } }] },
      { steps: [{ command: 'edit.duplicate' }, { set: { frame: 3 } }], label: 'Make a row' }, { steps: [{ command: 'remote.toggle' }] }, { steps: [{ command: 'file\u0000' }] },
    ];
    const runCases = runs.map((raw) => ({ raw, out: cleanRun(raw) }));

    const scripts: unknown[] = [null, 5, {}, { code: '' }, { code: '   ' }, { code: 5 }, { code: 'frameling.app.run("view.fit")' }, { code: 'x', name: ' My  script ' }, { code: 'x', name: '' }, { code: 'x', name: 'n'.repeat(60) }, { code: 'x'.repeat(100_000) }, { code: 'x'.repeat(100_001) }, { code: 'a\nb', name: 5 }];
    const scriptCases = scripts.map((raw) => ({ raw: typeof raw === 'object' && raw && 'code' in raw && typeof (raw as any).code === 'string' && (raw as any).code.length > 100 ? { ...(raw as any), code: { $repeat: ['x', (raw as any).code.length] } } : raw, out: (() => { const o = cleanScript(raw); return o.ok ? { ok: true, value: { code: o.value.code.length > 100 ? { $repeat: ['x', o.value.code.length] } : o.value.code, name: o.value.name } } : o; })() }));

    const busy: unknown[] = [];
    for (const pointerDown of [false, true]) for (const dialogOpen of [false, true]) for (const scriptRunning of [false, true]) for (const runInProgress of [false, true]) busy.push({ in: { pointerDown, dialogOpen, scriptRunning, runInProgress }, out: busyReason({ pointerDown, dialogOpen, scriptRunning, runInProgress }) });

    const doc: DocLike = {
      width: 1280, height: 720, fps: 12, length: 24,
      layers: [
        { id: 'l1', name: 'Back\u0000ground\n', kind: 'vector', visible: true, cels: [{ start: 0, length: 4, drawingId: 'd1' }, { start: 4, length: 4, drawingId: 'd2' }] },
        { id: 'l2', name: 'Pixels', kind: 'pixel', visible: false, cels: [{ start: 0, length: 24, drawingId: 'd3' }] },
        { id: 'l3', name: 'x'.repeat(120), kind: 'camera', visible: true, cels: [] },
        { id: 'l4', name: 'Missing', kind: 'vector', visible: true, cels: [{ start: 0, length: 1, drawingId: 'nope' }] },
      ],
      drawings: { d1: { kind: 'vector', shapes: [1, 2, 3] }, d2: { kind: 'vector', shapes: [] }, d3: { kind: 'pixel' } },
    };
    const summaries = [{ doc, out: summarize(doc) }, { doc: { ...doc, layers: [] }, out: summarize({ ...doc, layers: [] }) }];

    const labelOf = (id: string) => ({ 'edit.duplicate': 'Duplicate', 'view.fit': 'Fit to window', 'tween.make': 'Make in-betweens', 'select.all': 'Select all' } as Record<string, string>)[id];
    const names: RunStep[][] = [
      [{ command: 'edit.duplicate' }], [{ command: 'unknown.thing' }], [{ set: { frame: 1 } }], [{ command: 'edit.duplicate' }, { command: 'view.fit' }], [{ command: 'edit.duplicate' }, { command: 'view.fit' }, { command: 'tween.make' }],
      [{ command: 'edit.duplicate' }, { command: 'view.fit' }, { command: 'tween.make' }, { command: 'select.all' }], [{ command: 'edit.duplicate' }, { set: { frame: 3 } }], [{ set: { frame: 3 } }, { set: { color: '#000000' } }], [{ command: 'edit.duplicate' }, { set: { frame: 3 } }, { set: { frame: 4 } }],
      [{ command: 'view.fit' }, { command: 'unknown.thing' }],
    ];
    const describes = names.map((s) => ({ steps: s, out: describeRun(s, labelOf) }));

    // The door's own handling of a request, with a stand-in page that echoes what it was asked.
    const asked: unknown[] = [];
    const page = (mode: 'echo' | 'none' | 'bogus' | 'status') => async (op: any) => {
      asked.push(op);
      if (mode === 'none') return null;
      if (mode === 'bogus') return { status: 201, body: { ok: true } };
      if (mode === 'status') return { status: 409, body: { ok: false, reason: 'busy' } };
      return { status: 200, body: { ok: true, asked: op } };
    };
    const hdr = (extra: Record<string, string> = {}) => ({ host: '127.0.0.1:47231', authorization: `Bearer ${KEY}`, ...extra });
    const reqs: { method: string; url: string; headers: Record<string, string | string[]>; body: string; port: number; mode?: 'echo' | 'none' | 'bogus' | 'status' }[] = [
      { method: 'GET', url: '/v1', headers: hdr(), body: '', port: 47231 },
      { method: 'GET', url: '/v1/', headers: hdr(), body: '', port: 47231 },
      { method: 'GET', url: '/v1///', headers: hdr(), body: '', port: 47231 },
      { method: 'GET', url: '/v1?x=1', headers: hdr(), body: '', port: 47231 },
      { method: 'POST', url: '/v1', headers: hdr(), body: '', port: 47231 },
      { method: 'GET', url: '/v1/state', headers: hdr(), body: '', port: 47231 },
      { method: 'GET', url: '/v1/document', headers: hdr(), body: '', port: 47231 },
      { method: 'GET', url: '/v1/commands', headers: hdr(), body: '', port: 47231 },
      { method: 'POST', url: '/v1/commands', headers: hdr(), body: '', port: 47231 },
      { method: 'POST', url: '/v1/commands/edit.duplicate', headers: hdr(), body: '', port: 47231 },
      { method: 'GET', url: '/v1/commands/edit.duplicate', headers: hdr(), body: '', port: 47231 },
      { method: 'POST', url: '/v1/commands/edit%2Eduplicate', headers: hdr(), body: '', port: 47231 },
      { method: 'POST', url: '/v1/commands/%E0%A4%A', headers: hdr(), body: '', port: 47231 },
      { method: 'POST', url: '/v1/commands/', headers: hdr(), body: '', port: 47231 },
      { method: 'POST', url: '/v1/commands/a%2Fb', headers: hdr(), body: '', port: 47231 },
      { method: 'POST', url: '/v1/commands/a/b', headers: hdr(), body: '', port: 47231 },
      { method: 'POST', url: '/v1/run', headers: hdr(), body: '{"steps":[{"command":"view.fit"}]}', port: 47231 },
      { method: 'POST', url: '/v1/run', headers: hdr(), body: '', port: 47231 },
      { method: 'POST', url: '/v1/run', headers: hdr(), body: '   ', port: 47231 },
      { method: 'POST', url: '/v1/run', headers: hdr(), body: '{not json', port: 47231 },
      { method: 'POST', url: '/v1/run', headers: hdr(), body: 'x'.repeat(128 * 1024 + 1), port: 47231 },
      { method: 'GET', url: '/v1/run', headers: hdr(), body: '', port: 47231 },
      { method: 'POST', url: '/v1/script', headers: hdr(), body: '{"code":"1"}', port: 47231 },
      { method: 'GET', url: '/v1/script', headers: hdr(), body: '', port: 47231 },
      { method: 'GET', url: '/v2', headers: hdr(), body: '', port: 47231 },
      { method: 'GET', url: '/', headers: hdr(), body: '', port: 47231 },
      { method: 'GET', url: '/v1/nothing', headers: hdr(), body: '', port: 47231 },
      { method: 'GET', url: '/v1', headers: { host: '127.0.0.1:47231' }, body: '', port: 47231 },
      { method: 'GET', url: '/v1', headers: hdr({ authorization: 'Bearer nope' }), body: '', port: 47231 },
      { method: 'GET', url: '/v1', headers: { host: '127.0.0.1:47231', 'x-frameling-key': KEY }, body: '', port: 47231 },
      { method: 'GET', url: '/v1', headers: { host: '127.0.0.1:47231', 'x-frameling-key': `  ${KEY}  ` }, body: '', port: 47231 },
      { method: 'GET', url: '/v1', headers: { host: '127.0.0.1:47231', authorization: `bearer ${KEY}` }, body: '', port: 47231 },
      { method: 'GET', url: '/v1', headers: { host: '127.0.0.1:47231', authorization: `Basic ${KEY}` }, body: '', port: 47231 },
      { method: 'GET', url: '/v1', headers: { host: '127.0.0.1:47231', authorization: [`Bearer ${KEY}`, 'x'] }, body: '', port: 47231 },
      { method: 'GET', url: '/v1', headers: hdr({ origin: 'https://example.com' }), body: '', port: 47231 },
      { method: 'GET', url: '/v1', headers: hdr({ origin: 'null' }), body: '', port: 47231 },
      { method: 'GET', url: '/v1', headers: hdr({ 'sec-fetch-site': 'cross-site' }), body: '', port: 47231 },
      { method: 'GET', url: '/v1', headers: hdr({ 'sec-fetch-site': 'none' }), body: '', port: 47231 },
      { method: 'GET', url: '/v1', headers: hdr({ 'sec-fetch-site': 'same-origin' }), body: '', port: 47231 },
      { method: 'GET', url: '/v1', headers: hdr({ host: 'localhost:47231' }), body: '', port: 47231 },
      { method: 'GET', url: '/v1', headers: hdr({ host: 'evil.example:47231' }), body: '', port: 47231 },
      { method: 'GET', url: '/v1', headers: hdr({ host: '127.0.0.1:47232' }), body: '', port: 47231 },
      { method: 'GET', url: '/v1', headers: hdr({ host: '127.0.0.1:47232' }), body: '', port: 47232 },
      { method: 'GET', url: '/v1/state', headers: hdr(), body: '', port: 47231, mode: 'none' },
      { method: 'GET', url: '/v1/state', headers: hdr(), body: '', port: 47231, mode: 'bogus' },
      { method: 'POST', url: '/v1/run', headers: hdr(), body: '{"steps":[]}', port: 47231, mode: 'status' },
    ];
    const handled: unknown[] = [];
    for (const r of reqs) {
      asked.length = 0;
      const out = await handleRemoteRequest({ method: r.method, url: r.url, headers: r.headers as any, body: r.body, port: r.port }, { key: () => KEY, ask: page(r.mode ?? 'echo') });
      handled.push({ req: { ...r, body: r.body.length > 200 ? { $repeat: ['x', r.body.length] } : r.body, mode: r.mode ?? 'echo' }, out, asked: [...asked] });
    }

    // What the door answers once a script has run (the driver's side of it), and what it writes in its log.
    const scriptResults: { name: string; code: string; result: ScriptResult }[] = [
      { name: '', code: 'frameling.log(1)', result: { ok: true, changes: 3, ms: 12, printed: [{ level: 'log', text: 'hi' }] } },
      { name: 'Mine', code: 'a\nb\nc', result: { ok: true, changes: 0, ms: 1, printed: [] } },
      { name: 'Oops', code: 'x', result: { ok: false, message: 'oops. Your drawing is back how it was.', line: 4, changes: 0, ms: 5, printed: [{ level: 'error', text: 'bad' }] } },
      { name: 'Quiet', code: 'x', result: { ok: false, changes: 0, ms: 5, printed: [] } },
      { name: 'Halted', code: 'x', result: { ok: false, message: 'Stopped. Nothing was changed.', ended: 'stopped', changes: 0, ms: 9, printed: [] } },
      { name: 'Loop', code: 'while(1){}', result: { ok: false, message: 'It ran for more than 8 seconds without finishing.', ended: 'stuck', line: 1, changes: 0, ms: 8000, printed: [{ level: 'warn', text: 'w' }] } },
    ];
    const scriptAnswers: unknown[] = [];
    for (const c of scriptResults) {
      clearLog();
      const d = createDriver({
        commands: () => [], press: async () => {}, choose: () => {}, group: { start: () => 0, end: () => 0, abort: () => 0 }, isOpen: () => true,
        busy: () => ({ pointerDown: false, dialogOpen: false, scriptRunning: false }), state: () => ({}), doc: () => ({}) as never,
        runScript: async () => c.result, touched: () => {}, labelOf: () => undefined,
      });
      const body = c.name ? { code: c.code, name: c.name } : { code: c.code };
      const out = await d.answer({ op: 'script', body });
      const log = remoteLog.get().map((e) => ({ what: e.what, outcome: e.outcome, note: e.note ?? null }));
      scriptAnswers.push({ body, result: c.result, out, log });
    }
    const hello = await createDriver({
      commands: () => [], press: async () => {}, choose: () => {}, group: { start: () => 0, end: () => 0, abort: () => 0 }, isOpen: () => true,
      busy: () => ({ pointerDown: false, dialogOpen: false, scriptRunning: false }), state: () => ({}), doc: () => ({}) as never,
      runScript: async () => scriptResults[0].result, touched: () => {}, labelOf: () => undefined,
    }).answer({ op: 'hello' });

    mkdirSync(OUT, { recursive: true });
    writeFileSync(join(OUT, 'remote.json.gz'), gzipSync(JSON.stringify({ key: KEY, labels, runnable, setCases, runCases, scriptCases, busy, summaries, describes, handled, scriptAnswers, hello }) + '\n', { level: 9 }));
  });
});
