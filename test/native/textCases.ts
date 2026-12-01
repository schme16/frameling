/**
 * The text shapes behind native/goldens/text: every font, script, alignment, spacing, curve and animation the native text code
 * (native/crates/fl-text) is held to. Used by text.gen.test.ts. Each document holds a few text shapes and is drawn by today's
 * renderer (real Chromium); the layout of every shape (where each letter goes, the lines, the box) is read from today's text
 * code with Chromium measuring, and the native layout is compared with it.
 */
import { newDoc, uid } from '../../src/core/doc';
import type { Doc, SubPath, TextAnimator, TextShape } from '../../src/core/format';
import { addVectorLayer, ellipsePath, emptyOf, hold, vectorDrawing } from '../../src/templates/build';
import { newAnimator, newTextShape } from '../../src/text/model';
import { newOnPath } from '../../src/text/onPath';

export interface TextCase {
  name: string;
  /** Key into `docs`. */
  doc: string;
  frame: number;
  note?: string;
}

const INK = '#1d1b26';
const RED = '#e5484d';
const BLUE = '#3e63dd';

const at = (x: number, y: number, patch: Partial<TextShape> = {}, id?: string): TextShape => newTextShape(id ?? uid('tx'), { x, y }, { color: INK, ...patch });

function anim(kind: TextAnimator['kind'], patch: Partial<TextAnimator> = {}): TextAnimator {
  return { ...newAnimator(kind, uid('ta')), ...patch };
}

function mk(name: string, w: number, h: number, shapes: TextShape[], length = 24): Doc {
  const d = emptyOf(newDoc({ name, width: w, height: h, fps: 12, length, background: '#ffffff' }));
  const l = addVectorLayer(d, 'text');
  hold(l, vectorDrawing(d, shapes as never).id, 0, length);
  return d;
}

