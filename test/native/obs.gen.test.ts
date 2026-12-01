/**
 * Reference runs for going live with OBS in the native app, `native/crates/fl-stream/src/obs.rs` (and the worker in
 * `native/crates/fl-app/src/app/stream/obs.rs`). Written beside the inputs so `native/crates/fl-stream/tests/obs.rs` can be held to them:
 *
 *   obs.json.gz   parseObsAddress over many addresses, outputActive, classifyFailure, the rulebook (obsStep) over random walks,
 *                 obsLook, the status line, the Live pill (livePill) for every mix, and real conversations: today's ObsSession with
 *                 the real obs-websocket-js client against a pretend OBS server (with no password, the right one, the wrong one, none,
 *                 an old OBS, no OBS at all, an OBS that never answers), with every message each side sent.
 *
 * Only runs with NATIVE_GOLDENS=1:
 *   NATIVE_GOLDENS=1 npx vitest run test/native/obs.gen.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, expect, it } from 'vitest';
import { createRequire } from 'node:module';
import OBSWebSocket from 'obs-websocket-js/json';
import { createHash } from 'node:crypto';
import { OBS_START, classifyFailure, isLive, obsLook, obsStep, outputActive, parseObsAddress, retryDelay, type ObsEvent, type ObsLinkState, type ObsState } from '../../src/streamsafe/obsLogic';
import { ObsSession, type ObsClientLike, type ObsMessage } from '../../src/main/obsSession';
import { livePill } from '../../src/ui/liveState';

// The library has no types here, so it is loaded plainly.
/* eslint-disable @typescript-eslint/no-explicit-any */
const { WebSocketServer } = createRequire(__filename)('ws') as { WebSocketServer: any };
type Ws = any;

const OUT = join(__dirname, '../../native/goldens/obs');
const run = process.env.NATIVE_GOLDENS === '1';
const write = (name: string, value: unknown) => {
  mkdirSync(OUT, { recursive: true });
  writeFileSync(join(OUT, name), gzipSync(Buffer.from(JSON.stringify(value)), { level: 9 }));
};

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

// The status line lives in a React file (ObsPanel.tsx), so its words are copied here; the Rust side is held to them, and the
// test below checks the copy against the file's text so it can't drift.
function statusLine(s: ObsState): string {
  switch (s.link) {
    case 'off':
      return 'Off. Frameling is not looking for OBS.';
    case 'connecting':
      return 'Looking for OBS...';
    case 'waiting':
      return 'OBS is not running, or its WebSocket server is off. That is fine: Frameling keeps looking quietly.';
    case 'password':
      return 'OBS wants a password. Type it below.';
    case 'address':
      return 'That address does not work. Try localhost:4455.';
    case 'connected':
      return isLive(s) ? (s.streaming ? 'Connected. OBS is streaming, so Stream-safe is on.' : 'Connected. OBS is recording, so Stream-safe is on.') : 'Connected to OBS.';
  }
}

const ADDRESSES = [
  'localhost', 'localhost:4455', 'LOCALHOST:4456', '  localhost:4455  ', 'ws://localhost:4455', 'WSS://localhost', 'ws://localhost:4455/', 'localhost:4455///', '127.0.0.1', '127.0.0.1:1',
  '127.0.0.1:65535', '127.0.0.1:65536', '127.0.0.1:0', '127.1.2.3:99', '10.0.0.5', '192.168.1.20', '192.168.1.20:4456', '192.169.1.20', '172.16.0.1', '172.31.255.255', '172.32.0.1',
  '172.15.0.1', '169.254.10.10', '169.253.10.10', '256.1.1.1', '1.2.3', '1.2.3.4.5', '8.8.8.8', '8.8.8.8:4455', 'pc.local', 'pc.local:4456', 'ws://pc.local:4456', '.local', 'a.local',
  'PC.LOCAL', 'example.com', 'example.com:4455', 'obs.example.com', '[::1]', '[::1]:4460', '::1', '::1:4455', '[fe80::1]', '[fe80::1]:99', 'fe80::1', '[fd12:3456::1]:4455', 'fc00::1',
  'fd00:abcd::5', 'fb00::1', '[2001:db8::1]', '[2001:db8::1]:4455', '[]', '[]:4455', '[::1', '::1]', '[::1]:', '[::1]:abc', '[::1]x', '', '   ', 'ws://', 'ws:///', ':4455', ':', 'localhost:',
  'localhost:abc', 'localhost:44 55', 'localhost:-1', 'localhost:+1', 'localhost:4455:1', 'local host', 'local\thost', 'localhost/path', 'localhost?x=1', 'localhost#top', 'user@localhost',
  'localhost:99999999999999999999999999', 'localhost:0004455', 'localhost:00000', 'localhost ', '﻿localhost', '\u0085localhost', 'localhost ', 'http://localhost', 'ftp://localhost',
  'ws://ws://localhost', 'LocalHost', '[LOCALHOST]', '[localhost]:4455', 'localhost.', 'xlocalhost', '10.0.0.1:4455:1', '010.000.000.001', '0010.0.0.1', '1000.0.0.1',
  '[10.0.0.1]', '[10.0.0.1]:4455', 'ws://[::1]:4455/', 'ws://[fe80::1%25eth0]', 'féd.local', 'ü.local', 'ſ.local',
];

