// Looks at every drop-down in the real app, closed and open, and drives it with the keys and the mouse.
//
//   npm run build && xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/select-audit.cjs <outDir> [options]
//
//   --renderer <dir>   a build's dist/renderer (default this tree's), so the same run can shoot an older build for the "before"
//   --theme dark|light which theme (default dark)
//   --only a,b         just these places (names from select-audit-places.cjs)
//   --keys             the keyboard and pointer run instead of the pictures: one line per check, as JSON in keys.json
//   --seq "Space,Down,Enter" --only <place>   presses those keys on that place's first drop-down and prints its state after each
//   --dom <place>      prints the browser's own parts inside that place's first drop-down (what a rule can and can't reach)
//   --each             a short run over every place: pick an answer with the mouse and with the keys, and see that the change fires once with the right value (each.json)
//
// The pictures are taken of the X screen (not the page), because the old drop-down list was a window of its own and a
// page capture never holds it. So this must run under xvfb, with the window on that screen at 0,0.
//
// It writes <outDir>/<theme>/<place>-<n>-closed.png and -open.png (each a crop around the drop-down, the open one wide
// enough for the whole list), and places.json with what it measured: the box of the drop-down and the row it sits in,
// whether anything in the row is cut off or scrolls sideways, whether the words sit on one line, and where the open
// list landed against the window.
const { app, BrowserWindow, ipcMain } = require('electron');
const gpu = require('../lib/gpu.cjs');
gpu.use('software', { noGpu: true });
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const { installIpcStubs } = require('../ipc-stubs.cjs');
const { PLACES } = require('./select-audit-places.cjs');

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const fail = (why) => {
  console.error(`select-audit failed: ${why?.stack ?? why}`);
  app.exit(2);
};
process.on('unhandledRejection', fail);
process.on('uncaughtException', fail);

const argv = process.argv.slice(2).filter((a) => !a.endsWith('select-audit.cjs'));
const flag = (name) => {
  const i = argv.indexOf(`--${name}`);
  if (i >= 0) argv.splice(i, 1);
  return i >= 0;
};
const opt = (name, def) => {
  const i = argv.indexOf(`--${name}`);
  if (i < 0) return def;
  const v = argv[i + 1];
  argv.splice(i, 2);
  return v;
};
const rendererDir = path.resolve(opt('renderer', path.join(__dirname, '../../dist/renderer')));
const theme = opt('theme', 'dark');
const only = (opt('only', '') || '').split(',').filter(Boolean);
const keysRun = flag('keys');
const eachRun = flag('each');
const probe = opt('eval', '');
const seq = opt('seq', '');
const dom = opt('dom', '');
const seqSelect = Number(opt('nth', 0));
const [outDir] = argv;
if (!outDir) {
  console.error('usage: electron scripts/e2e/select-audit.cjs <outDir> [--renderer dir] [--theme dark|light] [--only a,b] [--keys]');
  process.exit(2);
}
const W = 1600;
const H = 1000;
app.setPath('userData', fs.mkdtempSync(path.join(os.tmpdir(), 'frameling-selaudit-')));

// A page script that never answers (a plugin that will not load) must not stall the whole run.
const js = (win, code) =>
  Promise.race([
    win.webContents.executeJavaScript(`(async () => { ${code} })()`),
    new Promise((_, no) => setTimeout(() => no(new Error('the page did not answer in 25 s')), 25_000)),
  ]);

/** The X screen as a PNG file. */
function screen(file) {
  const buf = execFileSync('import', ['-window', 'root', 'png:-'], { maxBuffer: 64 * 1024 * 1024 });
  fs.writeFileSync(file, buf);
}

function crop(src, dst, box) {
  const x = Math.max(0, Math.round(box.x));
  const y = Math.max(0, Math.round(box.y));
  const w = Math.min(W - x, Math.round(box.w));
  const h = Math.min(H - y, Math.round(box.h));
  execFileSync('convert', [src, '-crop', `${w}x${h}+${x}+${y}`, '+repage', dst]);
}

