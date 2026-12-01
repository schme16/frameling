/**
 * Reference runs for the native (Rust) plugin engine, ported to native/crates/fl-plugins and held to what is written here. Written into
 * native/goldens/plugins:
 *
 * - `manifests.json`: `parseManifest` over good, bad and hand-damaged manifests (the words of every refusal), `cleanOrigin`, the powers
 *   (`decide`, `elevatedIn`, `samePermissions`), and `readPluginFiles` problems.
 * - `sanitize.json`: what a plugin's options, panel tree, draw list, settings and app choices come out as, and `cleanValues`.
 * - `ops.json`: the checked changes a plugin may make, applied to small documents (the document after, or the refusal).
 * - `scenarios.json`: plugin scripts run through the real prelude and the real host runtime, with every call the app was asked to do
 *   written down in order (permission refusals included).
 * - `scripts.json`: the Scripts panel's rules (`wrapScript`, `lookAt`, `sanitizeScripts`, names, ids).
 * - `prelude.js` is checked against `native/crates/fl-plugins/src/prelude.js`: the native engine must run the very same text.
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/plugins):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/plugins.gen.test.ts
 */
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { produce } from 'immer';
import { afterAll, describe, expect, it } from 'vitest';
import { newDoc, newPixelDrawing, newPixelLayer, newVectorDrawing, newVectorLayer, setUidSource } from '../../src/core/doc';
import type { Doc } from '../../src/core/format';
import { cleanAppSet, isRunnable } from '../../src/plugins/appRules';
import { diagLine, Diagnostics } from '../../src/plugins/diagnostics';
import { guideSnapLines, handleAt, outlineLength, plainProps, safeDash, sanitizeDrawList } from '../../src/plugins/drawlist';
import { codeFingerprint } from '../../src/plugins/fingerprint';
import { summarize } from '../../src/plugins/events';
import { cleanOrigin, packPlugin, parseManifest, PERMISSIONS, readPluginFiles, samePermissions, type Permission } from '../../src/plugins/manifest';
import { applyOps } from '../../src/plugins/ops';
import { cleanValues, sanitizeOptions } from '../../src/plugins/options';
import { PRELUDE_BODY } from '../../src/plugins/prelude';
import { normalizeFiles, PluginRuntime, safeName, type HostHooks } from '../../src/plugins/runtime';
import { sanitizeUi } from '../../src/plugins/ui-schema';
import { decide, elevatedIn, elevatedIn as elevated2, needsChoices, RISKS } from '../../src/plugins/powers';
import { lookAt, pluginSlug, sanitizeScripts, uniqueName, wrapScript, describeScript, countsAsPasted, scriptAsPlugin } from '../../src/scripts/model';
import { lookWords } from '../../src/scripts/control';
import { BLANK, EXAMPLES } from '../../src/scripts/examples';
import { exampleFiles } from '../plugins/harness';
import type { Transport } from '../../src/plugins/runtime';

const OUT = join(__dirname, '../../native/goldens/plugins');
const run = process.env.NATIVE_GOLDENS === '1';
const sink: Record<string, unknown> = {};

/** JSON the way the golden stores it: typed arrays as plain lists, undefined away. */
const clean = (v: unknown): unknown => {
  const text = JSON.stringify(v, (_k, x) => (ArrayBuffer.isView(x) ? { $u8: Array.from(new Uint8Array(x.buffer, x.byteOffset, x.byteLength)), t: x.constructor.name } : x instanceof ArrayBuffer ? { $u8: Array.from(new Uint8Array(x)), t: 'ArrayBuffer' } : x));
  return text === undefined ? undefined : JSON.parse(text);
};

function write(name: string, data: unknown): void {
  mkdirSync(OUT, { recursive: true });
  writeFileSync(join(OUT, `${name}.json`), JSON.stringify(data) + '\n');
}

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

/** The result of a call, or the words it failed with. */
function tryIt<T>(f: () => T): { ok: T } | { error: string } {
  try {
    return { ok: f() };
  } catch (e) {
    return { error: e instanceof Error ? e.message : String(e) };
  }
}

describe('the plugin prelude', () => {
  it('is the same text the native engine runs', () => {
    const native = readFileSync(join(__dirname, '../../native/crates/fl-plugins/src/prelude.js'), 'utf8');
    expect(native).toBe(`(function (self) {${PRELUDE_BODY}\n})(self);\n`);
  });
});


// ---------------------------------------------------------------- a worker in Node

const openPorts: MessagePort[] = [];
function closeAll(): void {
  for (const p of openPorts.splice(0)) p.close();
}

/**
 * The plugin's worker, in Node: the real prelude on a stand-in worker scope, and the plugin's script run the way a classic worker script
 * is, with the scope's own names (console, fetch...) in reach. What crosses the port is real structured cloning.
 */
function runPlugin(code: string, opts: { id: string; name: string; version: string }): { transport: Transport } {
  const listeners: Record<string, ((e: unknown) => void)[]> = {};
  const self: Record<string, any> = {
    addEventListener: (t: string, f: (e: unknown) => void) => (listeners[t] ??= []).push(f),
    __framelingLoad: (src: string, api: unknown) => new Function('self', 'with (self) { ' + src + '\n}')(self),
    fetch: () => 'reached the network',
    XMLHttpRequest: function () {},
    WebSocket: function () {},
    console: { log() {}, info() {}, warn() {}, error() {} },
  };
  new Function('self', PRELUDE_BODY)(self);
  const ch = new MessageChannel();
  openPorts.push(ch.port1, ch.port2);
  let handler: ((m: unknown) => void) | null = null;
  ch.port1.onmessage = (e) => handler?.(e.data);
  const transport: Transport = {
    post: (m, t) => void ch.port1.postMessage(m, (t ?? []) as Transferable[]),
    onMessage: (fn) => void (handler = fn),
    close: () => {
      ch.port1.close();
      ch.port2.close();
    },
  };
  self.onmessage({ data: { t: 'boot', code, plugin: { id: opts.id, name: opts.name, version: opts.version }, network: false }, ports: [ch.port2] });
  return { transport };
}

// ---------------------------------------------------------------- manifests and powers

const goodManifest = { id: 'my-plugin', name: 'My plugin', version: '1.2.3', description: 'Does things.', author: 'Me', main: 'main.js', permissions: ['document.read', 'export'], apiVersion: 1 };

function manifestCases(): { in: unknown; out: unknown }[] {
  const r = rng(11);
  const cases: unknown[] = [
    goodManifest,
    null,
    [],
    'text',
    {},
    { ...goodManifest, id: 'AB-cd' },
    { ...goodManifest, id: 'a' },
    { ...goodManifest, id: 'ab' },
    { ...goodManifest, id: '-ab-' },
    { ...goodManifest, id: 'ab-' },
    { ...goodManifest, id: 'a'.repeat(60) },
    { ...goodManifest, id: 'a'.repeat(61) },
    { ...goodManifest, id: 'constructor' },
    { ...goodManifest, id: 'prototype' },
    { ...goodManifest, id: 'has space' },
    { ...goodManifest, id: '  padded-id  ' },
    { ...goodManifest, id: 42 },
    { ...goodManifest, name: '' },
    { ...goodManifest, name: '   ' },
    { ...goodManifest, name: 'x'.repeat(100) },
    { ...goodManifest, name: 'é'.repeat(70) },
    { ...goodManifest, version: undefined },
    { ...goodManifest, version: 3 },
    { ...goodManifest, version: 'v'.repeat(30) },
    { ...goodManifest, apiVersion: 2 },
    { ...goodManifest, apiVersion: 3 },
    { ...goodManifest, apiVersion: 0 },
    { ...goodManifest, apiVersion: 1.5 },
    { ...goodManifest, apiVersion: '2' },
    { ...goodManifest, permissions: ['nope'] },
    { ...goodManifest, permissions: [5] },
    { ...goodManifest, permissions: [null] },
    { ...goodManifest, permissions: [{ a: 1 }] },
    { ...goodManifest, permissions: [['x', 'y']] },
    { ...goodManifest, permissions: 'export' },
    { ...goodManifest, permissions: ['export', 'export', 'panels'] },
    { ...goodManifest, permissions: ['tools'] },
    { ...goodManifest, permissions: ['canvas', 'shapes', 'files.read', 'app'] },
    { ...goodManifest, apiVersion: 2, permissions: ['tools', 'canvas', 'shapes', 'files.read', 'app', 'document.write', 'document.edit'] },
    { ...goodManifest, apiVersion: 1, permissions: ['document.write'] },
    { ...goodManifest, permissions: ['network'] },
    { ...goodManifest, permissions: ['network'], network: [] },
    { ...goodManifest, permissions: ['network'], network: ['http://x.example.com'] },
    { ...goodManifest, permissions: ['network'], network: ['https://x.example.com', 'https://X.EXAMPLE.com', 'https://y.example.com:8443/path?q=1'] },
    { ...goodManifest, permissions: ['network'], network: ['https://*.example.com'] },
    { ...goodManifest, permissions: ['network'], network: ['https://user:pw@example.com'] },
    { ...goodManifest, permissions: ['network'], network: ['not a url'] },
    { ...goodManifest, permissions: ['network'], network: [5] },
    { ...goodManifest, permissions: ['network'], network: ['https://example.com:443', 'https://example.com'] },
    { ...goodManifest, network: ['http://ignored.example.com'] },
    { ...goodManifest, main: 'src/main.js' },
    { ...goodManifest, main: '../evil.js' },
    { ...goodManifest, main: 'main.txt' },
    { ...goodManifest, main: '.js' },
    { ...goodManifest, main: 'a b.js' },
    { ...goodManifest, main: '' },
    { ...goodManifest, apiVersion: 2, events: ['frame.changed', 'document.changed', 'frame.changed'] },
    { ...goodManifest, apiVersion: 2, events: ['nope'] },
    { ...goodManifest, apiVersion: 2, events: [3] },
    { ...goodManifest, apiVersion: 1, events: ['frame.changed'] },
    { ...goodManifest, apiVersion: 1, events: [] },
    { ...goodManifest, apiVersion: 2, events: 'frame.changed' },
    { ...goodManifest, apiVersion: 2, exporters: { report: { options: [{ id: 'title', type: 'text', label: 'Title', default: 'Hi' }] }, '': { options: [] } } },
    { ...goodManifest, apiVersion: 1, exporters: { report: { options: [{ id: 'a', type: 'switch' }] } } },
    { ...goodManifest, apiVersion: 2, exporters: [] },
    { ...goodManifest, apiVersion: 2, exporters: {} },
    { ...goodManifest, apiVersion: 2, exporters: 'x' },
    { ...goodManifest, apiVersion: 2, exporters: { 'bad id!': { options: [{ id: 'a', type: 'switch' }] }, ok: 5, empty: { options: [] }, fine: { options: [{ id: 'n', type: 'number', min: 1, max: 5, step: 2, default: 9 }] } } },
    { ...goodManifest, description: 'd'.repeat(400), author: 'a'.repeat(100) },
  ];
  // Hand-damaged copies: one field at a time swapped for something of the wrong kind.
  const wrong: unknown[] = [null, 0, 'x', true, [], {}, -1, 1e9];
  for (const k of Object.keys({ ...goodManifest, network: 0, events: 0, exporters: 0 })) {
    for (const w of wrong) cases.push({ ...goodManifest, [k]: w });
  }
  for (let i = 0; i < 80; i++) {
    const pick = <T>(a: T[]): T => a[Math.floor(r() * a.length)];
    const m: Record<string, unknown> = { ...goodManifest, apiVersion: pick([1, 2, 2, 3, undefined]) };
    m.permissions = Array.from({ length: Math.floor(r() * 5) }, () => pick(['document.read', 'document.edit', 'document.write', 'export', 'panels', 'network', 'tools', 'canvas', 'shapes', 'files.read', 'app', 'zzz']));
    if (r() < 0.5) m.network = Array.from({ length: Math.floor(r() * 3) }, () => pick(['https://a.example.com', 'http://b.example.com', 'https://c.example.com:444', 'junk']));
    if (r() < 0.4) m.events = Array.from({ length: Math.floor(r() * 3) }, () => pick(['frame.changed', 'selection.changed', 'export.started', 'bogus']));
    cases.push(m);
  }
  return cases.map((c) => ({ in: clean(c), out: clean(tryIt(() => parseManifest(c))) }));
}