const STATES = [
  'OBS_WEBSOCKET_OUTPUT_STARTING', 'OBS_WEBSOCKET_OUTPUT_STARTED', 'OBS_WEBSOCKET_OUTPUT_STOPPING', 'OBS_WEBSOCKET_OUTPUT_STOPPED', 'OBS_WEBSOCKET_OUTPUT_RECONNECTING',
  'OBS_WEBSOCKET_OUTPUT_RECONNECTED', 'OBS_WEBSOCKET_OUTPUT_PAUSED', 'OBS_WEBSOCKET_OUTPUT_RESUMED', 'OBS_WEBSOCKET_OUTPUT_UNKNOWN', '', 'nonsense', 'obs_websocket_output_started',
];

const FAILURES: { code?: unknown; message?: unknown }[] = [
  { code: 4009 }, { code: 4009, message: 'x' }, { message: 'Authentication failed.' }, { message: 'authentication FAILED' }, { code: 4010 }, { code: 4011, message: 'Session invalidated' },
  { code: 4000 }, { code: 3999 }, { code: 4012 }, { code: 5000 }, { code: 1000 }, { code: 1006, message: '' }, { code: 'ECONNREFUSED' }, { code: 'ETIMEDOUT', message: 'No answer from OBS.' },
  { message: 'connect ECONNREFUSED 127.0.0.1:4455' }, {}, { code: -1, message: 'Server sent no subprotocol' }, { code: 4009.5 }, { code: null, message: null },
];

const LINKS: ObsLinkState[] = ['off', 'connecting', 'connected', 'waiting', 'password', 'address'];

function events(r: () => number): ObsEvent {
  const pick = <T,>(xs: T[]): T => xs[Math.floor(r() * xs.length)];
  switch (Math.floor(r() * 10)) {
    case 0:
      return { t: 'enable' };
    case 1:
      return { t: 'disable' };
    case 2:
      return { t: 'retry' };
    case 3:
      return { t: 'connected', streaming: r() < 0.4, recording: r() < 0.3 };
    case 4:
      return { t: 'failed', why: pick(['unreachable', 'password', 'refused', 'address'] as const) };
    case 5:
      return { t: 'closed' };
    case 6:
    case 7:
      return { t: 'output', kind: pick(['stream', 'record'] as const), active: r() < 0.55 };
    default:
      return { t: 'safe', on: r() < 0.5 };
  }
}

// ---------------------------------------------------------------------------------------------- a pretend OBS

interface Scenario {
  name: string;
  /** Password the pretend OBS wants, with the salt and challenge it hands out. None means no password. */
  auth?: { password: string; salt: string; challenge: string };
  /** What the person typed ('' for none). */
  typed: string;
  streaming?: boolean;
  recording?: boolean;
  /** Messages the server pushes after the session is up, in order. */
  push?: { eventType: string; eventData: unknown }[];
  /** Close the line after the pushes (code, reason), or fail the Identify with this close instead of answering. */
  closeAfter?: { code: number; reason: string };
  onIdentify?: 'answer' | 'close4010' | 'silent';
  noServer?: boolean;
  timeoutMs?: number;
}

const sha = (s: string) => createHash('sha256').update(s).digest('base64');
const answerFor = (a: { password: string; salt: string; challenge: string }) => sha(sha(a.password + a.salt) + a.challenge);

const SALT = 'lM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=';
const CHALLENGE = '+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeYcTNS3PDaeY=';
const state = (s: string, a: boolean) => ({ outputActive: a, outputState: s });

