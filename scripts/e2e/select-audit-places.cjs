// Where the drop-downs are, for scripts/e2e/select-audit.cjs: each place says how to put one on screen in the real app.
// `setup` is a list run in order: a page script (a string), a number of ms to wait, or an async function (win, js) for what
// needs the harness (a file on disk). `keys: true` puts the place in the keyboard run. `pick` names the drop-downs to shoot by
// position; `max` shoots that many spread over the list. The files each place covers are in `file`, and the run's report names
// any file in src with a <select> that no place covers.
const fs = require('node:fs');
const path = require('node:path');
const tpl = (id) => `__frameling.template(${JSON.stringify(id)}); true`;
const run = (id) => `__frameling.run(${JSON.stringify(id)}); true`;
const prefs = (page) => `__frameling.overlays.openPrefs(${JSON.stringify(page)}); true`;
const ui = (patch) => `__frameling.store().setUi(${JSON.stringify(patch)}); true`;
const click = (sel) => `const e = document.querySelector(${JSON.stringify(sel)}); if (!e) return { error: 'no ' + ${JSON.stringify(sel)} }; e.click(); return true`;
const MODAL = ':is(.ui-modal, [role=dialog])';
const panel = (id, doc, extra = '') => [
  tpl(doc),
  500,
  `__frameling.store().setUi({ tool: 'select' }); __frameling.showPanel(${JSON.stringify(id)}); true`,
  500,
  ...(extra ? [extra, 500] : []),
];
const picture = (file) => async (win, js) => {
  const bytes = Array.from(fs.readFileSync(path.join(__dirname, '../docs/help/assets', file)));
  await js(win, `void __framelingPicture.open(${JSON.stringify(bytes)}, ${JSON.stringify(file)}); return true`);
};

/** A real mouse click in the middle of the first element that matches (so pointer capture and the like behave as for a person). */
const realClick = (selector, text) => async (win, js) => {
  const at = await js(win, `const els = [...document.querySelectorAll(${JSON.stringify(selector)})].filter((e) => !${JSON.stringify(text || '')} || (e.title + e.textContent + (e.getAttribute('aria-label') || '')).includes(${JSON.stringify(text || '')})); const e = els[0]; if (!e) return null; e.scrollIntoView({ block: 'center' }); await new Promise((r) => setTimeout(r, 200)); const r = e.getBoundingClientRect(); return { x: Math.round(r.x + r.width / 2), y: Math.round(r.y + r.height / 2) };`);
  if (!at) throw new Error(`nothing to click: ${selector} ${text || ''}`);
  const send = (e) => win.webContents.sendInputEvent(e);
  send({ type: 'mouseMove', x: at.x, y: at.y });
  send({ type: 'mouseDown', x: at.x, y: at.y, button: 'left', clickCount: 1 });
  await new Promise((r) => setTimeout(r, 40));
  send({ type: 'mouseUp', x: at.x, y: at.y, button: 'left', clickCount: 1 });
  await new Promise((r) => setTimeout(r, 300));
};
const example = (name) => ({
  'manifest.json': fs.readFileSync(path.join(__dirname, '../../plugins/examples', name, 'manifest.json'), 'utf8'),
  'main.js': fs.readFileSync(path.join(__dirname, '../../plugins/examples', name, 'main.js'), 'utf8'),
});
const install = (name) => async (win, js) => {
  await js(win, `void window.__framelingPlugins.install(${JSON.stringify(example(name))}); return true`);
  await new Promise((r) => setTimeout(r, 400));
  // Frameling asks first: say yes.
  await js(win, `document.querySelector('.plugin-approve .ui-btn-primary')?.click(); return true`);
  await new Promise((r) => setTimeout(r, 1500));
};

/** A one-second test video, made with ffmpeg, brought in the way a dropped file is. */
const video = async (win, js) => {
  const file = path.join(require('node:os').tmpdir(), 'frameling-select-audit.webm');
  if (!fs.existsSync(file)) require('node:child_process').execFileSync('ffmpeg', ['-y', '-loglevel', 'error', '-f', 'lavfi', '-i', 'testsrc=duration=1:size=160x120:rate=12', '-c:v', 'libvpx', '-b:v', '200k', file]);
  const bytes = Array.from(fs.readFileSync(file));
  await js(win, `void window.__framelingImport.video(${JSON.stringify(bytes)}, 'test.webm'); return true`);
  await new Promise((r) => setTimeout(r, 1500));
};

