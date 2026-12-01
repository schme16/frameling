// The native app bundles Quill's sheet and his lines as copies of the Electron app's own files. When Quill's pictures or words
// change here, copy them again (native/crates/fl-app/assets/mascot/) or this fails.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = join(__dirname, '..', '..');
const copies: [string, string][] = [
  ['public/mascot/mascot.png', 'native/crates/fl-app/assets/mascot/mascot.png'],
  ['public/mascot/mascot.json', 'native/crates/fl-app/assets/mascot/mascot.json'],
  ['src/ui/mascot/lines.json', 'native/crates/fl-app/assets/mascot/lines.json'],
  ['public/mascot/logo.png', 'native/crates/fl-app/assets/logo.png'],
];

describe('the native app bundles the same Quill files', () => {
  it.each(copies)('%s is the same as its copy', (from, to) => {
    expect(readFileSync(join(root, to)).equals(readFileSync(join(root, from)))).toBe(true);
  });
});
