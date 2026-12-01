// What `npm run install-local-native` decides about the ordinary and the beta copy of the native app, and that the release files the
// workflows and packaging scripts make are the ones the native updater looks for. The building, packing and copying themselves are
// run for real (see native/README.md).
import fs from 'node:fs';
import path from 'node:path';
import { describe, expect, it } from 'vitest';
// @ts-expect-error plain JS helpers
import { betaNativeEnv, betaSkipReason, carries, desktopEntry, NATIVE_SWITCHES, nativePaths, ordinaryNativeEnv } from '../../scripts/install-native-plan.mjs';

const root = path.resolve(__dirname, '../..');
const read = (p: string) => fs.readFileSync(path.join(root, p), 'utf8');
const KEY = 'pbk_TEST_ONLY_NOT_A_KEY';

describe('the ordinary native copy', () => {
  it('never sees the key, the board address or the updater switches', () => {
    const env = { PATH: '/bin', FRAMELING_INGEST_KEY: KEY, FRAMELING_INGEST_URL: 'https://x.example', FRAMELING_UPDATES: '1', FRAMELING_UPDATE_URL: 'http://localhost:1' };
    expect(ordinaryNativeEnv(env)).toEqual({ PATH: '/bin' });
    for (const name of NATIVE_SWITCHES) expect(ordinaryNativeEnv(env)).not.toHaveProperty(name);
  });
  it('is checked for the key inside the program', () => {
    expect(carries(Buffer.from(`xx${KEY}yy`), KEY)).toBe(true);
    expect(carries(Buffer.from('a program with no key'), KEY)).toBe(false);
    expect(carries(Buffer.from('anything'), '')).toBe(false);
  });
});

describe('the beta native copy', () => {
  it('keeps the key and the board, and does not switch the updater on', () => {
    const env = betaNativeEnv({ PATH: '/bin', FRAMELING_INGEST_KEY: ` ${KEY} `, FRAMELING_INGEST_URL: 'https://x.example', FRAMELING_UPDATES: '1' });
    expect(env).toMatchObject({ FRAMELING_INGEST_KEY: KEY, FRAMELING_INGEST_URL: 'https://x.example' });
    expect(env).not.toHaveProperty('FRAMELING_UPDATES');
  });
  it('is skipped without a key, and the reason never contains the key', () => {
    expect(betaSkipReason({})).toMatch(/FRAMELING_INGEST_KEY/);
    expect(betaSkipReason({ FRAMELING_INGEST_KEY: '  ' })).not.toBeNull();
    expect(betaSkipReason({ FRAMELING_INGEST_KEY: KEY })).toBeNull();
    expect(String(betaSkipReason({}))).not.toContain(KEY);
  });
  it('has its own program, launcher and settings folder', () => {
    const p = nativePaths('/apps/frameling-native', '/home/me', '/home/me/.local/share');
    expect(p.ordinary.program).toBe('/apps/frameling-native/frameling');
    expect(p.beta.program).toBe('/apps/frameling-native/frameling-beta');
    expect(p.ordinary.launcher).not.toBe(p.beta.launcher);
    expect(p.help).toBe('/apps/frameling-native/help');
    expect(p.beta.config).toContain('frameling-beta');
    const e = desktopEntry({ ...p.beta, beta: true });
    expect(e).toContain(`FRAMELING_CONFIG_DIR="${p.beta.config}"`);
    expect(e).toContain('Name=Frameling Native Beta');
    expect(desktopEntry({ ...p.ordinary })).toContain('Exec="/apps/frameling-native/frameling" %U');
  });
});

describe('the release files', () => {
  const rust = read('native/crates/fl-app/src/app/release/update.rs');
  const suffixes = [...rust.matchAll(/Kind::\w+ => "([^"]+)"/g)].map((m) => m[1]);

  it('are named the way the updater looks for them', () => {
    expect(suffixes.sort()).toEqual(['linux-x86_64.AppImage', 'linux-x86_64.tar.gz', 'macos-universal.zip', 'windows-x86_64.zip']);
    const prefix = /NAME_PREFIX: &str = "([^"]+)"/.exec(rust)![1];
    expect(prefix).toBe('frameling-native-');
    const scripts = read('native/packaging/linux.sh') + read('native/packaging/windows.sh') + read('native/packaging/macos.sh');
    expect(scripts).toContain('name=frameling-native-$version-linux-x86_64');
    expect(scripts).toContain('name=frameling-native-$version-windows-x86_64');
    expect(scripts).toContain('name=frameling-native-$version-macos-universal');
    expect(rust).toContain('format!("{NAME_PREFIX}{version}-SHA256SUMS.txt")');
    expect(read('.github/workflows/build.yml')).toContain('"frameling-native-$version-SHA256SUMS.txt"');
  });

  it('never carry the beta key, and the native artifacts do not clash with the Electron ones', () => {
    const native = read('.github/workflows/native.yml');
    expect(native).toMatch(/FRAMELING_INGEST_KEY: ''/);
    expect(native).not.toMatch(/secrets\.FRAMELING_INGEST/);
    expect(native).toContain('name: native-${{ matrix.name }}');
    // The Electron release job downloads frameling-*; the native artifacts must not match it.
    expect(native).not.toMatch(/name: frameling-/);
    expect(read('.github/workflows/build.yml')).toContain('pattern: frameling-*');
  });

  it('go on the draft release only behind the switch, and the Electron draft never waits on them', () => {
    const build = read('.github/workflows/build.yml');
    expect(build).toContain("vars.FRAMELING_NATIVE_IN_RELEASE == 'true'");
    expect(build).toContain("if: always() && github.event_name == 'push' && needs.build.result == 'success'");
    expect(read('.github/workflows/native.yml')).toContain("vars.FRAMELING_NATIVE_UPDATES == 'true'");
  });
});