/** The box that changed between two screens (the open list), or null. */
function diffBox(a, b, strip) {
  let info = '';
  const sx = Math.max(0, Math.round(strip.x));
  const sw = Math.min(W - sx, Math.round(strip.w));
  try {
    info = execFileSync('convert', [a, '-crop', `${sw}x${H}+${sx}+0`, '+repage', '(', b, '-crop', `${sw}x${H}+${sx}+0`, '+repage', ')', '-compose', 'difference', '-composite', '-colorspace', 'Gray', '-threshold', '2%', '-trim', 'info:'], { stdio: ['ignore', 'pipe', 'ignore'] }).toString();
  } catch {
    return null;
  }
  // "png:- PNG 300x200 1600x1000+640+300 ..." : the trimmed size and its offset
  const m = info.match(/ (\d+)x(\d+) \d+x\d+\+(\d+)\+(\d+)/);
  if (!m) return null;
  const [w, h, x, y] = [Number(m[1]), Number(m[2]), Number(m[3]), Number(m[4])];
  return { x: x + sx, y, w, h };
}

const find = (root) => `
  const vis = (el) => {
    for (let p = el; p && p.nodeType === 1; p = p.parentElement) {
      const cs = getComputedStyle(p);
      if (cs.display === 'none' || cs.visibility === 'hidden' || cs.opacity === '0') return false;
    }
    const r = el.getBoundingClientRect();
    return r.width > 4 && r.height > 4;
  };
  const all = [...document.querySelectorAll(${JSON.stringify(root || 'body') + " + ' select'"})].filter(vis);
`;

/** What one drop-down looks like in the layout: its box, and whether its row copes with it. */
const MEASURE = `
  const s = window.__sa_el;
  const r = s.getBoundingClientRect();
  const cs = getComputedStyle(s);
  const line = parseFloat(cs.lineHeight) || parseFloat(cs.fontSize) * 1.2;
  // Walk up: the first ancestor that clips or scrolls, and whether the drop-down pokes out of it.
  let clip = null;
  let sideways = null;
  for (let a = s.parentElement; a && a !== document.documentElement; a = a.parentElement) {
    const ac = getComputedStyle(a);
    const ar = a.getBoundingClientRect();
    if (!sideways && a.scrollWidth > a.clientWidth + 1 && ac.overflowX !== 'visible') sideways = { cls: a.className.toString().slice(0, 40), scroll: a.scrollWidth, client: a.clientWidth };
    if (!clip && (ac.overflowX !== 'visible' || ac.overflowY !== 'visible') && ar.width > 0 && (r.right > ar.right + 0.5 || r.left < ar.left - 0.5)) clip = { cls: a.className.toString().slice(0, 40), by: Math.round(Math.max(r.right - ar.right, ar.left - r.left)) };
    if (a.classList.contains('ui-modal') || a.getAttribute('role') === 'dialog') break;
  }
  const lab = s.closest('label');
  let own = '';
  if (lab) { const c = lab.cloneNode(true); c.querySelectorAll('select').forEach((x) => x.remove()); own = c.textContent.trim().slice(0, 30); }
  const label = s.getAttribute('aria-label') || own || s.className || s.dataset.testid || '';
  const picked = s.selectedOptions[0]?.text || '';
  const fit = s.style.getPropertyValue('--fit-w');
  const par = s.parentElement.getBoundingClientRect();
  return {
    label, picked, options: s.options.length,
    x: r.x, y: r.y, w: r.width, h: r.height, fit, font: cs.fontSize,
    oneLine: r.height < line * 2.2,
    rowRight: par.right, pokesOutOfParent: Math.round((r.right - par.right) * 10) / 10,
    clip, sideways,
    disabled: s.disabled,
    radius: cs.borderTopLeftRadius, bg: cs.backgroundColor, border: cs.borderTopWidth + ' ' + cs.borderTopColor,
    pad: [cs.paddingTop, cs.paddingRight, cs.paddingBottom, cs.paddingLeft].join(' '),
  };
`;

/**
 * Where the ink sits inside a closed drop-down, read from the screen picture: the gap above and below the words (so a box
 * whose words ride high or low shows), the gap before the words and after the arrow (so uneven side padding shows), and
 * whether the corners are round (the corner pixel is the page colour, not the box colour).
 */