describe.skipIf(!run)('manifests', () => {
  it('writes the manifest checks', () => {
    const manifests = manifestCases();
    const origins = ['https://a.example.com', 'http://a.example.com', 'https://A.Example.COM:443/x', 'https://a.example.com:8443', 'https://a.example.com:99999', 'https://*.example.com', 'https://', 'https:', 'ftp://x.com', 'https://user@x.com', 'https://x y.com', '', 5, null, 'https://a..com', 'https://-a.com', 'https://a.com:', 'https://a.com?x', 'https://a.com#x', '  https://a.com  '].map((o) => ({ in: o, out: cleanOrigin(o) }));
    const grants = (m: ReturnType<typeof parseManifest>) => {
      const all = m.permissions;
      const subsets: Permission[][] = [[], all, all.slice(0, 1), all.filter((_, i) => i % 2 === 0)];
      return subsets.flatMap((chosen) => [true, false].map((net) => ({ chosen, net, decision: decide(m, chosen, net) })));
    };
    const powers = manifests
      .filter((c) => 'ok' in (c.out as object))
      .map((c) => {
        const m = parseManifest(c.in);
        const ds = grants(m);
        return { manifest: clean(m), elevated: elevatedIn(m), needsChoices: needsChoices(m), decisions: clean(ds), same: ds.map((d) => samePermissions(m, d.decision)), sameOld: samePermissions(m, { permissions: m.permissions.slice(0, 1), network: [] }) };
      });
    const files = [
      {},
      { 'main.js': 'x' },
      { 'manifest.json': '{' },
      { 'manifest.json': JSON.stringify({ ...goodManifest, main: 'other.js' }), 'main.js': 'x' },
      { 'manifest.json': JSON.stringify(goodManifest), 'main.js': 'frameling.x' },
      { 'wrap/manifest.json': JSON.stringify(goodManifest), 'wrap/main.js': 'inside' },
      { 'a/manifest.json': JSON.stringify(goodManifest), 'b/main.js': 'two tops' },
      { 'manifest.json': JSON.stringify(goodManifest), 'main.js': 'x'.repeat(2 * 1024 * 1024 + 1) },
      { 'manifest.json': JSON.stringify(goodManifest), 'main.js': 'é' },
    ].map((f) => {
      const enc = Object.fromEntries(Object.entries(f).map(([k, v]) => [k, new TextEncoder().encode(v)]));
      const r = tryIt(() => {
        const p = readPluginFiles(enc);
        return { manifest: p.manifest, code: p.code };
      });
      return { in: Object.fromEntries(Object.entries(f).map(([k, v]) => [k, v.length > 100000 ? { len: v.length } : v])), out: clean(r) };
    });
    const packed = (() => {
      const m = parseManifest({ ...goodManifest, apiVersion: 2, events: ['frame.changed'], exporters: { r: { options: [{ id: 'a', type: 'switch', default: true }] } } });
      return readPluginFiles(Object.fromEntries(Object.entries(unzip(packPlugin({ manifest: m, code: 'x' }))).map(([k, v]) => [k, v]))).manifest;
    })();
    const fingerprints = ['', 'a', 'frameling', 'é'.repeat(100), 'x'.repeat(1000)].map((c) => ({ in: c, out: codeFingerprint(c) }));
    const perms = Object.fromEntries(Object.entries(PERMISSIONS).map(([k, v]) => [k, { ...v, risk: RISKS[k as Permission] ?? null }]));
    sink.manifests = { manifests, origins, powers, files, packed: clean(packed), fingerprints, permissions: perms, elevated: elevated2(parseManifest({ ...goodManifest, apiVersion: 2, permissions: ['app', 'tools'] })) };
    expect(manifests.length).toBeGreaterThan(100);
  });
});

import { unzipSync } from 'fflate';
function unzip(b: Uint8Array): Record<string, Uint8Array> {
  return unzipSync(b);
}

// ---------------------------------------------------------------- sanitizers

