// Builds the native Frameling (the Rust one in native/) and installs it as
// /mnt/109313D2109313D2/applications/frameling/frameling, with the help pictures beside it, its icon and a launcher
// (override the folder with FRAMELING_NATIVE_INSTALL_DIR). Nothing is touched outside that folder but the launcher in
// ~/.local/share/applications.
//
// If FRAMELING_INGEST_KEY is in the environment it also builds the beta copy, the same program with that key compiled in so it can send
// reports, as frameling-beta next to it, with a settings folder of its own (no launcher: start it by hand). --no-beta skips that. The ordinary copy is
// always built without the key (and without the updater), and is checked for the key before it is installed. --no-build installs the
// last build.
//
// Each build counts the version in native/Cargo.toml up by one patch number (both copies share it), to commit with your work. A build
// that fails puts it back; --no-build leaves it alone. The program is put in with a rename, so a copy that is running keeps running.
import { execFileSync, spawnSync } from 'node:child_process';
import { chmodSync, copyFileSync, cpSync, existsSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { betaNativeEnv, betaSkipReason, bumpPatch, carries, desktopEntry, ingestKey, nativePaths, ordinaryNativeEnv } from './install-plan-native.mjs';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const dir = process.env.FRAMELING_NATIVE_INSTALL_DIR ?? '/mnt/109313D2109313D2/applications/frameling';
const where = nativePaths(dir);
const skipBuild = process.argv.includes('--no-build');
const wantBeta = !process.argv.includes('--no-beta');
const built = path.join(root, 'native/target/release/frameling');

if (process.platform !== 'linux') {
  console.error('install-local installs the Linux build, so it only runs on Linux.');
  process.exit(1);
}

const build = (env) => {
  const r = spawnSync('cargo', ['build', '--release', '-p', 'fl-app'], { cwd: path.join(root, 'native'), stdio: 'inherit', env });
  if (r.status !== 0) throw new Error('cargo build failed');
};

// Atomic: a copy next to the target, then a rename over it.
function put(from, to, mode) {
  mkdirSync(path.dirname(to), { recursive: true });
  const tmp = `${to}.new`;
  copyFileSync(from, tmp);
  if (mode) chmodSync(tmp, mode);
  renameSync(tmp, to);
}

const key = ingestKey(process.env);
const skipReason = !wantBeta ? 'No beta copy: --no-beta was given.' : betaSkipReason(process.env);
mkdirSync(dir, { recursive: true });

const versionFiles = ['native/Cargo.toml', 'native/Cargo.lock'].map((f) => path.join(root, f));
const before = versionFiles.map((f) => readFileSync(f));
if (!skipBuild) {
  const { text, version } = bumpPatch(before[0].toString());
  writeFileSync(versionFiles[0], text);
  console.log(`Building Frameling ${version}`);
}

// The beta copy goes first, so the build left in native/target is the ordinary one.
let betaInstalled = false;
if (!skipReason && !skipBuild) {
  try {
    build(betaNativeEnv(process.env));
    if (!carries(readFileSync(built), key)) throw new Error('the beta build does not carry the key');
    put(built, where.beta.program, 0o755);
    betaInstalled = true;
  } catch (err) {
    console.error(`The beta build failed (${String(err.message).replaceAll(key, '<key>')}); the ordinary copy goes ahead without it.`);
  }
}

if (!skipBuild) {
  try {
    build(ordinaryNativeEnv(process.env));
  } catch (err) {
    // Nothing went out with the new number, so it is put back. (A beta copy already installed keeps it.)
    if (!betaInstalled) versionFiles.forEach((f, i) => writeFileSync(f, before[i]));
    throw err;
  }
}
if (!existsSync(built)) {
  console.error(`No program at ${built}.`);
  process.exit(1);
}
// An ordinary copy must carry no key; look inside the program before it goes anywhere.
if (key && carries(readFileSync(built), key)) {
  console.error('The ordinary build carries a key, so it was not installed. (Build again without --no-build.)');
  process.exit(1);
}
put(built, where.ordinary.program, 0o755);
console.log(`Installed ${where.ordinary.program}`);

// The help pictures and clips sit beside the program, where it looks for them first.
const helpTmp = `${where.help}.new`;
rmSync(helpTmp, { recursive: true, force: true });
cpSync(path.join(root, 'native/help'), helpTmp, { recursive: true });
rmSync(where.help, { recursive: true, force: true });
renameSync(helpTmp, where.help);
console.log(`Help pictures: ${where.help}`);

const icon = path.join(root, 'native/packaging/icons/256x256.png');
const launch = (copy, beta) => {
  copyFileSync(icon, copy.icon);
  mkdirSync(path.dirname(copy.launcher), { recursive: true });
  writeFileSync(copy.launcher, desktopEntry({ program: copy.program, icon: copy.icon, beta, config: copy.config }));
  console.log(`Launcher: ${copy.launcher}`);
};
launch(where.ordinary, false);
// One launcher only: the beta copy is started by hand. Launchers older installs left (the native ones, the beta ones, the Electron
// beta) are taken away so the menu holds just Frameling.
for (const old of ['frameling-native.desktop', 'frameling-native-beta.desktop', 'frameling-beta.desktop']) {
  const p = path.join(path.dirname(where.ordinary.launcher), old);
  if (existsSync(p)) {
    rmSync(p);
    console.log(`Removed the old launcher ${p}`);
  }
}
try {
  execFileSync('update-desktop-database', [path.dirname(where.ordinary.launcher)], { stdio: 'ignore' });
} catch {
  // The launcher works without it; it only speeds up the menus noticing it.
}

console.log('');
console.log('frameling       the ordinary copy; it carries no key, has no updater and sends nothing');
if (betaInstalled) console.log(`frameling-beta  the beta copy; it carries the key and can send reports, with its own settings (${where.beta.config}); start it by hand, it has no launcher`);
else console.log(`frameling-beta  not installed this time${existsSync(where.beta.program) ? ' (the one already there is left as it was)' : ''}. ${skipReason ?? ''}`.trim());
