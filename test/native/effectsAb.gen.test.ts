/**
 * The drawing the Electron and native effects A/B (native/scripts/effects-ab.sh) plays in both apps: a night scene whose effects move.
 * Only runs with NATIVE_AB=1, and writes native/target/effects-ab/effects.frameling:
 *   NATIVE_AB=1 npx vitest run test/native/effectsAb.gen.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, it } from 'vitest';
import { newDoc, setUidSource, uid } from '../../src/core/doc';
import type { Doc, LayerEffect, PathShape } from '../../src/core/format';
import { defaultValues } from '../../src/effects/model';
import { saveFile } from '../../src/io/file';
import { addVectorLayer, ellipsePath, emptyOf, hold, rectPath, smoothClosed, vectorDrawing } from '../../src/templates/build';

const OUT = join(__dirname, '../../native/target/effects-ab');
const run = process.env.NATIVE_AB === '1';

const fx = (kind: LayerEffect['kind'], values: Record<string, number | string>, keys?: { frame: number; values: Record<string, number> }[]): LayerEffect => ({ id: uid('fx'), kind, values: { ...defaultValues(kind), ...values }, ...(keys ? { keys } : {}) });
const blob = (paths: ReturnType<typeof ellipsePath>[], fill: string, opacity = 1): PathShape => ({ id: uid('s'), type: 'path', paths, fill, stroke: null, opacity });

describe.skipIf(!run)('effects A/B document', () => {
  it('writes the drawing both apps play', () => {
    let n = 0;
    setUidSource((prefix) => `${prefix}${(n++).toString(36)}`);
    try {
      const d: Doc = emptyOf(newDoc({ name: 'Effects', width: 640, height: 400, fps: 12, length: 24, background: '#16142a' }));
      d.animated = true;
      const layer = (name: string, shapes: PathShape[], effects: LayerEffect[] = []) => {
        const l = addVectorLayer(d, name);
        hold(l, vectorDrawing(d, shapes as never).id, 0, 24);
        l.effects = effects.length ? effects : undefined;
        return l;
      };
      // The sky, the moon (its glow swells and settles), the hills, a hero (outline and a shadow that swings), mist (soften that comes and goes, and a wave that flows),
      // and over everything a little grain and dark corners.
      layer('Sky', [blob([rectPath(0, 0, 640, 400)], '#2a2740')]);
      layer('Moon', [blob([ellipsePath(500, 100, 48, 48)], '#f5c542')], [fx('glow', { color: '#ffd76a', size: 20, strength: 1.5 }, [{ frame: 0, values: { size: 8, strength: 1 } }, { frame: 12, values: { size: 44, strength: 2.2 } }, { frame: 23, values: { size: 8, strength: 1 } }])]);
      layer('Hills', [blob([smoothClosed([[0, 330], [120, 290], [260, 320], [400, 280], [520, 315], [640, 285], [640, 400], [0, 400]])], '#30a46c')]);
      layer('Hero', [blob([ellipsePath(210, 235, 62, 62)], '#e5484d'), blob([rectPath(160, 270, 100, 76)], '#3e63dd')], [
        fx('outline', { color: '#ffffff', width: 4 }),
        fx('shadow', { color: '#000000', opacity: 0.55, x: 12, y: 12, softness: 8 }, [{ frame: 0, values: { x: -14, y: 12 } }, { frame: 12, values: { x: 14, y: 12 } }, { frame: 23, values: { x: -14, y: 12 } }]),
      ]);
      layer('Mist', [blob([ellipsePath(340, 330, 150, 60)], '#ffffff', 0.7)], [
        fx('blur', { radius: 6 }, [{ frame: 0, values: { radius: 1 } }, { frame: 12, values: { radius: 22 } }, { frame: 23, values: { radius: 1 } }]),
        fx('wave', { amount: 7, length: 70, ripple: 40 }, [{ frame: 0, values: { phase: 0 } }, { frame: 23, values: { phase: 330 } }]),
      ]);
      layer('Mood', [blob([rectPath(0, 0, 640, 400)], '#00000000', 0)], [fx('vignette', { amount: 55, size: 55, softness: 70, color: '#000000' }), fx('grain', { amount: 14, size: 2, colour: 0, change: 1, seed: 2 })]);
      mkdirSync(OUT, { recursive: true });
      writeFileSync(join(OUT, 'effects.frameling'), saveFile(d, 'effects-ab', new Date(Date.UTC(2026, 11, 1))));
    } finally {
      setUidSource(null);
    }
  });
});
