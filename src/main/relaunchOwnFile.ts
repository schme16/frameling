// Opening the AppImage again. Electron's app.relaunch leaves a helper behind that waits for this copy to quit and then
// starts the new one, but that helper is this very program, which in an AppImage lives on a temporary mount. The mount
// goes when this copy quits, the helper goes with it, and nothing opens. So here the waiting is done by the system
// shell instead, which lives outside the mount.
import { spawn } from 'node:child_process';

export interface Respawn {
  command: string;
  args: string[];
}

/** Waits for `pid` to be gone, then runs the file with the arguments. Pure, so it can be tested. */
export function respawnPlan(pid: number, file: string, args: readonly string[]): Respawn {
  const script = 'while kill -0 "$1" 2>/dev/null; do sleep 0.2; done; shift; exec "$@"';
  return { command: '/bin/sh', args: ['-c', script, 'frameling-relaunch', String(pid), file, ...args] };
}

/** True where app.relaunch can't be trusted: a Linux AppImage. */
export const needsOwnRelaunch = (platform: string, execPath: string | null): execPath is string => platform === 'linux' && !!execPath;

/** Starts the waiting shell, detached, so it outlives this copy. */
export function relaunchOwnFile(file: string, args: readonly string[]): void {
  const p = respawnPlan(process.pid, file, args);
  spawn(p.command, p.args, { detached: true, stdio: 'ignore', env: process.env }).unref();
}