function measureInk(file, m) {
  const x0 = Math.round(m.x), y0 = Math.round(m.y), w = Math.round(m.w), h = Math.round(m.h);
  if (w < 20 || h < 12 || x0 < 0 || y0 < 0) return null;
  const raw = execFileSync('convert', [file, '-crop', `${w}x${h}+${x0}+${y0}`, '+repage', '-depth', '8', 'rgb:-'], { maxBuffer: 64 * 1024 * 1024 });
  const px = (x, y) => { const i = (y * w + x) * 3; return [raw[i], raw[i + 1], raw[i + 2]]; };
  const dist = (a, b) => Math.abs(a[0] - b[0]) + Math.abs(a[1] - b[1]) + Math.abs(a[2] - b[2]);
  // The box colour: just inside the top edge, a third of the way across (clear of the corner and the words).
  const fill = px(Math.round(w / 3), 3);
  const edge = px(Math.round(w / 2), 0);
  const corner = px(0, 0);
  const inset = 3;
  const textEnd = w - 22;
  let top = null, bottom = null, left = null, right = null, arrowL = null;
  for (let y = inset; y < h - inset; y++) {
    for (let x = inset; x < w - inset; x++) {
      if (dist(px(x, y), fill) < 90) continue;
      if (x < textEnd) { if (top === null) top = y; bottom = y; if (left === null || x < left) left = x; }
      else { right = right === null || x > right ? x : right; arrowL = arrowL === null || x < arrowL ? x : arrowL; }
    }
  }
  return {
    gapTop: top, gapBottom: bottom === null ? null : h - 1 - bottom, gapLeft: left, gapRight: right === null ? null : w - 1 - right,
    // Positive: the words sit low. Words with a tail (g, p, y) read up to two pixels low.
    vOff: top === null ? null : Math.round(((top - (h - 1 - bottom)) / 2) * 10) / 10,
    roundCorner: dist(corner, edge) > 40,
  };
}

async function openPlace(win, place) {
  // A fresh page each time, so no dialog left open by the last place stands in the way.
  await loadApp(win, place.right ?? 'inspector');
  await js(win, `
    const f = __frameling;
    f.overlays.state.set((o) => ({ ...o, palette: false, prefs: null, help: null, sheet: null, about: false, onboarding: false }));
    document.activeElement?.blur?.();
    return true;
  `);
  await sleep(150);
  for (const step of [].concat(place.setup)) {
    if (typeof step === 'number') await sleep(step);
    else if (typeof step === 'function') await step(win, js);
    else {
      const r = await js(win, step);
      if (r && r.error) throw new Error(r.error);
      await sleep(place.stepWait ?? 350);
    }
  }
  await sleep(place.settle ?? 900);
}

async function loadApp(win, right = 'inspector') {
  await win.loadFile(path.join(rendererDir, 'index.html'), { query: { debug: '1' } });
  const prefs = { theme, look: 'cosy', darkTheme: 'midnight-sketchbook', showWelcome: false, onboarded: true, rightSide: right };
  await js(win, `localStorage.clear(); localStorage.setItem('frameling.prefs.v1', ${JSON.stringify(JSON.stringify(prefs))}); return true;`);
  await win.loadFile(path.join(rendererDir, 'index.html'), { query: { debug: '1' } });
  await sleep(2200);
}

const send = (win, e) => win.webContents.sendInputEvent(e);
async function key(win, k, mods = []) {
  send(win, { type: 'keyDown', keyCode: k, modifiers: mods });
  const text = k.length === 1 ? k : k === 'Space' ? ' ' : k === 'Enter' ? '\r' : '';
  if (text) send(win, { type: 'char', keyCode: text, modifiers: mods });
  send(win, { type: 'keyUp', keyCode: k, modifiers: mods });
  await sleep(120);
}
/** Closes the list if one is open, without touching the dialog behind it (Escape on a closed drop-down would close that). */
async function closeList(win) {
  const open = await js(win, `try { return !!document.querySelector('select:open'); } catch { return false; }`);
  if (open) await key(win, 'Escape');
  await sleep(150);
}
async function click(win, x, y) {
  send(win, { type: 'mouseMove', x, y });
  send(win, { type: 'mouseDown', x, y, button: 'left', clickCount: 1 });
  await sleep(40);
  send(win, { type: 'mouseUp', x, y, button: 'left', clickCount: 1 });
  await sleep(250);
}

/** Tags the n-th visible drop-down as window.__sa_el and gives how many there are, with a name for each. */
async function pick(win, n, root) {
  return js(win, `${find(root)}
    window.__sa_el = all[${n}] || null;
    window.__sa_el?.scrollIntoView({ block: 'center', inline: 'nearest' });
    return all.map((s) => s.getAttribute('aria-label') || s.closest('label')?.firstElementChild?.textContent?.trim().slice(0, 24) || s.className || s.dataset.testid || '?');
  `);
}

