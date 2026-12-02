// Help pictures and clips for the app shell: first run, welcome, help window, palette, preferences, themes, workspaces,
// panels, floating windows, the strips and menus, messages, examples, quests, sounds and shortcut sets.
// Steps are theme neutral: the runner picks the mode; nothing here sets a theme.
const { cmd, panel, template, wait, js, key } = require('./_lib.cjs');

const F = '__frameling';
/** Open Preferences on a page. */
const prefsPage = (page) => js(`${F}.overlays.openPrefs(${JSON.stringify(page)})`);
/** Open the help window (contents, or a topic). */
const helpOpen = (topic) => js(`${F}.overlays.openHelp(${topic ? JSON.stringify(topic) : ''})`);
/** Mark the first element matching `sel` (that contains `text`, when given) so a shot can crop to it with el '[data-shot]'. */
const tag = (sel, text) =>
  js(`(() => { document.querySelectorAll('[data-shot]').forEach((e) => e.removeAttribute('data-shot')); const t = ${JSON.stringify(text ?? null)}; const el = [...document.querySelectorAll(${JSON.stringify(sel)})].find((e) => !t || e.textContent.includes(t)); if (!el) throw new Error('tag: nothing for ' + ${JSON.stringify(sel)} + ' ' + t); el.setAttribute('data-shot', '1'); return true; })()`);
/** Scroll an element (by selector and text) into view inside its scroller. */
const scrollTo = (sel, text, block = 'start') =>
  js(`(() => { const t = ${JSON.stringify(text ?? null)}; const el = [...document.querySelectorAll(${JSON.stringify(sel)})].find((e) => !t || e.textContent.includes(t)); if (!el) throw new Error('scrollTo: nothing for ' + ${JSON.stringify(sel)}); el.scrollIntoView({ block: ${JSON.stringify(block)} }); return true; })()`);
const CALM = { reduceMotion: true }; // dialogs pop in; with motion off they are settled the moment they open, whatever the machine's load
const shotEl = (pad = 12) => ({ shot: '@', el: '[data-shot]', pad });
// The hidden window only paints (and so only runs animations and settles layout) when a frame is taken, so take a
// throwaway one and wait before measuring an element to crop to.
const settle = [{ shot: 'kick', crop: [0, 0, 8, 8] }, wait(500)];
/** Settle, tag the element, and shoot it with padding. */
const shotOf = (sel, text, pad = 12) => [...settle, tag(sel, text), shotEl(pad)];


/** Click the first element matching `sel` that contains `text`. */
const clickText = (sel, text) =>
  js(`(() => { const el = [...document.querySelectorAll(${JSON.stringify(sel)})].find((e) => e.textContent.includes(${JSON.stringify(text)})); if (!el) throw new Error('clickText: ' + ${JSON.stringify(text)}); el.click(); return true; })()`);
/** Press, glide through the points with the button held (slowly, so a clip shows it), pause, release. */
const dragSlow = (pts, { n = 8, after = 60, hold = 900 } = {}) => {
  const out = [{ down: pts[0], after: 120 }];
  for (let i = 1; i < pts.length; i++) {
    const [ax, ay] = pts[i - 1];
    const [bx, by] = pts[i];
    for (let k = 1; k <= n; k++) out.push({ held: [Math.round(ax + ((bx - ax) * k) / n), Math.round(ay + ((by - ay) * k) / n)], after });
  }
  const last = pts[pts.length - 1];
  out.push(wait(hold), { up: last, after: 150 });
  return out;
};
/** Press Quill's Next (or Let's go) button. */
const next = () => clickText('.ob-next', '');
/** Flip a switch by its label. */
const clickSwitch = (label) => js(`(() => { const el = document.querySelector('[role=switch][aria-label=' + JSON.stringify(${JSON.stringify(label)}) + ']'); if (!el) throw new Error('no switch ' + ${JSON.stringify(label)}); el.click(); return true; })()`);
/** Focus an input and type into it the way React notices. */
const focusType = (sel, text) =>
  js(`(() => { const el = document.querySelector(${JSON.stringify(sel)}); if (!el) throw new Error('focusType: ' + ${JSON.stringify(sel)}); el.focus(); const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set; set.call(el, ${JSON.stringify(text)}); el.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`);

/** The "Opening Frameling the first time" picture as a DOM overlay in the app's own theme colours. The two system
 * boxes keep their own colours (they are not Frameling's). */
