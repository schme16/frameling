import { describe, expect, it } from 'vitest';
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { needsOwnRelaunch, respawnPlan } from '../src/main/relaunchOwnFile';

describe('relaunching the AppImage', () => {
  it('only takes over from app.relaunch for a Linux file', () => {
    expect(needsOwnRelaunch('linux', '/apps/frameling.AppImage')).toBe(true);
    expect(needsOwnRelaunch('linux', null)).toBe(false);
    expect(needsOwnRelaunch('win32', 'C:/frameling.exe')).toBe(false);
    expect(needsOwnRelaunch('darwin', null)).toBe(false);
  });

  it('waits for the old copy to go, then opens the file with the same arguments', async () => {
    if (process.platform === 'win32') return;
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'relaunch-'));
    const out = path.join(dir, 'out.txt');
    const file = path.join(dir, 'fake app');
    fs.writeFileSync(file, `#!/bin/sh\nprintf '%s|' "$@" > "${out}"\n`, { mode: 0o755 });
    const old = spawn('/bin/sh', ['-c', 'sleep 0.6']);
    const plan = respawnPlan(old.pid!, file, ['a b', "it's", '--x']);
    const started = Date.now();
    // Async, so Node can reap the old copy when it ends (a blocked Node leaves it a zombie that still answers kill -0).
    const code = await new Promise<number | null>((done) => spawn(plan.command, plan.args).on('exit', done));
    expect(code).toBe(0);
    expect(Date.now() - started).toBeGreaterThan(400);
    expect(fs.readFileSync(out, 'utf8')).toBe("a b|it's|--x|");
    fs.rmSync(dir, { recursive: true, force: true });
  });
});