/** Which drop-downs of a place to show: all up to `max`, spread over the list when there are more. */
function chosen(count, max) {
  if (count <= max) return Array.from({ length: count }, (_, i) => i);
  return Array.from({ length: max }, (_, i) => Math.round((i * (count - 1)) / (max - 1)));
}

async function pictures(win, tmp) {
  const report = [];
  fs.mkdirSync(path.join(outDir, theme), { recursive: true });
  for (const place of PLACES) {
    if (only.length && !only.includes(place.id)) continue;
    const row = { id: place.id, file: place.file, selects: [], problem: null };
    try {
      await openPlace(win, place);
      const names = await pick(win, 0, place.root);
      row.count = names.length;
      if (!names.length) {
        row.problem = 'no drop-down on screen';
        if (process.env.SELAUDIT_DUMP) console.log(JSON.stringify(await js(win, `const r = document.querySelector(${JSON.stringify(place.root || 'body')}); return [__frameling.store().get().ui.selection.length, __frameling.store().get().ui.tool, r ? r.innerText.slice(0, 300) : 'no root']`)));
      }
      const which = place.pick ?? chosen(names.length, place.max ?? 3);
      for (const n of which) {
        const have = await pick(win, n, place.root);
        if (n >= have.length) { console.log('  gone: wanted', n, 'have', have.length); continue; }
        await sleep(350);
        const m = await js(win, MEASURE);
        // One that is scrolled out of sight, or not drawn, can't be clicked: say so and go on.
        if (m.y < 0 || m.y > H - 40 || m.x < 0 || m.x > W - 40) { console.log(`  skipped #${n} (${m.label}): not on screen at ${Math.round(m.x)},${Math.round(m.y)}`); continue; }
        const closed = path.join(tmp, 'closed.png');
        await js(win, `window.__sa_el.blur(); return 1`);
        await sleep(120);
        screen(closed);
        const ctx = { x: Math.max(0, m.x - 180), y: Math.max(0, m.y - 16), w: Math.max(m.w + 360, 520), h: m.h + 32 };
        const base = `${place.id}-${n}`;
        m.ink = measureInk(closed, m);
        if (process.env.SA_FULL) fs.copyFileSync(closed, path.join(outDir, theme, `${base}-full.png`));
        crop(closed, path.join(outDir, theme, `${base}-closed.png`), ctx);
        // Open it with a real click on the box.
        await click(win, Math.round(m.x + m.w / 2), Math.round(m.y + m.h / 2));
        await sleep(450);
        const open = path.join(tmp, 'open.png');
        screen(open);
        const state = await js(win, `const s = window.__sa_el; let o = false; try { o = s.matches(':open'); } catch {} return { open: o, value: s.value };`);
        const box = diffBox(closed, open, { x: m.x - 30, w: m.w + 330 });
        const union = box ? { x: Math.min(ctx.x, box.x - 8), y: Math.min(ctx.y, box.y - 8), r: Math.max(ctx.x + ctx.w, box.x + box.w + 8), b: Math.max(ctx.y + ctx.h, box.y + box.h + 8) } : { x: ctx.x, y: ctx.y, r: ctx.x + ctx.w, b: ctx.y + ctx.h };
        crop(open, path.join(outDir, theme, `${base}-open.png`), { x: union.x, y: union.y, w: union.r - union.x, h: union.b - union.y });
        row.selects.push({ n, ...m, openState: state, list: box, listFitsWindow: box ? box.x >= 0 && box.y >= 0 && box.x + box.w <= W && box.y + box.h <= H : null });
        await closeList(win);
      }
    } catch (e) {
      row.problem = `could not shoot: ${e.message}`;
    }
    console.log(`${row.problem ? 'x' : '.'} ${theme} ${place.id} (${row.count ?? '?'} found, ${row.selects.length} shot)${row.problem ? `: ${row.problem}` : ''}`);
    report.push(row);
  }
  fs.writeFileSync(path.join(outDir, theme, 'places.json'), JSON.stringify(report, null, 2));
  // The look of every closed box, from what was measured: rounded, filled, words in the middle top to bottom (within 2.5px,
  // since a word with no tail reads a little high), and the room before the words matching the room after the arrow.
  let boxes = 0;
  const bad = [];
  for (const r of report) for (const x of r.selects) {
    boxes++;
    const i = x.ink ?? {};
    const why = [];
    if (!(parseFloat(x.radius) > 0)) why.push('square');
    if (i.vOff == null || Math.abs(i.vOff) > 2.5) why.push(`words ${i.vOff} off the middle`);
    if (i.gapLeft == null || i.gapRight == null || Math.abs(i.gapLeft - i.gapRight) > 2.5) why.push(`sides ${i.gapLeft}/${i.gapRight}`);
    if (why.length) bad.push(`${r.id} #${x.n} (${x.label}): ${why.join(', ')}`);
  }
  console.log(`${theme}: ${boxes} drop-downs, ${boxes - bad.length} styled and centred`);
  for (const b of bad) console.log(`  not right: ${b}`);
}

