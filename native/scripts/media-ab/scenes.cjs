// The scenes the soft paint and dry media clips draw, written once and turned into both sides: the steps Electron's harness
// (scripts/shoot.cjs) plays with a pretend pen through real pointer events, and the scripted pen the native app plays (draw/dab/demo.rs).
// Every stroke is the same points at the same speed (one point every `delay` ms) in both.
//
//   node scenes.cjs <soft|dry> <dark|light> electron <out.json>      Electron's steps
//   node scenes.cjs <soft|dry> <dark|light> native <out.json> <framesDir> <shot.png>   the native pen script
const fs = require('node:fs');
const path = require('node:path');
const root = path.resolve(__dirname, '../../..');
const L = require(path.join(root, 'scripts/docs/help/_lib.cjs'));
const { HELPER } = require(path.join(root, 'scripts/docs/ab-soft-paint/_draw.cjs'));
const F = '__frameling';

const wave = (y, amp, x0, x1, n, p) => Array.from({ length: n }, (_, i) => { const t = i / (n - 1); return [Math.round(x0 + (x1 - x0) * t), Math.round(y + amp * Math.sin(t * Math.PI * 2)), p(t)]; });
const line = (x0, y0, x1, y1, n, p) => Array.from({ length: n }, (_, i) => { const t = i / (n - 1); return [Math.round(x0 + (x1 - x0) * t), Math.round(y0 + (y1 - y0) * t), p(t)]; });
const flat = (v) => () => v;

const PAGE = { light: '#f2e9d6', dark: '#26252d' };

// A stroke: the tool, its colour in [light, dark], its options, the points, and whether a pen (with pressure) or a mouse drew it.
const SOFT = [
  { tool: 'soft-brush', colour: ['#2a6fdb', '#6fa4ff'], soft: { size: 56, hardness: 1, flow: 1 }, path: line(95, 20, 95, 380, 28, flat(0.5)) },
  { tool: 'soft-brush', colour: ['#d6483f', '#ff7a6f'], soft: { size: 56, hardness: 1, flow: 1 }, path: line(200, 20, 200, 380, 28, flat(0.5)) },
  { tool: 'soft-brush', colour: ['#2f9d6a', '#5ee0a0'], soft: { size: 56, hardness: 1, flow: 1 }, path: line(305, 20, 305, 380, 28, flat(0.5)) },
  { tool: 'airbrush', colour: ['#7a4fd6', '#b79bff'], soft: { size: 40, hardness: 0, flow: 0.35 }, path: wave(70, 14, 40, 360, 50, flat(0.5)), pen: false },
  { tool: 'soft-brush', colour: ['#c9792a', '#ffc94a'], soft: { size: 26, hardness: 0.4, flow: 1 }, path: wave(150, 12, 40, 360, 50, (t) => 0.05 + 0.95 * t), pen: true },
  { tool: 'highlighter', colour: ['#ffe14a', '#ffe14a'], soft: { size: 30, hardness: 0.9, flow: 0.8 }, path: wave(230, 10, 40, 360, 50, flat(0.5)) },
  { tool: 'smudge', colour: ['#000000', '#000000'], soft: { size: 30, hardness: 0.3, flow: 0.7 }, path: line(60, 40, 340, 330, 40, flat(0.5)) },
  { tool: 'soft-eraser', colour: ['#000000', '#000000'], soft: { size: 30, hardness: 0.3, flow: 0.6 }, path: line(40, 330, 360, 60, 40, flat(0.5)) },
];

const INK = {
  'vine-charcoal': ['#1d1c21', '#e8e3d6'],
  'compressed-charcoal': ['#17161a', '#efe9da'],
  chalk: ['#2a2830', '#f1ede2'],
  'soft-pastel': ['#d6483f', '#ee6a5f'],
  crayon: ['#d9531e', '#f07a3c'],
  'sketch-pencil': ['#34333b', '#cfcdd6'],
};
const dry = (medium, paper, y, extra = {}) => ({ tool: 'charcoal', colour: INK[medium], dry: { medium, paper, ...extra }, path: wave(y, 12, 30, 370, 60, flat(0.7)), pen: true });
const DRY = [
  dry('vine-charcoal', 'medium', 40),
  dry('compressed-charcoal', 'medium', 100),
  dry('chalk', 'rough', 160),
  dry('soft-pastel', 'laid', 220),
  dry('crayon', 'fine', 280),
  dry('sketch-pencil', 'smooth', 340),
  { ...dry('compressed-charcoal', 'medium', 100, { size: 14 }), path: line(40, 380, 360, 380, 40, (t) => 0.05 + 0.95 * t) },
];

const SCENES = { soft: SOFT, dry: DRY };
const DELAY = 10;

function electron(scene, theme) {
  const dark = theme === 'dark' ? 1 : 0;
  const steps = [
    L.js(`__framelingPixel.newSprite('picture', 400)`),
    L.wait(700),
    L.js(`${F}.store().update('page', (d) => { d.background = ${JSON.stringify(PAGE[theme])}; })`),
    L.js(`${F}.run('view.fit')`),
    L.js(HELPER),
    L.js(`${F}.declinePenCheck()`),
    L.js(`__framelingSoft.reset(); __framelingSoft.edge('smooth'); __framelingDry.reset()`),
    L.wait(1500),
  ];
  for (const s of scene) {
    steps.push(L.js(`${F}.store().setUi({ tool: ${JSON.stringify(s.tool)}, color: ${JSON.stringify(s.colour[dark])} })`));
    if (s.soft) steps.push(L.js(`__framelingSoft.set(${JSON.stringify(s.tool)}, ${JSON.stringify(s.soft)})`));
    if (s.dry) {
      steps.push(L.js(`__framelingDry.medium(${JSON.stringify(s.dry.medium)}); __framelingDry.paper(${JSON.stringify(s.dry.paper)})`));
      if (s.dry.size) steps.push(L.js(`__framelingDry.set(${JSON.stringify(s.dry.medium)}, { size: ${s.dry.size} })`));
    }
    steps.push(L.js(`__sp.stroke(${JSON.stringify(s.path)}, ${JSON.stringify({ pen: !!s.pen, delay: DELAY })})`));
    steps.push(L.wait(300));
  }
  steps.push({ move: [640, 780] }, L.wait(60000));
  return steps;
}

function native(scene, theme, frames, shot) {
  const dark = theme === 'dark' ? 1 : 0;
  return {
    doc: { width: 400, height: 400, pixelSize: 1, background: PAGE[theme] },
    tool: 'soft-brush', eventMs: DELAY, frameMs: 1000 / 30, frames, shot,
    strokes: scene.map((s) => ({
      tool: s.tool, colour: s.colour[dark],
      media: { ...(s.soft ? { soft: s.tool, ...s.soft } : {}), ...(s.dry ? { medium: s.dry.medium, paper: s.dry.paper, ...(s.dry.size ? { size: s.dry.size } : {}) } : {}) },
      mouse: !s.pen,
      events: s.path.map((p, i) => [i * DELAY, p[0], p[1], p[2]]),
    })),
  };
}

const [, , sceneName, theme, side, out, frames, shot] = process.argv;
if (sceneName) {
  const scene = SCENES[sceneName];
  fs.writeFileSync(out, JSON.stringify(side === 'electron' ? electron(scene, theme) : native(scene, theme, frames, shot)));
}
module.exports = { SCENES, PAGE };