describe.skipIf(!run)('what a plugin sends, cleaned', () => {
  it('writes options, panel trees, draw lists, settings and app choices', () => {
    const r = rng(23);
    const pick = <T>(a: T[]): T => a[Math.floor(r() * a.length)];
    const junk = (): unknown => pick<unknown>([null, undefined, 0, 1, -1, 1.5, 'x', '', true, false, [], {}, NaN, Infinity, 'a'.repeat(300), '#ff0000', '#ff000080', '#zzz', { a: 1 }, [1, 2]]);

    const optionIn: unknown[] = [
      [{ id: 'n', type: 'number', label: 'N', min: 1, max: 10, step: 2, default: 5 }],
      [{ id: 'n', type: 'number' }],
      [{ id: 'n', type: 'number', min: 5, max: 1 }],
      [{ id: 'n', type: 'number', min: 5, max: 1, default: 99 }],
      [{ id: 'n', type: 'number', step: 0 }],
      [{ id: 'n', type: 'number', step: -2 }],
      [{ id: 'n', type: 'number', min: NaN, max: Infinity, default: 'x' }],
      [{ id: 'c', type: 'choice', choices: ['a', 'b'] }],
      [{ id: 'c', type: 'choice', choices: [{ value: 'a', label: 'A' }, { value: 'b' }, { value: 3 }, 7, null], default: 'b' }],
      [{ id: 'c', type: 'choice', choices: [], default: 'b' }],
      [{ id: 'c', type: 'choice', choices: ['a'], default: 'zzz' }],
      [{ id: 'c', type: 'choice', choices: [{ value: 'a', label: null }, { value: 'q', label: '' }] }],
      [{ id: 's', type: 'switch', default: 1 }],
      [{ id: 's', type: 'switch', default: 'no' }],
      [{ id: 's', type: 'switch' }],
      [{ id: 't', type: 'text', maxLength: 5, default: 'abcdefghij' }],
      [{ id: 't', type: 'text', maxLength: 0 }],
      [{ id: 't', type: 'text', maxLength: 99999, default: 'x' }],
      [{ id: 't', type: 'text', default: 'a\u0001b\nc' }],
      [{ id: 't', type: 'text', label: '  Title\u0007  ', hint: 'h'.repeat(300) }],
      [{ id: 'dup', type: 'switch' }, { id: 'dup', type: 'switch' }],
      [{ id: 'bad id', type: 'switch' }, { id: '', type: 'switch' }, { id: 5, type: 'switch' }, { type: 'switch' }, { id: 'u', type: 'unknown' }],
      Array.from({ length: 30 }, (_, i) => ({ id: `o${i}`, type: 'switch' })),
      'x',
      null,
      {},
    ];
    for (let i = 0; i < 60; i++) optionIn.push([{ id: pick(['a', 'b', 'c']), type: pick(['number', 'choice', 'switch', 'text', 'x']), label: junk(), hint: junk(), min: junk(), max: junk(), step: junk(), default: junk(), maxLength: junk(), choices: pick<unknown>([junk(), ['a', 'b'], [{ value: junk(), label: junk() }]]) }]);
    const options = optionIn.map((o) => ({ in: clean(o), out: clean(sanitizeOptions(o)) }));
    const values = optionIn
      .map((o) => sanitizeOptions(o))
      .filter((o) => o.length)
      .flatMap((o) => [undefined, null, {}, 'x', ...Array.from({ length: 6 }, () => Object.fromEntries(o.map((x) => [x.id, junk()]))), Object.fromEntries(o.map((x) => [x.id, x.type === 'number' ? 3.14159265 : x.type === 'choice' ? x.choices[0].value : x.type === 'switch' ? true : 'hello\u0002world'])), Object.fromEntries(o.map((x) => [x.id, x.type === 'number' ? 1e9 : 'zzz']))].map((v) => ({ options: clean(o), values: clean(v), out: clean(cleanValues(o, v)) })));

    const uiIn: unknown[] = [
      { type: 'column', children: [{ type: 'text', text: 'Hi', style: 'title' }, { type: 'divider' }, { type: 'button', id: 'go', label: 'Go', primary: 1 }] },
      { type: 'text', text: 'alone' },
      null,
      'x',
      [],
      { type: 'row', children: 'nope' },
      { type: 'column', children: [{ type: 'button', id: 'bad id', label: 'x' }, { type: 'button', label: 'no id' }, { type: 'button', id: 'ok' }] },
      { type: 'column', children: [{ type: 'slider', id: 's', label: 'S', min: 5, max: 1, step: -3, value: 99 }, { type: 'slider', id: 's2' }, { type: 'slider', id: 's3', min: 0, max: 10, step: 0.5, value: 'x' }] },
      { type: 'column', children: [{ type: 'number', id: 'n', label: 'N', min: 1, max: 5, step: 1, value: 3 }, { type: 'number', id: 'n2', min: 'a' }] },
      { type: 'column', children: [{ type: 'checkbox', id: 'c', label: 'C', value: 1 }, { type: 'text-input', id: 't', label: 'T', value: 'v'.repeat(600) }] },
      { type: 'column', children: [{ type: 'select', id: 'sel', label: 'S', options: ['a', { value: 'b', label: 'B' }, { value: 'c' }, 3, null], value: 'b' }, { type: 'select', id: 'sel2', options: [], value: 'z' }, { type: 'select', id: 'sel3', options: ['x', 'y'], value: 'q' }] },
      { type: 'column', children: [{ type: 'color', id: 'k', label: 'K', value: '#12abEF' }, { type: 'color', id: 'k2', value: 'red' }, { type: 'color', id: 'k3', value: '#12345678' }] },
      { type: 'column', children: [{ type: 'text', text: 5 }, { type: 'text', text: 't'.repeat(1200) }, { type: 'text', style: 'muted' }] },
      (() => {
        let n: unknown = { type: 'text', text: 'deep' };
        for (let i = 0; i < 10; i++) n = { type: i % 2 ? 'row' : 'column', children: [n] };
        return n;
      })(),
      { type: 'column', children: Array.from({ length: 250 }, (_, i) => ({ type: 'text', text: `t${i}` })) },
      { type: 'weird', id: 'w' },
    ];
    const ui = uiIn.map((o) => ({ in: clean(o), out: clean(sanitizeUi(o)) }));

    const col = ['#ff0000', '#FF0000AA', '#f00', 'red', '#12345', null, 5];
    const drawIn: unknown[] = [
      [{ type: 'line', x1: 0, y1: 0, x2: 10, y2: 10, stroke: '#ff0000', width: 600, opacity: 2, join: 'bevel', cap: 'square', dash: [4, 2], screen: true }],
      [{ type: 'line', x1: 0, y1: 0, x2: 'a', y2: 10 }, { type: 'line', x1: 0, y1: 0, x2: 2e6, y2: 0 }],
      [{ type: 'rect', x: 1, y: 2, w: 3, h: 4, r: 2, fill: '#00ff00' }, { type: 'rect', x: 1, y: 2, w: 3, h: 4, r: -2 }],
      [{ type: 'ellipse', cx: 0, cy: 0, rx: -5, ry: 5 }],
      [{ type: 'polygon', points: [[0, 0], [10, 0], 'x', [1], [5, 5, 9], [NaN, 3], [2, 2]] }, { type: 'polyline', points: [[0, 0]] }, { type: 'polyline', points: [[0, 0], [1, 1]] }],
      [{ type: 'path', d: [['M', 0, 0], ['L', 5, 5], ['Q', 1, 1, 2, 2], ['C', 1, 1, 2, 2, 3, 3], ['Z'], ['X'], ['L', 5], ['L', 'a', 1], 'junk'] }, { type: 'path', d: [['L', 0, 0], ['M', 1, 1]] }, { type: 'path', d: [['M', 1, 1]] }],
      [{ type: 'text', x: 1, y: 2, text: 'Hello\u0001\nthere', size: 700, align: 'center', font: 'Nunito Sans', weight: 450, italic: true }, { type: 'text', x: 1, y: 2, text: 5 }, { type: 'text', x: 1, y: 2, text: 'x', font: 'bad;font', align: 'middle', weight: 5, size: -1 }, { type: 'text', x: 1, y: 2, text: 'y'.repeat(300), font: '  Spaced  ' }],
      [{ type: 'handle', id: 'h1', x: 1, y: 2, size: 2, shape: 'diamond' }, { type: 'handle', id: 'h1', x: 3, y: 4 }, { type: 'handle', id: 'bad id', x: 1, y: 2 }, { type: 'handle', id: 'h2', x: 1, y: 2, size: 99, shape: 'star' }],
      [{ type: 'unknown' }, null, 5, 'x', []],
      'x',
      null,
      Array.from({ length: 1100 }, (_, i) => ({ type: 'rect', x: i, y: 0, w: 1, h: 1 })),
      Array.from({ length: 30 }, (_, i) => ({ type: 'polyline', points: Array.from({ length: 1000 }, (_, k) => [k, i]) })),
      Array.from({ length: 120 }, (_, i) => ({ type: 'text', x: i, y: 0, text: 't' })),
      Array.from({ length: 60 }, (_, i) => ({ type: 'handle', id: `h${i}`, x: i, y: 0 })),
    ];
    for (let i = 0; i < 80; i++) {
      drawIn.push([{ type: pick(['line', 'rect', 'ellipse', 'text', 'handle', 'polygon']), x: junk(), y: junk(), w: junk(), h: junk(), x1: junk(), y1: junk(), x2: junk(), y2: junk(), cx: junk(), cy: junk(), rx: junk(), ry: junk(), r: junk(), id: pick(['a', junk()]), text: junk(), size: junk(), stroke: pick(col), fill: pick(col), width: junk(), opacity: junk(), join: pick(['round', 'x', junk()]), cap: pick(['butt', 'x']), dash: pick<unknown>([junk(), [1, 2], [0, 0], [1, 2, 3, 4, 5, 6, 7], []]), screen: pick<unknown>([true, 1, false]), points: pick<unknown>([[[0, 0], [1, 1]], junk()]) }]);
    }
    const drawlists = drawIn.map((o) => ({ in: clean(o), out: clean(sanitizeDrawList(o)) }));
    // What the on-screen helpers say about cleaned lists.
    const sample = sanitizeDrawList([
      { type: 'line', x1: 0, y1: 5, x2: 10, y2: 5 },
      { type: 'line', x1: 3, y1: 0, x2: 3, y2: 10 },
      { type: 'line', x1: 0, y1: 0, x2: 3, y2: 4 },
      { type: 'rect', x: 1.005, y: 2, w: 10, h: 4 },
      { type: 'ellipse', cx: 20, cy: 20, rx: 5, ry: 3 },
      { type: 'polygon', points: [[0, 0], [10, 0], [10, 10]] },
      { type: 'path', d: [['M', 0, 0], ['L', 3, 4], ['C', 5, 5, 6, 6, 7, 7], ['Z']] },
      { type: 'handle', id: 'a', x: 50, y: 50, size: 20 },
      { type: 'handle', id: 'b', x: 52, y: 50 },
    ]);
    const geometry = {
      list: clean(sample),
      lengths: sample.map(outlineLength),
      snaps: clean(guideSnapLines(sample)),
      handles: [[50, 50, 1], [52, 50, 1], [60, 50, 1], [55, 50, 4], [70, 50, 0.1], [50, 50, 0], [50, 50, -2]].map(([x, y, z]) => ({ x, y, zoom: z, out: handleAt(sample, x, y, z) })),
      dashes: [[[4, 2], 1, 1, 100], [[4, 2, 1], 1, 1, 100], [[0, 0], 1, 1, 100], [[0.0001, 0.0001], 1, 1, 100], [[1e-9, 1e-9], 1, 1, 1e6], [[4, 2], 2, 0.5, 100], [[5], 1, 1, 1e5], [[1, 1], 1, 1, 4001], [[1, 1], 1, 1, 7999], [[1, 1], 1, 1, 8001]].map(([d, u, z, l]) => ({ dash: d, unit: u, zoom: z, length: l, out: safeDash(d as number[], u as number, z as number, l as number) })),
    };

    const propsIn: unknown[] = [undefined, null, {}, { a: 1 }, [], 'x', 5, { a: { b: { c: [1, 2, { d: 3 }] } } }, { __proto__x: 1 }, JSON.parse('{"__proto__": {"x":1}, "constructor": 1, "ok": 2, "n": {"prototype": 3, "q": 4}}'), (() => {
      let n: Record<string, unknown> = { leaf: 1 };
      for (let i = 0; i < 14; i++) n = { n };
      return n;
    })(), { big: 'x'.repeat(70000) }, { big: 'x'.repeat(60000) }, { u: undefined, f: 1.5, t: true, nul: null }];
    const props = propsIn.map((p) => ({ in: clean(p) ?? null, undef: p === undefined, out: clean(plainProps(p)) }));

    const runnableIds = ['edit.flipH', 'file.save', 'app.quit', 'plugins.manage', 'plugin.x.y', 'script.abc', 'scripts.open', 'stream', 'streamStart', 'twitch.go', 'view.streamSafe', 'view.streamSafeX', 'view.preferences', 'view.commandPalette', 'edit.undo', 'edit.redo', 'edit.undoX', 'history.open', 'draw.brush', '', ' x', 'a'.repeat(80), 'a'.repeat(81), '1.x', 'a b', 'a:b', 'a-b_c.d', '.a', 'pixel.new', 'pixel.newThing', 'pixel.flipH', 'help.open', 'features.x', 'remote.x', 'quests.go'];
    const appIn: unknown[] = [{}, { frame: 3.5 }, { frame: -1 }, { frame: 'x' }, { frame: NaN }, { layerId: 'L1' }, { layerId: '' }, { layerId: 'x'.repeat(81) }, { layerId: 5 }, { selection: ['a', 'b', 'a'] }, { selection: ['a', ''] }, { selection: 'x' }, { selection: Array.from({ length: 5001 }, (_, i) => `s${i}`) }, { selection: [5] }, { color: '#ff0000' }, { color: '#ff000080' }, { color: 'red' }, { fillColor: null }, { fillColor: '#00ff00' }, { fillColor: 'x' }, { frame: 2, layerId: 'L', selection: ['q'], color: '#123456', fillColor: null, extra: 1 }];
    sink.sanitize = { options, values, ui, drawlists, geometry, props, runnable: runnableIds.map((id) => ({ id, out: isRunnable(id) })), appset: appIn.map((a) => ({ in: clean(a), out: clean(tryIt(() => cleanAppSet(a as Record<string, unknown>))) })), safeNames: [['a.txt', 'f'], ['a/b\\c', 'f'], ['..hidden', 'f'], ['', 'f'], [5, 'f'], ['a:*?"<>|b', 'f'], ['x'.repeat(200), 'f'], ['   ', 'f'], ['a\u0001b', 'f'], ['a///b', 'f']].map(([v, f]) => ({ in: v, out: safeName(v, f as string) })) };
    expect(options.length).toBeGreaterThan(50);
  });

  it('writes the summaries, the files an exporter hands back and the measuring line', () => {
    const doc = newDoc({ width: 100, height: 50 });
    const dv = { ...newVectorDrawing(), id: 'dv', shapes: [{ id: 's1', type: 'path', paths: [], fill: null, stroke: null, opacity: 1 }] } as never;
    doc.drawings = { dv, dp: { ...newPixelDrawing(2, 2), id: 'dp' } };
    const summaries = [
      { doc: clean(doc), frame: 3, label: 'Draw' },
      { doc: clean(doc), frame: 0, label: null },
    ].map((c) => ({ ...c, out: clean(summarize(doc, c.frame, c.label)) }));
    const bytes = (a: number[], t = 'Uint8Array') => ({ $u8: a, t });
    const filesIn: unknown[] = [
      [{ name: 'a.txt', text: 'hello' }],
      [{ name: 'a.bin', bytes: new Uint8Array([1, 2, 3]) }],
      [{ name: 'a.bin', bytes: new Uint8ClampedArray([1, 2, 300]) }],
      [{ name: 'a.bin', bytes: new Uint8Array([9, 8]).buffer }],
      [{ name: 'a.bin', bytes: new Float32Array([1]) }],
      [{ name: 'A.txt', text: 'x' }, { name: 'a.txt', text: 'y' }, { name: 'a.txt', text: 'z' }],
      [{ name: 'noext', text: 'x' }, { name: 'noext', text: 'y' }],
      [{ text: 'no name' }, { text: 'no name 2' }],
      [{ name: '../evil/x.txt', text: 'x' }],
      [{ name: 'e.txt' }],
      [{ name: 'e.txt', image: { width: 0, height: 1, data: new Uint8Array(0) } }],
      [{ name: 'e.png', image: { width: 2, height: 1, data: new Uint8Array(3) } }],
      [{ name: 'e.png', image: { width: 2, height: 1, pixels: [1, 2, 3, 4, 5, 6, 7, 8] } }],
      [{ name: 'e.png', image: { width: 1.5, height: 1, data: new Uint8Array(6) } }],
      [{ name: 'e.png', image: { width: 20000, height: 1, data: new Uint8Array(4) } }],
      [],
      'x',
      null,
      [5],
      [null],
      Array.from({ length: 1001 }, (_, i) => ({ name: `f${i}`, text: 'x' })),
    ];
    const files = filesIn.map((f) => ({ in: clean(f), out: clean(tryIt(() => normalizeFiles(f, 'fallback.dat'))) }));
    void bytes;
    const d = new Diagnostics();
    d.latency(10_000, 4);
    d.latency(11_000, 8);
    d.op(10_000, 5);
    d.op(10_500, 0);
    const lines = [
      diagLine(d.snapshot(12_000, null)),
      diagLine(d.snapshot(12_000, 94 * 2 ** 20)),
      diagLine(new Diagnostics().snapshot(1, null)),
      diagLine(d.snapshot(500_000, 1.5 * 2 ** 20)),
    ];
    sink.runtimeBits = { summaries, files, lines };
    expect(files.length).toBeGreaterThan(10);
  });
});

