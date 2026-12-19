// The choices install-local makes, kept apart from the building and copying.
import os from 'node:os';
import path from 'node:path';
/** The beta reports key, from the environment of a build you make yourself (never from CI). */
export const ingestKey = (env) => (env.FRAMELING_INGEST_KEY ?? '').trim();

export function betaSkipReason(env) {
  return ingestKey(env) ? null : 'No beta copy this time: FRAMELING_INGEST_KEY is not set in the environment, so there is nothing to send reports with.';
}

/** Names that make a native build able to send reports or look for updates. The ordinary copy never sees them. */
export const NATIVE_SWITCHES = ['FRAMELING_INGEST_KEY', 'FRAMELING_INGEST_URL', 'FRAMELING_UPDATES', 'FRAMELING_UPDATE_REPO', 'FRAMELING_UPDATE_URL'];

/** The environment for the ordinary build: no key, no updater, so it can never end up able to send or to swap itself. */
export function ordinaryNativeEnv(env) {
  const out = { ...env };
  for (const name of NATIVE_SWITCHES) delete out[name];
  return out;
}

/** The environment for the beta build: the key kept, and nothing else switched on. */
export function betaNativeEnv(env) {
  const out = ordinaryNativeEnv(env);
  out.FRAMELING_INGEST_KEY = ingestKey(env);
  if (env.FRAMELING_INGEST_URL) out.FRAMELING_INGEST_URL = env.FRAMELING_INGEST_URL;
  return out;
}

/** native/Cargo.toml's text with the version one patch number up (0.5.0 to 0.5.1), and the new version. */
export function bumpPatch(toml) {
  let version = null;
  const text = toml.replace(/^version = "(\d+)\.(\d+)\.(\d+)[^"]*"/m, (_, a, b, c) => {
    version = `${a}.${b}.${Number(c) + 1}`;
    return `version = "${version}"`;
  });
  if (!version) throw new Error('native/Cargo.toml has no version I can read');
  return { text, version };
}

/** Where the two copies, their icons and their launchers go. The beta copy keeps its settings apart, so it never mixes with the other. */
export function nativePaths(dir, home = os.homedir(), dataHome = process.env.XDG_DATA_HOME || path.join(home, '.local/share')) {
  const apps = path.join(dataHome, 'applications');
  const configHome = process.env.XDG_CONFIG_HOME || path.join(home, '.config');
  return {
    ordinary: { program: path.join(dir, 'frameling'), icon: path.join(dir, 'frameling.png'), launcher: path.join(apps, 'frameling.desktop') },
    beta: { program: path.join(dir, 'frameling-beta'), icon: path.join(dir, 'frameling-beta.png'), launcher: path.join(apps, 'frameling-native-beta.desktop'), config: path.join(configHome, 'frameling-beta') },
    help: path.join(dir, 'help'),
  };
}

/** The launcher. The beta one starts the program with its own settings folder, so the two copies never share (or overwrite) settings. */
export function desktopEntry({ program, icon, beta = false, config = '' }) {
  return [
    '[Desktop Entry]',
    'Type=Application',
    beta ? 'Name=Frameling Beta' : 'Name=Frameling',
    beta ? 'Comment=Draw and animate 2D art (the beta copy, which can send reports)' : 'Comment=Draw and animate 2D art, vector and pixel alike',
    beta ? `Exec=env FRAMELING_CONFIG_DIR="${config}" "${program}" %U` : `Exec="${program}" %U`,
    `Icon=${icon}`,
    'Terminal=false',
    'Categories=Graphics;2DGraphics;',
    'StartupWMClass=Frameling',
    '',
  ].join('\n');
}

/** Whether a built program has this text inside it. How an ordinary copy is checked for the key before it goes anywhere. */
export const carries = (bytes, text) => !!text && Buffer.from(bytes).includes(Buffer.from(text));