const SCENARIOS: Scenario[] = [
  {
    name: 'no password, then streaming starts and stops and OBS goes away',
    typed: '',
    push: [
      { eventType: 'StreamStateChanged', eventData: state('OBS_WEBSOCKET_OUTPUT_STARTING', true) },
      { eventType: 'StreamStateChanged', eventData: state('OBS_WEBSOCKET_OUTPUT_STARTED', true) },
      { eventType: 'RecordStateChanged', eventData: { ...state('OBS_WEBSOCKET_OUTPUT_STARTED', true), outputPath: '/home/secret/v.mkv' } },
      { eventType: 'StreamStateChanged', eventData: state('OBS_WEBSOCKET_OUTPUT_STOPPING', true) },
      { eventType: 'StreamStateChanged', eventData: state('OBS_WEBSOCKET_OUTPUT_STOPPED', false) },
      { eventType: 'RecordStateChanged', eventData: state('OBS_WEBSOCKET_OUTPUT_STOPPED', false) },
      { eventType: 'StreamStateChanged', eventData: { outputActive: true } },
      { eventType: 'StreamStateChanged', eventData: { outputActive: false } },
      { eventType: 'StreamStateChanged', eventData: {} },
      { eventType: 'StreamStateChanged', eventData: state('OBS_WEBSOCKET_OUTPUT_RECONNECTING', true) },
      { eventType: 'RecordStateChanged', eventData: state('OBS_WEBSOCKET_OUTPUT_PAUSED', true) },
      { eventType: 'RecordStateChanged', eventData: state('OBS_WEBSOCKET_OUTPUT_RESUMED', true) },
      { eventType: 'CurrentProgramSceneChanged', eventData: { sceneName: 'Main' } },
    ],
    closeAfter: { code: 1001, reason: 'going away' },
  },
  { name: 'already on air and recording when Frameling arrives', typed: '', streaming: true, recording: true },
  { name: 'already on air only', typed: '', streaming: true },
  { name: 'a password, the right one', typed: 'supersecretpassword', auth: { password: 'supersecretpassword', salt: SALT, challenge: CHALLENGE } },
  { name: 'a password with symbols and accents', typed: 'päss wörd ☃ +/=', auth: { password: 'päss wörd ☃ +/=', salt: SALT, challenge: CHALLENGE } },
  { name: 'a password, the wrong one', typed: 'nope', auth: { password: 'supersecretpassword', salt: SALT, challenge: CHALLENGE } },
  { name: 'a password wanted and none typed', typed: '', auth: { password: 'supersecretpassword', salt: SALT, challenge: CHALLENGE } },
  { name: 'a password typed but OBS wants none', typed: 'extra' },
  { name: 'an OBS that refuses this protocol version', typed: '', onIdentify: 'close4010' },
  { name: 'an OBS that never answers', typed: '', onIdentify: 'silent', timeoutMs: 400 },
  { name: 'no OBS at all', typed: '', noServer: true },
];

interface Convo {
  name: string;
  typed: string;
  /** Every message the client sent, with request ids made plain (r1, r2...). */
  client: unknown[];
  /** Every message the server sent, in order, as text. */
  server: string[];
  result: unknown;
  emitted: ObsMessage[];
}

async function converse(sc: Scenario): Promise<Convo> {
  const client: unknown[] = [];
  const server: string[] = [];
  const emitted: ObsMessage[] = [];
  let wss: any = null;
  let port = 1; // nothing listens on port 1
  let sock: Ws | null = null;
  const send = (s: Ws, m: unknown) => {
    const text = JSON.stringify(m);
    server.push(text);
    s.send(text);
  };
  if (!sc.noServer) {
    wss = new WebSocketServer({ port: 0, host: '127.0.0.1', handleProtocols: (p: Set<string>) => (p.has('obswebsocket.json') ? 'obswebsocket.json' : false) });
    await new Promise<void>((ok) => wss!.once('listening', () => ok()));
    port = (wss.address() as { port: number }).port;
    wss.on('connection', (s: Ws) => {
      sock = s;
      send(s, { op: 0, d: { obsWebSocketVersion: '5.5.4', rpcVersion: 1, ...(sc.auth ? { authentication: { challenge: sc.auth.challenge, salt: sc.auth.salt } } : {}) } });
      s.on('message', (raw: unknown) => {
        const m = JSON.parse(String(raw));
        client.push(m);
        if (m.op === 1) {
          if (sc.onIdentify === 'silent') return;
          if (sc.onIdentify === 'close4010') return void s.close(4010, 'Unsupported RPC version');
          if (sc.auth && m.d.authentication !== answerFor(sc.auth)) return void s.close(4009, 'Authentication failed.');
          send(s, { op: 2, d: { negotiatedRpcVersion: m.d.rpcVersion } });
        } else if (m.op === 6) {
          const stream = m.d.requestType === 'GetStreamStatus';
          const on = !!(stream ? sc.streaming : sc.recording);
          send(s, { op: 7, d: { requestType: m.d.requestType, requestId: m.d.requestId, requestStatus: { result: true, code: 100 }, responseData: { outputActive: on, outputState: on ? 'OBS_WEBSOCKET_OUTPUT_STARTED' : 'OBS_WEBSOCKET_OUTPUT_STOPPED' } } });
        }
      });
    });
  }
  const session = new ObsSession({ make: () => new OBSWebSocket() as unknown as ObsClientLike, emit: (m) => emitted.push(m), timeoutMs: sc.timeoutMs });
  session.setPassword(sc.typed);
  const result = await session.connect(`127.0.0.1:${port}`);
  if ((result as { ok: boolean }).ok && sock) {
    for (const p of sc.push ?? []) {
      send(sock, { op: 5, d: { eventType: p.eventType, eventIntent: 64, eventData: p.eventData } });
      await new Promise((ok) => setTimeout(ok, 15));
    }
    if (sc.closeAfter) (sock as Ws).close(sc.closeAfter.code, sc.closeAfter.reason);
    await new Promise((ok) => setTimeout(ok, 120));
  }
  await session.disconnect();
  await new Promise<void>((ok) => (wss ? wss.close(() => ok()) : ok()));
  // Plain request ids: r1, r2... in the order they were first used.
  const ids = new Map<string, string>();
  const plain = (id: string) => {
    if (!ids.has(id)) ids.set(id, `r${ids.size + 1}`);
    return ids.get(id)!;
  };
  const fixClient = client.map((m) => {
    const c = JSON.parse(JSON.stringify(m));
    if (c.d?.requestId) c.d.requestId = plain(c.d.requestId);
    return c;
  });
  const fixServer = server.map((t) => {
    const m = JSON.parse(t);
    if (m.d?.requestId) m.d.requestId = plain(m.d.requestId);
    return JSON.stringify(m);
  });
  return { name: sc.name, typed: sc.typed, client: fixClient, server: fixServer, result, emitted };
}