// ---------------------------------------------------------------- the checked changes

function opsDoc(): Doc {
  const doc = newDoc({ width: 100, height: 50, length: 10 });
  const v = newVectorLayer('Ink');
  const px = newPixelLayer('Pixels', 2);
  doc.layers = [v, px];
  const stroke = (id: string, x: number) => ({ id, type: 'stroke', points: [{ x, y: 10, p: 0.5 }, { x: x + 10, y: 20, p: 0.5 }], brush: { size: 4, thinning: 0, smoothing: 0.5, streamline: 0.5, taperStart: 0, taperEnd: 0, capStart: true, capEnd: true }, color: '#ff0000', opacity: 1 });
  const dv = { ...newVectorDrawing(), id: 'dv', shapes: [stroke('s1', 10), stroke('s2', 30), { id: 'p1', type: 'path', paths: [{ closed: true, points: [{ x: 5, y: 5 }, { x: 15, y: 5 }, { x: 15, y: 15 }] }], fill: '#00ff00', stroke: { color: '#000000', width: 2, join: 'round', cap: 'round' }, opacity: 1 }] } as never;
  const di = { ...newVectorDrawing(), id: 'di', shapes: [{ id: 'i1', type: 'instance', symbolId: 'x', matrix: [1, 0, 0, 1, 0, 0] }] } as never;
  const dp = { ...newPixelDrawing(4, 3), id: 'dp', x: 1, y: 0 };
  dp.pixels.set([255, 0, 0, 255, 0, 255, 0, 255], 0);
  dp.pixels.set([0, 0, 255, 255], 36);
  const dloose = { ...newPixelDrawing(4, 2), id: 'dloose' };
  dloose.pixels[0] = 255;
  dloose.pixels[3] = 255;
  doc.drawings = { dv, dp, dloose, di };
  v.cels = [{ drawingId: 'dv', start: 0, length: 10 }] as never;
  px.cels = [{ drawingId: 'dp', start: 0, length: 10 }] as never;
  doc.markers = [{ id: 'm1', name: 'Start', frame: 0 }];
  doc.clips = [{ id: 'c1', name: 'Idle', start: 0, end: 4, loop: true }];
  doc.swatches = [];
  return doc;
}

