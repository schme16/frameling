// Makes the fixture the native app's settings import is tested against: a LevelDB folder written by the real Electron app
// (Chromium's own localStorage), holding a few preferences, remembered answers and a dock layout, the way the app keeps them.
//
//   xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/native/make-electron-fixture.cjs
//
// Writes native/crates/fl-app/tests/fixtures/electron-userdata/Local Storage/leveldb. Needs `npm run build` first.
const { app, BrowserWindow } = require('electron');
const fs = require('node:fs');
const path = require('node:path');

const out = path.join(__dirname, '../../native/crates/fl-app/tests/fixtures/electron-userdata');
fs.rmSync(out, { recursive: true, force: true });
fs.mkdirSync(out, { recursive: true });
app.setPath('userData', out);
app.disableHardwareAcceleration();

const prefs = {
  theme: 'dark',
  darkTheme: 'midnight-sketchbook',
  lightTheme: 'paper-and-honey',
  look: 'crisp',
  keymapSet: 'pixel',
  uiScale: 1.25,
  sounds: false,
  historySteps: 300,
  // A name with letters Latin-1 has no room for, so the value is stored as UTF-16.
  customThemes: [{ id: 'cafe-night', name: 'Café ☕', mode: 'dark', builtIn: false, tokens: { bg: '#1b1410', text: '#f4e8d8', accent: '#d9822b' } }],
  recentCommands: ['file.save', 'edit.undo'],
};
const dock = { version: 1, left: ['tools'], right: ['properties', 'layers'] };
const choices = { 'canvas.wheel': 'scroll', 'draw.heldFrame': 'copy' };

app.whenReady().then(async () => {
  const win = new BrowserWindow({ width: 900, height: 600, show: false, webPreferences: { sandbox: true, contextIsolation: true } });
  await win.loadFile(path.join(__dirname, '../../dist/renderer/index.html'));
  // Let the app finish its own start first: it writes its preferences and a few answers of its own as it comes up.
  await new Promise((r) => setTimeout(r, 4000));
  await win.webContents.executeJavaScript(`
    localStorage.setItem('frameling.prefs.v1', ${JSON.stringify(JSON.stringify(prefs))});
    localStorage.setItem('frameling.dock.v1', ${JSON.stringify(JSON.stringify(dock))});
    localStorage.setItem('frameling.choices.v1', ${JSON.stringify(JSON.stringify(choices))});
    localStorage.setItem('frameling.choices.sheetsMet.v1', '2');
  `);
  // Chromium writes localStorage a few seconds after it changes, and again on the way out.
  await new Promise((r) => setTimeout(r, 6000));
  win.destroy();
  app.quit();
});

// Only the localStorage folder is the fixture; the rest of the data folder is Chromium's cache and has no place in the repo.
// (Chromium can write a little more as it exits: delete whatever is beside `Local Storage` and the LOG and LOCK files inside it.)
app.on('quit', () => {
  for (const name of fs.readdirSync(out)) if (name !== 'Local Storage') fs.rmSync(path.join(out, name), { recursive: true, force: true });
});
