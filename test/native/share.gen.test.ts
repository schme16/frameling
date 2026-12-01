/**
 * Reference runs for native/crates/fl-share: today's share code, link, handshake secret, review wire reader, comments file, inbox and
 * Keep, run on a fixed set of inputs so the native app can be held to the very same answers.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/share.gen.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, expect, it } from 'vitest';
import { formatCode, maskedCode, parseCode } from '../../src/share/code';
import { codeFromArgs, codeFromLink, codeFromPaste, looksLikeLink, reviewLink } from '../../src/share/link';
import { secretToW, topicFor } from '../../src/share/derive';
import { textToCopy, linkVerdict } from '../../src/livereview/linkLogic';
import { WORDS } from '../../src/share/wordlist';
import { RFC9382_VECTORS } from '../share/rfc9382.vectors';
import { cleanReviewText, cleanReviewerName, cleanChatText, withoutLinksAndMentions } from '../../src/audience/cleanText';
import { readFromReviewer, type ReviewItem } from '../../src/review/wire';
import { readComments, writeComments } from '../../src/review/commentsFile';
import { Inbox, keepInto } from '../../src/review/inbox';
import { driftOf, structureSig } from '../../src/review/drift';
import { forReviewer, reviewerPatches } from '../../src/review/forReviewer';

const run = process.env.NATIVE_GOLDENS === '1';
const out = join(__dirname, '..', '..', 'native', 'goldens', 'share');
const write = (name: string, v: unknown) => {
  mkdirSync(out, { recursive: true });
  writeFileSync(join(out, name), name.endsWith('.gz') ? gzipSync(JSON.stringify(v)) : JSON.stringify(v));
};

const w = WORDS.slice(10, 14).join('-');
const sample = [WORDS.slice(0, 4), WORDS.slice(100, 104), WORDS.slice(900, 904), WORDS.slice(1832, 1836)];

describe.runIf(run)('share goldens, the code side', () => {
  it('parses what people type', () => {
    const texts = [
      '', '   ', w, w.toUpperCase(), w.split('-').join(' '), `  ${w.split('-').join(',  ')}  `, w.split('-').join('.'), w.split('-').join('_'), w.split('-').join('\n'),
      'sing wolf', 'sing wolf young wood wink', 'river-lantern-copper-owl', 'sing wolf young', '1 2 3 4', 'sing wolf young wood!', 'SING-Wolf-young-WOOD', 'sing--wolf--young--wood',
      'sing wolf young woöd', 'İ sing wolf young wood',
    ];
    const cases = texts.map((t) => {
      const r = parseCode(t);
      return { text: t, result: r.ok ? { ok: true, code: formatCode(r.code), meet: r.code.meet, secret: r.code.secret, masked: maskedCode(r.code) } : r };
    });
    write('code.json', { cases, count: WORDS.length });
  });

  it('reads links', () => {
    const a = WORDS.slice(0, 4).join('-');
    const links = [
      reviewLink(w), `frameling://review/?code=${w}`, `FRAMELING://Review?code=${w.toUpperCase()}`, `  frameling://review?code=${w}  `, `frameling://review?code=${w}&utm=chat#top`,
      '', 'not a link', `https://review?code=${w}`, `frameling://open?code=${w}`, 'frameling://open?path=/x/a.frameling', 'frameling://review', 'frameling://review?code=',
      `frameling://review/deep/path?code=${w}`, `frameling://me:pw@review?code=${w}`, `frameling://review:80?code=${w}`, `frameling://evil.example/review?code=${w}`,
      `frameling://review?code=${WORDS.slice(0, 3).join('-')}`, `frameling://review?code=${WORDS.slice(0, 5).join('-')}`, `frameling://review?code=${a.split('-').slice(0, 3).join('-')}-notaword`,
      `frameling://review?code=${a.split('-').join('+')}`, `frameling://review?code=${a.split('-').join('%20')}`, `frameling://review?code=${w}--`,
      `frameling://review?code=${w}&code=${WORDS.slice(20, 24).join('-')}`, `frameling://review?code=${w}&x=${'a'.repeat(500)}`, `frameling:review?code=${w}`, `frameling:///review?code=${w}`,
      `frameling://review?CODE=${w}`, `frameling://review?code=${w.replace('-', '%2D')}`, `frameling://review/?code=${w}#x`, `frameling://review//?code=${w}`,
    ];
    const cases = links.map((l) => ({ link: l, code: codeFromLink(l), looks: looksLikeLink(l), paste: codeFromPaste(l) }));
    const args = [
      { args: ['/usr/bin/frameling', '--flag', reviewLink(w)], code: codeFromArgs(['/usr/bin/frameling', '--flag', reviewLink(w)]) },
      { args: ['x', 'frameling://open?path=/a.frameling'], code: null },
      { args: [], code: null },
    ];
    const copies = [
      { code: w, link: textToCopy(w, 'link'), message: textToCopy(w, 'message') },
    ];
    const verdicts = [
      { code: w, mine: '', asking: false, v: linkVerdict(w, '', false) }, { code: w, mine: w, asking: false, v: linkVerdict(w, w, false) },
      { code: w, mine: w, asking: true, v: linkVerdict(w, w, true) }, { code: w, mine: 'x', asking: false, v: linkVerdict(w, 'x', false) },
    ];
    write('link.json', { cases, args, copies, verdicts });
  });

  it('derives the meeting place and the password number', async () => {
    const cases = [];
    for (const words of sample) {
      const code = { meet: words.slice(0, 2), secret: words.slice(2) };
      cases.push({ meet: code.meet, secret: code.secret, topic: topicFor(code).toString('hex'), w: (await secretToW(code)).toString(16).padStart(64, '0') });
    }
    write('derive.json', { cases });
    expect(cases.length).toBe(4);
  });

  it('holds the RFC vectors', () => {
    write('rfc9382.json', RFC9382_VECTORS);
  });
});

const NOW = 1_700_000_000_000;
const j = (v: unknown) => JSON.parse(JSON.stringify(v ?? null));

describe.runIf(run)('share goldens, what a reviewer says', () => {
  it('cleans words and names', () => {
    const texts: string[] = [
      '', '   ', 'hello', '  hello   world  ', 'see https://example.com/x?y=1 now', 'www.example.org/path ok', 'visit example.com or foo.bar.io/z', '@bob look at this', 'mail me@site.com',
      'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa wide', 'ooooo noo ooo', 'line1\r\nline2\rline3', 'a\n\n\n\n\n\nb', 'tab\there', 'zero\u200bwidth\u202ertl', '\u0007bell\u0000nul', 'caf\u00e9 e\u0301clair',
      'emoji \u{1F600} fine', '\u{1F600}', '!!!', '...', '12345', 'ok?', 'x'.repeat(5000), 'word '.repeat(2000), '\ufeffbom start', 'Hello,   World!!!!   ok....', 'a  b   c',
      '\u00a0nbsp\u00a0here\u00a0', '\u3000ideographic\u3000space', "it's fine \u2019 yes", '(parens) & plus+ 50% #tag $5 *star* /slash/ ~tilde', '<b>bold</b> [link](x)', 'z\u0300\u0301\u0302\u0303 stacked',
      '\u0645\u0631\u062d\u0628\u0627 arabic', '\u4f60\u597d world', 'Sam_the-Man.', '  \n  \n ', 'abcd'.repeat(300),
    ];
    const names: (string | null)[] = ['Sam', '  Sam  ', 'Sam Lee the third of the line of kings', '@bob', 'http://x.y', '', 'www.site.com', '\u{1F600}', 'A\u200bB', 'Zo\u00eb', 'aaaaaaa', '12', '...', null];
    const cases = {
      review: texts.flatMap((t) => [20, 4000].map((max) => ({ text: t, max, out: cleanReviewText(t, max) }))),
      chat: texts.map((t) => ({ text: t, max: 24, out: cleanChatText(t, 24)?.text ?? null })),
      without: texts.map((t) => ({ text: t, out: withoutLinksAndMentions(t) })),
      names: names.map((t) => ({ text: t, out: cleanReviewerName(t), custom: cleanReviewerName(t, 'A reviewer') })),
    };
    write('clean.json.gz', cases);
  });

  const marks = {
    arrow: { id: 'm1', kind: 'arrow', pts: [1, 2, 30, 40] },
    circle: { id: 'm2', kind: 'circle', pts: [5, 5, 50, 60], color: '#3B82F6', w: 6 },
    scribble: { id: 'm3', kind: 'scribble', pts: [0, 0, 1, 1, 2, 3, 4, 4], color: '#ff3b5c', w: 3, pin: 'frame', frame: 4.5 },
    text: { id: 'm4', kind: 'text', pts: [10, 20], text: 'Hi\u200b there https://x.y', pin: 'layer', layer: 'L1', board: 'b', by: 'x', at: 5 },
  };
  const raws: unknown[] = [
    null, 5, 'x', [], {}, { t: 5 }, { t: 'nope' },
    { t: 'join', name: 'Sam', gid: 'abc-123' }, { t: 'join', name: '@bob', gid: 'g' }, { t: 'join', name: 'Sam' }, { t: 'join', name: 'Sam', gid: 'has space' }, { t: 'join', name: 'Sam', gid: 'x'.repeat(65) }, { t: 'join', gid: 'g1' },
    { t: 'hello' }, { t: 'hello', extra: 1 }, { t: 'done' },
    { t: 'point', n: 3, x: 10, y: 20 }, { t: 'point', n: 3, x: 10, y: 20, off: true }, { t: 'point', n: 3, x: 1e7, y: 20 }, { t: 'point', n: 'a', x: 1, y: 2 }, { t: 'point', n: 1, x: 1 },
    { t: 'note', id: 'n1', x: 10, y: 20, text: 'Fix this', frame: 3, sig: '24.abc', at: 1 }, { t: 'note', id: 'n2', x: 10.5, y: -20.25, text: '  hi  ' }, { t: 'note', id: 'n3', x: 1, y: 2, text: '' },
    { t: 'note', id: 'bad id', x: 1, y: 2, text: 'x' }, { t: 'note', id: 'n4', x: 1, y: 2, text: 'x', frame: -1 }, { t: 'note', id: 'n5', x: 1, y: 2, text: 'x', frame: 2.5 }, { t: 'note', id: 'n6', x: 1, y: 2, text: 'x', frame: 1e6 },
    { t: 'note', id: 'n7', x: 1, y: 2, text: 'x', sig: 's'.repeat(201) }, { t: 'note', id: 'n8', x: 1, y: 2, text: 5 }, { t: 'note', id: 'n9', x: NaN, y: 2, text: 'x' }, { t: 'note', id: 'n10', x: 2e6, y: 2, text: 'x' },
    { t: 'reply', id: 'r1', to: 'n1', text: 'Done it' }, { t: 'reply', id: 'r2', to: '', text: 'x' }, { t: 'reply', id: 'r3', to: 'n1', text: '   ' },
    { t: 'tick', id: 't1', to: 'n1', done: true }, { t: 'tick', id: 't2', to: 'n1', done: false }, { t: 'tick', id: 't3', to: 'n1', done: 'yes' }, { t: 'tick', id: 't4', done: true },
    { t: 'mark', mark: marks.arrow }, { t: 'mark', mark: marks.circle, sig: '1.x' }, { t: 'mark', mark: marks.scribble }, { t: 'mark', mark: marks.text },
    { t: 'mark', mark: { id: 'm5', kind: 'arrow', pts: [1, 2, 3] } }, { t: 'mark', mark: { id: 'm6', kind: 'arrow', pts: [1, 2, 3, 4, 5] } }, { t: 'mark', mark: { id: 'm7', kind: 'blob', pts: [1, 2] } },
    { t: 'mark', mark: { id: 'm8', kind: 'text', pts: [1, 2], text: '  ' } }, { t: 'mark', mark: { id: 'm9', kind: 'arrow', pts: [1, 2, 'x', 4] } }, { t: 'mark', mark: { kind: 'arrow', pts: [1, 2, 3, 4] } },
    { t: 'mark', mark: { id: 'm10', kind: 'arrow', pts: [1, 2, 3, 4], color: '#nothex', w: 99 } }, { t: 'mark', mark: { id: 'm11', kind: 'arrow', pts: [1, 2, 3, 4], color: '#FF3B5C', w: 3 } }, { t: 'mark', mark: { id: 'm12', kind: 'arrow', pts: [1, 2, 3, 4], w: 0.5 } },
    { t: 'mark', mark: { id: 'm13', kind: 'text', pts: [1, 2], text: 'z'.repeat(900) } }, { t: 'mark', mark: { id: 'm14', kind: 'arrow', pts: [1, 2, 3, 4], text: 'sneaky' } }, { t: 'mark', mark: 'x' },
    { t: 'mark', mark: { id: 'm15', kind: 'scribble', pts: Array.from({ length: 4002 }, (_, i) => i) } }, { t: 'mark', mark: { id: 'm16', kind: 'scribble', pts: Array.from({ length: 4000 }, (_, i) => i) } },
  ];

  it('reads from a reviewer', () => {
    write('wire.json.gz', { now: NOW, cases: raws.map((r) => ({ raw: j(r), out: j(readFromReviewer(r, NOW)) })) });
  });

  const good: ReviewItem[] = [
    { t: 'note', id: 'n1', x: 10, y: 20, text: 'Fix the eye', frame: 3, sig: 'sig', at: NOW },
    { t: 'note', id: 'n2', x: 1, y: 2, text: 'Page note', at: NOW },
    { t: 'reply', id: 'r1', to: 'n1', text: 'And the mouth', at: NOW },
    { t: 'tick', id: 't1', to: 'n1', done: true },
    { t: 'mark', mark: { id: 'm1', kind: 'arrow', pts: [1, 2, 3, 4] } },
    { t: 'mark', mark: { id: 'm2', kind: 'text', pts: [1, 2], text: 'here', pin: 'frame', frame: 40 } },
  ];

  it('writes and reads a comments file', () => {
    const file = writeComments('Sam', good, NOW);
    const texts = [
      file, '', 'not json', '[]', '{}', JSON.stringify({ format: 'frameling-review', version: 2, items: [] }), JSON.stringify({ format: 'frameling-review', version: 1 }),
      JSON.stringify({ format: 'frameling-review', version: 1, from: '@bob https://x.y', items: [{ t: 'note', id: 'a', x: 1, y: 2, text: 'ok', at: 3 }, { t: 'join', name: 'x', gid: 'g' }, { t: 'done' }, { t: 'point', n: 1, x: 1, y: 2 }, { t: 'hello' }, { t: 'zzz' }, 4] }),
      JSON.stringify({ format: 'frameling-review', version: 1, from: 5, items: [{ t: 'note', id: 'a', x: 1, y: 2, text: 'ok' }] }),
    ];
    write('comments.json.gz', { now: NOW, written: file, cases: texts.map((t) => ({ text: t, out: j(readComments(t, NOW)) })) });
  });

  it('keeps what reviewers said, quiet or not', () => {
    const scenes: unknown[] = [];
    const docs = {
      plain: () => ({ length: 24, layers: [{ id: 'L1' }, { id: 'L2' }] }),
      boards: () => ({ length: 10, layers: [{ id: 'L1' }], artboards: [{ id: 'b1', name: 'A' }, { id: 'b2', name: 'B', content: {} }], activeArtboard: 'b1' }),
      withNotes: () => ({ length: 5, layers: [], notes: [{ id: 'mine', x: 1, y: 1, text: 'own' }], marks: [] }),
    };
    for (const [name, make] of Object.entries(docs)) {
      for (const quiet of [false, true]) {
        const inbox = new Inbox();
        const acks: (string | null)[] = [];
        acks.push(inbox.add(0, 'Sam', good[0], NOW + 1, false));
        acks.push(inbox.add(0, 'Sam', good[1], NOW + 2, true));
        acks.push(inbox.add(0, 'Sam', good[2], NOW + 3));
        acks.push(inbox.add(0, 'Sam', good[3], NOW + 4));
        acks.push(inbox.add(1, 'Alex', { t: 'reply', id: 'r9', to: 'n1', text: 'not yours', at: NOW }, NOW + 5));
        acks.push(inbox.add(1, 'Alex', good[0], NOW + 6));
        acks.push(inbox.add(0, 'Sam', good[0], NOW + 7));
        acks.push(inbox.add(0, 'Sam', good[4], NOW + 8));
        acks.push(inbox.add(0, 'Sam', good[5], NOW + 9));
        acks.push(inbox.add(0, 'Sam', { t: 'tick', id: 't2', to: 'n1', done: false }, NOW + 10));
        const doc = make() as never;
        const wrote = keepInto(doc, inbox.entries, quiet);
        const again = keepInto(doc, inbox.entries, quiet);
        const other = keepInto(doc, inbox.entries, !quiet);
        scenes.push({ name, quiet, acks, wrote, again, other, doc: j(doc), entries: j(inbox.entries), unread: inbox.unread, waiting: inbox.waiting });
      }
    }
    write('inbox.json.gz', { scenes });
  });

  it('knows when frames moved, and what a reviewer is sent', () => {
    const docs = [{ length: 24, layers: [{ id: 'a' }, { id: 'b' }] }, { length: 24, layers: [{ id: 'b' }, { id: 'a' }] }, { length: 25, layers: [] }, { length: 1, layers: [{ id: 'x\u00e9' }] }, { length: 24.5, layers: [] }];
    const sigs = docs.map((d) => ({ doc: d, sig: structureSig(d as never), drift: [undefined, '', structureSig(docs[0] as never), 'zz'].map((s) => driftOf(s, d as never)) }));
    const doc = { format: 'frameling', version: 5, id: 'i', name: 'n', width: 10, height: 10, fps: 12, length: 3, layers: [], drawings: {}, notes: [{ id: 'x' }], marks: [], audio: {}, history: {}, swatches: [], odd: 1 };
    const patches = [[{ op: 'add', path: ['layers', 0], value: 1 }, { op: 'add', path: ['notes', 0], value: 1 }], [{ op: 'replace', path: [], value: {} }], [{ op: 'replace', path: ['audio', 'x'], value: 1 }], []];
    write('reviewer-view.json', { sigs, doc, sent: j(forReviewer(doc as never)), patches: patches.map((p) => ({ patches: p, out: j(reviewerPatches(p as never)) })) });
  });
});