function installingDom() {
  const steps = (items) => items.map((t, i) => `<li><b>${i + 1}</b><span>${t}</span></li>`).join('');
  const html = `
<style>
#help-installing{position:fixed;left:40px;top:40px;width:1200px;height:550px;box-sizing:border-box;padding:28px 40px;background:var(--bg);color:var(--text);font-family:inherit;z-index:99999}
#help-installing h1{margin:0;font-size:32px;font-weight:700}
#help-installing .sub{margin:8px 0 0;font-size:19px;color:var(--muted)}
#help-installing .cols{display:flex;gap:40px;margin-top:22px}
#help-installing .card{flex:1;box-sizing:border-box;height:400px;padding:22px 24px;border:2px solid var(--line);border-radius:22px;background:var(--panel)}
#help-installing h2{margin:0 0 14px;font-size:22px;color:var(--sunny-deep, var(--chosen-bg))}
#help-installing ol{margin:0;padding:0;list-style:none}
#help-installing li{display:flex;align-items:center;gap:14px;margin:0 0 14px;font-size:19px}
#help-installing li b{flex:none;display:grid;place-items:center;width:28px;height:28px;border-radius:50%;background:var(--chosen-bg);color:var(--chosen-fg);font-size:16px}
#help-installing .win{margin-top:20px;padding:20px 20px 16px;border-radius:8px;background:#1f4e8c;color:#fff;position:relative;height:170px;box-sizing:border-box}
#help-installing .win h3{margin:0 0 8px;font-size:21px}
#help-installing .win p{margin:0;font-size:17px;color:#dbe6f5;line-height:1.35}
#help-installing .win u{display:inline-block;margin-top:10px;font-size:17px;font-weight:600;color:#fff;text-decoration:none;border-bottom:3px solid #ffc94a}
#help-installing .win .btn{position:absolute;right:20px;bottom:16px;padding:9px 30px;border:2px solid #fff;border-radius:4px;font-size:17px;font-weight:600}
#help-installing .mac{margin-top:20px;padding:18px 20px;border-radius:8px;background:#e9e6f1;color:#26242d;position:relative;height:170px;box-sizing:border-box}
#help-installing .mac h3{margin:0;font-size:18px;line-height:1.4}
#help-installing .mac p{margin:14px 0 0;font-size:17px;color:#5b5766}
#help-installing .mac .btn{position:absolute;right:20px;bottom:16px;padding:9px 26px;border-radius:4px;background:#5b86e5;color:#fff;font-size:17px;font-weight:600}
</style>
<h1>Opening Frameling the first time</h1>
<p class="sub">It's signed, but not with a paid certificate yet, so your computer asks you to say it's OK, once.</p>
<div class="cols">
 <div class="card"><h2>On Windows</h2><ol>${steps(['Open the installer or the portable .exe.', 'On the blue box, click More info.', 'Click Run anyway.'])}</ol>
  <div class="win"><h3>Windows protected your PC</h3><p>Microsoft Defender SmartScreen prevented an unrecognised app from starting.</p><u>More info</u><span class="btn">Run anyway</span></div></div>
 <div class="card"><h2>On a Mac</h2><ol>${steps(['Open the .dmg, drag Frameling to Applications.', 'Right-click Frameling, choose Open, then Open.', 'Or: Privacy &amp; Security &rsaquo; Open Anyway.'])}</ol>
  <div class="mac"><h3>&ldquo;Frameling&rdquo; can&rsquo;t be opened because<br>Apple cannot check it for malicious software.</h3><p>System Settings &rsaquo; Privacy &amp; Security</p><span class="btn">Open Anyway</span></div></div>
</div>`;
  return `(() => { const d = document.createElement('div'); d.id = 'help-installing'; d.innerHTML = ${JSON.stringify(html)}; document.body.appendChild(d); return true; })()`;
}

