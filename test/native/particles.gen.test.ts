/**
 * Goldens for the native particle code (native/crates/fl-particles): today's particle maths run over every emitter in
 * particlesCases.ts at a spread of times, so the native positions can be held to them (exact to 1e-9). Pure maths, so it needs no
 * browser:
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/particles.gen.test.ts
 *
 * Writes native/goldens/particles/particles.json.gz: the emitters, their particles at each time, the random numbers, the colour
 * mixes, the emitters' boxes and the presets as they make a new emitter.
 *
 * The pictures are in native/goldens/render (see renderCases.ts, which takes the same documents), and so are the Lottie, SVG and PDF
 * exports of them (export.gen.test.ts and export3.gen.test.ts run over every document there).
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, expect, it, vi } from 'vitest';
import { setChoice } from '../../src/core/choices';
import { newDoc, setUidSource } from '../../src/core/doc';
import type { Doc, Layer } from '../../src/core/format';
import { store } from '../../src/core/store';
import { addParticles, applyPreset, shuffleSeed, updateParticles } from '../../src/particles/ops';
import { addVectorLayer, emptyOf, hold, vectorDrawing } from '../../src/templates/build';
import { emitterBox, maxLife, mixHex, newParticles, particlesAt, PARTICLE_PRESETS, rand } from '../../src/particles/model';
import { particleDocs, loneEmitters } from './particlesCases';

const OUT = join(__dirname, '../../native/goldens/particles');
const run = process.env.NATIVE_GOLDENS === '1';

const TIMES = [0, 0.02, 0.04, 0.1, 0.5, 1, 1.25, 2, 3.3, 7.9, 30, -1];

describe.skipIf(!run)('native particle goldens', () => {
  it('writes particles.json.gz', () => {
    // Steady ids, so the file only changes when the cases do.
    let n = 0;
    setUidSource((prefix) => `${prefix}${(n++).toString(36)}`);
    let set: ReturnType<typeof particleDocs>;
    let lone: ReturnType<typeof loneEmitters>;
    try {
      set = particleDocs();
      lone = loneEmitters();
    } finally {
      setUidSource(null);
    }
    const emitters = [...set.shapes.map((s) => ({ name: `${s.doc}/${s.shape.id}`, shape: s.shape })), ...lone.map((e) => ({ name: `lone/${e.name}`, shape: e.shape }))];
    const cases = emitters.map((e) => ({
      name: e.name,
      shape: e.shape,
      maxLife: maxLife(e.shape),
      box: emitterBox(e.shape),
      boxBig: emitterBox(e.shape, 100),
      at: TIMES.map((t) => ({ t, particles: particlesAt(e.shape, t) })),
    }));
    const randoms: { seed: number; n: number; trait: number; v: number }[] = [];
    for (const seed of [1, 7, -5, 123456789, 4294967299.5, 0]) for (const n of [-91, -1, 0, 1, 2, 99, 1234567]) for (const trait of [0, 1, 5, 10]) randoms.push({ seed, n, trait, v: rand(seed, n, trait) });
    const mixes: { a: string; b: string; t: number; v: string }[] = [];
    for (const [a, b] of [['#ff0000', '#0000ff'], ['#fff', '#000'], ['#ff5d8f80', '#3ec7ffcc'], ['#abc', '#abcd'], ['#ffffff', '#ffffff'], ['#112233', '#445566ff'], ['nonsense', '#123456']])
      for (const t of [-1, 0, 0.1, 0.5, 0.999, 1, 2]) mixes.push({ a, b, t, v: mixHex(a, b, t) });
    const presets = PARTICLE_PRESETS.map((p) => ({
      id: p.id,
      label: p.label,
      description: p.description,
      icon: p.icon,
      values: p.values,
      made: [newParticles('pt1', p.id, { x: 10, y: 20 }), newParticles('pt2', p.id, { x: 160, y: 100 }, { width: 321, height: 200 }, 77)],
    }));
    mkdirSync(OUT, { recursive: true });
    writeFileSync(join(OUT, 'particles.json.gz'), gzipSync(JSON.stringify({ about: 'Today\'s particle maths: positions, sizes, colours and ages at a spread of times (exact to 1e-9).', times: TIMES, cases, randoms, mixes, presets })));
    expect(cases.length).toBeGreaterThan(20);
  });

  it('writes ops.json.gz: adding, changing and undoing emitters through today\'s store', () => {
    let n = 0;
    setUidSource((prefix) => `${prefix}${(n++).toString(36)}`);
    // Every random seed comes out the same, so the numbers can be written down: 1 + floor(0.5 * 99999) and 1 + floor(0.5 * 999999).
    const rnd = vi.spyOn(Math, 'random').mockReturnValue(0.5);
    const scenes: unknown[] = [];
    try {
      const blank = (name: string, lock = false): Doc => {
        const d = emptyOf(newDoc({ name, width: 320, height: 200, fps: 12, length: 24, background: '#ffffff' }));
        const l = addVectorLayer(d, 'Sketch');
        hold(l, vectorDrawing(d, [{ id: 'keep', type: 'path', paths: [], fill: null, stroke: null, opacity: 1 }]).id, 0, 24);
        if (lock) (l as Layer).locked = true;
        return d;
      };
      type Step =
        | { do: 'add'; preset: string; at?: { x: number; y: number }; where: 'new-layer' | 'this-layer' }
        | { do: 'set'; key: string; value: number | string | boolean; label: string }
        | { do: 'preset'; id: string }
        | { do: 'shuffle' }
        | { do: 'select'; ids: string[] }
        | { do: 'frame'; frame: number }
        | { do: 'undo' }
        | { do: 'redo' };
      const snap = () => {
        const s = store().get();
        const emitters: unknown[] = [];
        for (const d of Object.values(s.doc.drawings)) if (d.kind === 'vector') for (const sh of d.shapes) if (sh.type === 'particles') emitters.push({ drawing: d.id, shape: sh });
        return {
          undo: store().undoLabel(),
          redo: store().redoLabel(),
          selection: s.ui.selection,
          active: s.ui.activeLayerId,
          layers: s.doc.layers.map((l) => ({ id: l.id, name: l.name, folder: l.folder, cels: l.cels })),
          emitters,
        };
      };
      const scene = (name: string, doc: Doc, steps: Step[]) => {
        n = 1000 * (scenes.length + 1);
        store().load(doc);
        store().setUi({ activeLayerId: doc.layers[0].id, frame: 0, selection: [] });
        const after: unknown[] = [snap()];
        for (const st of steps) {
          if (st.do === 'add') {
            setChoice('particles.where', st.where);
            addParticles(st.preset, st.at);
          } else if (st.do === 'set') {
            const id = store().get().ui.selection[0];
            updateParticles(`Particles: ${st.label}`, (d) => void ((d as unknown as Record<string, unknown>)[st.key] = st.value), { coalesce: `pt-${st.key}-${id}` });
          } else if (st.do === 'preset') applyPreset(st.id);
          else if (st.do === 'shuffle') shuffleSeed();
          else if (st.do === 'select') store().setUi({ selection: st.ids });
          else if (st.do === 'frame') store().setUi({ frame: st.frame });
          else if (st.do === 'undo') store().undo();
          else store().redo();
          after.push(snap());
        }
        scenes.push({ name, doc: structuredClone(doc), steps, after });
      };
      scene('add-on-a-new-layer', blank('add-new'), [{ do: 'add', preset: 'smoke', where: 'new-layer' }, { do: 'add', preset: 'rain', where: 'new-layer' }, { do: 'undo' }, { do: 'undo' }, { do: 'redo' }]);
      scene('add-on-this-layer', blank('add-this'), [{ do: 'add', preset: 'sparkle', where: 'this-layer' }, { do: 'add', preset: 'dust', at: { x: 40, y: 50 }, where: 'this-layer' }, { do: 'undo' }]);
      scene('add-on-a-later-frame', blank('add-later'), [{ do: 'frame', frame: 6 }, { do: 'add', preset: 'confetti', where: 'new-layer' }, { do: 'add', preset: 'snow', where: 'this-layer' }]);
      scene('add-on-a-locked-layer', blank('add-locked', true), [{ do: 'add', preset: 'sparkle', where: 'this-layer' }, { do: 'add', preset: 'smoke', where: 'new-layer' }]);
      scene('change-and-undo', blank('change'), [
        { do: 'add', preset: 'sparkle', where: 'new-layer' },
        { do: 'set', key: 'speed', value: 120, label: 'speed' },
        { do: 'set', key: 'speed', value: 140, label: 'speed' },
        { do: 'set', key: 'gravity', value: 90, label: 'gravity' },
        { do: 'set', key: 'colorStart', value: '#112233', label: 'colour' },
        { do: 'undo' },
        { do: 'undo' },
        { do: 'redo' },
        { do: 'shuffle' },
        { do: 'shuffle' },
        { do: 'undo' },
      ]);
      scene('presets-on-an-emitter', blank('presets'), [
        { do: 'add', preset: 'rain', where: 'new-layer' },
        { do: 'preset', id: 'smoke' },
        { do: 'preset', id: 'snow' },
        { do: 'preset', id: 'sparkle' },
        { do: 'preset', id: 'dust' },
        { do: 'preset', id: 'confetti' },
        { do: 'undo' },
        { do: 'preset', id: 'nonsense' },
        { do: 'select', ids: [] },
        { do: 'preset', id: 'rain' },
        { do: 'shuffle' },
      ]);
    } finally {
      rnd.mockRestore();
      setUidSource(null);
    }
    mkdirSync(OUT, { recursive: true });
    writeFileSync(join(OUT, 'ops.json.gz'), gzipSync(JSON.stringify({ about: 'Today\'s particle edits through the real store: what each step leaves (undo and redo names, selection, layers, emitters). Every random seed is the same (Math.random is 0.5).', scenes })));
    expect(scenes.length).toBe(6);
  });
});

