// @vitest-environment jsdom
/**
 * Reference runs for the second half of the native streaming logic, `native/crates/fl-stream`: Twitch (notices, kinds, links, the
 * EventSub line), the actions door, the stream overlay and Stream control's board. Written beside the inputs so
 * `native/crates/fl-stream/tests/stream2.rs` can be held to them:
 *
 *   twitch.json.gz   normaliseNotice, kinds, scopes, links (clean, match, payload, sample, starter), the approval address
 *   eventsub.json.gz whole sessions of the EventSub client with a pretend socket, clock and Twitch
 *   door.json.gz     handleDoorRequest over many requests, the say-lines, cleanVerdict and cleanList, the key rules
 *   overlay.json.gz  overlayText, cleanOverlayState, liveOverlay, withoutWords, the handler over many requests
 *   scrub.json.gz    kindOfPath, standInPath, scrubPathsAlways, hasPath
 *   board.json.gz    the tiles over many situations, the layout moves, privacy, the board's view and the private side
 *
 * It also writes the overlay's page (html, script, styles) into native/crates/fl-stream/data, so what OBS loads is today's page.
 * Only runs with NATIVE_GOLDENS=1:
 *   NATIVE_GOLDENS=1 npx vitest run test/native/stream2.gen.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, expect, it } from 'vitest';
import { cleanKinds, coveredKinds, isTwitchApprovalAddress, KIND_INFO, KINDS, normaliseNotice, scopesFor } from '../../src/shared/twitch';
import { EventSubClient, backoff, type SocketLike, type SubscribeOutcome } from '../../src/main/twitchEventSub';
import { cleanRules, matchRules, payloadFor, sampleEvent, starterRules, welcomePayload } from '../../src/twitch/rules';
import { looksLikeClientId } from '../../src/main/twitchSession';
import { handleDoorRequest, hostOk, keyFrom, sameKey, fromAWebPage } from '../../src/main/doorHandler';
import { cleanList, cleanVerdict, statusForVerdict } from '../../src/shared/streamDoor';
import { sayFor } from '../../src/shared/doorSay';
import { cleanOverlayState, emptyOverlay, liveOverlay, overlayText, overlayIsEmpty } from '../../src/shared/streamOverlay';
import { handleOverlayRequest, type OverlayAsset } from '../../src/main/overlayHandler';
import { privateWordsOf, withoutWords } from '../../src/main/overlayHub';
import { OVERLAY_CSS, OVERLAY_HTML, OVERLAY_JS } from '../../src/main/overlayPage';
import { hasPath, kindOfPath, scrubPathsAlways, standInPath } from '../../src/core/streamSafePure';
import { STOP_COMMAND, STOP_LABEL, TILES, QUIET, type Situation } from '../../src/streamboard/tiles';
import { bringBack, defaultLayout, moveOnto, moveTo, nudge, putAway, readLayout, resize, sameLayout, type Layout } from '../../src/streamboard/layout';
import { boardCovers, privacyLine, privacyOf } from '../../src/streamboard/privacy';
import { guessSide, jarSide, keepRead, outcomeWords, voteSide } from '../../src/streamboard/side';
import { pressPlan, promptView, whyNot } from '../../src/streamboard/model';
import { createRound } from '../../src/guess/round';
import { createVote } from '../../src/votes/tally';
import { addArrival, addName, askWords, DECLINED_CAP, lookFor, newNames, newPile, newRecent, parseArrival, takeTurn, welcomeWords, type Arrival, type WelcomeKind } from '../../src/quillreacts/welcome';
import { lines } from '../../src/ui/mascot/lines';
import { cleanSign } from '../../src/quillreacts/sign';
import { PEN_COOLDOWN, PEN_KIND, penMods } from '../../src/penmods/catalogue';

const OUT = join(__dirname, '../../native/goldens/stream');
const DATA = join(__dirname, '../../native/crates/fl-stream/data');
const run = process.env.NATIVE_GOLDENS === '1';
const write = (name: string, value: unknown) => {
  mkdirSync(OUT, { recursive: true });
  writeFileSync(join(OUT, name), gzipSync(Buffer.from(JSON.stringify(value)), { level: 9 }));
};
const clean = <T,>(v: T): T => JSON.parse(JSON.stringify(v, (_k, x) => (typeof x === 'number' && !Number.isFinite(x) ? `NONFINITE:${x}` : x)));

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

// ---------------------------------------------------------------------------------------------------------------------
// Twitch

const NOTICES: [string, unknown][] = [
  ['channel.channel_points_custom_reward_redemption.add', { reward: { id: 'r1', title: 'Hydrate' }, user_input: 'draw a cat', user_name: 'Bob', user_id: '5' }],
  ['channel.channel_points_custom_reward_redemption.add', { reward: { id: 'r1' } }],
  ['channel.channel_points_custom_reward_redemption.add', { reward: { title: 'No id' } }],
  ['channel.channel_points_custom_reward_redemption.add', { reward: { id: 'x'.repeat(200), title: 't'.repeat(300) }, user_input: 'u'.repeat(900) }],
  ['channel.channel_points_custom_reward_redemption.add', {}],
  ['channel.channel_points_custom_reward_redemption.add', null],
  ['channel.cheer', { bits: 100, user_name: 'Cheerer', is_anonymous: false }],
  ['channel.cheer', { bits: 100, user_name: 'Cheerer', is_anonymous: true }],
  ['channel.cheer', { bits: -5 }],
  ['channel.cheer', { bits: 12.9 }],
  ['channel.cheer', { bits: '100' }],
  ['channel.cheer', { bits: 100, user_name: '   ' }],
  ['channel.cheer', { bits: 100, user_name: 'n'.repeat(80) }],
  ['channel.follow', { user_name: 'Fran' }],
  ['channel.follow', {}],
  ['channel.follow', { user_name: 5 }],
  ['channel.subscribe', { user_name: 'Sue', is_gift: false }],
  ['channel.subscription.message', { user_name: 'Sue' }],
  ['channel.raid', { viewers: 25, from_broadcaster_user_name: 'Big Streamer', from_broadcaster_user_id: '9' }],
  ['channel.raid', { viewers: 0 }],
  ['channel.raid', { viewers: 'many' }],
  ['channel.unknown', { x: 1 }],
  ['', {}],
  ['channel.follow', [1, 2]],
  ['channel.follow', 'string'],
];

const RULES_IN: unknown[] = [
  [
    { id: 'a', event: 'redemption', action: 'quill.cheer', rewardId: 'r1', rewardTitle: 'Hydrate', text: 'hello', useViewerText: true },
    { id: 'b', event: 'cheer', action: 'quill.snack', min: 50.7 },
    { id: 'c', event: 'raid', action: 'quill.welcome.raid', min: 0 },
    { id: 'd', event: 'follow', action: 'door.message', text: '   ' },
    { id: 'e', event: 'sub', action: 'Bad Action' },
    { id: 'f', event: 'nope', action: 'quill.hop' },
    { id: 'g', event: 'follow', action: 'quill.hop', on: false },
    { id: 'h'.repeat(60), event: 'redemption', action: 'dare.flip', rewardId: 'r'.repeat(120), rewardTitle: 5 },
    { id: 'i', event: 'cheer', action: 'quill.snack', rewardId: 'ignored', useViewerText: true, min: 5_000_000 },
    null,
    5,
    { id: 'j', event: 'follow', action: 'quill.hop', text: 't'.repeat(200) },
  ],
  'nope',
  null,
  [],
  [{ id: 'a', event: 'follow', action: 'quill.hop' }, { id: 'a', event: 'follow', action: 'quill.hop' }, { event: 'follow', action: 'quill.hop' }, { id: '', event: 'raid', action: 'quill.wave' }],
  Array.from({ length: 50 }, (_, i) => ({ id: `r${i}`, event: 'follow', action: 'quill.hop' })),
];

function twitchGolden() {
  const notices = NOTICES.flatMap(([type, event]) => [false, true].map((names) => ({ type, event, names, out: clean(normaliseNotice(type, event, { names })) })));
  const kindsIn: unknown[] = [['cheer', 'redemption'], ['raid', 'raid', 'nope'], 'x', null, [], ['sub', 'follow', 'cheer', 'redemption', 'raid']];
  const kinds = kindsIn.map((raw) => ({ raw, out: cleanKinds(raw), scopes: scopesFor(cleanKinds(raw)) }));
  const granted = [[], ['bits:read'], ['channel:read:redemptions', 'bits:read'], ['moderator:read:followers', 'channel:read:subscriptions']];
  const covered = granted.map((g) => ({ kinds: [...KINDS], granted: g, out: coveredKinds([...KINDS], g) }));
  const info = KINDS.map((k) => ({ kind: k, label: KIND_INFO[k].label, why: KIND_INFO[k].why, scope: KIND_INFO[k].scope, subs: KIND_INFO[k].subs.map((s) => ({ type: s.type, version: s.version, condition: s.condition('42') })) }));
  const addresses = ['https://www.twitch.tv/activate?device-code=ABC', 'https://id.twitch.tv/x', 'https://twitch.tv/', 'http://www.twitch.tv/activate', 'https://evil.com/www.twitch.tv', 'https://www.twitch.tv.evil.com/', 'https://user@www.twitch.tv/', 'https://user:pw@www.twitch.tv/', 'https://@www.twitch.tv/', 'not a url', '', 'https://WWW.TWITCH.TV/x', 'https://www.twitch.tv:8443/x', 'javascript:alert(1)'];
  const ids = ['wvn3dtyucsey0bcorph85kbiqapjnq', 'short', 'UPPERCASEUPPERCASEUPPERCASE', 'a'.repeat(20), 'a'.repeat(40), 'a'.repeat(41), '', 'abc def ghi jkl mno pqr stu', 'wvn3dtyucsey0bcorph85kbiqapjn!'];
  const rules = RULES_IN.map((raw, i) => {
    const out = cleanRules(raw);
    // A rule with no id (or a repeat) is given a random one: only its shape is compared.
    return { raw, out: out.map((r) => ({ ...r, id: /^r\d+-[a-z0-9]+$/.test(r.id) ? `$fresh${i}` : r.id })) };
  });
  const clean1 = cleanRules(RULES_IN[0]);
  const events = notices.map((n) => n.out).filter(Boolean);
  const matches = events.map((e) => ({ event: e, ids: matchRules(clean1, e as never).map((r) => r.id) }));
  const payloads = clean1.flatMap((r) => events.map((e) => ({ rule: r.id, event: e, out: clean(payloadFor(r, e as never) ?? null) })));
  const welcome = events.map((e) => ({ event: e, out: clean(welcomePayload(e as never)) }));
  const samples = clean1.map((r) => ({ rule: r, out: clean(sampleEvent(r)) }));
  const have = [[], ['quill.cheer'], ['quill.cheer', 'quill.welcome.raid', 'quill.hop', 'quill.nuzzle', 'quill.snack'], ['quill.wave', 'quill.welcome.follow', 'quill.welcome.sub', 'quill.welcome.cheer']];
  const starters = have.map((h) => ({ have: h, out: starterRules((id) => h.includes(id)) }));
  write('twitch.json.gz', {
    notices,
    kinds,
    covered,
    info,
    defaults: [...(['redemption', 'raid'] as const)],
    addresses: addresses.map((url) => ({ url, out: isTwitchApprovalAddress(url) })),
    clientIds: ids.map((id) => ({ id, out: looksLikeClientId(id) })),
    rules,
    cleanedFirst: clean1,
    matches,
    payloads,
    welcome,
    samples,
    starters,
  });
}

// ---------------------------------------------------------------------------------------------------------------------
// EventSub

interface EsOp {
  op: string;
  [k: string]: unknown;
}

const msg = (type: string, extra: Record<string, unknown> = {}, id = '', stamp = '') => ({ metadata: { message_id: id, message_type: type, message_timestamp: stamp, ...extra.metadata as object }, payload: extra.payload ?? {} });
const welcome = (id: string, keep = 10) => msg('session_welcome', { payload: { session: { id, keepalive_timeout_seconds: keep } } });
const notification = (type: string, event: unknown, id: string, stamp = '2023-07-15T21:36:50.123456789Z') => msg('notification', { metadata: { subscription_type: type }, payload: { event } }, id, stamp);

async function eventSubSession(ops: EsOp[]) {
  let now = Date.parse('2023-07-15T21:37:00.000Z');
  const log: unknown[] = [];
  const socks: { sock: SocketLike; url: string }[] = [];
  const timers: { fn: () => void; dead: boolean; ord: number }[] = [];
  const subs: { resolve: (o: SubscribeOutcome) => void }[] = [];
  const client = new EventSubClient({
    socket: (url) => {
      const s: SocketLike = {
        onopen: null,
        onmessage: null,
        onclose: null,
        onerror: null,
        close: () => {
          log.push({ close: socks.findIndex((x) => x.sock === s) });
        },
      };
      socks.push({ sock: s, url });
      log.push({ open: url });
      return s;
    },
    later: (fn, ms) => {
      const t = { fn, dead: false, ord: timers.length };
      timers.push(t);
      log.push({ later: ms });
      return () => {
        t.dead = true;
      };
    },
    now: () => now,
    subscribe: (id, kinds) =>
      new Promise<SubscribeOutcome>((resolve) => {
        log.push({ subscribe: id, kinds });
        subs.push({ resolve });
      }),
    onEvent: (e) => log.push({ event: e }),
    onState: (s) => log.push({ state: s.listening, refused: s.refused }),
    onAuthLost: () => log.push({ authLost: true }),
    url: 'wss://fake.test/ws',
  });
  const steps: unknown[] = [];
  for (const o of ops) {
    switch (o.op) {
      case 'start':
        client.start(o.kinds as never, o.names === true);
        break;
      case 'stop':
        client.stop();
        break;
      case 'message':
        socks[o.sock as number]?.sock.onmessage?.({ data: typeof o.data === 'string' ? o.data : JSON.stringify(o.data) });
        break;
      case 'closed':
        socks[o.sock as number]?.sock.onclose?.({ code: 1006 });
        break;
      case 'fire': {
        const t = timers[o.ord as number];
        if (t && !t.dead) {
          t.dead = true;
          t.fn();
        }
        break;
      }
      case 'subscribed':
        subs[o.n as number]?.resolve(o.outcome as SubscribeOutcome);
        break;
      case 'now':
        now += o.ms as number;
        break;
      default:
        throw new Error(o.op);
    }
    await new Promise((r) => setTimeout(r, 0));
    steps.push({ op: o, log: clean(log.splice(0)), state: client.state });
  }
  return { ops, steps, start: Date.parse('2023-07-15T21:37:00.000Z') };
}

async function eventSubGolden() {
  const good = ['2023-07-15T21:36:50.123456789Z'];
  void good;
  const sessions: unknown[] = [];
  sessions.push(
    await eventSubSession([
      { op: 'start', kinds: ['redemption', 'raid', 'cheer'], names: false },
      { op: 'start', kinds: ['redemption'], names: true },
      { op: 'message', sock: 0, data: welcome('S1', 10) },
      { op: 'subscribed', n: 0, outcome: { refused: ['cheer'] } },
      { op: 'message', sock: 0, data: msg('session_keepalive') },
      { op: 'message', sock: 0, data: notification('channel.raid', { viewers: 12, from_broadcaster_user_name: 'Big' }, 'n1') },
      { op: 'message', sock: 0, data: notification('channel.raid', { viewers: 12, from_broadcaster_user_name: 'Big' }, 'n1') },
      { op: 'message', sock: 0, data: notification('channel.cheer', { bits: 5 }, 'n2') },
      { op: 'message', sock: 0, data: notification('channel.follow', { user_name: 'F' }, 'n3') },
      { op: 'message', sock: 0, data: notification('channel.channel_points_custom_reward_redemption.add', { reward: { id: 'r', title: 'T' }, user_input: 'hi' }, 'n4') },
      { op: 'message', sock: 0, data: notification('channel.raid', { viewers: 3 }, 'n5', '2023-07-15T21:20:00.000Z') },
      { op: 'message', sock: 0, data: notification('channel.raid', { viewers: 3 }, 'n6', 'not a date') },
      { op: 'message', sock: 0, data: notification('channel.raid', { viewers: 4 }, '', '2023-07-15T21:36:59.999+00:00') },
      { op: 'message', sock: 0, data: notification('channel.raid', { viewers: 5 }, 'n7', '2023-07-15T23:36:59.5+02:00') },
      { op: 'message', sock: 0, data: 'not json' },
      { op: 'message', sock: 0, data: '[1,2]' },
      { op: 'message', sock: 0, data: msg('session_reconnect', { payload: { session: { reconnect_url: 'ws://insecure/ws' } } }) },
      { op: 'message', sock: 0, data: msg('session_reconnect', { payload: { session: { reconnect_url: 'wss://moved.test/ws' } } }) },
      { op: 'message', sock: 0, data: msg('session_reconnect', { payload: { session: { reconnect_url: 'wss://moved2.test/ws' } } }) },
      { op: 'message', sock: 1, data: welcome('S1', 20) },
      { op: 'message', sock: 0, data: notification('channel.raid', { viewers: 9 }, 'n8') },
      { op: 'message', sock: 1, data: notification('channel.raid', { viewers: 9 }, 'n9') },
      { op: 'closed', sock: 0 },
      { op: 'fire', ord: 99 },
      { op: 'stop' },
      { op: 'stop' },
    ]),
  );
  // The line drops: tries again, slowly, and a good welcome resets it.
  sessions.push(
    await eventSubSession([
      { op: 'start', kinds: ['raid'], names: false },
      { op: 'closed', sock: 0 },
      { op: 'fire', ord: 0 },
      { op: 'closed', sock: 1 },
      { op: 'closed', sock: 1 },
      { op: 'fire', ord: 3 },
      { op: 'message', sock: 2, data: welcome('S2', 10) },
      { op: 'subscribed', n: 0, outcome: { refused: [] } },
      { op: 'closed', sock: 2 },
      { op: 'fire', ord: 99 },
      { op: 'stop' },
    ]),
  );
  // Quiet line: the watch timer runs out.
  sessions.push(
    await eventSubSession([
      { op: 'start', kinds: ['raid', 'follow'], names: true },
      { op: 'message', sock: 0, data: welcome('S3', 5) },
      { op: 'subscribed', n: 0, outcome: { refused: [] } },
      { op: 'message', sock: 0, data: notification('channel.follow', { user_name: 'Named' }, 'q1') },
      { op: 'fire', ord: 1 },
      { op: 'fire', ord: 2 },
      { op: 'fire', ord: 3 },
      { op: 'fire', ord: 4 },
      { op: 'fire', ord: 5 },
      { op: 'fire', ord: 6 },
      { op: 'fire', ord: 7 },
      { op: 'fire', ord: 8 },
      { op: 'stop' },
    ]),
  );
  // Auth lost while subscribing, and offline while subscribing, and a revocation.
  sessions.push(
    await eventSubSession([
      { op: 'start', kinds: ['raid'], names: false },
      { op: 'message', sock: 0, data: welcome('S4') },
      { op: 'subscribed', n: 0, outcome: { refused: [], authLost: true } },
      { op: 'start', kinds: ['raid'], names: false },
      { op: 'message', sock: 1, data: welcome('S5') },
      { op: 'subscribed', n: 1, outcome: { refused: [], offline: true } },
      { op: 'fire', ord: 99 },
      { op: 'stop' },
      { op: 'start', kinds: ['raid'], names: false },
      { op: 'message', sock: 2, data: welcome('S6') },
      { op: 'subscribed', n: 2, outcome: { refused: [] } },
      { op: 'message', sock: 2, data: msg('revocation', { payload: { subscription: { status: 'user_removed' } } }) },
      { op: 'message', sock: 2, data: msg('revocation', { payload: { subscription: { status: 'authorization_revoked' } } }) },
      { op: 'message', sock: 2, data: welcome('') },
    ]),
  );
  // A welcome with no id, a welcome after stop, a moved line that dies.
  sessions.push(
    await eventSubSession([
      { op: 'start', kinds: [], names: false },
      { op: 'start', kinds: ['raid'], names: false },
      { op: 'message', sock: 0, data: welcome('') },
      { op: 'message', sock: 0, data: welcome('S7', 30) },
      { op: 'message', sock: 0, data: msg('session_reconnect', { payload: { session: { reconnect_url: 'wss://moved.test/ws' } } }) },
      { op: 'closed', sock: 1 },
      { op: 'message', sock: 0, data: msg('session_reconnect', { payload: { session: { reconnect_url: 'wss://moved3.test/ws' } } }) },
      { op: 'subscribed', n: 0, outcome: { refused: ['follow'] } },
      { op: 'message', sock: 0, data: msg('other_type') },
      { op: 'stop' },
      { op: 'message', sock: 0, data: welcome('S8') },
    ]),
  );
  // Plenty of notices: the list of seen ids stays short.
  {
    const ops: EsOp[] = [{ op: 'start', kinds: ['raid'], names: false }, { op: 'message', sock: 0, data: welcome('S9') }, { op: 'subscribed', n: 0, outcome: { refused: [] } }];
    for (let i = 0; i < 230; i++) ops.push({ op: 'message', sock: 0, data: notification('channel.raid', { viewers: i + 1 }, `m${i}`) });
    ops.push({ op: 'message', sock: 0, data: notification('channel.raid', { viewers: 1 }, 'm0') });
    ops.push({ op: 'message', sock: 0, data: notification('channel.raid', { viewers: 1 }, 'm40') });
    sessions.push(await eventSubSession(ops));
  }
  write('eventsub.json.gz', { sessions, backoff: [0, 1, 2, 3, 4, 5, 6, 10].map((n) => ({ n, out: backoff(n) })) });
}

// ---------------------------------------------------------------------------------------------------------------------
// The door

const KEY = 'fld_testkey_0123456789abcdefghij';
const doorHeaders = (extra: Record<string, string | string[]> = {}, key: string | null = KEY): Record<string, string | string[] | undefined> => ({ host: '127.0.0.1:47213', ...(key ? { authorization: `Bearer ${key}` } : {}), ...extra });

async function doorGolden() {
  const answers: Record<string, unknown> = {
    'vote.cast': { ok: true, outcome: 'ran' },
    'q.queued': { ok: true, outcome: 'queued', position: 3 },
    'q.queuedbad': { ok: true, outcome: 'queued' },
    'x.cool': { ok: false, reason: 'cooldown', retryInMs: 2500.4 },
    'x.cool0': { ok: false, reason: 'cooldown', retryInMs: 0 },
    'x.full': { ok: false, reason: 'queue-full' },
    'x.off': { ok: false, reason: 'off' },
    'x.unknown': { ok: false, reason: 'unknown' },
    'x.unavail': { ok: false, reason: 'unavailable' },
    'x.invalid': { ok: false, reason: 'invalid', detail: 'closed' },
    'x.baddetail': { ok: false, reason: 'invalid', detail: 'Bad Detail!' },
    'x.badreason': { ok: false, reason: 'weird' },
    'x.garbage': { hello: 1 },
    'x.string': 'ran',
    'guess.send': { ok: false, reason: 'invalid', detail: 'again' },
    'jar.add': { ok: false, reason: 'cooldown', retryInMs: 1500, detail: 'channel-wait' },
  };
  const list = { on: true, actions: [{ id: 'vote.cast', label: 'Cast a vote', kind: 'vote', cooldownMs: 0, touchesDrawing: false, ready: true }, { id: 'dare.googly', label: 'Googly eyes', kind: 'dare-draw', cooldownMs: 25000.4, touchesDrawing: true, ready: false }, { id: 'a.b', label: 'No ready field', kind: 'k', cooldownMs: 5, touchesDrawing: 'yes', extra: 1 }] };
  const makeDeps = (listAnswer: unknown) => ({
    key: () => KEY,
    ask: async (op: { op: string; id?: string }) => {
      if (op.op === 'list') return listAnswer;
      if (op.id && op.id in answers) return answers[op.id];
      if (op.id === 'x.noanswer') return null;
      return { ok: false, reason: 'unknown' };
    },
  });
  const reqs: { name: string; req: Record<string, unknown>; list?: unknown }[] = [];
  const add = (name: string, method: string, url: string, headers: Record<string, string | string[] | undefined>, body = '', listAnswer: unknown = list) => reqs.push({ name, req: { method, url, headers, body, port: 47213 }, list: listAnswer });
  add('list', 'GET', '/v1/actions', doorHeaders());
  add('list slash', 'GET', '/v1/actions/', doorHeaders());
  add('list query', 'GET', '/v1/actions?x=1', doorHeaders());
  add('list wrong method', 'POST', '/v1/actions', doorHeaders());
  add('list not ready', 'GET', '/v1/actions', doorHeaders(), '', null);
  add('list bad shape', 'GET', '/v1/actions', doorHeaders(), '', { on: 'yes', actions: [] });
  add('list bad action', 'GET', '/v1/actions', doorHeaders(), '', { on: false, actions: [{ id: 5 }] });
  add('list empty', 'GET', '/v1/actions', doorHeaders(), '', { on: false, actions: [] });
  add('no key', 'GET', '/v1/actions', doorHeaders({}, null));
  add('wrong key', 'GET', '/v1/actions', doorHeaders({}, 'fld_nope'));
  add('x-key header', 'GET', '/v1/actions', { host: '127.0.0.1:47213', 'x-frameling-key': KEY });
  add('x-key spaced', 'GET', '/v1/actions', { host: '127.0.0.1:47213', 'x-frameling-key': `  ${KEY}  ` });
  add('bearer lower', 'GET', '/v1/actions', { host: '127.0.0.1:47213', authorization: `bearer ${KEY}` });
  add('basic', 'GET', '/v1/actions', { host: '127.0.0.1:47213', authorization: `Basic ${KEY}` });
  add('bearer two words', 'GET', '/v1/actions', { host: '127.0.0.1:47213', authorization: `Bearer ${KEY} extra` });
  add('origin', 'GET', '/v1/actions', doorHeaders({ origin: 'https://evil.example' }));
  add('origin null', 'GET', '/v1/actions', doorHeaders({ origin: 'null' }));
  add('fetch site', 'GET', '/v1/actions', doorHeaders({ 'sec-fetch-site': 'cross-site' }));
  add('fetch site none', 'GET', '/v1/actions', doorHeaders({ 'sec-fetch-site': 'none' }));
  add('fetch site same-origin', 'GET', '/v1/actions', doorHeaders({ 'sec-fetch-site': 'same-origin' }));
  add('host wrong', 'GET', '/v1/actions', doorHeaders({ host: 'evil.example:47213' }));
  add('host localhost', 'GET', '/v1/actions', doorHeaders({ host: 'localhost:47213' }));
  add('host wrong port', 'GET', '/v1/actions', doorHeaders({ host: '127.0.0.1:1234' }));
  add('host none', 'GET', '/v1/actions', { authorization: `Bearer ${KEY}` });
  for (const id of Object.keys(answers)) add(`run ${id}`, 'POST', `/v1/actions/${id}`, doorHeaders(), '{"option":1}');
  add('run no answer', 'POST', '/v1/actions/x.noanswer', doorHeaders());
  add('run empty body', 'POST', '/v1/actions/vote.cast', doorHeaders());
  add('run blank body', 'POST', '/v1/actions/vote.cast', doorHeaders(), '   ');
  add('run bad json', 'POST', '/v1/actions/vote.cast', doorHeaders(), '{nope');
  add('run big body', 'POST', '/v1/actions/vote.cast', doorHeaders(), JSON.stringify({ x: 'y'.repeat(5000) }));
  add('run just under', 'POST', '/v1/actions/vote.cast', doorHeaders(), JSON.stringify({ x: 'y'.repeat(4000) }));
  add('run get', 'GET', '/v1/actions/vote.cast', doorHeaders());
  add('run encoded', 'POST', '/v1/actions/vote%2Ecast', doorHeaders(), '{}');
  add('run bad escape', 'POST', '/v1/actions/vote%zz', doorHeaders(), '{}');
  add('run bad utf8', 'POST', '/v1/actions/%ff', doorHeaders(), '{}');
  add('run slash', 'POST', '/v1/actions/a%2Fb', doorHeaders(), '{}');
  add('run nested', 'POST', '/v1/actions/a/b', doorHeaders(), '{}');
  add('run empty id', 'POST', '/v1/actions//', doorHeaders(), '{}');
  add('other path', 'GET', '/v2/actions', doorHeaders());
  add('root', 'GET', '/', doorHeaders());
  add('weird url', 'GET', 'http://[bad', doorHeaders());
  add('dot segments', 'POST', '/v1/actions/../actions/vote.cast', doorHeaders(), '{}');
  const cases: unknown[] = [];
  for (const r of reqs) {
    const out = await handleDoorRequest(r.req as never, makeDeps(r.list));
    cases.push({ name: r.name, req: r.req, list: r.list ?? null, out: clean(out) });
  }
  const verdicts = [...Object.values(answers), null, undefined, 5, { ok: true }, { ok: false }, { ok: false, reason: 'cooldown', retryInMs: -5 }, { ok: false, reason: 'cooldown', retryInMs: 'soon' }, { ok: true, outcome: 'queued', position: Infinity }].map((raw) => ({ raw: clean(raw ?? null), out: clean(cleanVerdict(raw)) }));
  const lists = [list, null, 5, { on: true }, { on: true, actions: 'x' }, { on: false, actions: [] }, { on: true, actions: [{ id: 'a', label: 'b', kind: 'c', cooldownMs: 'x' }] }].map((raw) => ({ raw: clean(raw), out: clean(cleanList(raw)) }));
  const statuses = ['ran', 'queued', 'off', 'unknown', 'unavailable', 'invalid', 'cooldown', 'queue-full'].map((w) => {
    const v = w === 'ran' ? { ok: true as const, outcome: 'ran' as const } : w === 'queued' ? { ok: true as const, outcome: 'queued' as const, position: 1 } : { ok: false as const, reason: w as never };
    return { v, out: statusForVerdict(v) };
  });
  const says: unknown[] = [];
  for (const id of ['vote.cast', 'guess.send', 'jar.add', 'door.message', 'dare.flip']) {
    for (const reason of ['off', 'unknown', 'unavailable', 'invalid', 'cooldown', 'queue-full']) {
      for (const detail of [undefined, 'closed', 'no-option', 'no-voter', 'again', 'full', 'no-guess', 'no-player', 'no-prompt', 'channel-wait', 'other']) {
        for (const retryInMs of [undefined, 0, 400, 1000, 1001, 61_000]) {
          const v = { ok: false as const, reason: reason as never, ...(detail ? { detail } : {}), ...(retryInMs === undefined ? {} : { retryInMs }) };
          says.push({ id, v, out: sayFor(id, v) });
        }
      }
    }
  }
  const keyRules = {
    same: [['a', 'a'], ['a', 'b'], ['', ''], ['a', ''], ['', 'a'], ['fld_x', 'fld_x']].map(([a, b]) => ({ a, b, out: sameKey(a, b) })),
    from: [{}, { authorization: 'Bearer k' }, { authorization: 'Bearer  k  ' }, { authorization: 'bearer k' }, { authorization: 'Bearer' }, { authorization: 'Bearer a b' }, { 'x-frameling-key': ' k ' }, { authorization: ['Bearer k'] }, { authorization: 'Bearer k', 'x-frameling-key': 'z' }].map((h) => ({ h, out: keyFrom(h as never) })),
    host: [['', 1], ['127.0.0.1:1', 1], ['localhost:1', 1], ['127.0.0.1:2', 1], ['example.com', 1], ['LOCALHOST:1', 1]].map(([h, p]) => ({ h, p, out: hostOk(h as string, p as number) })),
    page: [{}, { origin: 'x' }, { 'sec-fetch-site': 'none' }, { 'sec-fetch-site': 'same-site' }, { 'sec-fetch-site': '' }, { 'sec-fetch-site': ['cross-site'] }].map((h) => ({ h, out: fromAWebPage(h as never) })),
  };
  write('door.json.gz', { key: KEY, cases, verdicts, lists, statuses, says, keyRules });
}

// ---------------------------------------------------------------------------------------------------------------------
// The overlay and scrub

function overlayGolden() {
  const NOW = 1_700_000_000_000;
  const texts: unknown[] = ['Hello there', 'see https://x.com/a now', 'mail me bob@example.com please', '@bob hi', 'key fld_abcdef123456 here', 'a long secret AAAAAAAAAAAAAAAAAAAAAAAAAAAA end', 'C:\\Users\\bob\\art\\cat.png is mine', '/home/bob/art/cat.png is mine', '"/home/bob/my art/cat.png" quoted', '~/pictures/x.jpg', 'file:///home/bob/x.frameling', 'zero\u200bwidth\u202etext', 'tab\tand\nnewline', '   ', '', 5, null, { a: 1 }, 'x'.repeat(700), 'emoji 😀 here', 'nbsp\u00a0\u00a0spaces', 'ünï côdé', 'path /usr/local/bin/tool and more', 'url www.example.org/page ok', 'a.b@c.d.e'];
  const textCases = texts.flatMap((raw) => [WORDS(120), WORDS(40), WORDS(10)].map((max) => ({ raw, max, out: overlayText(raw, max) })));
  const states: unknown[] = [
    null,
    5,
    {},
    { theme: { dark: true, text: '#ffffff', raised: '#000000', accent: '#9b7bff', line: '#4a4360' } },
    { theme: { dark: 'yes', text: '#fff', raised: '#000000', accent: '#9b7bff', line: '#4a4360' } },
    { quill: { id: 4.7, anim: 'wave', words: 'Hi from Quill', sign: true, until: NOW + 5000 } },
    { quill: { id: 'x', anim: 'dance', words: 'C:\\Users\\bob\\x.png', until: NOW + 5000 } },
    { quill: { anim: 'wave', until: NOW + 99_999_999_999 } },
    { quill: { anim: 'wave', until: 'soon' } },
    { banner: { text: 'Draw a cat', startedAt: NOW, endsAt: NOW + 30_000 } },
    { banner: { text: '', startedAt: NOW, endsAt: NOW + 30_000 } },
    { banner: { text: 'x', startedAt: NOW, endsAt: NOW + 10 ** 12 } },
    { countdown: { text: 'Beat the clock', endsAt: NOW + 20_000, over: false } },
    { countdown: { text: 'Time', endsAt: NOW, over: true, until: NOW + 2500 } },
    { countdown: { text: 'x'.repeat(200), endsAt: NOW + 5, until: 'later' } },
    { chips: [{ label: 'Flipped view', endsAt: NOW + 9000 }, { label: '', endsAt: NOW + 1 }, { label: 'Late', endsAt: NOW + 10 ** 12 }, { label: 'Third', endsAt: NOW + 4 }, { label: 'Fourth', endsAt: NOW + 4 }] },
    { chips: 'nope' },
    { prompt: { id: 3.9, text: 'Draw a hedgehog' } },
    { prompt: { id: 3, text: '   ' } },
    { vote: { status: 'open', question: 'Which colour?', options: [{ label: 'Red', votes: 3 }, { label: 'Blue', votes: 5.9 }], endsAt: NOW + 20_000, winner: -1 } },
    { vote: { status: 'ended', question: 'Q', options: [{ label: 'Red', votes: 3 }, { label: 'Blue', votes: 9 }], endsAt: null, winner: 1 } },
    { vote: { status: 'ended', question: 'Q', options: [{ label: 'Red', votes: 3 }, { label: 'Blue', votes: 9 }], winner: 7 } },
    { vote: { status: 'ended', question: 'Q', options: [{ label: 'Red', votes: 3 }], winner: 0 } },
    { vote: { status: 'open', question: 'Q', options: [{ label: 'Red', votes: 3 }, { label: '', votes: 1 }] } },
    { vote: { status: 'open', question: 'Q', options: [{ label: 'Red', votes: 3 }, { label: 'B', votes: 'x' }] } },
    { vote: { status: 'maybe', question: 'Q', options: [{ label: 'Red', votes: 3 }, { label: 'B', votes: 1 }] } },
    { vote: { status: 'open', question: 'Q', options: [{ label: 'Red', votes: -3 }, { label: 'B', votes: 4_000_000 }], endsAt: 'later' } },
    { vote: { status: 'open', question: 'Q', options: Array.from({ length: 9 }, (_, i) => ({ label: `o${i}`, votes: i })), endsAt: null } },
    { theme: { dark: false, text: '#112233', raised: '#aabbcc', accent: '#ddeeff', line: '#010203' }, quill: { id: 1, anim: 'hop', words: 'a', until: NOW + 1 }, banner: { text: 'b', startedAt: NOW, endsAt: NOW + 1 }, countdown: { text: 'c', endsAt: NOW + 1, over: false }, chips: [{ label: 'd', endsAt: NOW + 1 }], prompt: { id: 1, text: 'e' }, vote: { status: 'open', question: 'f', options: [{ label: 'g', votes: 1 }, { label: 'h', votes: 2 }], endsAt: null, winner: -1 }, extra: 'ignored' },
  ];
  const stateCases = states.map((raw) => ({ raw: clean(raw ?? null), out: clean(cleanOverlayState(raw, NOW)) }));
  const lives = stateCases.flatMap((c) => [NOW, NOW + 3000, NOW + 8000, NOW + 100_000].map((now) => ({ state: c.out, now, out: clean(liveOverlay(c.out as never, now)), empty: overlayIsEmpty(liveOverlay(c.out as never, now)) })));
  const words = [[], ['bobsmith'], ['bobsmith', 'myhost'], ['a.b'], ['Hello']];
  const full = cleanOverlayState(states[states.length - 1], NOW);
  const noWords = words.flatMap((w) => [full, cleanOverlayState(states[5], NOW), emptyOverlay()].map((s) => ({ state: clean(s), words: w, out: clean(withoutWords(s, w)) })));
  const privates = [['bobsmith', 'my-pc.local'], ['bob', 'host'], ['bobsmith', 'bobsmith.lan'], ['', ''], ['  longname  ', 'other.example.com']].map(([u, h]) => ({ u, h, out: privateWordsOf(u, h) }));
  // The handler.
  const TOKEN = 'ov_testtoken_0123456789abcdef';
  const assets: Record<string, OverlayAsset> = { '': { type: 'text/html; charset=utf-8', data: '<html>page</html>' }, 'overlay.js': { type: 'text/javascript; charset=utf-8', data: 'js' }, 'overlay.css': { type: 'text/css; charset=utf-8', data: 'css' } };
  const latest = { state: cleanOverlayState(states[states.length - 1], NOW), at: NOW - 1000 };
  const stale = { state: cleanOverlayState(states[states.length - 1], NOW), at: NOW - 60_000 };
  const hreq: { name: string; method: string; url: string; headers: Record<string, string>; enabled: boolean; latest: unknown }[] = [];
  const h = (name: string, method: string, url: string, headers: Record<string, string> = { host: '127.0.0.1:47213' }, enabled = true, l: unknown = latest) => hreq.push({ name, method, url, headers, enabled, latest: l });
  h('page', 'GET', `/overlay/${TOKEN}/`);
  h('page no slash', 'GET', `/overlay/${TOKEN}`);
  h('page head', 'HEAD', `/overlay/${TOKEN}/`);
  h('js', 'GET', `/overlay/${TOKEN}/overlay.js`);
  h('css', 'GET', `/overlay/${TOKEN}/overlay.css`);
  h('quill png none', 'GET', `/overlay/${TOKEN}/quill.png`);
  h('state', 'GET', `/overlay/${TOKEN}/state`);
  h('state query', 'GET', `/overlay/${TOKEN}/state?x=1`);
  h('state stale', 'GET', `/overlay/${TOKEN}/state`, { host: '127.0.0.1:47213' }, true, stale);
  h('state none', 'GET', `/overlay/${TOKEN}/state`, { host: '127.0.0.1:47213' }, true, null);
  h('state off', 'GET', `/overlay/${TOKEN}/state`, { host: '127.0.0.1:47213' }, false);
  h('wrong token', 'GET', '/overlay/ov_nope/state');
  h('no token', 'GET', '/overlay/');
  h('no token bare', 'GET', '/overlay');
  h('post', 'POST', `/overlay/${TOKEN}/state`);
  h('deep', 'GET', `/overlay/${TOKEN}/a/b/c`);
  h('four parts', 'GET', `/overlay/${TOKEN}/a/b`);
  h('host wrong', 'GET', `/overlay/${TOKEN}/state`, { host: 'evil:47213' });
  h('origin own', 'GET', `/overlay/${TOKEN}/state`, { host: '127.0.0.1:47213', origin: 'http://127.0.0.1:47213' });
  h('origin localhost', 'GET', `/overlay/${TOKEN}/state`, { host: '127.0.0.1:47213', origin: 'http://localhost:47213' });
  h('origin other', 'GET', `/overlay/${TOKEN}/state`, { host: '127.0.0.1:47213', origin: 'https://evil.example' });
  h('fetch cross', 'GET', `/overlay/${TOKEN}/state`, { host: '127.0.0.1:47213', 'sec-fetch-site': 'cross-site' });
  h('fetch same-origin', 'GET', `/overlay/${TOKEN}/state`, { host: '127.0.0.1:47213', 'sec-fetch-site': 'same-origin' });
  h('fetch none', 'GET', `/overlay/${TOKEN}/state`, { host: '127.0.0.1:47213', 'sec-fetch-site': 'none' });
  h('bad url', 'GET', 'http://[bad');
  const handled = hreq.map((r) => {
    const deps = { token: () => TOKEN, enabled: () => r.enabled, latest: () => r.latest as never, asset: (n: string) => assets[n] ?? null, now: () => NOW };
    const out = handleOverlayRequest({ method: r.method, url: r.url, headers: r.headers, port: 47213 }, deps);
    return { ...r, out: clean({ status: out.status, headers: out.headers, body: typeof out.body === 'string' ? out.body : out.body.toString('utf8') }) };
  });
  mkdirSync(DATA, { recursive: true });
  writeFileSync(join(DATA, 'overlay.html'), OVERLAY_HTML);
  writeFileSync(join(DATA, 'overlay.css'), OVERLAY_CSS);
  writeFileSync(join(DATA, 'overlay.js'), OVERLAY_JS);
  write('overlay.json.gz', { now: NOW, token: TOKEN, texts: textCases, states: stateCases, lives, noWords, privates, handled });
  const paths = ['C:\\Users\\bob\\art\\cat.png', '/home/bob/art/cat.frameling', '/home/bob/music/x.mp3', '/home/bob/clips/x.webm', '/home/bob/bundle.zip', '/home/bob/data.json', '/home/bob/folder/', '/home/bob/folder', 'x.PNG', 'noext', 'a.verylongextension1', 'a.b.c.gif', 'a.', '.png'];
  const sentences = ['open C:\\Users\\bob\\art\\cat.png now', 'see /home/bob/art/cat.png.', 'in "/home/bob/my art/cat.png" or \'C:\\x y\\z.png\'', 'folder ~/pictures/ is mine', 'a/b is not a path', 'ratio 1/2/3', 'file:///home/bob/x.frameling and more', '\\\\server\\share\\x.png ok', 'no paths at all', '', '`/tmp/some thing/x.png` quoted', 'http://example.com/a/b is a link', 'the /usr/bin/x: broken.'];
  write('scrub.json.gz', {
    kinds: paths.map((p) => ({ p, out: kindOfPath(p) })),
    standIns: paths.flatMap((p) => [undefined, 1, 3].flatMap((n) => ['file', 'folder', undefined].map((kind) => ({ p, n: n ?? null, kind: kind ?? null, out: standInPath(p, { ...(kind ? { kind: kind as 'file' | 'folder' } : {}), ...(n ? { n } : {}) }) })))),
    scrub: sentences.map((s) => ({ s, out: scrubPathsAlways(s), has: hasPath(s) })),
  });
}

const WORDS = (n: number) => n;

// ---------------------------------------------------------------------------------------------------------------------
// The board

function boardGolden() {
  const sits: Situation[] = [QUIET];
  const r = rng(11);
  for (let i = 0; i < 60; i++) {
    const ph = () => (['none', 'open', 'result'] as const)[Math.floor(r() * 3)];
    sits.push({ vote: ph(), voteTotal: Math.floor(r() * 5), guess: ph(), guessPlayers: Math.floor(r() * 3), hintsLeft: Math.floor(r() * 4), jarCount: Math.floor(r() * 60), jarHand: r() < 0.5, audienceOn: r() < 0.5, drawingAllowed: r() < 0.5, waiting: Math.floor(r() * 4), daresGoing: r() < 0.5, penModOn: r() < 0.5, streamSafe: r() < 0.5, captureOpen: r() < 0.5, asks: r() < 0.5 });
  }
  const tiles = TILES.map((t) => ({ id: t.id, name: t.name, about: t.about, tone: t.tone, defaultOn: t.defaultOn, faces: sits.map((s) => clean(t.face(s))) }));
  const base = defaultLayout();
  const layouts: unknown[] = [null, 5, {}, { shown: ['vote', 'nope', 'vote', 'guess'], hidden: ['hint', 'guess', 5], size: 2 }, { shown: [], hidden: [], size: 9 }, { shown: ['jar'], hidden: [], size: 1.5 }, { shown: 'x', hidden: null, size: 0 }, { size: 3 }, base];
  const reads = layouts.map((raw) => ({ raw: clean(raw ?? null), out: clean(readLayout(raw)) }));
  const ops: { name: string; layout: Layout; id: string; arg: unknown; out: Layout }[] = [];
  const start: Layout = defaultLayout();
  for (const id of ['vote', 'jar', 'putback', 'obs', 'nope']) {
    for (const to of [-3, 0, 1, 2.5, 3.5, 99]) ops.push({ name: 'moveTo', layout: start, id, arg: to, out: moveTo(start, id, to) });
    for (const target of ['vote', 'queue', 'putback', 'nope']) ops.push({ name: 'moveOnto', layout: start, id, arg: target, out: moveOnto(start, id, target) });
    for (const step of [-1, 1] as const) ops.push({ name: 'nudge', layout: start, id, arg: step, out: nudge(start, id, step) });
    ops.push({ name: 'putAway', layout: start, id, arg: null, out: putAway(start, id) });
    ops.push({ name: 'bringBack', layout: start, id, arg: null, out: bringBack(start, id) });
  }
  for (const step of [-1, 1] as const) for (const size of [0, 1, 3]) ops.push({ name: 'resize', layout: { ...start, size }, id: '', arg: step, out: resize({ ...start, size }, step) });
  const same = [[start, defaultLayout()], [start, { ...start, size: 2 }], [start, putAway(start, 'vote')]].map(([a, b]) => ({ a, b, out: sameLayout(a as Layout, b as Layout) }));
  const facts = ['capture', 'display', 'screen', undefined, 'weird'].flatMap((answer) => [false, true].flatMap((onStream) => [false, true].map((apart) => ({ answer, onStream, apart }))));
  const privacy = facts.map((f) => {
    const p = privacyOf(f);
    return { f: clean(f), out: p, line: privacyLine(p), covers: boardCovers(f) };
  });
  // The private side.
  const mkVote = (counts: number[], end: boolean, seconds: number | null = 60) => {
    const options = ['Red', 'Blue', 'Green'].slice(0, counts.length);
    const v = createVote({ question: 'Which colour?', options, seconds }, { now: () => 1000, salt: () => Uint8Array.from([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]) });
    counts.forEach((c, i) => {
      for (let n = 0; n < c; n++) {
        const p = v.prepare(i + 1, `${i}-${n}`, { again: 'first', noId: 'refuse' });
        if (typeof p !== 'string') v.cast(p, { again: 'first', noId: 'refuse' });
      }
    });
    if (end) v.end(2000);
    return v.view();
  };
  const voteCases = [
    { phase: 'none', view: null },
    { phase: 'open', view: mkVote([3, 5], false) },
    { phase: 'result', view: mkVote([3, 5], true) },
    { phase: 'result', view: mkVote([4, 4, 1], true) },
    { phase: 'result', view: mkVote([0, 0], true) },
    { phase: 'open', view: mkVote([1, 1, 1], false, null) },
  ].map((c) => ({ c: clean(c), out: clean(voteSide(c.phase === 'none' ? { phase: 'none' } : { phase: c.phase as 'open', view: c.view! }, { lengths: [], seconds: 60 })) }));
  const words = ['phase', 'x'].length && [{ kind: 'winner', index: 1 }, { kind: 'tie', indices: [0, 2] }, { kind: 'none' }, { kind: 'winner', index: 9 }, { kind: 'tie', indices: [0, 9] }].map((o) => ({ o, out: outcomeWords(o as never, ['A', 'B', 'C']) }));
  const mkRound = (guesses: [string, number][], end: boolean) => {
    const rd = createRound({ word: 'ice cream', seconds: 90, ending: 'first' }, { now: () => 1000, salt: () => Uint8Array.from([9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9]) });
    for (const [g, who] of guesses) {
      const p = rd.prepare(g, who, null, { names: false });
      if (typeof p !== 'string') rd.cast(p);
    }
    rd.hint(() => 0.2);
    const recent = [...rd.recent()];
    if (end) rd.end('revealed', 2000);
    return { view: rd.view(), recent, secret: rd.secret() };
  };
  const rounds = [mkRound([], false), mkRound([['cat', 1], ['dog', 2], ['ice crean', 3], ['icecream', 4]], false), mkRound([['cat', 1]], true)];
  const guessCases: unknown[] = [];
  for (const [ri, rd] of rounds.entries()) {
    for (const covers of [false, true]) {
      for (const read of [false, true]) {
        for (const phase of ['none', 'open', 'result'] as const) {
          if (ri === 2 && phase === 'open') continue;
          const screen = phase === 'none' ? { phase: 'none' as const } : { phase, view: rd.view };
          const out = guessSide({ screen, secret: rd.secret, recent: rd.recent, covers, read, setup: { lengths: [], seconds: 60 } });
          guessCases.push({ ri, covers, read, phase, view: clean(phase === 'none' ? null : rd.view), secret: rd.secret, recent: clean(rd.recent), out: clean(out) });
        }
      }
    }
  }
  const slips = [{ id: 1, text: 'a frog' }, { id: 2, text: 'a cat' }, { id: 3, text: 'a dragon' }];
  const jars = [new Set<number>(), new Set([2]), new Set([1, 2, 3, 9])].flatMap((read) => [false, true].map((covers) => ({ read: [...read], covers, out: clean(jarSide(slips, 50, covers, read)), keep: [...keepRead(read, slips.slice(0, 2))] })));
  const prompts = [null, { id: 4, text: 'a hedgehog' }].flatMap((hand) => [false, true].flatMap((covers) => [null, 4, 5].map((readId) => ({ hand, covers, readId, out: clean(promptView(hand, covers, readId)) }))));
  // The model.
  const infos = [undefined, { exists: false, enabled: false }, { exists: true, enabled: true }, { exists: true, enabled: false }, { exists: true, enabled: false, reason: '  Switch audience features on first.  ' }, { exists: true, enabled: false, reason: '   ' }];
  const whys = infos.map((i) => ({ i: clean(i ?? null), out: whyNot(i) }));
  const plans: unknown[] = [];
  for (const t of TILES) {
    for (const s of [QUIET, { ...QUIET, audienceOn: true }, { ...QUIET, asks: true }, { ...QUIET, vote: 'open' as const }]) {
      for (const info of [infos[2], infos[3], undefined]) {
        for (const front of [undefined, 'front', 'stay']) {
          plans.push({ tile: t.id, s, info: clean(info ?? null), front: front ?? null, out: clean(pressPlan(t.id, s, info, front as never)) });
        }
      }
    }
  }
  plans.push({ tile: 'nope', s: QUIET, info: null, front: null, out: clean(pressPlan('nope', QUIET, undefined, undefined)) });
  // The board's whole view (tiles with their why, tray) is built in the app from the pieces above.
  write('board.json.gz', { stop: { command: STOP_COMMAND, label: STOP_LABEL }, sits, tiles, reads, ops: ops.map((o) => clean(o)), same, privacy, voteCases, words, guessCases, jars, prompts, whys, plans });
}

function quillGolden() {
  const raws: unknown[] = [undefined, null, {}, { name: 'Ann', amount: 150.9, resub: true }, { name: '@bad https://x.com', amount: -3 }, { name: 'Zoë_1', amount: 99999999999 }, { amount: 'many' }, 'text', [1], { name: '   ', resub: 'yes' }];
  const arrivals = (['follow', 'sub', 'cheer', 'raid'] as const).flatMap((kind) => raws.flatMap((raw) => [false, true].map((names) => ({ kind, raw: raw === undefined ? '$undefined' : raw, names, out: clean(parseArrival(kind, raw === '$undefined' ? undefined : raw, names)) }))));
  const sessions: unknown[] = [];
  const script = (ops: { op: string; [k: string]: unknown }[]) => {
    const pile = newPile();
    const recent = newRecent();
    const declined = newNames(DECLINED_CAP);
    const steps: unknown[] = [];
    for (const o of ops) {
      let result: unknown = null;
      if (o.op === 'add') {
        const a = o.a as Arrival;
        result = addArrival(pile, a, recent, declined);
        if (a.name && (a.kind === 'follow' || a.kind === 'sub')) addName(recent[a.kind], a.name);
      } else if (o.op === 'decline') addName(declined, o.name as string);
      else if (o.op === 'take') {
        const t = takeTurn(pile);
        result = clean(t);
        if (t) {
          const words = [0, 0.5, 0.99].flatMap((r) => [false, true].map((named) => welcomeWords(t, named, () => r)));
          result = { turn: clean(t), words, ask: askWords(t), look: lookFor(t.kind) };
        }
      }
      steps.push({ op: o, result: clean(result), pile: clean(pile), recent: clean(recent), declined: clean(declined) });
    }
    sessions.push({ steps });
  };
  const a = (kind: WelcomeKind, extra: Partial<Arrival> = {}): Arrival => ({ kind, ...extra });
  script([
    { op: 'add', a: a('follow', { name: 'Ann' }) }, { op: 'add', a: a('follow', { name: 'ann' }) }, { op: 'add', a: a('follow', { name: 'Bo' }) }, { op: 'add', a: a('sub', { name: 'Ann' }) }, { op: 'add', a: a('sub', { name: 'Cy', resub: true }) },
    { op: 'add', a: a('cheer', { amount: 100, name: 'Di' }) }, { op: 'add', a: a('cheer', { amount: 50 }) }, { op: 'add', a: a('raid', { amount: 12, name: 'Big' }) }, { op: 'add', a: a('raid', { amount: 3 }) }, { op: 'add', a: a('raid', { amount: 4 }) }, { op: 'add', a: a('raid', { amount: 5 }) }, { op: 'add', a: a('raid', { amount: 6 }) },
    { op: 'take' }, { op: 'take' }, { op: 'take' }, { op: 'take' }, { op: 'take' }, { op: 'take' }, { op: 'take' }, { op: 'take' },
  ]);
  script([
    { op: 'decline', name: 'Rude' }, { op: 'add', a: a('follow', { name: 'Rude' }) }, { op: 'add', a: a('follow', { name: 'Kind' }) }, { op: 'add', a: a('follow', { name: 'Kind2' }) }, { op: 'add', a: a('follow', { name: 'Kind3' }) }, { op: 'add', a: a('follow', { name: 'Kind4' }) }, { op: 'add', a: a('follow', { name: 'Kind5' }) }, { op: 'add', a: a('follow') },
    { op: 'take' }, { op: 'add', a: a('sub', { resub: true, name: 'Back' }) }, { op: 'take' }, { op: 'add', a: a('sub', { resub: true, name: 'Back2' }) }, { op: 'add', a: a('sub', { name: 'New' }) }, { op: 'take' },
    { op: 'add', a: a('cheer', { amount: 7 }) }, { op: 'add', a: a('cheer', { amount: 8, name: 'Two' }) }, { op: 'take' },
  ]);
  const signs: unknown[] = ['hello', { text: 'hi there' }, 'x'.repeat(100), 'https://x.com', '', null, 5];
  const strs = ['stream.cheer', 'stream.hop', 'stream.snack', 'stream.nuzzle', 'stream.wave', 'stream.guess.close', 'stream.guess.win', 'stream.guess.nobody', 'stream.welcome.raid', 'stream.nope'].map((id) => ({ id, out: (() => { try { return lines(id as never); } catch { return []; } })() }));
  const named = ['stream.guess.winNamed', 'stream.welcome.follow.named', 'stream.welcome.ask.more'].map((id) => ({ id, out: lines(id as never, { name: 'Ann', others: 3, count: 2, bits: 100, raiders: 5 }) }));
  write('penmods.json.gz', { kind: PEN_KIND, cooldown: PEN_COOLDOWN, mods: penMods.map((m) => clean(m)) });
  write('quill.json.gz', { arrivals, sessions, signs: signs.map((raw) => ({ raw, out: clean(cleanSign(raw)) })), strs, named });
}

describe.skipIf(!run)('native streaming goldens, part two', () => {
  it('quill', () => {
    quillGolden();
    expect(true).toBe(true);
  });
  it('twitch', () => {
    twitchGolden();
    expect(true).toBe(true);
  });
  it('eventsub', async () => {
    await eventSubGolden();
    expect(true).toBe(true);
  });
  it('door', async () => {
    await doorGolden();
    expect(true).toBe(true);
  });
  it('overlay and scrub', () => {
    overlayGolden();
    expect(true).toBe(true);
  });
  it('board', () => {
    boardGolden();
    expect(true).toBe(true);
  });
});