const PLACES = [
  { id: 'prefs-keyboard', root: MODAL, file: 'src/ui/PrefsModal.tsx', setup: prefs('keyboard'), keys: true },
  { id: 'prefs-behaviour', root: MODAL, file: 'src/ui/ChoiceDialog.tsx', setup: prefs('behaviour'), pick: [0, 7, 25], keys: true },
  { id: 'prefs-streaming', root: MODAL, file: 'src/twitch/PrefsRow.tsx', setup: prefs('streaming'), max: 8 },
  { id: 'prefs-pen', root: MODAL, file: 'src/tablet/PenPage.tsx', setup: prefs('pen'), max: 2 },
  { id: 'export', root: MODAL, file: 'src/export/ExportDialog.tsx', setup: [tpl('hero-sprites'), run('file.export'), 600, realClick('.ex-seg button', 'A clip')], max: 3, keys: true },
  { id: 'export-stills', root: MODAL, file: 'src/export/options/stills.tsx', setup: [tpl('bouncing-ball'), run('file.export'), `document.querySelector('.ex-more[aria-expanded=false]')?.click(); true`, 300, `[...document.querySelectorAll('.ex-card')].find((c) => /Contact sheet/.test(c.textContent))?.click(); true`], max: 3 },
  { id: 'export-tileset', root: MODAL, file: 'src/tiles/ExportTilesetDialog.tsx', setup: [tpl('tileset'), run('tiles.export')], max: 3 },
  { id: 'save-template', root: MODAL, file: 'src/templates/SaveTemplateDialog.tsx', setup: run('file.saveAsTemplate'), max: 2, keys: true },
  { id: 'font-swap', root: MODAL, file: 'src/text/FontSwapDialog.tsx', setup: [tpl('title-card'), run('text.swapFonts')], max: 3 },
  { id: 'name-frames', root: MODAL, file: 'src/lipsync/NameFrames.tsx', setup: [tpl('lip-sync'), run('lipsync.nameFrames')], max: 2 },
  { id: 'lipsync-start', root: MODAL, file: 'src/lipsync/commands.tsx', setup: [tpl('lip-sync'), `__frameling.store().update('Two sounds', (d) => { d.audio = [{ id: 'a1', name: 'Hello there', start: 0, data: new Uint8Array(8), mime: 'audio/wav' }, { id: 'a2', name: 'Goodbye', start: 0, data: new Uint8Array(8), mime: 'audio/wav' }]; }); true`, run('lipsync.autoWords')], max: 2 },
  { id: 'import-picture', root: MODAL, file: 'src/pixel/import/ImportDialog.tsx', setup: [tpl('hero-sprites'), picture('slime-sheet.png')], max: 3 },
  { id: 'import-video', file: 'src/import/video/VideoDialog.tsx', root: MODAL, setup: [tpl('bouncing-ball'), video], max: 1 },
  { id: 'palette', right: 'tabs', root: '#ui-panel-palette', file: 'src/pixel/PalettePanel.tsx', setup: panel('palette', 'blank-pixel'), max: 2 },
  { id: 'text', right: 'tabs', root: '#ui-panel-text', file: 'src/text/TextPanel.tsx', setup: [...panel('text', 'title-card', '__frameling.seed.text(); true')], max: 4, keys: true },
  { id: 'rig', right: 'tabs', root: '#ui-panel-rig', file: 'src/rig/RigPanel.tsx', setup: panel('rig', 'puppet', run('select.all')), max: 2 },
  { id: 'rig-weights', file: 'src/rig/WeightsOptions.tsx', right: 'tabs', root: '#ui-panel-tool-options', setup: [tpl('puppet'), 500, `const l = __frameling.store().get().doc.layers.find((x) => x.name === 'Body'); __frameling.store().setUi({ activeLayerId: l.id, selection: [] }); true`, run('rig.bendLayer'), 500, `__frameling.store().setUi({ tool: 'weights' }); __frameling.showPanel('tool-options'); true`, 600], max: 2 },
  { id: 'scripts', right: 'tabs', root: '#ui-panel-scripts', file: 'src/scripts/ScriptsPanel.tsx', setup: panel('scripts', 'bouncing-ball'), max: 4, keys: true },
  { id: 'symbol-props', right: 'tabs', root: '#ui-panel-symbol-props', file: 'src/symbols/PropertiesPanel.tsx', setup: panel('symbol-props', 'bouncing-logo', run('select.all')), max: 3 },
  { id: 'particles', right: 'tabs', root: '#ui-panel-particles', file: 'src/particles/ParticlesPanel.tsx', setup: [...panel('particles', 'sparkle-fx'), realClick('button', 'Sparkle burst')], max: 2 },
  { id: 'lipsync-panel', right: 'tabs', root: '#ui-panel-lipsync', file: 'src/lipsync/LipSyncPanel.tsx', setup: panel('lipsync', 'lip-sync'), max: 2 },
  { id: 'tileset', right: 'tabs', root: '#ui-panel-tileset', file: 'src/tiles/TileProps.tsx', setup: [...panel('tileset', 'tileset'), `const b = (t) => [...document.querySelectorAll('#ui-panel-tileset button')].find((x) => (x.title + x.textContent + (x.getAttribute('aria-label') || '')).includes(t)); b('Add a terrain')?.click(); await new Promise((r) => setTimeout(r, 300)); return true`,
    // The tileset's tool asks about a missing layer: answer it, so the question isn't over the panel.
    `[...document.querySelectorAll('[role="dialog"] button')].find((x) => x.textContent.trim() === 'OK')?.click(); await new Promise((r) => setTimeout(r, 300)); return true`], max: 4 },
  { id: 'clip-play', file: 'src/timeline/ClipPlay.tsx', right: 'tabs', root: '#ui-panel-clip-play', setup: [tpl('hero-sprites'), `__frameling.pickClip(0); __frameling.showPanel('clip-play'); true`, 600], max: 2 },
  { id: 'flow-clip', file: 'src/flow/FlowPanel.tsx', right: 'tabs', root: '#ui-panel-clip-flow', setup: [...panel('clip-flow', 'hero-sprites'), realClick('.fl-graph .fl-rect:not([stroke-dasharray])')], max: 3 },
  { id: 'flow-checks', file: 'src/flow/FlowPanel.tsx', right: 'tabs', root: '#ui-panel-clip-flow', setup: [...panel('clip-flow', 'hero-sprites'), realClick('button', 'A switch the game sets'), realClick('.fl-graph .fl-rect:not([stroke-dasharray])'), realClick('button', 'Draws an arrow from Any clip'), realClick('button', 'Add a check')], max: 4 },
  { id: 'notes', file: 'src/notes/NotesLayer.tsx', setup: [tpl('bouncing-ball'), `__frameling.seed.notes(); __frameling.store().setUi({ tool: 'notes' }); true`, 500, realClick('.nt-layer button, .nt-layer [role=button]')], root: '.nt-card', max: 2 },
  { id: 'plugin-panel', file: 'src/plugins/PluginPanel.tsx', right: 'tabs', root: '[id^="ui-panel-plugin"]', setup: [tpl('bouncing-ball'), install('flip-every-other-frame'), 800, run('view.panel.plugin.flip-every-other-frame.flip')], max: 2 },
  { id: 'plugin-shape', file: 'src/plugins/PluginShapePanel.tsx', right: 'tabs', root: '#ui-panel-plugin-shape', setup: [tpl('bouncing-ball'), install('star-kit'), `__frameling.store().setUi({ tool: 'plugin.star-kit.stamp' }); true`, 400, async (win) => { const send = (e) => win.webContents.sendInputEvent(e); send({ type: 'mouseMove', x: 600, y: 400 }); await new Promise((r) => setTimeout(r, 200)); send({ type: 'mouseDown', x: 600, y: 400, button: 'left', clickCount: 1 }); await new Promise((r) => setTimeout(r, 60)); send({ type: 'mouseUp', x: 600, y: 400, button: 'left', clickCount: 1 }); await new Promise((r) => setTimeout(r, 600)); }, `__frameling.store().setUi({ tool: 'select' }); __frameling.showPanel('plugin-shape'); true`, 600], max: 2 },
  { id: 'plugin-export', file: 'src/plugins/PluginExportDialog.tsx', root: MODAL, setup: [tpl('bouncing-ball'), install('export-report'), 800, run('plugin.export-report.export.report')], max: 3 },
  { id: 'dab-options', file: 'src/dab/DynamicsOptions.tsx', right: 'tabs', root: '#ui-panel-tool-options', setup: [tpl('hero-sprites'), `const l = __frameling.store().get().doc.layers.find((x) => x.kind === 'pixel'); __frameling.store().setUi({ activeLayerId: l.id, tool: 'smudge' }); __frameling.showPanel('tool-options'); true`, 700, `for (let i = 0; i < 4; i++) { document.querySelectorAll('#ui-panel-tool-options .cv-more-btn[aria-expanded=false]').forEach((b) => b.click()); await new Promise((r) => setTimeout(r, 200)); } return true`, 500], max: 3 },
];
module.exports = { PLACES };
