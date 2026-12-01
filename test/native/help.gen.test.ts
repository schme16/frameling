// @vitest-environment jsdom
/**
 * Reference runs for the native (Rust) help browser: src/ui/help/markdown.tsx (the parser, not the React part), search.ts
 * (the ranking and the contents order) and media.tsx (which file a topic's picture is). Ported to
 * native/crates/fl-app/src/app/help/.
 *
 * - `parse.json.gz`: for every topic, parseBlocks of its words, plus the `plain` text and `slug` of each heading.
 * - `inline.json`: parseInline and plain over a set of tricky strings.
 * - `search.json.gz`: searchHelp over a few hundred queries (titles, keywords, typos, two words, nonsense), with every hit's
 *   topic, heading, snippet and score, and `sections` (the contents order).
 * - `media.json`: modeFile, posterFor and isVideo over every topic's media.
 *
 * Only runs with NATIVE_GOLDENS=1 (it writes into native/goldens/help):
 *   NATIVE_GOLDENS=1 npx vitest run test/native/help.gen.test.ts
 */
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { loadRealApp } from './realApp';
import { describe, it } from 'vitest';

const OUT = join(__dirname, '../../native/goldens/help');
const run = process.env.NATIVE_GOLDENS === '1';

function write(name: string, data: unknown, gz = true): void {
  const text = JSON.stringify(data);
  if (gz) writeFileSync(join(OUT, `${name}.json.gz`), gzipSync(Buffer.from(text), { level: 9 }));
  else writeFileSync(join(OUT, `${name}.json`), text + '\n');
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

const INLINE = [
  'plain words',
  'a **bold** word and *italic* and _under_ and `code`',
  'snake_case_name is not emphasis, but _this_ is',
  '**unterminated bold',
  '*lonely star',
  '[a link](help:undo#history) and [out](https://example.com/x)',
  '[not a link] (help:undo)',
  'escaped \\*stars\\* and \\[brackets\\]',
  '2 * 3 * 4',
  '**bold with `code` and [link](help:x)**',
  '`code with **stars**`',
  '`unterminated',
  'Press **Ctrl+K** (**Cmd+K** on a Mac).',
  '[](help:empty)',
  '*a b*',
  '* spaced star*',
  'tail backslash \\',
  'curly “quotes” and an ellipsis… and é accents',
];

const MARKDOWN = [
  '',
  '# One\n\ntext\n\n## Two words!\n\nmore',
  '- a\n- b\n  wrapped\n- c\n\n1. x\n2. y\n   z\n',
  '```js\nlet a = 1;\n```\n\nafter',
  '| A | B |\n|---|---|\n| 1 | 2 |\n| **3** | [x](help:y) |\n',
  '> note one\n> note two\n\npara\nsecond line',
  '---\n\n***\n\ntext',
  '#### Deep\n##### Not a heading\n',
  'para\n- list right after\n',
  '| not | a table |\ntext',
  '\r\nwindows\r\nlines\r\n',
  '* star list\n* second\n\n10. ten\n',
];

describe.skipIf(!run)('help goldens', () => {
  it('writes them', async () => {
    rmSync(OUT, { recursive: true, force: true });
    mkdirSync(OUT, { recursive: true });
    await loadRealApp();
    const reg = await import('../../src/core/registry');
    const { loadApp } = await import('../findability/app');
    await loadApp();
    await reg.loadHelpBodies();
    const md = await import('../../src/ui/help/markdown');
    const search = await import('../../src/ui/help/search');
    const media = await import('../../src/ui/help/media');

    const topics = reg.allHelp();
    write(
      'parse',
      topics.map((t) => {
        const body = reg.helpBody(t);
        const blocks = md.parseBlocks(body);
        return { id: t.id, blocks, plain: md.plain(body), headings: blocks.filter((b) => b.t === 'heading').map((b) => (b as { text: string }).text) };
      }),
    );
    write(
      'inline',
      {
        inline: INLINE.map((s) => ({ s, nodes: md.parseInline(s), plain: md.plain(s) })),
        blocks: MARKDOWN.map((s) => ({ s, blocks: md.parseBlocks(s), plain: md.plain(s) })),
        slugs: ['Pick a colour!', '  --Hello, World--  ', 'Élan vital', 'a/b c', '', '!!!', 'Über Straße', 'Numbers 123 and CAPS'].map((s) => ({ s, slug: md.slug(s) })),
        links: ['help:undo', 'help:undo#history', 'help:', 'help:a#', 'https://x.y', 'cmd:edit.undo'].map((s) => ({ s, link: md.parseHelpLink(s) })),
      },
      false,
    );

    // Queries: every title, every keyword, a few words from summaries with and without a typo, and nonsense.
    const r = rng(20261201);
    const queries: string[] = ['', ' ', 'a', 'e', 'zzzzqq', 'undo', 'brush', 'onion skin', 'onoin skin', 'exprot gif', 'export gif', 'how do i save', 'lost my work', 'save', 'ctrl+z', 'f1', 'pixel', 'layer', 'timeline', 'colour', 'color', 'rig', 'bone', 'sound', 'record', 'the', 'drawing animation frames'];
    for (const t of topics) {
      queries.push(t.title);
      for (const k of (t.keywords ?? []).slice(0, 4)) queries.push(k);
    }
    const typo = (w: string): string => {
      if (w.length < 5) return w;
      const i = 1 + Math.floor(r() * (w.length - 2));
      const mode = Math.floor(r() * 3);
      if (mode === 0) return w.slice(0, i) + w.slice(i + 1);
      if (mode === 1) return w.slice(0, i - 1) + w[i] + w[i - 1] + w.slice(i + 1);
      return w.slice(0, i) + 'q' + w.slice(i);
    };
    for (let n = 0; n < 220; n++) {
      const t = topics[Math.floor(r() * topics.length)];
      const ws = (t.summary + ' ' + reg.helpBody(t).slice(0, 400)).split(/\s+/).filter((w) => /^[A-Za-z]{3,}$/.test(w));
      if (!ws.length) continue;
      const a = ws[Math.floor(r() * ws.length)];
      const b = ws[Math.floor(r() * ws.length)];
      const q = n % 3 === 0 ? a : n % 3 === 1 ? `${a} ${b}` : `${typo(a)} ${b}`;
      queries.push(q);
    }
    const uniq = [...new Set(queries)];
    write(
      'search',
      {
        queries: uniq.map((q) => ({ q, hits: search.searchHelp(q, 14).map((h) => ({ id: h.topic.id, anchor: h.anchor ?? null, heading: h.heading ?? null, snippet: h.snippet, score: h.score })) })),
        sections: search.sections(topics).map((s) => ({ name: s.name, ids: s.topics.map((t) => t.id) })),
        order: search.SECTION_ORDER,
      },
    );

    const files = [...new Set(topics.map((t) => t.media).filter((m): m is string => !!m))];
    write(
      'media',
      {
        topics: topics.map((t) => ({ id: t.id, media: t.media ?? null })),
        files: files.map((m) => ({ media: m, dark: media.modeFile(m, 'dark'), light: media.modeFile(m, 'light'), video: media.isVideo(m), poster: media.posterFor(media.modeFile(m, 'dark')), all: media.mediaFiles(m) })),
        mixed: ['x.png', 'x.MP4', 'a.b.webm', 'noext', 'dir/x.mp4'].map((m) => ({ media: m, dark: media.modeFile(m, 'dark'), video: media.isVideo(m), poster: media.posterFor(m) })),
      },
      false,
    );
  }, 120000);
});