describe('native obs goldens', () => {
  it('the status line copy matches ObsPanel.tsx', async () => {
    const { readFileSync } = await import('node:fs');
    const text = readFileSync(join(__dirname, '../../src/streamsafe/ObsPanel.tsx'), 'utf8');
    for (const l of LINKS) for (const streaming of [true, false]) for (const recording of [true, false]) expect(text).toContain(statusLine({ ...OBS_START, link: l, streaming, recording }));
  });

  (run ? it : it.skip)('writes obs.json.gz', async () => {
    const addresses = ADDRESSES.map((a) => ({ in: a, out: parseObsAddress(a) }));
    const states = STATES.map((s) => ({ in: s, out: outputActive(s) ?? null }));
    const failures = FAILURES.map((f) => ({ in: f, out: classifyFailure(f) }));
    const delays = [0, 1, 2, 3, 4, 5, 6, 9].map((n) => ({ in: n, out: retryDelay(n) }));

    // Random walks of events through the rulebook.
    const walks: { start: ObsState; steps: { ev: ObsEvent; state: ObsState; actions: unknown[] }[] }[] = [];
    const r = rng(2026);
    for (let w = 0; w < 240; w++) {
      let s: ObsState = w < 40 ? OBS_START : { link: LINKS[Math.floor(r() * 6)], streaming: r() < 0.3, recording: r() < 0.2, safe: r() < 0.4, owns: r() < 0.3, tries: Math.floor(r() * 7) };
      const start = s;
      const steps = [];
      for (let i = 0; i < 14; i++) {
        const ev = events(r);
        const out = obsStep(s, ev);
        steps.push({ ev, state: out.state, actions: out.actions });
        s = out.state;
      }
      walks.push({ start, steps });
    }

    // Every link with every on-air mix: the look, the status line and the pill.
    const looks = [];
    for (const link of LINKS)
      for (const streaming of [false, true])
        for (const recording of [false, true])
          for (const safe of [false, true]) {
            const s: ObsState = { link, streaming, recording, safe, owns: false, tries: 2 };
            const pills = [];
            for (const audience of [false, true])
              for (const waiting of [0, 3]) pills.push({ audience, waiting, out: livePill({ audience, waiting, obs: s }) });
            looks.push({ state: s, look: obsLook(s), status: statusLine(s), pills });
          }

    const talks = [];
    for (const sc of SCENARIOS) talks.push(await converse(sc));

    // The challenge answer, for a handful of triples.
    const auths = [
      ['supersecretpassword', SALT, CHALLENGE],
      ['', SALT, CHALLENGE],
      ['päss ☃', 'salt', 'challenge'],
      ['a', 'b', 'c'],
      ['x'.repeat(200), SALT, CHALLENGE],
    ].map(([password, salt, challenge]) => ({ password, salt, challenge, out: sha(sha(password + salt) + challenge) }));

    write('obs.json.gz', { addresses, states, failures, delays, walks, looks, talks, auths, outputEvents: 1 << 6 });
    expect(talks.length).toBe(SCENARIOS.length);
  }, 60000);
});