// ---- the keyboard and pointer run ----

const TRACK = `
  if (!window.__sa_log) {
    window.__sa_log = [];
    document.addEventListener('change', (e) => { if (e.target instanceof HTMLSelectElement) window.__sa_log.push({ type: 'change', value: e.target.value }); }, true);
  }
  window.__sa_log.length = 0;
  return true;
`;
const STATE = `
  const s = window.__sa_el; let o = false; try { o = s.matches(':open'); } catch {}
  return { open: o, value: s.value, text: s.selectedOptions[0]?.text ?? '', index: s.selectedIndex, changes: window.__sa_log.map((c) => c.value), focused: document.activeElement === s, activeIsOther: document.activeElement !== s && document.activeElement !== document.body, modal: !!document.querySelector('.ui-modal, [role=dialog]') };
`;

/** Every place, two checks each: pick an answer by clicking it, and pick one with the keys. Each must fire one change with the answer's value. */
async function eachChecks(win) {
  const results = [];
  for (const place of PLACES) {
    if (only.length && !only.includes(place.id)) continue;
    const row = { place: place.id, click: null, keys: null };
    try {
      await openPlace(win, place);
      const names = await pick(win, 0, place.root);
      let idx = -1;
      for (let i = 0; i < names.length; i++) {
        await pick(win, i, place.root);
        await sleep(250);
        const ok = await js(win, `const s = window.__sa_el; const r = s.getBoundingClientRect(); return !s.disabled && [...s.options].filter((o) => !o.disabled).length >= 2 && r.width > 0 && r.top >= 0 && r.bottom <= innerHeight`);
        if (ok) { idx = i; break; }
      }
      if (idx < 0) { row.click = row.keys = { ok: false, note: 'no drop-down to try' }; results.push(row); console.log(`x ${theme} ${place.id}: none`); continue; }
      await pick(win, idx, place.root);
      await sleep(300);
      await js(win, TRACK);
      row.label = (await js(win, MEASURE)).label;
      // with the mouse
      const m = await js(win, MEASURE);
      await click(win, Math.round(m.x + m.w / 2), Math.round(m.y + m.h / 2));
      const ob = await js(win, `const s = window.__sa_el; const o = [...s.options].find((x) => !x.disabled && x.index !== s.selectedIndex); if (!o) return null; const r = o.getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2, w: r.width, value: o.value, text: o.text, index: o.index };`);
      if (ob && ob.w > 0) {
        await click(win, Math.round(ob.x), Math.round(ob.y));
        const st = await js(win, STATE);
        row.click = { want: ob.value, got: st.value, changes: st.changes, ok: st.changes.length === 1 && st.changes[0] === ob.value && !st.open };
      } else row.click = { ok: false, note: 'the list did not open or the answer has no box', open: (await js(win, STATE)).open };
      await closeList(win);
      // with the keys
      await pick(win, idx, place.root);
      await js(win, TRACK);
      await js(win, `window.__sa_el.focus(); return 1`);
      const before = await js(win, STATE);
      // Down, or Up when the picked answer is the last one (and a list that has nowhere to go that way would show nothing).
      const last = await js(win, `const s = window.__sa_el; const on = [...s.options].filter((o) => !o.disabled); return on[on.length - 1] === s.options[s.selectedIndex]`);
      await key(win, 'Space');
      await key(win, last ? 'Up' : 'Down');
      await key(win, 'Enter');
      const st2 = await js(win, STATE);
      // An answer that runs an action and then puts the box back (Start from an example...) is right if one change fired and it was not the same value twice.
      row.keys = { before: before.value, got: st2.value, changes: st2.changes, ok: st2.changes.length === 1 && st2.changes[0] !== before.value && !st2.open };
    } catch (e) {
      row.error = e.message;
    }
    results.push(row);
    console.log(`${row.click?.ok && row.keys?.ok ? '.' : 'x'} ${theme} ${place.id} ${row.label ?? ''}: click ${row.click?.ok ? 'ok' : JSON.stringify(row.click)}; keys ${row.keys?.ok ? 'ok' : JSON.stringify(row.keys)}${row.error ? ' ERROR ' + row.error : ''}`);
  }
  fs.mkdirSync(path.join(outDir, theme), { recursive: true });
  fs.writeFileSync(path.join(outDir, theme, 'each.json'), JSON.stringify(results, null, 2));
}