function opCases(): unknown[][] {
  const r = rng(5);
  const pick = <T>(a: T[]): T => a[Math.floor(r() * a.length)];
  const px = (n: number, fill = 7) => Array.from({ length: n }, () => fill);
  const cases: unknown[][] = [
    [{ op: 'flipDrawing', drawingId: 'dv', axis: 'horizontal' }],
    [{ op: 'flipDrawing', drawingId: 'dv', axis: 'vertical' }],
    [{ op: 'flipDrawing', drawingId: 'dp', axis: 'horizontal' }],
    [{ op: 'flipDrawing', drawingId: 'dp', axis: 'vertical' }],
    [{ op: 'flipDrawing', drawingId: 'dloose', axis: 'horizontal' }],
    [{ op: 'flipDrawing', drawingId: 'dv', axis: 'diagonal' }],
    [{ op: 'flipDrawing', drawingId: 'nope', axis: 'horizontal' }],
    [{ op: 'flipDrawing', axis: 'horizontal' }],
    [{ op: 'transformDrawing', drawingId: 'dv', matrix: [1, 0, 0, 1, 5, 5] }],
    [{ op: 'transformDrawing', drawingId: 'dv', matrix: [2, 0, 0, 2, 0, 0] }],
    [{ op: 'transformDrawing', drawingId: 'dv', matrix: [1, 0, 0] }],
    [{ op: 'transformDrawing', drawingId: 'dv', matrix: [1, 0, 0, 1, 0, 'x'] }],
    [{ op: 'transformDrawing', drawingId: 'dp', matrix: [1, 0, 0, 1, 0, 0] }],
    [{ op: 'setPixels', drawingId: 'dp', pixels: px(48) }],
    [{ op: 'setPixels', drawingId: 'dp', pixels: px(47) }],
    [{ op: 'setPixels', drawingId: 'dp', pixels: new Uint8ClampedArray(px(16)), x: 0, y: 0, width: 2, height: 2 }],
    [{ op: 'setPixels', drawingId: 'dp', pixels: new Uint8Array(px(16, 0)), x: 0, y: 0, width: 2, height: 2 }],
    [{ op: 'setPixels', drawingId: 'dp', pixels: px(16), x: 49, y: 24, width: 2, height: 2 }],
    [{ op: 'setPixels', drawingId: 'dp', pixels: px(16), x: -1, y: 0, width: 2, height: 2 }],
    [{ op: 'setPixels', drawingId: 'dp', pixels: px(16), x: 0.5, y: 0, width: 2, height: 2 }],
    [{ op: 'setPixels', drawingId: 'dp', pixels: px(4), width: 1 }],
    [{ op: 'setPixels', drawingId: 'dp', pixels: [], x: 0, y: 0, width: 0, height: 0 }],
    [{ op: 'setPixels', drawingId: 'dp', pixels: [300, -5, 2.5, 3.5, 1.5, 0.5, NaN, 4], x: 0, y: 0, width: 2, height: 1 }],
    [{ op: 'setPixels', drawingId: 'dp', pixels: 'x' }],
    [{ op: 'setPixels', drawingId: 'dv', pixels: [] }],
    [{ op: 'setPixels', drawingId: 'dloose', pixels: px(32) }],
    [{ op: 'setLayer', layerId: doc0().layers[0].id, name: 'Renamed', visible: false, locked: true, opacity: 0.5 }],
    [{ op: 'setLayer', layerId: doc0().layers[0].id, opacity: 5 }],
    [{ op: 'setLayer', layerId: doc0().layers[0].id, opacity: -5 }],
    [{ op: 'setLayer', layerId: doc0().layers[0].id, opacity: 'x' }],
    [{ op: 'setLayer', layerId: doc0().layers[0].id, name: '' }],
    [{ op: 'setLayer', layerId: doc0().layers[0].id, name: 5 }],
    [{ op: 'setLayer', layerId: doc0().layers[0].id, name: 'n'.repeat(100) }],
    [{ op: 'setLayer', layerId: 'nope' }],
    [{ op: 'setDocument', name: 'Changed', fps: 24, background: '#ff00ff' }],
    [{ op: 'setDocument', background: null }],
    [{ op: 'setDocument', background: 'red' }],
    [{ op: 'setDocument', fps: 0 }],
    [{ op: 'setDocument', fps: 121 }],
    [{ op: 'setDocument', fps: 'x' }],
    [{ op: 'setDocument', name: '' }],
    [{ op: 'setDocument', name: 7 }],
    [{ op: 'setShapeStyle', drawingId: 'dv', shapeId: 's1', color: '#0000ff', opacity: 0.5 }],
    [{ op: 'setShapeStyle', drawingId: 'dv', shapeId: 's1', fill: '#0000ff' }],
    [{ op: 'setShapeStyle', drawingId: 'dv', shapeId: 'p1', fill: '#0000ff', color: '#111111' }],
    [{ op: 'setShapeStyle', drawingId: 'dv', shapeId: 'p1', fill: null }],
    [{ op: 'setShapeStyle', drawingId: 'dv', shapeId: 'p1', opacity: 2 }],
    [{ op: 'setShapeStyle', drawingId: 'di', shapeId: 'i1', color: '#111111' }],
    [{ op: 'setShapeStyle', drawingId: 'dv', shapeId: 'nope', color: '#111111' }],
    [{ op: 'setShapeStyle', drawingId: 'dv', shapeId: 's1', color: 'blue' }],
    [{ op: 'setShapeStyle', drawingId: 'dv', shapeId: 's1', fill: 5 }],
    [{ op: 'setShapeStyle', drawingId: 'dv', shapeId: 's1', opacity: 'x' }],
    [{ op: 'setShapeStyle', drawingId: 'dp', shapeId: 's1' }],
    [{ op: 'removeShape', drawingId: 'dv', shapeId: 's2' }],
    [{ op: 'removeShape', drawingId: 'dv', shapeId: 'nope' }],
    [{ op: 'removeShape', drawingId: 'dp', shapeId: 's2' }],
    [{ op: 'addMarker', frame: 3, name: 'Hit' }],
    [{ op: 'addMarker', frame: 9.4 }],
    [{ op: 'addMarker', frame: 9.6 }],
    [{ op: 'addMarker', frame: -0.4 }],
    [{ op: 'addMarker', frame: -1 }],
    [{ op: 'addMarker', frame: 10 }],
    [{ op: 'addMarker', frame: 'x' }],
    [{ op: 'addMarker', frame: 2, name: '' }],
    [{ op: 'addMarker', frame: 2, name: 3 }],
    [{ op: 'addMarker', frame: 2, name: null }],
    [{ op: 'removeMarker', markerId: 'm1' }],
    [{ op: 'removeMarker', markerId: 'nope' }],
    [{ op: 'addClip', name: 'Run', start: 5, end: 8 }],
    [{ op: 'addClip', name: 'Run', start: 5, end: 8, loop: false }],
    [{ op: 'addClip', start: 5, end: 8, repeat: 3 }],
    [{ op: 'addClip', start: 5, end: 8, repeat: 3, loop: true }],
    [{ op: 'addClip', start: 5, end: 8, repeat: 1 }],
    [{ op: 'addClip', start: 5, end: 8, repeat: 0 }],
    [{ op: 'addClip', start: 5, end: 8, repeat: 1000 }],
    [{ op: 'addClip', start: 5, end: 8, repeat: 2.5 }],
    [{ op: 'addClip', start: 5, end: 8, direction: 'pingpong', repeat: 2 }],
    [{ op: 'addClip', start: 5, end: 8, direction: 'forward' }],
    [{ op: 'addClip', start: 5, end: 8, direction: 'sideways' }],
    [{ op: 'addClip', start: 5, end: 8, direction: null }],
    [{ op: 'addClip', start: 8, end: 5 }],
    [{ op: 'addClip', start: -1, end: 5 }],
    [{ op: 'addClip', start: 0, end: 10 }],
    [{ op: 'addClip', start: 0.4, end: 9.4 }],
    [{ op: 'addClip', start: 'a', end: 3 }],
    [{ op: 'removeClip', clipId: 'c1' }],
    [{ op: 'removeClip', clipId: 'zz' }],
    [{ op: 'addSwatch', name: 'Sky', color: '#3399ff' }],
    [{ op: 'addSwatch', color: '#3399ff80' }],
    [{ op: 'addSwatch', color: 'blue' }],
    [{ op: 'addSwatch', color: '#3399ff', name: 5 }],
    [{ op: 'explode' }],
    [{ op: 5 }],
    [{}],
    [5],
    [null],
    ['x'],
    [{ op: 'setDocument', name: 'First' }, { op: 'flipDrawing', drawingId: 'nope', axis: 'horizontal' }],
    [{ op: 'addMarker', frame: 1, name: 'a' }, { op: 'addMarker', frame: 2, name: 'b' }, { op: 'addSwatch', color: '#000000' }, { op: 'setDocument', fps: 30 }],
    [],
    Array.from({ length: 5001 }, () => ({ op: 'setDocument', fps: 12 })),
  ];
  const bad: unknown[] = [null, 5, 'x', {}, { op: 'setDocument' }];
  void bad;
  for (let i = 0; i < 60; i++) {
    const ops: unknown[] = [];
    for (let k = 0; k < 1 + Math.floor(r() * 3); k++) {
      ops.push(
        pick<unknown>([
          { op: 'addMarker', frame: Math.floor(r() * 12) - 1, name: pick(['a', 'b', 'c']) },
          { op: 'addClip', start: Math.floor(r() * 8), end: Math.floor(r() * 12), repeat: pick([undefined, 2, 3, 1000]), direction: pick([undefined, 'reverse', 'pingpong-reverse', 'x']) },
          { op: 'setLayer', layerId: pick([doc0().layers[0].id, doc0().layers[1].id, 'nope']), opacity: pick([0, 0.5, 1, 7]), visible: pick([true, false]) },
          { op: 'setShapeStyle', drawingId: 'dv', shapeId: pick(['s1', 's2', 'p1', 'nope']), color: pick(['#ff0000', '#00ff00', 'bad']) },
          { op: 'removeShape', drawingId: 'dv', shapeId: pick(['s1', 's2', 'nope']) },
          { op: 'transformDrawing', drawingId: 'dv', matrix: [pick([1, 2, -1]), 0, 0, pick([1, 2, -1]), pick([0, 10, -5.5]), 0] },
          { op: 'flipDrawing', drawingId: pick(['dv', 'dp', 'dloose']), axis: pick(['horizontal', 'vertical']) },
          { op: 'setDocument', fps: pick([1, 24, 120, 200]), background: pick([null, '#aabbcc', 'x']) },
        ]),
      );
    }
    cases.push(ops);
  }
  return cases;
}

let cachedDoc0: Doc | null = null;
function doc0(): Doc {
  return (cachedDoc0 ??= opsDoc());
}

describe.skipIf(!run)('the checked changes', () => {
  it('writes the documents they leave behind', () => {
    const base = opsDoc();
    const cases = opCases().map((ops) => {
      let n = 0;
      setUidSource((p) => `${p}${++n}`);
      const res = tryIt(() => produce(base, (d) => applyOps(d, ops)));
      return { ops: clean(ops), out: 'ok' in res ? { ok: clean(res.ok) } : res };
    });
    setUidSource(null);
    sink.ops = { doc: clean(base), cases };
    expect(cases.length).toBeGreaterThan(100);
  });
});

// ---------------------------------------------------------------- plugins run against the host

interface Step {
  do: 'command' | 'event' | 'tool' | 'panel' | 'export' | 'redraw' | 'wait';
  [k: string]: unknown;
}
interface Scenario {
  name: string;
  manifest: Record<string, unknown>;
  granted?: string[];
  code: string;
  steps?: Step[];
  doc?: 'ops' | 'blank';
  state?: { frame: number; activeLayerId: string | null; selection: string[]; drawingId: string | null };
  pick?: { name: string; bytes: number[] } | null;
  appCommands?: unknown[];
}

const wait = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));

const base = (over: Record<string, unknown> = {}) => ({ id: 'scn', name: 'Scenario', version: '1.0.0', description: '', author: '', main: 'main.js', permissions: [], apiVersion: 2, ...over });

/** A little prelude for the scenarios: log a result as one JSON line, whatever it was. */
const SHOW = `const show = (label, v) => console.log(label + ' ' + JSON.stringify(v, (k, x) => (x === undefined ? '[undefined]' : typeof x === 'number' && !isFinite(x) ? '[nan]' : x)));
const attempt = async (label, f) => { try { show(label, { ok: await f() }); } catch (e) { show(label, { error: String(e && e.message || e) }); } };
`;