export function textCases(): { docs: Record<string, Doc>; cases: TextCase[] } {
  const docs: Record<string, Doc> = {};
  const cases: TextCase[] = [];
  const add = (name: string, w: number, h: number, shapes: TextShape[], frames: number[] = [0], note?: string) => {
    docs[name] = mk(name, w, h, shapes);
    for (const f of frames) cases.push({ name: frames.length > 1 || f ? `${name}-f${f}` : name, doc: name, frame: f, note });
  };

  add('fonts', 480, 300, [
    at(20, 50, { text: 'Hello, Frameling!', font: 'Nunito', size: 40, weight: 700 }),
    at(20, 100, { text: 'Quick brown fox jumps over', font: 'Nunito', size: 28, weight: 300 }),
    at(20, 140, { text: 'Quick brown fox jumps over', font: 'Nunito', size: 28, weight: 900, italic: true }),
    at(20, 190, { text: 'AVATAR Type Wavy Toy 1/2', font: 'Inter', size: 32, weight: 600 }),
    at(20, 230, { text: 'office fi fl ffi (kerning, ligatures)', font: 'Inter', size: 22, weight: 400 }),
    at(20, 275, { text: 'Inter thin 100 and black 900', font: 'Inter', size: 22, weight: 100 }),
  ]);

  add('align', 480, 300, [
    at(120, 50, { text: 'Left\nlines line up\nat the start', align: 'left', size: 28, lineHeight: 1.2 }),
    at(240, 130, { text: 'Centred\nlines, a longer one\nok', align: 'center', size: 28, lineHeight: 1.5 }),
    at(460, 60, { text: 'Right\nends line up\nhere', align: 'right', size: 28, lineHeight: 1 }),
  ]);

  add('spacing', 480, 260, [
    at(20, 50, { text: 'Spaced out letters', size: 32, letterSpacing: 8 }),
    at(20, 100, { text: 'Squeezed together', size: 32, letterSpacing: -2 }),
    at(240, 160, { text: 'Centred AV spaced', size: 28, letterSpacing: 4, align: 'center' }),
    at(20, 220, { text: 'Tall lines\nof text', size: 24, lineHeight: 2 }),
  ]);

  add('latin-ext', 520, 260, [
    at(20, 50, { text: 'Zażółć gęślą jaźń', font: 'Nunito', size: 30 }),
    at(20, 100, { text: 'Việt Nam: ĂÂÊÔƠƯ đ', font: 'Inter', size: 30 }),
    at(20, 150, { text: 'Привет, мир! Фреймлинг', font: 'Nunito', size: 30 }),
    at(20, 200, { text: 'Γειά σου Κόσμε', font: 'Inter', size: 30 }),
    at(20, 245, { text: 'é ä ñ (combining marks)', font: 'Inter', size: 24 }),
  ]);

  add('system-fonts', 520, 330, [
    at(20, 40, { text: 'DejaVu Sans: Sphinx of black quartz', font: 'DejaVu Sans', size: 24, weight: 400 }),
    at(20, 80, { text: 'Liberation Serif: Sphinx of black quartz', font: 'Liberation Serif', size: 24, weight: 700 }),
    at(20, 120, { text: 'Courier New: Sphinx of black quartz', font: 'Courier New', size: 24, weight: 400 }),
    at(20, 160, { text: 'Comic Sans MS: Sphinx of black quartz', font: 'Comic Sans MS', size: 24 }),
    at(20, 200, { text: 'Georgia: Sphinx of black quartz', font: 'Georgia', size: 24, italic: true }),
    at(20, 240, { text: 'Arial: Sphinx of black quartz', font: 'Arial', size: 24 }),
    at(20, 280, { text: 'JetBrains Mono: Sphinx of quartz', font: 'JetBrains Mono', size: 22, weight: 600 }),
    at(20, 320, { text: 'No such font installed: falls back', font: 'Not A Real Font', size: 22 }),
  ]);

  add('scripts', 520, 420, [
    at(20, 40, { text: 'Hello 世界 мир (mixed)', font: 'Nunito', size: 30 }),
    at(20, 90, { text: 'こんにちは世界', font: 'Nunito', size: 30 }),
    at(20, 140, { text: '你好，世界', font: 'Inter', size: 30 }),
    at(20, 190, { text: '안녕하세요 세계', font: 'Inter', size: 30 }),
    at(20, 240, { text: 'नमस्ते दुनिया', font: 'Nunito', size: 30 }),
    at(20, 290, { text: 'สวัสดีชาวโลก', font: 'Nunito', size: 30 }),
    at(20, 340, { text: 'שלום עולם', font: 'Inter', size: 30 }),
    at(20, 390, { text: 'مرحبا بالعالم', font: 'Inter', size: 30 }),
  ]);

  add('transform', 400, 300, [
    at(60, 80, { text: 'Turned', size: 40, transform: { x: 60, y: 80, scaleX: 1, scaleY: 1, rotation: 20, skew: 0 }, color: RED }),
    at(200, 60, { text: 'Big', size: 30, transform: { x: 200, y: 60, scaleX: 2, scaleY: 1.5, rotation: 0, skew: 0 }, color: BLUE }),
    at(40, 200, { text: 'Skewed and faint', size: 34, opacity: 0.5, transform: { x: 40, y: 200, scaleX: 1, scaleY: 1, rotation: 0, skew: 15 } }),
    at(40, 260, { text: 'Italic faux', size: 34, italic: true, font: 'Courier New' }),
  ]);

  const arc: SubPath = { closed: false, points: [{ x: -150, y: 40 }, { x: 0, y: -60, c1: { x: -100, y: -40 }, c2: { x: -50, y: -60 } }, { x: 150, y: 40, c1: { x: 50, y: -60 }, c2: { x: 100, y: -40 } }] };
  const wave: SubPath = { closed: false, points: [{ x: -200, y: 0 }, { x: -100, y: -40, c1: { x: -170, y: -40 }, c2: { x: -130, y: -40 } }, { x: 0, y: 0, c1: { x: -70, y: -40 }, c2: { x: -30, y: 0 } }, { x: 100, y: 40, c1: { x: 30, y: 40 }, c2: { x: 70, y: 40 } }, { x: 200, y: 0, c1: { x: 130, y: 40 }, c2: { x: 170, y: 0 } }] };
  const circle = ellipsePath(0, 0, 90, 90);
  const path = (curve: SubPath, patch: Partial<TextShape> = {}, over: Parameters<typeof newOnPath>[2] = 'outside'): TextShape => at(0, 0, { size: 28, ...patch, onPath: newOnPath(curve, undefined, over) });
  const placed = (s: TextShape, x: number, y: number): TextShape => ({ ...s, transform: { ...s.transform, x, y } });
  add('on-path-open', 500, 360, [
    placed(path(arc, { text: 'Words along an arc', weight: 700 }), 250, 110),
    placed(path(wave, { text: 'A title along a wave', size: 26, color: RED, align: 'center', onPath: { ...newOnPath(wave, undefined, 'outside'), start: 0.5 } }), 250, 260),
    placed(path(arc, { text: 'Hanging inside', size: 22, color: BLUE }, 'inside'), 250, 330),
  ]);
  add('on-path-closed', 500, 330, [
    placed(path(circle, { text: 'A name round a badge, outside', size: 20, weight: 800 }), 130, 160),
    placed(path(circle, { text: 'Inside the ring, anticlockwise', size: 18, color: RED }, 'inside'), 370, 160),
  ]);
  add('on-path-flip', 400, 280, [
    placed({ ...path(arc, { text: 'Flipped over', size: 26 }), onPath: { ...newOnPath(arc, undefined, 'outside'), flip: true, offset: 6 } }, 200, 100),
    placed({ ...path(circle, { text: 'Flipped round', size: 18, color: BLUE }), onPath: { ...newOnPath(circle, undefined, 'outside'), flip: true } }, 200, 200),
  ]);

  const word = (kind: TextAnimator['kind'], patch: Partial<TextAnimator> = {}, shape: Partial<TextShape> = {}): TextShape =>
    at(30, 60, { text: 'Animate every letter\nthen words and lines', size: 30, animators: [anim(kind, patch)], ...shape });
  const FRAMES = [0, 3, 6, 10, 16];
  add('anim-fade', 480, 150, [word('fade', { by: 'letter', start: 1, duration: 8, stagger: 1 })], FRAMES);
  add('anim-slide', 480, 150, [word('slide', { by: 'word', amount: 60, angle: 0, start: 0, duration: 10, stagger: 2, ease: 'backOut' })], FRAMES);
  add('anim-scale', 480, 150, [word('scale', { by: 'letter', amount: 0, start: 0, duration: 8, stagger: 1, ease: 'backOut', order: 'middle' })], FRAMES);
  add('anim-rotate', 480, 150, [word('rotate', { by: 'line', amount: -90, start: 0, duration: 10, stagger: 4, ease: 'easeOut', direction: 'out' })], FRAMES);
  add('anim-typewriter', 480, 150, [word('typewriter', { by: 'letter', start: 2, stagger: 1, order: 'backward' })], FRAMES);
  add('anim-wave', 480, 150, [word('wave', { by: 'letter', amount: 12, duration: 24, stagger: 1 })], FRAMES);
  add('anim-random', 480, 150, [word('fade', { by: 'letter', start: 0, duration: 6, stagger: 1, order: 'random', seed: 7 })], FRAMES);
  add('anim-on-path', 400, 220, [placed(path(arc, { text: 'Animated on a curve', animators: [anim('scale', { by: 'letter', amount: 0, duration: 6, stagger: 1 })] }), 200, 120)], FRAMES);

  // Letters the shipped fonts lack come from a system font a browser picks at regular weight, then thickens itself for bold.
  add('fallback-bold', 520, 330, [
    at(20, 45, { text: '你好，世界 こんにちは', font: 'Nunito', size: 34, weight: 700 }),
    at(20, 95, { text: '你好，世界 こんにちは', font: 'Nunito', size: 34, weight: 400 }),
    at(20, 150, { text: 'สวัสดีชาวโลก नमस्ते', font: 'Inter', size: 30, weight: 700 }),
    at(20, 200, { text: 'สวัสดีชาวโลก नमस्ते', font: 'Inter', size: 30, weight: 400 }),
    at(20, 255, { text: 'Big 世界 bold', font: 'Nunito', size: 72, weight: 900 }),
    at(20, 315, { text: '한국어 bold italic', font: 'Nunito', size: 30, weight: 700, italic: true }),
  ]);

  // Colour emoji: pictures from the emoji font, at the text's size, whatever the weight asked for.
  add('emoji', 520, 300, [
    at(20, 50, { text: 'Hello 😀 🎨 👍🏽 🐱', font: 'Nunito', size: 36, weight: 400 }),
    at(20, 110, { text: 'Bold 😀 ❤️ ⭐ 🇦🇺', font: 'Inter', size: 36, weight: 700 }),
    at(20, 200, { text: '🌈🍕', font: 'Nunito', size: 80 }),
    at(260, 250, { text: 'small 🙂 and spaced', font: 'Nunito', size: 20, letterSpacing: 3 }),
  ]);

  return { docs, cases };
}