async function keyChecks(win) {
  const report = [];
  const results = [];
  const record = (placeId, name, data) => {
    results.push({ place: placeId, check: name, ...data });
  };
  for (const place of PLACES.filter((p) => p.keys)) {
    if (only.length && !only.includes(place.id)) continue;
    try {
      await openPlace(win, place);
      const names = await pick(win, 0, place.root);
      if (!names.length) {
        record(place.id, 'found', { ok: false, note: 'no drop-down on screen' });
        continue;
      }
      // First enabled drop-down with at least 3 answers.
      let idx = -1;
      for (let i = 0; i < names.length; i++) {
        await pick(win, i, place.root);
        const ok = await js(win, `const s = window.__sa_el; return !s.disabled && s.options.length >= 3 && [...s.options].filter((o) => !o.disabled).length >= 3`);
        if (ok) { idx = i; break; }
      }
      if (idx < 0) { record(place.id, 'found', { ok: false, note: 'no drop-down with three answers' }); continue; }
      await pick(win, idx, place.root);
      await js(win, TRACK);
      const focus = async () => {
        // A check that closed the dialog it sat in (Escape) puts it back first.
        const here = await pick(win, idx, place.root);
        if (!here.length) { await openPlace(win, place); await pick(win, idx, place.root); await js(win, TRACK); }
        await js(win, `window.__sa_el.scrollIntoView({ block: 'center' }); window.__sa_el.focus(); return 1`); await sleep(100);
      };
      const reset = async () => { await closeList(win); await js(win, `window.__sa_log.length = 0; return 1`); };
      const optsOf = () => js(win, `return [...window.__sa_el.options].map((o, i) => ({ i, v: o.value, t: o.text, off: o.disabled }))`);
      const opts = await optsOf();
      const enabled = opts.filter((o) => !o.off);
      const start = await js(win, `return window.__sa_el.selectedIndex`);

      // a: Space opens
      await focus(); await key(win, 'Space');
      record(place.id, 'space opens', { ...(await js(win, STATE)) });
      await reset();
      // b: Alt+Down opens
      await focus(); await key(win, 'Down', ['alt']);
      record(place.id, 'alt+down opens', { ...(await js(win, STATE)) });
      await reset();
      // c: Enter opens
      await focus(); await key(win, 'Enter');
      record(place.id, 'enter opens', { ...(await js(win, STATE)) });
      await reset();
      // d: open, Down, Enter commits once
      await focus(); await key(win, 'Space'); await key(win, 'Down');
      const mid = await js(win, STATE);
      await key(win, 'Enter');
      record(place.id, 'open, down, enter', { before: start, mid: mid.index, ...(await js(win, STATE)) });
      await reset();
      // e: open, Down, Escape leaves it alone
      await focus();
      const v0 = await js(win, STATE);
      await key(win, 'Space'); await key(win, 'Down'); await key(win, 'Escape');
      record(place.id, 'open, down, escape', { was: v0.index, ...(await js(win, STATE)) });
      await reset();
      // f: End / Home
      await focus(); await key(win, 'Space'); await key(win, 'End'); await key(win, 'Enter');
      record(place.id, 'open, end, enter', { wantLastEnabled: enabled[enabled.length - 1]?.t, ...(await js(win, STATE)) });
      await reset();
      await focus(); await key(win, 'Space'); await key(win, 'Home'); await key(win, 'Enter');
      record(place.id, 'open, home, enter', { wantFirstEnabled: enabled[0]?.t, ...(await js(win, STATE)) });
      await reset();
      // g: type-ahead while open: the first letter of an answer that is not the picked one
      const cur = await js(win, STATE);
      const target = enabled.find((o) => o.i !== cur.index && o.t.trim() && /[a-z0-9]/i.test(o.t.trim()[0]) && enabled.filter((q) => q.t.trim()[0]?.toLowerCase() === o.t.trim()[0].toLowerCase()).length === 1);
      if (target) {
        await sleep(1300); await focus(); await key(win, 'Space'); await key(win, target.t.trim()[0].toLowerCase()); await key(win, 'Enter');
        record(place.id, 'open, type a letter, enter', { letter: target.t.trim()[0], want: target.t, ...(await js(win, STATE)) });
        await reset();
        // h: type-ahead while closed
        await sleep(1300);
        await focus();
        await js(win, `window.__sa_log.length = 0; return 1`);
        const t2 = enabled.find((o) => o.i !== target.i && o.t.trim() && enabled.filter((q) => q.t.trim()[0]?.toLowerCase() === o.t.trim()[0].toLowerCase()).length === 1 && /[a-z0-9]/i.test(o.t.trim()[0]));
        if (t2) {
          await key(win, t2.t.trim()[0].toLowerCase());
          record(place.id, 'closed, type a letter', { letter: t2.t.trim()[0], want: t2.t, ...(await js(win, STATE)) });
          await reset();
        }
      }
      // i: closed arrows
      await focus();
      await js(win, `window.__sa_log.length = 0; return 1`);
      const a0 = await js(win, STATE);
      await key(win, 'Down');
      record(place.id, 'closed, down', { was: a0.index, ...(await js(win, STATE)) });
      await key(win, 'Up');
      record(place.id, 'closed, up', { ...(await js(win, STATE)) });
      await reset();
      // j: open then Tab out
      await focus();
      await js(win, `window.__sa_log.length = 0; return 1`);
      await key(win, 'Space'); await key(win, 'Down'); await key(win, 'Tab');
      record(place.id, 'open, down, tab', { ...(await js(win, STATE)), activeIsOther: await js(win, `return document.activeElement !== window.__sa_el`) });
      await reset();
      // k: click to open, click an answer
      await focus();
      await js(win, `window.__sa_log.length = 0; return 1`);
      const m = await js(win, MEASURE);
      await click(win, Math.round(m.x + m.w / 2), Math.round(m.y + m.h / 2));
      const afterOpen = await js(win, STATE);
      // The answer to click: the first enabled one that is not the picked one. Its row is found by its words on the screen
      // (the list is part of the page) via the option's own box.
      const ob = await js(win, `
        const s = window.__sa_el;
        const o = [...s.options].filter((x) => !x.disabled && x.index !== s.selectedIndex)[1] || [...s.options].find((x) => !x.disabled && x.index !== s.selectedIndex);
        if (!o) return null;
        const r = o.getBoundingClientRect();
        return { x: r.x + r.width / 2, y: r.y + r.height / 2, w: r.width, h: r.height, text: o.text, value: o.value, index: o.index };`);
      record(place.id, 'click opens', { ...afterOpen, optionBox: ob && { w: Math.round(ob.w), h: Math.round(ob.h) } });
      if (ob && ob.w > 0) {
        await click(win, Math.round(ob.x), Math.round(ob.y));
        record(place.id, 'click an answer', { want: ob.value, wantText: ob.text, ...(await js(win, STATE)) });
      } else {
        record(place.id, 'click an answer', { ok: false, note: 'option has no box while open' });
      }
      await reset();
      // l: a second pick from the same list straight after (a list that will not reopen)
      await focus();
      await js(win, `window.__sa_log.length = 0; return 1`);
      const m2 = await js(win, MEASURE);
      await click(win, Math.round(m2.x + m2.w / 2), Math.round(m2.y + m2.h / 2));
      const again = await js(win, STATE);
      record(place.id, 'reopens by click', again);
      await reset();
    } catch (e) {
      record(place.id, 'run', { ok: false, note: e.message });
    }
    console.log(`. ${theme} ${place.id}`);
  }
  report.push(...results);
  fs.mkdirSync(path.join(outDir, theme), { recursive: true });
  fs.writeFileSync(path.join(outDir, theme, 'keys.json'), JSON.stringify(report, null, 2));
}