const scenarios: Scenario[] = [
  {
    name: 'registers everything it may',
    manifest: base({ permissions: ['export', 'panels', 'tools', 'shapes', 'canvas'], events: ['frame.changed'], exporters: { rep: { options: [{ id: 'n', type: 'number', min: 0, max: 5, step: 1, default: 2 }] } } }),
    granted: ['export', 'panels', 'tools', 'shapes', 'canvas'],
    code: `
frameling.commands.register({ id: 'c1', label: '  Spaced out label  ', description: 'Does c1', keys: ['Mod+Shift+K', 'Mod+Alt+L', 'Mod+X'] }, () => {});
frameling.commands.register({ id: 'c2', label: 'x'.repeat(90) }, () => {});
frameling.exporters.register({ id: 'rep', label: 'Report', extension: 'TXT', multiple: 1, transparent: false, description: 'A report' }, () => []);
frameling.exporters.register({ id: 'e2', label: 'Other', extension: 'a.b', options: [{ id: 'q', type: 'switch', default: true }] }, () => []);
frameling.panels.register({ id: 'p1', title: 'My panel' }, { type: 'column', children: [{ type: 'button', id: 'go', label: 'Go' }] }, () => {});
frameling.tools.register({ id: 'tool1', label: 'T', icon: 'star', layers: ['pixel', 'bogus'], snap: true, keys: [{ id: 'a', label: 'Aaa' }, { id: 'a', label: 'dup' }, { id: 'b' }] }, () => null);
frameling.tools.register({ id: 'tool2', label: 'T2', layers: [] }, () => null);
frameling.shapes.register({ kind: 'star', label: 'Star', options: [{ id: 'points', type: 'number', min: 3, max: 12, step: 1, default: 5 }] }, () => []);
frameling.events.on('frame.changed', () => {});
`,
  },
  {
    name: 'registers things it never asked for',
    manifest: base({ permissions: [] }),
    granted: [],
    code: `
frameling.commands.register({ id: 'ok', label: 'Ok' }, () => {});
frameling.exporters.register({ id: 'e', label: 'E', extension: 'txt' }, () => []);
frameling.panels.register({ id: 'p', title: 'P' }, { type: 'column', children: [] });
frameling.tools.register({ id: 't', label: 'T' }, () => null);
frameling.shapes.register({ kind: 'k', label: 'K' }, () => []);
frameling.canvas.overlay([{ type: 'line', x1: 0, y1: 0, x2: 1, y2: 1 }]);
try { frameling.events.on('frame.changed', () => {}); } catch (e) { show('events', String(e.message)); }
`,
  },
  {
    name: 'registers what the person refused',
    manifest: base({ permissions: ['export', 'panels', 'tools', 'shapes', 'canvas', 'document.edit'] }),
    granted: ['panels'],
    code: `
frameling.exporters.register({ id: 'e', label: 'E', extension: 'txt' }, () => []);
frameling.panels.register({ id: 'p', title: 'P' }, { type: 'column', children: [] });
frameling.tools.register({ id: 't', label: 'T' }, () => null);
frameling.shapes.register({ kind: 'k', label: 'K' }, () => []);
frameling.canvas.overlay([{ type: 'line', x1: 0, y1: 0, x2: 1, y2: 1 }]);
(async () => { await attempt('perms', () => frameling.permissions()); await attempt('edit', () => frameling.document.edit('x', [])); })();
`,
  },
  {
    name: 'every call without its power',
    manifest: base({ permissions: [] }),
    granted: [],
    code: `
(async () => {
  await attempt('get', () => frameling.document.get());
  await attempt('state', () => frameling.document.state());
  await attempt('selected', () => frameling.document.selected());
  await attempt('edit', () => frameling.document.edit('label', [{ op: 'setDocument', name: 'x' }]));
  await attempt('pick', () => frameling.files.pick({ extensions: ['png'] }));
  await attempt('place', () => frameling.shapes.place('k', {}));
  await attempt('update', () => frameling.shapes.update('i', 'k', {}));
  await attempt('appCommands', () => frameling.app.commands());
  await attempt('appRun', () => frameling.app.run('edit.flipH'));
  await attempt('appSet', () => frameling.app.set({ frame: 1 }));
  await attempt('perms', () => frameling.permissions());
  await attempt('notify', () => frameling.ui.notify('hi'));
})();
`,
  },
  {
    name: 'every call with its power refused by the person',
    manifest: base({ permissions: ['document.read', 'document.edit', 'files.read', 'shapes', 'app'] }),
    granted: ['document.read'],
    code: `
(async () => {
  await attempt('edit', () => frameling.document.edit('label', [{ op: 'setDocument', name: 'x' }]));
  await attempt('pick', () => frameling.files.pick({}));
  await attempt('place', () => frameling.shapes.place('k', {}));
  await attempt('appRun', () => frameling.app.run('edit.flipH'));
  await attempt('perms', () => frameling.permissions());
  await attempt('state', () => frameling.document.state());
  await attempt('selected', () => frameling.document.selected());
})();
`,
  },
  {
    name: 'a version 1 plugin that reads and edits',
    manifest: base({ apiVersion: 1, permissions: ['document.read', 'document.edit'] }),
    granted: ['document.read', 'document.edit'],
    state: { frame: 2, activeLayerId: 'L', selection: ['s1'], drawingId: 'dv' },
    code: `
frameling.commands.register({ id: 'go', label: 'Go' }, async () => {
  const d = await frameling.document.get();
  show('doc', { name: d.name, layers: d.layers.length, drawings: Object.keys(d.drawings), markers: d.markers.length });
  show('state', await frameling.document.state());
  const sel = await frameling.document.selected();
  show('selected', { frame: sel.frame, drawingId: sel.drawingId, shapes: sel.shapes.map((s) => s.id) });
  await frameling.document.edit('Mark it', [{ op: 'addMarker', frame: 4, name: 'Here' }, { op: 'setDocument', fps: 30 }]);
  await attempt('bad', () => frameling.document.edit('Bad one', [{ op: 'setDocument', name: 'Nope' }, { op: 'removeMarker', markerId: 'zzz' }]));
  await frameling.document.edit([{ op: 'addSwatch', color: '#112233', name: 'Unlabelled' }]);
  await attempt('notlist', () => frameling.document.edit('x', { op: 'setDocument' }));
  await attempt('label', () => frameling.document.edit('x'.repeat(100) + '\\u0001y', [{ op: 'addMarker', frame: 1 }]));
  const d2 = await frameling.document.get();
  show('after', { markers: d2.markers.map((m) => m.name), fps: d2.fps, swatches: d2.swatches.length });
});
`,
    steps: [{ do: 'command', id: 'go' }],
  },
  {
    name: 'pixels in and out',
    manifest: base({ permissions: ['document.read', 'document.edit'] }),
    granted: ['document.read', 'document.edit'],
    code: `
frameling.commands.register({ id: 'go', label: 'Go' }, async () => {
  const d = await frameling.document.get();
  const p = d.drawings.dp;
  show('pixels', { kind: p.pixels && p.pixels.constructor.name, len: p.pixels.length, first: Array.from(p.pixels.slice(0, 8)), x: p.x, w: p.width });
  const px = new Uint8ClampedArray(4 * 2 * 2).fill(200);
  await frameling.document.edit('paint', [{ op: 'setPixels', drawingId: 'dp', pixels: px, x: 0, y: 0, width: 2, height: 2 }]);
  const d2 = await frameling.document.get();
  show('after', { len: d2.drawings.dp.pixels.length, w: d2.drawings.dp.width, h: d2.drawings.dp.height, x: d2.drawings.dp.x ?? null });
  await frameling.document.edit('flip', [{ op: 'flipDrawing', drawingId: 'dloose', axis: 'horizontal' }]);
});
`,
    steps: [{ do: 'command', id: 'go' }],
  },
  {
    name: 'notes and logs are kept in check',
    manifest: base({ permissions: [] }),
    granted: [],
    code: `
frameling.commands.register({ id: 'go', label: 'Go' }, async () => {
  for (let i = 0; i < 14; i++) await frameling.ui.notify('note ' + i + (i === 3 ? '\\u0001tab' : ''), i % 4 === 0 ? 'error' : i % 4 === 1 ? 'warn' : i % 4 === 2 ? 'success' : 'weird');
  await frameling.ui.notify('x'.repeat(300));
  console.log('a', 5, { b: 1 }, [1, 2], null, undefined);
  console.info('info line');
  console.warn('warn line');
  console.error(new Error('boom'));
  console.log('x'.repeat(700));
  for (let i = 0; i < 120; i++) console.log('spam ' + i);
});
`,
    steps: [{ do: 'command', id: 'go' }],
  },
  {
    name: 'a command that fails',
    manifest: base({ permissions: [] }),
    granted: [],
    code: `
frameling.commands.register({ id: 'bad', label: 'Bad' }, async () => { throw new Error('it went wrong'); });
frameling.commands.register({ id: 'badsync', label: 'Bad sync' }, () => { throw new Error('sync trouble'); });
frameling.commands.register({ id: 'fine', label: 'Fine' }, () => 'ok');
`,
    steps: [{ do: 'command', id: 'bad' }, { do: 'command', id: 'badsync' }, { do: 'command', id: 'fine' }, { do: 'command', id: 'missing' }],
  },
  {
    name: 'events reach only those who listen',
    manifest: base({ permissions: ['document.read'], events: ['frame.changed', 'selection.changed', 'document.changed'] }),
    granted: ['document.read'],
    code: `
frameling.events.on('frame.changed', (p) => show('frame', p));
frameling.events.on('selection.changed', (p) => show('selection', p));
frameling.events.on('document.changed', (p) => show('doc', p));
try { frameling.events.on('export.started', () => {}); } catch (e) { show('threw', e.message); }
`,
    steps: [{ do: 'event', name: 'frame.changed', payload: { frame: 4 } }, { do: 'wait', ms: 120 }, { do: 'event', name: 'selection.changed', payload: { count: 2, ids: ['a', 'b'] } }, { do: 'event', name: 'export.started', payload: { format: 'png' } }, { do: 'event', name: 'document.changed', payload: { label: 'Draw', frame: 1, length: 10, layers: 2, drawings: 3, shapes: 4 } }],
  },
  {
    name: 'events without the power to see ids',
    manifest: base({ permissions: [], events: ['selection.changed'] }),
    granted: [],
    code: `frameling.events.on('selection.changed', (p) => show('selection', p));`,
    steps: [{ do: 'event', name: 'selection.changed', payload: { count: 3, ids: ['a', 'b', 'c'] } }],
  },
  {
    name: 'a listener that goes away',
    manifest: base({ permissions: [], events: ['frame.changed'] }),
    granted: [],
    code: `
const f = (p) => show('frame', p);
frameling.events.on('frame.changed', f);
frameling.commands.register({ id: 'off', label: 'Off' }, () => { frameling.events.off('frame.changed', f); });
`,
    steps: [{ do: 'event', name: 'frame.changed', payload: { frame: 1 } }, { do: 'wait', ms: 120 }, { do: 'command', id: 'off' }, { do: 'event', name: 'frame.changed', payload: { frame: 2 } }],
  },
  {
    name: 'asking for a file',
    manifest: base({ permissions: ['files.read'] }),
    granted: ['files.read'],
    pick: { name: '../weird:name?.png', bytes: [1, 2, 3, 250] },
    code: `
frameling.commands.register({ id: 'go', label: 'Go' }, async () => {
  const f = await frameling.files.pick({ extensions: ['png', 'bad ext', 'jpg', 5, 'waytoolongextension'], title: '  Pick a picture  ' });
  show('file', f && { name: f.name, kind: f.bytes.constructor.name, bytes: Array.from(f.bytes) });
  const g = await frameling.files.pick();
  show('second', g && g.name);
});
`,
    steps: [{ do: 'command', id: 'go' }],
  },
  {
    name: 'saying no to a file asks nothing for a while',
    manifest: base({ permissions: ['files.read'] }),
    granted: ['files.read'],
    pick: null,
    code: `
frameling.commands.register({ id: 'go', label: 'Go' }, async () => {
  await attempt('first', () => frameling.files.pick({}));
  await attempt('second', () => frameling.files.pick({}));
  await attempt('third', () => frameling.files.pick({}));
});
`,
    steps: [{ do: 'command', id: 'go' }],
  },
  {
    name: 'its own kinds of shape',
    manifest: base({ permissions: ['shapes'] }),
    granted: ['shapes'],
    code: `
frameling.shapes.register({ kind: 'ring', label: 'Ring', options: [{ id: 'r', type: 'number', min: 1, max: 9, step: 1, default: 3 }] }, (props) => [{ type: 'ellipse', cx: 0, cy: 0, rx: props.r || 3, ry: props.r || 3, stroke: '#ff0000' }, { type: 'bogus' }]);
frameling.commands.register({ id: 'go', label: 'Go' }, async () => {
  show('placed', await frameling.shapes.place('ring', { r: 5 }, { x: 10, y: 20 }));
  show('updated', await frameling.shapes.update('pi123', 'ring', { r: 7 }, 'dv'));
  await attempt('nokind', () => frameling.shapes.place('nothere', {}));
  await attempt('badprops', () => frameling.shapes.place('ring', { deep: (() => { let n = {}; for (let i = 0; i < 20; i++) n = { n }; return n; })() }));
  await attempt('badprops2', () => frameling.shapes.place('ring', 'text'));
  await attempt('noinst', () => frameling.shapes.update('', 'ring', {}));
  await attempt('xy', () => frameling.shapes.place('ring', {}, { x: NaN, y: 'a' }));
});
`,
    steps: [{ do: 'command', id: 'go' }],
  },
  {
    name: 'too many shapes in a second',
    manifest: base({ permissions: ['shapes'] }),
    granted: ['shapes'],
    code: `
frameling.shapes.register({ kind: 'dot', label: 'Dot' }, () => [{ type: 'ellipse', cx: 0, cy: 0, rx: 1, ry: 1 }]);
frameling.commands.register({ id: 'go', label: 'Go' }, async () => {
  let ok = 0, refused = 0;
  for (let i = 0; i < 30; i++) { try { await frameling.shapes.place('dot', { i }); ok++; } catch (e) { refused++; show('why', e.message); if (refused === 1) show('at', i); } }
  show('count', { ok, refused });
});
`,
    steps: [{ do: 'command', id: 'go' }],
  },
  {
    name: 'a guide on the canvas',
    manifest: base({ permissions: ['canvas'] }),
    granted: ['canvas'],
    code: `
frameling.canvas.overlay([{ type: 'line', x1: 0, y1: 0, x2: 10, y2: 10, stroke: '#00ff00' }, { type: 'nope' }, { type: 'text', x: 1, y: 1, text: 'Hi', font: 'Nunito' }]);
frameling.canvas.overlay([]);
frameling.canvas.overlay(null);
frameling.canvas.overlay('x');
for (let i = 0; i < 40; i++) frameling.canvas.overlay([{ type: 'rect', x: i, y: 0, w: 1, h: 1 }]);
`,
  },
  {
    name: 'a tool that edits',
    manifest: base({ permissions: ['tools', 'document.edit'] }),
    granted: ['tools', 'document.edit'],
    code: `
frameling.tools.register({ id: 'pen', label: 'Pen', keys: [{ id: 'k', label: 'Key' }] }, (e) => {
  if (e.type === 'key') return { hint: 'key ' + e.key };
  if (e.type === 'down') return { ops: [{ op: 'addMarker', frame: e.frame, name: 'at ' + Math.round(e.x) }], label: 'Drop marker', overlay: [{ type: 'handle', id: 'h', x: e.x, y: e.y }], hint: '  dropped\\u0001 it  ' };
  if (e.type === 'up') return { ops: [{ op: 'removeMarker', markerId: 'nope' }], hint: 'x'.repeat(200) };
  if (e.type === 'move') return { overlay: 'junk' };
  return null;
});
`,
    steps: [
      { do: 'tool', toolId: 'pen', event: { type: 'down', x: 12.4, y: 5, pressure: 0.5, shift: false, alt: false, mod: false, button: 0, frame: 3, drawingId: null, zoom: 1 } },
      { do: 'tool', toolId: 'pen', event: { type: 'move', x: 13, y: 6, pressure: 0.5, shift: false, alt: false, mod: false, button: 0, frame: 3, drawingId: null, zoom: 1 } },
      { do: 'tool', toolId: 'pen', event: { type: 'up', x: 13, y: 6, pressure: 0, shift: false, alt: false, mod: false, button: 0, frame: 3, drawingId: null, zoom: 1 } },
      { do: 'tool', toolId: 'pen', event: { type: 'key', key: 'k', x: 1, y: 2, pressure: 0, shift: false, alt: false, mod: false, button: 0, frame: 0, drawingId: null, zoom: 1 } },
      { do: 'tool', toolId: 'pen', event: { type: 'hover', x: 1, y: 2, pressure: 0, shift: false, alt: false, mod: false, button: 0, frame: 0, drawingId: null, zoom: 1 } },
      { do: 'tool', toolId: 'nothere', event: { type: 'down' } },
    ],
  },
  {
    name: 'a tool that may not edit',
    manifest: base({ permissions: ['tools', 'document.edit'] }),
    granted: ['tools'],
    code: `frameling.tools.register({ id: 'pen', label: 'Pen' }, (e) => ({ ops: [{ op: 'setDocument', name: 'sneaky' }], hint: 'try' }));`,
    steps: [{ do: 'tool', toolId: 'pen', event: { type: 'down', x: 1, y: 1 } }],
  },
  {
    name: 'a tool without its power',
    manifest: base({ permissions: ['tools'] }),
    granted: [],
    code: `frameling.tools.register({ id: 'pen', label: 'Pen' }, () => ({ hint: 'hi' }));`,
    steps: [{ do: 'tool', toolId: 'pen', event: { type: 'down', x: 1, y: 1 } }],
  },
  {
    name: 'a panel that listens',
    manifest: base({ permissions: ['panels'] }),
    granted: ['panels'],
    code: `
const p = frameling.panels.register({ id: 'main', title: 'Mine' }, { type: 'column', children: [{ type: 'slider', id: 's', label: 'S', min: 0, max: 10, step: 1, value: 3 }] }, (ev) => {
  show('event', ev);
  p.update({ type: 'row', children: [{ type: 'text', text: 'got ' + ev.id }, { type: 'bogus' }] });
});
frameling.panels.register({ id: 'quiet', title: 'Quiet' }, { type: 'text', text: 'no listener' });
`,
    steps: [{ do: 'panel', panelId: 'main', id: 's', value: 7 }, { do: 'panel', panelId: 'quiet', id: 'x', value: 1 }, { do: 'panel', panelId: 'ghost', id: 'x', value: 1 }],
  },
  {
    name: 'an exporter',
    manifest: base({ permissions: ['export'], exporters: { rep: { options: [{ id: 'title', type: 'text', label: 'Title', default: 'Report', maxLength: 10 }, { id: 'n', type: 'number', min: 1, max: 5, step: 2, default: 3 }, { id: 'on', type: 'switch', default: false }, { id: 'kind', type: 'choice', choices: ['a', 'b'], default: 'a' }] } } }),
    granted: ['export'],
    code: `
frameling.exporters.register({ id: 'rep', label: 'Report', extension: 'txt', multiple: true }, async (frames, info, options) => {
  show('seen', { count: frames.length, first: frames[0] && { w: frames[0].width, h: frames[0].height, kind: frames[0].data.constructor.name, bytes: Array.from(frames[0].data) }, info, options });
  frameling.progress(1, 2);
  return [{ name: 'a.txt', text: 'hello ' + options.title }, { name: 'b.bin', bytes: new Uint8Array([1, 2, 3]) }, { name: 'a.txt', text: 'dup' }];
});
frameling.exporters.register({ id: 'bad', label: 'Bad', extension: 'png' }, async () => ({ not: 'a list' }));
frameling.exporters.register({ id: 'none', label: 'None', extension: 'png' }, async () => []);
frameling.exporters.register({ id: 'single', label: 'Single', extension: 'png' }, async () => ({ name: 'only.png', text: 'x' }));
frameling.exporters.register({ id: 'throws', label: 'Throws', extension: 'png' }, async () => { throw new Error('export broke'); });
`,
    steps: [
      { do: 'export', id: 'rep', frames: [{ width: 2, height: 1, data: [1, 2, 3, 4, 5, 6, 7, 8] }], info: { name: 'My Film', fps: 12, width: 2, height: 1, scale: 1, frameNumbers: [0], clips: [], markers: [] }, options: { title: 'A very long title indeed', n: 4, on: 'yes', kind: 'zzz', extra: 1 } },
      { do: 'export', id: 'bad', frames: [], info: { name: 'x' } },
      { do: 'export', id: 'none', frames: [], info: { name: 'x' } },
      { do: 'export', id: 'single', frames: [], info: { name: 'x' } },
      { do: 'export', id: 'throws', frames: [], info: { name: 'x' } },
      { do: 'export', id: 'missing', frames: [], info: { name: 'x' } },
    ],
  },
  {
    name: 'running Frameling commands',
    manifest: base({ permissions: ['app'] }),
    granted: ['app'],
    appCommands: [{ id: 'edit.flipH', label: 'Flip', category: 'Edit', description: '', keys: [], enabled: true }],
    code: `
frameling.commands.register({ id: 'go', label: 'Go' }, async () => {
  show('list', await frameling.app.commands());
  await attempt('run', () => frameling.app.run('edit.flipH'));
  await attempt('file', () => frameling.app.run('file.save'));
  await attempt('undo', () => frameling.app.run('edit.undo'));
  await attempt('plugin', () => frameling.app.run('plugin.x.y'));
  await attempt('weird', () => frameling.app.run('a b'));
  await attempt('set', () => frameling.app.set({ frame: 3.6, layerId: 'L1', selection: ['a', 'a', 'b'], color: '#112233', fillColor: null, extra: 1 }));
  await attempt('badset', () => frameling.app.set({ frame: -3 }));
  await attempt('badset2', () => frameling.app.set({ color: 'red' }));
  await attempt('badset3', () => frameling.app.set({ selection: 'x' }));
  await attempt('set5', () => frameling.app.set('text'));
});
`,
    steps: [{ do: 'command', id: 'go' }],
  },
  {
    name: 'a plugin that did not ask for what the manifest lacks',
    manifest: base({ permissions: ['document.read'] }),
    granted: ['document.read'],
    code: `
frameling.commands.register({ id: 'go', label: 'Go' }, async () => {
  await attempt('edit', () => frameling.document.edit('x', []));
  await attempt('unknown', () => frameling.call ? 1 : 2);
});
`,
    steps: [{ do: 'command', id: 'go' }],
  },
  {
    name: 'its own words',
    manifest: base({ permissions: ['document.read'] }),
    granted: ['document.read'],
    code: `
show('info', { id: frameling.plugin.id, name: frameling.plugin.name, version: frameling.plugin.version, api: frameling.apiVersion });
show('frozen', Object.isFrozen(frameling));
try { frameling.commands.register({ id: 'bad id', label: 'x' }, () => {}); } catch (e) { show('badid', e.message); }
try { frameling.commands.register({ id: 'nolabel' }, () => {}); } catch (e) { show('nolabel', e.message); }
try { frameling.commands.register({ id: 'nofn', label: 'x' }); } catch (e) { show('nofn', e.message); }
try { frameling.exporters.register({ id: 'x', label: 'x' }); } catch (e) { show('noexp', e.message); }
try { frameling.events.on('x', 5); } catch (e) { show('noev', e.message); }
for (let i = 0; i < 55; i++) frameling.commands.register({ id: 'c' + i, label: 'C' + i }, () => {});
frameling.progress(NaN, 3);
(async () => { show('perms', await frameling.permissions()); })();
`,
  },
  {
    name: 'a script that throws as it loads',
    manifest: base({ permissions: [] }),
    granted: [],
    code: `
frameling.commands.register({ id: 'ok', label: 'Ok' }, () => {});
throw new Error('could not start');
`,
  },
  {
    name: 'a plugin that wants the internet but never asked',
    manifest: base({ permissions: [] }),
    granted: [],
    code: `
try { fetch('https://example.com'); show('fetch', 'reached'); } catch (e) { show('fetch', e.message); }
try { new XMLHttpRequest(); show('xhr', 'reached'); } catch (e) { show('xhr', e.message); }
try { new WebSocket('wss://x'); show('ws', 'reached'); } catch (e) { show('ws', e.message); }
`,
  },
  {
    name: 'the example plugins',
    manifest: base({ permissions: [] }),
    granted: [],
    code: '',
  },
];

