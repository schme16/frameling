// Writes native/crates/fl-text/src/pixel_font.rs from src/text/pixel/fontData.ts, so the two pixel fonts are the same data in both apps.
//   node scripts/native/pixel-font-rs.mjs
import { readFileSync, writeFileSync } from 'node:fs';
const src = readFileSync(new URL('../../src/text/pixel/fontData.ts', import.meta.url), 'utf8');
const table = (name) => {
  const m = src.match(new RegExp(`export const ${name}[^=]*= \\{([\\s\\S]*?)\\n\\};`));
  const out = [];
  for (const line of m[1].split('\n')) {
    const e = line.match(/^\s*(?:'((?:\\.|[^'\\])*)'|"((?:\\.|[^"\\])*)"|([^:\s]+)):\s*'([^']*)',?\s*$/);
    if (!e) continue;
    const key = (e[1] ?? e[2] ?? e[3]).replace(/\\'/g, "'").replace(/\\\\/g, '\\').replace(/\\"/g, '"');
    out.push([key, e[4]]);
  }
  return out;
};
const lit = (k) => JSON.stringify(k);
let rs = '//! The two pixel fonts (written by scripts/native/pixel-font-rs.mjs from src/text/pixel/fontData.ts: edit that, not this).\n\n';
for (const n of ['CLASSIC', 'TINY']) {
  const t = table(n);
  rs += `pub static ${n}: &[(&str, &str)] = &[\n${t.map(([k, v]) => `    (${lit(k)}, ${lit(v)}),`).join('\n')}\n];\n\n`;
}
writeFileSync(new URL('../../native/crates/fl-text/src/pixel_font.rs', import.meta.url), rs.trimEnd() + '\n');
console.log('ok');
