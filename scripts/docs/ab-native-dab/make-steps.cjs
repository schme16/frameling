// The Electron side of the native pixel brush look (brand/ab/native-dab): the same four strokes, sample for sample, that the native
// app's scripted pen draws (native/scripts/dab-demo/make.cjs writes ab-events.json), as steps for scripts/docs/record.cjs. One picture of
// the canvas for every 1/60 s of the pen, so the native frames and these line up.
//   node scripts/docs/ab-native-dab/make-steps.cjs <ab-events.json> <steps.json> [--frames N] [--last]
//   SHOT_W=1400 SHOT_H=900 SHOT_SHOW=1 xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/docs/record.cjs <outDir> <steps.json> --theme dark
const fs = require('node:fs');

const F = '__frameling';
const argv = process.argv.slice(2);
const [src, out] = argv;
const only = argv.includes('--last');
const ab = JSON.parse(fs.readFileSync(src, 'utf8'));
const { width: W, height: H } = ab.doc;
const dt = ab.frameMs;

const js = (code) => ({ eval: code });
const wait = (ms) => ({ wait: ms });

// The page's pointer events, as the Pen would send them: a press, moves with the button held, a lift. Everything in document pixels.
const HELPER = `(() => {
  const root = () => document.querySelector('.cv-root');
  const client = (x, y) => { const { zoom, panX, panY } = ${F}.store().get().ui; const r = root().getBoundingClientRect(); return [r.left + x * zoom + panX, r.top + y * zoom + panY]; };
  const send = (type, x, y, pressure) => { const [cx, cy] = client(x, y); root().dispatchEvent(new PointerEvent(type, { bubbles: true, cancelable: true, pointerId: 7, pointerType: 'pen', isPrimary: true, clientX: cx, clientY: cy, pressure, button: 0, buttons: type === 'pointerup' ? 0 : 1, tiltX: 0, tiltY: 0 })); };
  window.__dab = {
    ev: [], i: 0,
    load(ev) { this.ev = ev; this.i = 0; },
    // Sends every sample up to time t (ms from the stroke's start).
    run(t) {
      const ev = this.ev;
      while (this.i < ev.length && (ev[this.i][0] <= t || this.i === 0)) {
        const [, x, y, p] = ev[this.i];
        send(this.i === 0 ? 'pointerdown' : this.i === ev.length - 1 ? 'pointerup' : 'pointermove', x, y, this.i === ev.length - 1 ? 0 : p);
        this.i++;
      }
      return this.i + '/' + ev.length;
    },
  };
})()`;

const steps = [
  js(`__framelingPixel.newSprite('picture', ${W})`),
  wait(700),
  // The sprite is square; the page is made the shape asked for, and paper-coloured.
  js(`${F}.store().update('page', (d) => { d.height = ${H}; d.background = '#f2e9d6'; })`),
  js(`${F}.run('view.fit')`),
  js(HELPER),
  js(`${F}.declinePenCheck()`),
  js(`__framelingDab.reset(); __framelingSoft.edge('smooth')`),
  js(`${F}.store().setUi({ tool: 'pixel-brush', color: ${JSON.stringify(ab.colours[0])}, fillColor: '#ffc94a' })`),
  js(`${F}.run('pixel.zoom1')`),
  wait(500),
  { log: `(() => { const { zoom, panX, panY } = ${F}.store().get().ui; const r = document.querySelector('.cv-root').getBoundingClientRect(); return 'view ' + JSON.stringify({ zoom, panX, panY, w: r.width, h: r.height, left: r.left, top: r.top }); })()` },
];

let n = 0;
ab.strokes.forEach((s, k) => {
  steps.push(js(`${F}.store().setUi({ color: ${JSON.stringify(ab.colours[k])} })`));
  steps.push(js(`__framelingDab.whole(${JSON.stringify(s.brush)})`));
  steps.push(js(`__dab.load(${JSON.stringify(s.events)})`));
  const total = s.events[s.events.length - 1][0];
  // Like the native scripted pen: the pen clock starts a sample early and moves 1/60 s a frame; the first frame presses, the last lifts.
  const frames = Math.ceil((total + ab.eventMs) / dt);
  for (let f = 0; f < frames; f++) {
    steps.push(js(`__dab.run(${((f + 1) * dt - ab.eventMs).toFixed(3)})`));
    if (!only || (k === ab.strokes.length - 1 && f === frames - 1)) steps.push({ shot: `s${k}-${String(f).padStart(4, '0')}`, el: '.cv-root', pad: 0 });
    n++;
  }
  steps.push(wait(120));
});
steps.push(wait(300));
steps.push({ shot: 'final', el: '.cv-root', pad: 0 });
fs.writeFileSync(out, JSON.stringify(steps));
console.log(`${steps.length} steps, ${n} frames`);