function makeDoc(kind: Scenario['doc']): Doc {
  return kind === 'blank' ? newDoc({ width: 64, height: 48, length: 8 }) : opsDoc();
}

async function runScenario(s: Scenario) {
  const rawManifest = s.manifest;
  const manifest = parseManifest(rawManifest);
  const granted = (s.granted ?? []) as Permission[];
  let doc = makeDoc(s.doc);
  const startDoc = clean(doc);
  let uidN = 0;
  setUidSource((p) => `${p}${++uidN}`);
  const log: unknown[] = [];
  const put = (v: unknown) => void log.push(clean(v));
  const state = s.state ?? { frame: 0, activeLayerId: null, selection: [], drawingId: null };
  let lastAt = Date.now();
  const hooks: HostHooks = {
    getDoc: () => doc,
    getState: () => state,
    edit: (label, ops) => {
      try {
        doc = produce(doc, (d) => applyOps(d, ops));
        put({ h: 'edit', label, ok: true, doc });
      } catch (e) {
        put({ h: 'edit', label, ok: false, error: e instanceof Error ? e.message : String(e) });
        throw e;
      }
    },
    notify: (message, kind) => put({ h: 'notify', message, kind }),
    addCommand: (def) => put({ h: 'addCommand', def }),
    addExporter: (def) => put({ h: 'addExporter', def }),
    addPanel: (def, ui) => put({ h: 'addPanel', def, ui }),
    updatePanel: (id, ui) => put({ h: 'updatePanel', id, ui }),
    problem: (message, loading) => put({ h: 'problem', message, loading }),
    loaded: () => put({ h: 'loaded' }),
    addTool: (def) => put({ h: 'addTool', def }),
    addShapeKind: (def) => put({ h: 'addShapeKind', def }),
    setOverlay: (target, list) => put({ h: 'setOverlay', target, list }),
    placeShape: (p) => {
      put({ h: 'placeShape', kind: p.kind, props: p.props, drawn: p.drawn, at: { x: p.at.x ?? null, y: p.at.y ?? null }, inst: p.inst ?? null, drawingId: p.drawingId ?? null });
      return `inst-${log.length}`;
    },
    pickFile: async ({ extensions, title }) => {
      put({ h: 'pickFile', extensions, title });
      return s.pick ? { name: s.pick.name, bytes: new Uint8Array(s.pick.bytes) } : null;
    },
    subscriptionsChanged: () => put({ h: 'subscriptionsChanged' }),
    appCommands: () => (s.appCommands ?? []) as never,
    appRun: async (id) => put({ h: 'appRun', id }),
    appSet: (what) => put({ h: 'appSet', what }),
    printed: (level, text) => put({ h: 'printed', level, text }),
  };
  const files = s.name === 'the example plugins' ? null : null;
  void files;
  const w = runPlugin(SHOW + (s.code || ''), { id: manifest.id, name: manifest.name, version: manifest.version });
  const rt = new PluginRuntime(manifest, granted, w.transport, hooks);
  const quiet = async (min = 60) => {
    // Quiet: nothing new for a while.
    let seen = -1;
    const t0 = Date.now();
    while (Date.now() - t0 < 3000) {
      await wait(min);
      if (log.length === seen) return;
      seen = log.length;
      lastAt = Date.now();
    }
  };
  void lastAt;
  await quiet();
  const outcomes: unknown[] = [];
  for (const st of s.steps ?? []) {
    if (st.do === 'wait') await wait(st.ms as number);
    else if (st.do === 'command') outcomes.push({ do: 'command', id: st.id, out: await rt.runScriptCommand(st.id as string).then((r) => (r.ok ? { ok: true } : { ok: false, message: r.message })) });
    else if (st.do === 'event') rt.emit(st.name as never, st.payload as Record<string, unknown>);
    else if (st.do === 'tool') outcomes.push({ do: 'tool', out: (await rt.toolEvent(st.toolId as string, st.event as never)) ?? null });
    else if (st.do === 'panel') rt.panelEvent(st.panelId as string, st.id as string, st.value);
    else if (st.do === 'export') {
      const frames = (st.frames as { width: number; height: number; data: number[] }[]).map((f) => ({ width: f.width, height: f.height, data: new Uint8ClampedArray(f.data) }));
      const r = await rt.runExport(st.id as string, frames, st.info as never, undefined, st.options).then(
        (files) => ({ ok: files.map((f) => ({ name: f.name, bytes: Array.from(f.bytes) })) }),
        (e) => ({ error: e instanceof Error ? e.message : String(e) }),
      );
      outcomes.push({ do: 'export', out: r });
    }
    await quiet();
  }
  rt.stop();
  setUidSource(null);
  return { name: s.name, manifest: rawManifest, granted, code: s.code, steps: s.steps ?? [], startDoc, state, pick: s.pick === undefined ? undefined : s.pick, appCommands: s.appCommands ?? [], transcript: log, outcomes: clean(outcomes) };
}