app.whenReady().then(async () => {
  await gpu.confirmOrExit();
  installIpcStubs(ipcMain, { 'video:probe': () => ({ ok: true }) });
  fs.mkdirSync(outDir, { recursive: true });
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'frameling-selaudit-shots-'));
  const win = new BrowserWindow({
    width: W, height: H, x: 0, y: 0, show: true, frame: false, resizable: false, useContentSize: true,
    webPreferences: { preload: path.join(__dirname, '../../dist/preload/preload.cjs'), contextIsolation: true, sandbox: true, additionalArguments: ['--frameling-version=select-audit'], backgroundThrottling: false },
  });
  win.setBounds({ x: 0, y: 0, width: W, height: H });
  win.focus();
  const logs = [];
  win.webContents.on('console-message', (e) => {
    if (e.level === 'error' || e.level === 3) logs.push(String(e.message ?? e));
  });
  if (probe) await loadApp(win);
  if (dom) {
    // --dom <place>: prints the browser's own parts inside that place's first drop-down (its shadow tree), for working out what a rule can reach.
    const place = PLACES.find((p) => p.id === dom);
    await openPlace(win, place);
    await pick(win, 0, place.root);
    await js(win, `window.__sa_el.id = '__sa_el'; return 1`);
    const dbg = win.webContents.debugger;
    dbg.attach('1.3');
    const { root } = await dbg.sendCommand('DOM.getDocument', { depth: -1, pierce: true });
    const find = (n) => (n.attributes && n.attributes.includes('__sa_el') ? n : (n.children || []).concat(n.shadowRoots || []).map(find).find(Boolean));
    const node = find(root);
    const show = (n, d = 0) => { console.log('  '.repeat(d) + n.nodeName + (n.attributes ? ' ' + JSON.stringify(n.attributes) : '') + (n.pseudoType ? ' ::' + n.pseudoType : '') + (n.shadowRootType ? ' #shadow-' + n.shadowRootType : '') + (n.nodeType === 3 ? ' ' + JSON.stringify(n.nodeValue) : '')); for (const c of [...(n.shadowRoots || []), ...(n.pseudoElements || []), ...(n.children || [])]) show(c, d + 1); };
    if (node) show(node); else console.log('not found');
    if (node) {
      const inner = node.shadowRoots[0].children[0];
      const { computedStyle } = await dbg.sendCommand('CSS.getComputedStyleForNode', { nodeId: inner.nodeId }).catch(async () => { await dbg.sendCommand('DOM.enable'); await dbg.sendCommand('CSS.enable'); return dbg.sendCommand('CSS.getComputedStyleForNode', { nodeId: inner.nodeId }); });
      console.log(JSON.stringify(Object.fromEntries(computedStyle.filter((c) => ['overflow-x', 'overflow-y', 'min-width', 'flex-grow', 'flex-shrink', 'flex-basis', 'text-overflow', 'width', 'display', 'white-space', 'padding-left', 'padding-right', 'margin-left'].includes(c.name)).map((c) => [c.name, c.value]))));
    }
  } else if (seq) {
    // --only <place> --seq "Space,Down,Enter" [--nth 0]: presses those keys on that place's drop-down and prints what it looks like after each.
    const place = PLACES.find((p) => p.id === only[0]);
    await openPlace(win, place);
    await pick(win, seqSelect, place.root);
    await js(win, TRACK);
    await js(win, `window.__sa_el.focus(); return 1`);
    for (const k of seq.split(',')) {
      if (k.startsWith('click')) { const m = await js(win, MEASURE); await click(win, Math.round(m.x + m.w / 2), Math.round(m.y + m.h / 2)); }
      else await key(win, k);
      await sleep(250);
      console.log(k.padEnd(8), JSON.stringify(await js(win, STATE + '; ')).replace('"text"', 'text'));
    }
  } else if (probe) console.log(JSON.stringify(await js(win, probe)));
  else if (eachRun) await eachChecks(win);
  else if (keysRun) await keyChecks(win);
  else await pictures(win, tmp);
  // Files with a drop-down that no place covers.
  const covered = new Set(PLACES.map((p) => p.file));
  const uncovered = [];
  const walk = (dir) => {
    for (const f of fs.readdirSync(dir, { withFileTypes: true })) {
      const full = path.join(dir, f.name);
      if (f.isDirectory()) walk(full);
      else if (/\.tsx$/.test(f.name) && fs.readFileSync(full, 'utf8').includes('<select')) {
        const rel = path.relative(path.join(__dirname, '../..'), full);
        if (!covered.has(rel)) uncovered.push(rel);
      }
    }
  };
  walk(path.join(__dirname, '../../src'));
  if (uncovered.length) console.log(`files with a <select> that no place covers:\n  ${uncovered.join('\n  ')}`);
  const real = logs.filter((l) => !/Autofill|favicon/.test(l));
  if (real.length) console.log(`console errors:\n  ${[...new Set(real)].slice(0, 8).join('\n  ')}`);
  fs.rmSync(tmp, { recursive: true, force: true });
  win.destroy();
  app.quit();
});
