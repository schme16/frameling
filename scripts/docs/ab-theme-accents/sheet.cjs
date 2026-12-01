// A contact sheet per mode of every built-in theme's accent and chosen colours, before | after, each in a small app view:
// a picked tab, a pressed button, a link, a keyboard focus ring and an open drop-down with its lit row.
//
//   (bundle the two token sets once)  npx esbuild <script that writes themes.json = { old: [...], new: [...] }> ...
//   xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/docs/ab-theme-accents/sheet.cjs <themes.json> <outDir>
//
// themes.json holds { old: Theme[], new: Theme[] } with { id, name, mode, tokens }. Writes <outDir>/themes-dark.png and
// themes-light.png. The page uses the same rule theme.css does for the words on the lit row (white on a deep accent, dark ink
// on a pale one), so the lit row here is what the app draws.
const { app, BrowserWindow } = require('electron');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

const [jsonPath, outDir] = process.argv.slice(2).filter((a) => !a.endsWith('sheet.cjs') && !a.startsWith('--') && a !== '.');
if (!jsonPath || !outDir) { console.error('usage: electron sheet.cjs <themes.json> <outDir>'); process.exit(2); }
const data = JSON.parse(fs.readFileSync(jsonPath, 'utf8'));

const vars = (t) => Object.entries(t.tokens).map(([k, v]) => `--${k}:${v}`).join(';');
const cell = (t, tag, changed) => `
  <div class="cell" style="${vars(t)}">
    <div class="app">
      <div class="tabs"><span class="tab on">Draw</span><span class="tab">Colour</span><span class="tab">Time</span><a class="link">a link</a></div>
      <div class="row">
        <button class="btn on">Pressed</button><button class="btn">Button</button><button class="btn ring">Focused</button>
      </div>
      <div class="sel"><div class="box">Forward<i></i></div>
        <div class="list"><div>Forward</div><div class="lit">Backward</div><div>Back and forth</div></div></div>
    </div>
    <div class="cap"><b>${tag}</b> accent <u style="background:${t.tokens.accent}"></u>${t.tokens.accent} &nbsp;chosen <u style="background:${t.tokens['chosen-bg']}"></u>${t.tokens['chosen-bg']}</div>
  </div>`;

const page = (mode) => {
  const rows = data.new.map((n, i) => ({ n, o: data.old[i] })).filter(({ n }) => n.mode === mode);
  const body = rows.map(({ n, o }) => `
    <section><h3>${n.name}</h3><div class="pair">${cell(o, 'before')}${cell(n, 'after')}</div></section>`).join('');
  return `<!doctype html><meta charset="utf-8"><style>
  *{box-sizing:border-box}
  body{margin:0;padding:18px;background:${mode === 'dark' ? '#0c0b10' : '#d9d6cf'};font:13px/1.3 system-ui,sans-serif;color:${mode === 'dark' ? '#eee' : '#222'}}
  h1{font-size:16px;margin:0 0 12px}
  .grid{display:grid;grid-template-columns:repeat(2,max-content);gap:14px 28px}
  h3{margin:0 0 4px;font-size:13px}
  .pair{display:flex;gap:8px}
  .cell{width:340px}
  .app{position:relative;height:198px;padding:10px;background:var(--bg);color:var(--text);border:1px solid var(--line);border-radius:6px}
  .tabs{display:flex;gap:6px;align-items:center;margin-bottom:8px}
  .tab{padding:4px 10px;border-radius:8px;background:var(--panel-2);color:var(--muted)}
  .tab.on{background:var(--chosen-bg);color:var(--chosen-fg);font-weight:600}
  .link{margin-left:auto;color:var(--accent);text-decoration:underline}
  .row{display:flex;gap:8px;margin-bottom:8px}
  .btn{font:inherit;padding:4px 10px;border-radius:8px;border:1px solid var(--line);background:var(--raised);color:var(--text)}
  .btn.on{background:var(--chosen-bg);color:var(--chosen-fg);border-color:transparent;font-weight:600}
  .btn.ring{outline:2px solid var(--focus);outline-offset:2px}
  .sel{position:relative;width:180px}
  .box{display:flex;align-items:center;justify-content:space-between;padding:6px 10px;border:1px solid var(--line);border-radius:8px;background:var(--panel-2);color:var(--text)}
  .box i{width:8px;height:8px;border-right:2px solid currentColor;border-bottom:2px solid currentColor;transform:rotate(45deg) translate(-2px,-2px)}
  .list{position:absolute;top:34px;left:0;right:0;padding:4px;border:1px solid var(--line);border-radius:8px;background:var(--panel-2);box-shadow:0 6px 14px #0006;z-index:2}
  .list div{padding:3px 6px;border-radius:5px}
  .list .lit{background:var(--accent);color:oklch(from var(--accent) clamp(0.14,(0.59 - l)*1000,0.99) 0 0)}
  .cap{margin-top:4px;font-size:11px;opacity:.85}
  .cap u{display:inline-block;width:10px;height:10px;border-radius:3px;vertical-align:-1px;margin:0 3px 0 2px;text-decoration:none;border:1px solid #8886}
  </style><h1>${mode === 'dark' ? 'Dark' : 'Light'} themes: accent and chosen colour, before | after</h1><div class="grid">${body}</div>`;
};

app.disableHardwareAcceleration();
app.on('window-all-closed', () => {});
app.whenReady().then(async () => {
  fs.mkdirSync(outDir, { recursive: true });
  for (const mode of ['dark', 'light']) {
    const f = path.join(os.tmpdir(), `theme-sheet-${process.pid}-${mode}.html`);
    fs.writeFileSync(f, page(mode));
    const win = new BrowserWindow({ show: false, width: 1500, height: 900, useContentSize: true, webPreferences: { offscreen: false } });
    await win.loadFile(f);
    const [w, h] = await win.webContents.executeJavaScript('[document.documentElement.scrollWidth, document.documentElement.scrollHeight]');
    win.setContentSize(w, h);
    await new Promise((r) => setTimeout(r, 400));
    const img = await win.webContents.capturePage({ x: 0, y: 0, width: w, height: h });
    fs.writeFileSync(path.join(outDir, `themes-${mode}.png`), img.toPNG());
    win.close();
    await new Promise((r) => setTimeout(r, 300));
    fs.unlinkSync(f);
  }
  app.quit();
});