const entries = [
  // Preferences, General: the Units row.
  {
    name: 'units',
    steps: [template('bouncing-ball'), prefsPage('general'), wait(1800), scrollTo('.ui-pref-row', 'Units', 'center'), wait(300), ...shotOf('.ui-pref-row', 'Units', 10)],
  },
  // The new-drawing chooser: the cards.
  {
    name: 'new-document-cards',
    prefs: CALM,
    // Custom open, a favourite saved from an animation setup so it sits beside the cards, and the message about it gone.
    steps: [
      template('bouncing-ball'),
      cmd('file.newCustom'),
      wait(1300),
      js(`(() => { const f = (t) => [...document.querySelectorAll('.ui-custom label')].find((l) => l.textContent.trim().startsWith(t)).querySelector('input'); f('Width').focus(); })()`),
      { type: '1920' },
      js(`(() => { const f = (t) => [...document.querySelectorAll('.ui-custom label')].find((l) => l.textContent.trim().startsWith(t)).querySelector('input'); f('Height').focus(); })()`),
      { type: '1080' },
      js(`[...document.querySelectorAll('.ui-custom label')].find((l) => l.textContent.trim().startsWith('Add animation')).querySelector('input').click()`),
      wait(300),
      js(`[...document.querySelectorAll('.ui-custom label')].find((l) => l.textContent.trim().startsWith('Frames')).querySelector('input').focus()`),
      { type: '24' },
      js(`document.querySelector('[data-testid="welcome.custom.favourite"]').click()`),
      wait(300),
      js(`document.querySelector('[data-testid="welcome.favourite.name"]').focus()`),
      { type: 'Film 1080' },
      js(`document.querySelector('[data-testid="welcome.favourite.keep"]').click()`),
      wait(5500),
      { move: [1100, 40] },
      wait(600),
      ...shotOf('.ui-welcome', null, 0),
    ],
  },
  // The welcome sheet: cards and the start of the examples.
  {
    name: 'welcome',
    prefs: { ...CALM, firstDrawn: false },
    steps: [template('bouncing-ball'), js(`${F}.overlays.state.set((o) => ({ ...o, sheet: 'welcome' }))`), wait(1500), ...shotOf('.ui-welcome', null, 10)],
  },
  // The help window on its contents page.
  {
    name: 'using-help',
    prefs: CALM,
    steps: [template('bouncing-ball'), helpOpen(), wait(900), ...shotOf('.ui-help-modal', null, 10)],
  },
  // The command palette with a search typed.
  {
    name: 'command-palette',
    prefs: CALM,
    steps: [template('bouncing-ball'), cmd('view.commandPalette'), wait(700), { type: 'onion' }, wait(500), ...shotOf('.ui-palette', null, 12)],
  },
  // Preferences, Keyboard.
  {
    name: 'keyboard-shortcuts',
    prefs: CALM,
    steps: [template('bouncing-ball'), prefsPage('keyboard'), wait(900), ...shotOf('.ui-prefs', null, 10)],
  },
  // Preferences, Performance: the card found (the harness gives a fixed ordinary report), and the settings under it.
  {
    name: 'performance',
    prefs: CALM,
    size: [1280, 1300],
    steps: [template('bouncing-ball'), prefsPage('performance'), wait(1500), js(`document.querySelector('.ui-prefs').style.height = '1200px'; true`), wait(300), ...shotOf('.ui-prefs', null, 10)],
  },
  // Preferences, General.
  {
    name: 'preferences',
    steps: [template('bouncing-ball'), prefsPage('general'), wait(1800), ...shotOf('.ui-prefs', null, 10)],
  },

  // Preferences, the search box in use: "smoothing" is what other apps call the stabilizer.
  {
    name: 'preferences-search',
    prefs: CALM,
    steps: [
      template('bouncing-ball'),
      prefsPage('general'),
      wait(1500),
      js(`(() => { const i = document.querySelector('[data-testid="prefs-search"]'); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(i, 'smoothing'); i.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`),
      wait(600),
      ...shotOf('.ui-prefs', null, 10),
    ],
  },

  // Preferences, Features.
  {
    name: 'features',
    size: [1280, 1000], // the list now has Camera, Particles, Text and Godot exports
    // With the streaming tools tucked away, scrolled to the bottom: the one Streaming tools switch, and the nine folded under it.
    steps: [template('bouncing-ball'), js(`for (const id of ['stream-guess', 'stream-votes', 'stream-overlay', 'stream-twitch', 'prompt-jar', 'quill-reacts', 'stream-dares', 'stream-penmods', 'stream-door']) __framelingFeatures.set(id, false); true`), prefsPage('features'), wait(1800), js(`document.querySelector('.ui-prefs').style.height = '880px'; true`), wait(300), js(`(() => { let p = document.querySelector('.features-page'); while (p && p.scrollHeight <= p.clientHeight + 2) p = p.parentElement; if (p) p.scrollTop = p.scrollHeight; return true; })()`), wait(300), ...shotOf('.ui-prefs', null, 10)],
  },

  // Preferences, Behaviour: every choice listed, and the button that switches the questions off.
  {
    name: 'behaviour-choice',
    prefs: CALM,
    size: [1280, 1000],
    steps: [template('bouncing-ball'), prefsPage('behaviour'), wait(1500), ...shotOf('.ui-prefs', null, 10)],
  },
  // Quill's offer of a bigger interface on a very dense screen (a pretend 4k panel; the capture screen isn't one).
  {
    name: 'interface-size',
    prefs: CALM,
    steps: [
      template('bouncing-ball'),
      js(`${F}.screenOffer({ id: 7, width: 3840, height: 2160, scaleFactor: 1, workWidth: 3840, workHeight: 2100 })`),
      wait(1200),
      ...shotOf('.ui-choice', null, 16),
    ],
  },
  // The tightened layout on a 1280 x 720 screen (the capture window is that size, and told it is that screen).
  {
    name: 'small-screens',
    prefs: CALM,
    size: [1280, 720],
    steps: [
      template('bouncing-ball'),
      js(`${F}.fit.consider({ id: 7, width: 1280, height: 720, scaleFactor: 1, workWidth: 1280, workHeight: 720 })`),
      wait(1200),
      ...settle,
      { shot: '@' },
    ],
  },
  // Preferences, General: the top of the page (mode, theme, look).
  {
    name: 'look-and-feel',
    steps: [template('bouncing-ball'), prefsPage('general'), wait(1800), ...settle, { shot: '@', crop: [180, 176, 920, 446] }],
  },
  // Preferences, Themes: both groups of cards, the mode switch.
  {
    name: 'themes',
    prefs: CALM,
    steps: [template('bouncing-ball'), prefsPage('themes'), wait(1200), ...shotOf('.ui-prefs', null, 10)],
  },
  // The theme editor, opened on a copy of the theme in use ("Make my own theme" copies the one you are using).
  {
    name: 'theme-editor',
    prefs: CALM,
    steps: [template('bouncing-ball'), prefsPage('themes'), wait(1200), clickText('button', 'Make my own theme'), wait(1500), ...shotOf('.ui-prefs', null, 10)],
  },
  // Preferences, Workspaces: the built-ins, one in use, and two of your own.
  {
    name: 'workspaces',
    prefs: CALM,
    steps: [
      template('bouncing-ball'),
      js(`(() => { const d = ${F}.dock; d.applyWorkspace('draw'); d.floatPanel('preview', { x: 760, y: 120 }); d.saveWorkspace('Preview on the side'); d.applyWorkspace('draw'); d.placeTools('top'); d.saveWorkspace('Tools along the top'); d.applyWorkspace('animate'); return true; })()`),
      wait(600),
      prefsPage('workspaces'),
      wait(1200),
      ...shotOf('.ui-prefs', null, 10),
    ],
  },
  // Preferences, General scrolled to Sounds and Volume.
  {
    name: 'sounds',
    steps: [template('bouncing-ball'), prefsPage('general'), wait(1800), scrollTo('.ui-pref-row', 'Look', 'start'), wait(300), ...settle, ...shotOf('.ui-prefs', null, 10)],
  },
  // Preferences, Keyboard, with the Flash / Animate shortcut set picked.
  {
    name: 'shortcut-sets',
    prefs: { ...CALM, keymapSet: 'flash' },
    steps: [template('bouncing-ball'), prefsPage('keyboard'), wait(1200), focusType('input[type=search][aria-label="Search shortcuts"]', 'F5'), wait(500), ...shotOf('.ui-prefs', null, 10)],
  },
  // A drawn picture of what the first time looks like: the Windows and macOS "say it is OK" boxes, in the app's colours.
  {
    name: 'installing',
    width: 1200,
    steps: [template('bouncing-ball'), js(installingDom()), wait(400), ...settle, ...shotOf('#help-installing', null, 0)],
  },

  // The tool strip on a vector layer as it comes: group names over the groups, only the tools that work here, the tooltip on the Brush.
  {
    name: 'tool-strip',
    prefs: CALM,
    steps: [template('bouncing-ball'), wait(800), { clickOn: "[data-command='tools.brush']", hover: true, after: 1800 }, ...settle, { shot: '@', crop: [0, 40, 380, 720] }],
  },
  // Two tools dragged: the eyedropper into the drawing group, then the pen into a group of its own between two others.
  {
    name: 'tool-arrange',
    // Group names off and tools greyed rather than hidden, so the strip is as it was when the drag points below were measured.
    prefs: { ...CALM, toolNames: false, toolsOffLayer: 'grey' },
    steps: [
      template('bouncing-ball'),
      wait(1000),
      ...settle,
      { rec: '@', crop: [0, 40, 400, 640], every: 70 },
      wait(1200),
      { dragOn: '[data-tool-id="pen"]', to: '[data-tool-gap="3"]', toDy: 12, steps: 14, delay: 50, hold: 1200, after: 300 },
      { move: [300, 500] },
      wait(1400),
      { dragOn: '[data-tool-id="eyedropper"]', to: '[data-tool-group="draw"]', steps: 14, delay: 50, hold: 1200, after: 300 },
      { move: [300, 500] },
      wait(1400),
      // Then the new group gets a name: double-click the divider above it, type, Save.
      js(`(() => { const gap = document.querySelector('[data-tool-gap="3"]'); gap.dispatchEvent(new MouseEvent('dblclick', { bubbles: true })); return true; })()`),
      wait(900),
      { type: 'Pens', after: 900 },
      clickText('.ui-dock-rename button', 'Save'),
      { move: [300, 500] },
      wait(900),
      // Resting on the divider shows the name.
      { clickOn: '[data-tool-gap="3"]', hover: true, after: 2200 },
      { rec: 'stop' },
    ],
  },
  // Moving the tool strip by its grip: first pulled wider by its edge, then out over the canvas, back on the left exactly as it was, then the right, the top and
  // the bottom, a drop on the top bar that springs back, and home again. Edges are reached from the middle of the work area.
  {
    name: 'tool-move',
    prefs: CALM,
    steps: [
      template('bouncing-ball'),
      wait(1000),
      ...settle,
      { rec: '@', crop: [0, 0, 1280, 800], every: 80 },
      wait(1000),
      // The width edge pulls the strip wider (a different thing from the grip), so the return shows the width is kept.
      { dragOn: '.ui-rail-splitter', to: '.ui-rail-splitter', toDx: 64, steps: 10, delay: 40, hold: 500, after: 300 },
      { move: [620, 420] },
      wait(900),
      { dragOn: '.ui-tools-grip', to: '.ui-canvas', steps: 12, delay: 45, hold: 1100, after: 1100 },
      { dragOn: '.ui-tools-grip', to: '.ui-body', toDx: -610, steps: 12, delay: 45, hold: 1500, after: 1200 },
      { dragOn: '.ui-tools-grip', to: '.ui-body', toDx: 610, steps: 12, delay: 45, hold: 1100, after: 1100 },
      { dragOn: '.ui-tools-grip', to: '.ui-body', toDy: -330, steps: 12, delay: 45, hold: 1100, after: 1100 },
      { dragOn: '.ui-tools-grip', to: '.ui-body', toDy: 330, steps: 12, delay: 45, hold: 1100, after: 1100 },
      { dragOn: '.ui-tools-grip', to: '.ui-topbar', steps: 12, delay: 45, hold: 1300, after: 1300 },
      { dragOn: '.ui-tools-grip', to: '.ui-body', toDx: -610, steps: 12, delay: 45, hold: 900, after: 1500 },
      { rec: 'stop' },
    ],
  },

  // Change the tools: open it, name a group, start one, move a tool, put one away, fold a group, put it all back.
  {
    name: 'tool-builder',
    prefs: CALM,
    steps: [
      template('bouncing-ball'),
      wait(1000),
      ...settle,
      { rec: '@', crop: [0, 40, 720, 640], every: 70 },
      wait(900),
      cmd('view.toolbarBuilder'),
      wait(1500),
      // Name a group: Shapes becomes Blocking.
      { clickOn: '[data-tool-head="shapes"] .ui-tool-head-name', after: 700 },
      { type: 'Blocking', after: 700 },
      clickText('.ui-dock-rename button', 'Save'),
      { move: [560, 500] },
      wait(1100),
      // Make a group: a click on the Star opens its menu, and Start a new group here divides the shapes there.
      js(`document.querySelector('[data-tool-id="star"]')?.scrollIntoView({ block: 'center' })`),
      wait(400),
      { clickOn: '[data-tool-id="star"]', after: 900 },
      { clickOn: '.ui-menu-item', text: 'Start a new group here', after: 400 },
      { move: [560, 500] },
      wait(1300),
      // Move a tool: the Text tool goes up into the drawing group.
      { dragOn: '[data-tool-id="text"]', to: '[data-tool-group="draw"]', hold: 800 },
      wait(1300),
      // Put one away: the Eraser goes onto the shelf.
      { dragOn: '[data-tool-id="eraser"]', to: '[data-tool-shelf]', hold: 800 },
      wait(1300),
      // Fold a group: the Select group becomes one button.
      { clickOn: '[data-tool-head="select"] .ui-tool-fold', after: 400 },
      { move: [560, 500] },
      wait(1500),
      // Make the strip wider: drag its inner edge until the longest group name shows whole.
      { dragOn: '.ui-rail-splitter', to: '.ui-rail-splitter', toDx: 125, steps: 24, delay: 40, hold: 500 },
      { move: [560, 500] },
      wait(1800),
      // Put it all back: the width goes too.
      { clickOn: '.ui-tb-back', after: 500 },
      { move: [560, 500] },
      wait(1800),
      { rec: 'stop' },
    ],
  },
  // Lock the tools: right-click the strip, Lock the tools, try to carry it (it says why), then Unlock and carry it.
  {
    name: 'lock-layout',
    prefs: CALM,
    steps: [
      template('bouncing-ball'),
      wait(1000),
      ...settle,
      { rec: '@', crop: [0, 0, 1280, 800], every: 80 },
      wait(900),
      // Right-click the Ellipse (a button on its own: the Brush and the Eraser open their pull-outs instead).
      { rclickOn: '[data-tool-id="ellipse"]' },
      wait(1200),
      { clickOn: '.ui-menu-item', text: 'Lock the tools', after: 700 },
      { move: [620, 420] },
      wait(900),
      // Locked: the grip is gone (a small lock sits where it was), and the rail's edge can't be grabbed.
      wait(2600),
      // The menu now offers Unlock, with the rest greyed and a reason under each.
      { rclickOn: '[data-tool-id="ellipse"]' },
      wait(2200),
      { clickOn: '.ui-menu-item', text: 'Unlock the tools', after: 700 },
      { move: [620, 420] },
      wait(900),
      // Unlocked: the same drag works.
      { dragOn: '.ui-tools-grip', to: '.ui-body', toDx: 610, steps: 12, delay: 45, hold: 1000, after: 1100 },
      { dragOn: '.ui-tools-grip', to: '.ui-body', toDx: -610, steps: 12, delay: 45, hold: 900, after: 1300 },
      { rec: 'stop' },
    ],
  },
  // The View menu open under the menu bar.
  {
    name: 'menus',
    prefs: CALM,
    steps: [template('bouncing-ball'), wait(800), { click: [255, 24] }, wait(900), ...settle, { shot: '@', crop: [120, 0, 470, 640] }],
  },
  // The strip at the bottom: zoom, size, speed, frame.
  {
    name: 'status-bar',
    prefs: CALM,
    steps: [template('bouncing-ball'), wait(800), ...settle, { shot: '@', crop: [0, 770, 760, 30] }],
  },
  // The drawing's name in the top bar, picked to rename, with the undo and redo buttons beside it.
  {
    name: 'document-name',
    prefs: CALM,
    steps: [template('bouncing-ball'), wait(800), { click: [926, 23] }, wait(500), ...settle, { shot: '@', crop: [560, 0, 720, 46] }],
  },
  // A little message with an Undo button: delete everything with Select All, Delete.
  {
    name: 'messages',
    prefs: CALM,
    steps: [
      template('bouncing-ball'),
      wait(800),
      key('v'),
      { click: [700, 380] },
      key('a', ['control']),
      wait(200),
      js(`window.__gone = ${F}.store().get().ui.selection.length`),
      key('Delete'),
      wait(500),
      js(`${F}.toast('Deleted ' + window.__gone + ' shapes.', { action: { label: 'Undo', run: () => ${F}.store().undo() } })`),
      wait(900),
      ...shotOf('.ui-toast', null, 22),
    ],
  },
  // The examples: the chooser scrolled to the cards.
  {
    name: 'examples',
    prefs: CALM,
    steps: [template('bouncing-ball'), js(`${F}.overlays.state.set((o) => ({ ...o, sheet: 'examples' }))`), wait(1500), ...shotOf('.ui-welcome', null, 10)],
  },
  // The Panels list on the right rail.
  {
    name: 'panels',
    prefs: CALM,
    steps: [template('bouncing-ball'), wait(800), clickText('[data-panels-button]', 'Panels'), wait(900), ...settle, wait(300), { shot: '@', crop: [760, 120, 520, 640] }],
  },
  // The explanations tucked away: the Variations heading in the Artboards panel with its ? icon pointed at, the words in the tip.
  {
    name: 'explanations',
    prefs: { ...CALM, showExplanations: false },
    steps: [
      template('bouncing-ball'),
      js(`${F}.showPanel('artboards')`),
      wait(1200),
      ...settle,
      { clickOn: '.sy-section-title .ui-explain', hover: true, after: 1400 },
      { shot: '@', crop: [660, 90, 620, 440] },
    ],
  },
  // Stacked groups: Preview dragged off the rail to the bottom edge of the right side, then the line between them pulled.
  {
    name: 'panel-groups',
    prefs: CALM,
    steps: [
      template('bouncing-ball'),
      wait(1000),
      ...settle,
      { rec: '@', crop: [880, 40, 400, 760], every: 70 },
      wait(1200),
      ...dragSlow([[1233, 338], [1150, 480], [1090, 700], [1090, 712]], { n: 8, after: 70, hold: 1400 }),
      wait(1400),
      ...dragSlow([[1090, 404], [1090, 360], [1090, 290]], { n: 8, after: 70, hold: 500 }),
      { move: [600, 500] },
      wait(1800),
      { rec: 'stop' },
    ],
  },

  // Reset panels to defaults: a window dragged out, a panel stacked, two renamed or closed, the side pulled wide; then the menu entry, and its Undo.
  {
    name: 'panels-back',
    prefs: CALM,
    choices: { 'panels.putBackWindows': 'dock' },
    steps: [
      template('bouncing-ball'),
      wait(1000),
      ...settle,
      { rec: '@', crop: [0, 0, 1280, 800], every: 80 },
      wait(1000),
      ...dragSlow([[1233, 338], [1100, 320], [600, 235]], { n: 9, after: 70, hold: 900 }),
      wait(600),
      ...dragSlow([[1233, 290], [1150, 480], [1090, 700], [1090, 712]], { n: 8, after: 70, hold: 700 }),
      wait(500),
      js(`${F}.dock.resizeZone('right', 440); ${F}.dock.renamePanel('layers', 'My layers'); ${F}.dock.hidePanel('history'); true`),
      wait(1500),
      { rclick: [1233, 165] },
      wait(1300),
      { clickOn: '.ui-menu-item', text: 'Reset panels to defaults', after: 900 },
      { move: [640, 420] },
      wait(2600),
      { clickOn: '.ui-toast button', text: 'Undo', after: 900 },
      wait(1600),
      { rclick: [1233, 165] },
      wait(900),
      { clickOn: '.ui-menu-item', text: 'Reset panels to defaults', after: 900 },
      { move: [640, 420] },
      wait(2200),
      { rec: 'stop' },
    ],
  },

  // Undo and redo: three strokes drawn, taken back one at a time, then put back.
  {
    name: 'undo',
    prefs: CALM,
    width: 800,
    steps: [
      template('blank-vector'),
      key('b'),
      wait(800),
      ...settle,
      { rec: '@', crop: [0, 0, 1280, 520], every: 80 },
      wait(500),
      js(`${F}.store().setUi({ color: '#ff4f8b' })`),
      { drag: [[240, 190], [400, 180], [560, 188], [700, 180]], steps: 8, delay: 14 },
      wait(300),
      js(`${F}.store().setUi({ color: '#ffa63d' })`),
      { drag: [[240, 270], [400, 262], [560, 270], [700, 262]], steps: 8, delay: 14 },
      wait(300),
      js(`${F}.store().setUi({ color: '#27c19a' })`),
      { drag: [[240, 350], [400, 342], [560, 350], [700, 342]], steps: 8, delay: 14 },
      wait(900),
      key('z', ['control']),
      wait(600),
      key('z', ['control']),
      wait(600),
      key('z', ['control']),
      wait(900),
      key('z', ['control', 'shift']),
      wait(600),
      key('z', ['control', 'shift']),
      wait(600),
      key('z', ['control', 'shift']),
      wait(1200),
      { rec: 'stop' },
    ],
  },

  // Quill's hello, step by step: hello, what you make, colours (looked at, not changed), settings, then the last page (a name, and the start).
  {
    name: 'first-run',
    steps: [
      template('bouncing-ball'),
      wait(500),
      js(`${F}.overlays.state.set((o) => ({ ...o, onboarding: true, sheet: null }))`),
      wait(1500),
      ...settle,
      { rec: '@', crop: [41, 16, 1198, 764], every: 100 },
      wait(3600),
      next(),
      wait(1800),
      clickText('.ob-card', 'Sketches'),
      wait(1800),
      clickText('.ob-card', 'Game sprites'),
      wait(2200),
      next(),
      wait(3200),
      next(),
      wait(3000),
      next(),
      wait(1200),
      focusType('#ob-name-input', 'Bouncy Pancake'),
      wait(3200),
      { rec: 'stop' },
    ],
  },
  // Quill's goodbye: Show Quill turned off on the settings step, then back on.
  {
    name: 'quill-goodbye',
    steps: [
      template('bouncing-ball'),
      wait(500),
      js(`${F}.overlays.state.set((o) => ({ ...o, onboarding: true, sheet: null }))`),
      wait(1500),
      next(),
      wait(700),
      next(),
      wait(700),
      next(),
      wait(1800),
      ...settle,
      { rec: '@', crop: [41, 16, 1198, 764], every: 100 },
      wait(1500),
      clickSwitch('Show Quill'),
      wait(6500),
      clickSwitch('Show Quill'),
      wait(3500),
      { rec: 'stop' },
    ],
  },

  // A quick tour: pick an example, play it, look at Export and Help, then draw on it.
  {
    name: 'tour',
    steps: [
      wait(500),
      cmd('file.new'),
      wait(1500),
      ...settle,
      { rec: '@', crop: [0, 0, 1280, 800], every: 100 },
      wait(2200),
      clickText('.ui-example', 'Bouncing ball'),
      wait(2000),
      cmd('timeline.play'),
      wait(3000),
      cmd('timeline.play'),
      wait(700),
      cmd('file.export'),
      wait(2800),
      key('Escape'),
      wait(800),
      cmd('help.contents'),
      wait(2500),
      key('Escape'),
      wait(800),
      key('b'),
      js(`${F}.store().setUi({ color: '#ff4f8b' })`),
      { drag: [[330, 170], [430, 130], [530, 170], [630, 135]], steps: 10, delay: 16 },
      wait(1800),
      { rec: 'stop' },
    ],
  },

  // Properties: the settings for what you are doing, as sections. Select a symbol and its sections lead; fold one; find a panel.
  {
    name: 'properties',
    prefs: CALM,
    width: 1000,
    steps: [
      template('bouncing-logo'),
      js(`${F}.store().setUi({ frame: 30 })`),
      key('v'),
      wait(1000),
      ...settle,
      { rec: '@', crop: [0, 0, 1280, 800], every: 100 },
      wait(2200),
      { click: [472, 278] },
      wait(2800),
      clickText('.rd-sec-toggle', 'Symbol and motion'),
      wait(1500),
      clickText('.rd-sec-toggle', 'Symbol and motion'),
      wait(1500),
      clickText('[data-panels-button]', 'Panels'),
      wait(1400),
      focusType('input[aria-label="Find a panel"]', 'glow'),
      wait(2200),
      key('Escape'),
      wait(1200),
      { rec: 'stop' },
    ],
  },

  // Floating windows: pop Preview out of the rail onto the canvas, group Lip sync with it, then move the window.
  {
    name: 'floating-windows',
    prefs: CALM,
    steps: [
      template('bouncing-ball'),
      wait(1000),
      ...settle,
      { rec: '@', crop: [0, 0, 1280, 800], every: 70 },
      wait(1200),
      ...dragSlow([[1233, 338], [1100, 320], [600, 235]], { n: 9, after: 70, hold: 1300 }),
      wait(1400),
      ...dragSlow([[1233, 290], [900, 250], [760, 233]], { n: 8, after: 70, hold: 1000 }),
      wait(1600),
      ...dragSlow([[860, 233], [700, 190], [540, 135]], { n: 9, after: 70, hold: 600 }),
      wait(1000),
      // Then the keyboard: Alt and Shift with the arrow keys on the window's grip make it bigger.
      js(`(() => { document.querySelector('.ui-float-grip').focus(); return true; })()`),
      wait(700),
      ...[1, 2, 3, 4].map(() => ({ key: 'Right', mods: ['alt', 'shift'], after: 260 })),
      ...[1, 2, 3].map(() => ({ key: 'Down', mods: ['alt', 'shift'], after: 260 })),
      wait(1800),
      { rec: 'stop' },
    ],
  },

  // The first quest: start it from the welcome sheet, open the Quests panel, and let "Show me" do the steps.
  {
    name: 'quests-first-steps',
    prefs: { firstDrawn: false },
    steps: [
      template('bouncing-ball'),
      js(`${F}.overlays.state.set((o) => ({ ...o, sheet: 'welcome' }))`),
      wait(1500),
      ...settle,
      { rec: '@', crop: [0, 0, 1280, 800], every: 100 },
      wait(2200),
      clickText('.ui-quest .ui-btn', 'Show me'),
      wait(2400),
      clickText('.rd-item', 'Quests'),
      wait(2200),
      clickText('.qb-go', ''),
      wait(2700),
      clickText('.qb-go', ''),
      wait(2700),
      clickText('.qb-go', ''),
      wait(2700),
      clickText('.qb-go', ''),
      wait(2700),
      { rec: 'stop' },
    ],
  },
  // The quest card finds free room beside what the step points at; drag it, tuck it away, bring it back.
  {
    name: 'quest-card',
    size: [1280, 720],
    prefs: { firstDrawn: true },
    steps: [
      js(`${F}.quests.start('first-animation')`),
      wait(2200),
      ...settle,
      { rec: '@', crop: [0, 0, 1280, 720], every: 100 },
      wait(1200),
      clickText('.qb-go', 'Show me'),
      wait(2600),
      clickText('.qb-go', 'Next'),
      wait(2600),
      // Step two points at the Copy button in the timeline, and the card keeps off it. Drag the card across.
      js(`(() => { const h = document.querySelector('.qb-head'); const r = h.getBoundingClientRect(); const x = r.left + 40, y = r.top + 12;
        h.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, cancelable: true, button: 0, clientX: x, clientY: y }));
        let i = 0; const step = () => { i++; window.dispatchEvent(new PointerEvent('pointermove', { clientX: x + i * 26, clientY: y - i * 22 })); if (i < 14) setTimeout(step, 60); else window.dispatchEvent(new PointerEvent('pointerup', { clientX: x + i * 26, clientY: y - i * 22 })); };
        step(); return true; })()`),
      wait(2200),
      // Tuck it away for a moment, then bring it back.
      js(`document.querySelector('.qb-tuck').click()`),
      wait(2000),
      js(`document.querySelector('.qb-tuck').click()`),
      wait(2400),
      { rec: 'stop' },
    ],
  },
  // The His things tab of Quill's house: the drawings he has been given.
  {
    name: 'quill-things',
    prefs: CALM,
    steps: [
      template('bouncing-ball'),
      wait(800),
      panel('quill-pet'),
      wait(900),
      clickText('.qp-tabs .ui-seg', 'His things'),
      wait(500),
      js(`(() => { const s = ${F}.store(); for (const f of [0, 6, 12]) { s.setUi({ frame: f }); document.querySelector('.qp-give').click(); } return true; })()`),
      wait(2200),
      js(`document.querySelector('.qp-panel').scrollIntoView({ block: 'start' })`),
      ...settle,
      tag('.qp-panel'),
      shotEl(2),
    ],
  },
  // The Presents tab of Quill's house: a present he has made, with the tab bar above it.
  {
    name: 'quill-presents',
    prefs: CALM,
    steps: [
      template('bouncing-ball'),
      wait(800),
      panel('quill-pet'),
      wait(900),
      // Give him a couple of frames on His things, then have him make one out of the newest and show the Presents tab.
      clickText('.qp-tabs .ui-seg', 'His things'),
      wait(500),
      js(`(() => { const s = ${F}.store(); for (const f of [0, 8]) { s.setUi({ frame: f }); document.querySelector('.qp-give').click(); } return true; })()`),
      wait(2200),
      js(`window.__framelingQuillPet.present()`),
      wait(1800),
      clickText('.qp-tabs .ui-seg', 'Presents'),
      wait(600),
      js(`document.querySelector('.qp-panel').scrollIntoView({ block: 'start' })`),
      ...settle,
      tag('.qp-panel'),
      shotEl(2),
    ],
  },
  // The Room tab once you have made things: a drawing of yours on his wall and a sprite of yours as a toy on his floor.
  {
    name: 'quill-yours',
    prefs: CALM,
    steps: [
      template('bouncing-ball'),
      wait(800),
      js(`window.__framelingQuillPet.made.clear()`),
      panel('quill-pet'),
      wait(900),
      js(`window.__framelingQuillPet.made.fromOpen('Bouncing ball', 6)`),
      template('hero-sprites'),
      wait(800),
      js(`window.__framelingQuillPet.made.fromOpen('Hero', 0)`),
      wait(900),
      js(`document.querySelector('.qp-panel').scrollIntoView({ block: 'start' })`),
      ...settle,
      tag('.qp-panel'),
      shotEl(2),
    ],
  },
  // The Quill tab: he potters about, you give him a stroke, and the bar shows how well you know each other.
  {
    name: 'quill-pet',
    prefs: CALM,
    steps: [
      template('bouncing-ball'),
      wait(800),
      panel('quill-pet'),
      // A colour worth giving him, so the strip under him reads.
      js(`${F}.store().setUi({ color: '#ff6f91' })`),
      wait(1200),
      ...settle,
      tag('.qp-panel'),
      { rec: '@', el: '[data-shot]', pad: 0, every: 70 },
      wait(1600),
      clickText('.qp-pat', ''),
      wait(2000),
      // His pencils take the colour you are drawing with, and he keeps a picture of the frame you are on.
      clickText('.qp-feed', ''),
      wait(2600),
      { rec: 'stop' },
    ],
  },
  // The Room after a long break: what he got up to, with the toy he moved on the floor and him found asleep somewhere new.
  {
    name: 'quill-lately',
    prefs: CALM,
    steps: [
      template('bouncing-ball'),
      wait(800),
      panel('quill-pet'),
      wait(900),
      clickText('.qp-tabs .ui-seg', 'His things'),
      wait(500),
      js(`(() => { const s = ${F}.store(); for (const f of [0, 6, 12]) { s.setUi({ frame: f }); document.querySelector('.qp-give').click(); } for (const c of ['#ff6f91', '#4cc9a0', '#5b8def']) __framelingQuillPet.tell({ kind: 'noticed', colour: c }); return true; })()`),
      wait(2200),
      js(`__framelingQuillPet.comeBack(400, 11)`),
      // Let the fuss of giving settle first, so he is still asleep where he was found when the Room opens.
      wait(4600),
      clickText('.qp-tabs .ui-seg', 'Room'),
      wait(900),
      js(`document.querySelector('.qp-panel').scrollIntoView({ block: 'start' })`),
      ...settle,
      tag('.qp-panel'),
      shotEl(2),
    ],
  },
  // Quill waking from a nap: left alone for a minute he dozes off, then a nudge of the mouse wakes him with a stretch.
  {
    name: 'quill-wake',
    steps: [
      template('bouncing-ball'),
      wait(800),
      panel('quill-pet'),
      wait(1500),
      tag('.qp-him'),
      // No input for the minute it takes him to nod off.
      wait(64000),
      { rec: '@', el: '[data-shot]', pad: 10, every: 50 },
      wait(1200),
      js(`window.dispatchEvent(new Event('pointermove')); true`),
      wait(2600),
      { rec: 'stop' },
    ],
  },
  // The workspace switcher at the top: press each tab and watch the room rearrange.
  {
    name: 'workspace-switcher',
    // Wide enough for the tabs (a window under 1400 wide shows the chip instead).
    size: [1600, 900],
    prefs: CALM,
    steps: [
      template('bouncing-ball'),
      wait(900),
      { rec: '@', crop: [0, 0, 1600, 900], every: 80 },
      wait(1200),
      { clickOn: '.ws-tab', text: 'Animate', after: 1800 },
      { clickOn: '.ws-tab', text: 'Pixel', after: 1800 },
      { clickOn: '.ws-tab', text: 'Draw', after: 1600 },
      { rec: 'stop' },
    ],
  },
];

module.exports = entries.map((e) => ({ ...e, steps: e.steps.flat() }));
