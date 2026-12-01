// Help pictures in public/help that only the native app's own topics use (native/crates/fl-app/src/app/extras.rs), so
// today's help checks don't count them as unused.
import { readFileSync } from 'node:fs';
import path from 'node:path';

const extras = path.resolve(__dirname, '../../native/crates/fl-app/src/app/extras.rs');

export function nativeOnlyHelpFiles(): Set<string> {
  const src = readFileSync(extras, 'utf8');
  const out = new Set<string>();
  for (const m of src.matchAll(/Some\("([a-z0-9-]+)\.(png|mp4)"\)/g)) {
    for (const mode of ['dark', 'light']) {
      out.add(`${m[1]}-${mode}.${m[2]}`);
      if (m[2] === 'mp4') out.add(`${m[1]}-${mode}-poster.png`);
    }
  }
  return out;
}