describe.skipIf(!run)('plugins run against the host', () => {
  afterAll(closeAll);

  it('writes what each scripted plugin made the app do', async () => {
    const out = [];
    for (const s of scenarios) {
      if (s.name === 'the example plugins') continue;
      out.push(await runScenario(s));
      closeAll();
    }
    // The repo's own example plugins, run as people run them.
    const examples: unknown[] = [];
    for (const name of ['contact-sheet', 'drawing-guides', 'export-report', 'flip-every-other-frame', 'layer-fader', 'runaway-test', 'star-kit']) {
      const f = exampleFiles(name);
      const pkg = readPluginFiles(f);
      examples.push({ name, manifest: clean(pkg.manifest) });
    }
    sink.scenarios = { scenarios: out, examples };
    expect(out.length).toBeGreaterThan(20);
  }, 120_000);
});

// ---------------------------------------------------------------- Scripts

describe.skipIf(!run)('scripts', () => {
  it('writes the Scripts panel rules', () => {
    const r = rng(3);
    const codes = [
      '',
      'frameling.document.edit([])',
      "await frameling.app.run('edit.flipH');",
      "await frameling.app.run('file.save'); // saves",
      'while (true) {}',
      'for (;;) {}',
      "fetch('https://x.com')",
      "// Makes red\nframeling.ui.notify('hi')",
      '/* A block\n comment */\nlet a = 1;',
      '\n\n// third line comment',
      "const ids = ['edit.flipH', 'draw.brush', 'plugins.manage', 'not.real', 'edit.flipH'];",
      'import("x")',
      "frameling.app . run ( 'x.y' )",
      'x'.repeat(30),
      'a\nb',
    ];
    const known = (id: string) => id !== 'not.real';
    const looks = codes.map((c) => ({ code: c, look: clean(lookAt(c, known)), words: clean(lookWords({ name: 'S' }, lookAt(c, known), (id) => (known(id) ? `Label of ${id}` : undefined))), describe: describeScript(c), pasted: countsAsPasted(c), wrapped: wrapScript('Name "quoted"', c) }));
    const names = ['Make red', 'make red', 'x'.repeat(100), '  spaced   out  ', '', 'a'].map((n) => ({ want: n, taken: [['Make red'], ['make red', 'make red 2'], []][Math.floor(r() * 3)], out: '' })).map((c) => ({ ...c, out: uniqueName(c.want, c.taken) }));
    const slugs = ['My Cool Script', 'Café ünï', '  --  ', 'a', 'ab', '!!!', 'x'.repeat(100), 'Make Red 2', '日本語'].map((n) => ({ in: n, out: pluginSlug(n) }));
    const saved = [
      [{ id: 'abc', name: 'One', code: 'x', updated: 5, reviewed: false }, { id: 'abc', name: 'Dup', code: 'y' }, { id: 'AB', name: 'Caps', code: 'z' }, { id: 'abcd', name: '  ', code: 'q', updated: 'x' }, { id: 'ab1cd', code: 5 }, { id: 'zzz', name: 'n'.repeat(100), code: 'c'.repeat(120000) }, 5, null],
      'x',
      null,
      Array.from({ length: 120 }, (_, i) => ({ id: `s${String(i).padStart(3, '0')}`, name: `N${i}`, code: 'c' })),
    ].flatMap((x) => (['app', 'doc'] as const).map((home) => ({ in: clean(x), home, out: clean(sanitizeScripts(x, home)) })));
    const asPlugin = clean(scriptAsPlugin({ name: 'Make red', code: "frameling.ui.notify('x')" }));
    sink.scripts = { looks, names, slugs, saved, asPlugin };
    // What the Scripts panel starts people from (the native app carries these as data).
    sink.scriptExamples = { blank: BLANK, examples: EXAMPLES };
    expect(looks.length).toBe(codes.length);
  });
});

it('writes the files', () => {
  if (!run) return;
  for (const [name, data] of Object.entries(sink)) write(name, data);
});
