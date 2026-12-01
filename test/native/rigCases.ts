/**
 * The documents the rig goldens run over (see rig.gen.test.ts): skeletons with chains, moved joints, stretch and tweens, layers
 * that follow a bone rigidly or bend through a mesh (with weights that leave bones out), a pixel layer on a bone, bound layers
 * with key offsets, a rig inside a symbol, ids that repeat across the stage and a symbol, and layers attached to nothing. Ids are made
 * by a counter so the files don't churn.
 */
import { newDoc, newPixelDrawing, newPixelLayer } from '../../src/core/doc';
import type { Doc, Layer } from '../../src/core/format';
import { boneBetween, gridMesh, skinMesh } from '../../src/rig/math';
import { cel, fillShape, inst, pathShape, vdraw, vlayer } from './poseCases';

/** A bones layer: a vector layer with a `rig` whose keys are drawings holding a `pose`. */
function bonesLayer(doc: Doc, id: string, rig: any, keys: { start: number; length: number; pose: any; tween?: any }[]): Layer {
  const cels = keys.map((k, i) => {
    const d = vdraw(doc, [], { pose: k.pose });
    return cel(k.start, k.length, d.id, k.tween ? { tween: k.tween } : {});
  });
  return vlayer('bones', cels, { id, rig, onion: false }) as Layer;
}

/** A long skeleton: a spine of four bones, an arm hanging off its second bone, a bone with a missing parent. */
export function docChain(): Doc {
  const doc = newDoc({ name: 'Chain', width: 240, height: 160, length: 24 });
  const b1 = boneBetween('b1', 'Hip', { x: 40, y: 140 }, { x: 40, y: 110 }, null);
  const b2 = boneBetween('b2', 'Spine', { x: 40, y: 110 }, { x: 55, y: 80 }, 'b1');
  const b3 = boneBetween('b3', 'Chest', { x: 55, y: 80 }, { x: 60, y: 50 }, 'b2');
  const b4 = boneBetween('b4', 'Head', { x: 60, y: 50 }, { x: 60, y: 25 }, 'b3');
  const b5 = boneBetween('b5', 'Arm', { x: 55, y: 80 }, { x: 95, y: 90 }, 'b2');
  const b6 = boneBetween('b6', 'Hand', { x: 95, y: 90 }, { x: 115, y: 100 }, 'b5');
  const orphan = boneBetween('b7', 'Orphan', { x: 150, y: 120 }, { x: 190, y: 120 }, 'gone');
  const rig = { bones: [b1, b2, b3, b4, b5, b6, orphan] };
  const bones = bonesLayer(doc, 'rigA', rig, [
    { start: 0, length: 6, pose: {}, tween: { ease: 'easeInOut' } },
    { start: 6, length: 6, pose: { b2: { r: 15 }, b3: { r: -25, x: 3, y: -2 }, b5: { r: 40, s: 1.5 }, b6: { r: -30 }, b7: { r: 20, x: 5, y: 5 } }, tween: { ease: 'backOut' } },
    { start: 12, length: 4, pose: { b1: { r: -10, x: 8, y: 0 }, b2: { r: -20 }, b4: { r: 35, s: 0.5 }, b5: { r: -50, s: 3.5 }, b6: { r: 90, s: 0.1 } } },
    // A gap, then a key that does not touch the one before (no tween across it).
    { start: 18, length: 6, pose: { b2: { r: 180 }, b6: { r: -180 } }, tween: { ease: 'linear' } },
  ]);
  const rigL = bones as any;
  const rest = rigL.rig;
  const mesh = skinMesh(rest, gridMesh({ x: 30, y: 20, w: 60, h: 130 }, 6));
  // Weights that leave a bone out (the point rests partly where it was) and name a bone the rig does not have.
  mesh.weights[3] = [0, 0.25, 1, 0.25];
  mesh.weights[4] = [];
  mesh.weights[5] = [0, 0.5, 9, 0.5];
  mesh.bones = [...mesh.bones, 'nope'];
  mesh.weights[6] = [7, 1];
  const body = vlayer('body', [cel(0, 24, vdraw(doc, [fillShape(30, 20, 60, 130, '#4488cc', {}, true)]).id)], { bind: { rig: 'rigA', bone: 'b2', mesh } });
  const armSkin = skinMesh(rest, gridMesh({ x: 50, y: 70, w: 70, h: 40 }, 5));
  const sleeve = vlayer('sleeve', [cel(0, 24, vdraw(doc, [pathShape(50, 70, 70, 40, '#aa5577', { color: '#222222', width: 2 }, {}, true)]).id)], { bind: { rig: 'rigA', bone: 'b5', mesh: armSkin } });
  const noPoints = vlayer('empty mesh', [cel(0, 24, vdraw(doc, [fillShape(0, 0, 10, 10)]).id)], { bind: { rig: 'rigA', bone: 'b6', mesh: { points: [], triangles: [], bones: [], weights: [] } } });
  const hand = vlayer('hand', [cel(0, 24, vdraw(doc, [fillShape(95, 90, 20, 12, '#ddaa22', {}, true)]).id)], { bind: { rig: 'rigA', bone: 'b6' } });
  const head = vlayer('head', [cel(0, 12, vdraw(doc, [fillShape(50, 15, 20, 20, '#eecc99', {}, true)]).id), cel(12, 12, vdraw(doc, [fillShape(50, 15, 20, 20, '#99ccee', {}, true)]).id, { offset: { x: 3, y: -2 } })], { bind: { rig: 'rigA', bone: 'b4' } });
  const offset = vlayer('moved', [cel(0, 24, vdraw(doc, [fillShape(0, 0, 8, 8)]).id, { offset: { x: 6, y: 9 } })], { bind: { rig: 'rigA', bone: 'b3' } });
  const orphan1 = vlayer('on the orphan', [cel(0, 24, vdraw(doc, [fillShape(150, 110, 40, 20)]).id)], { bind: { rig: 'rigA', bone: 'b7' } });
  // Pixel art on a bone, a bone the rig has not got, a rig that is not there, a layer that is not a rig, itself.
  const pix = newPixelLayer('pixel', 4);
  const pd = newPixelDrawing(4, 4);
  pd.pixels.fill(200);
  pd.x = 20;
  pd.y = 25;
  doc.drawings[pd.id] = pd;
  const pixel = { ...pix, id: 'pixbound', cels: [cel(0, 24, pd.id)], bind: { rig: 'rigA', bone: 'b3' } } as Layer;
  const noBone = vlayer('no such bone', [cel(0, 24, vdraw(doc, [fillShape(0, 0, 8, 8)]).id)], { bind: { rig: 'rigA', bone: 'zzz' } });
  const noRig = vlayer('no such rig', [cel(0, 24, vdraw(doc, [fillShape(0, 0, 8, 8)]).id)], { bind: { rig: 'void', bone: 'b1' } });
  const plain = vlayer('not a rig', [cel(0, 24, vdraw(doc, [fillShape(0, 0, 8, 8)]).id)], { id: 'plain1' });
  const toPlain = vlayer('on a plain layer', [cel(0, 24, vdraw(doc, [fillShape(0, 0, 8, 8)]).id)], { bind: { rig: 'plain1', bone: 'b1' } });
  const itself = vlayer('on itself', [cel(0, 24, vdraw(doc, [fillShape(0, 0, 8, 8)]).id)], { id: 'selfish', bind: { rig: 'selfish', bone: 'b1' } });
  // A bound layer that holds a symbol instance, and one with no keys.
  doc.symbols = { sq: { id: 'sq', name: 'Sq', layers: [vlayer('s', [cel(0, 4, vdraw(doc, [fillShape(0, 0, 10, 10, '#00aa00')]).id)])], length: 4, origin: { x: 5, y: 5 } } };
  const host = vlayer('host', [cel(0, 24, vdraw(doc, [inst('sq', 100, 40)]).id)], { bind: { rig: 'rigA', bone: 'b1' } });
  const keyless = vlayer('no keys', [], { bind: { rig: 'rigA', bone: 'b1' } });
  doc.layers = [body, sleeve, noPoints, hand, head, offset, orphan1, pixel, noBone, noRig, plain, toPlain, itself, host, keyless, bones];
  return doc;
}

/** A rig inside a symbol, bound layers beside it, and the same layer ids on the stage with other rigs (a layer finds its own list's bones). */
export function docRigSymbol(): Doc {
  const doc = newDoc({ name: 'Symbols', width: 200, height: 120, length: 12 });
  const mk = (rid: string, ang: number) => {
    const a = boneBetween('ba', 'A', { x: 20, y: 60 }, { x: 60, y: 60 }, null);
    const b = boneBetween('bb', 'B', { x: 60, y: 60 }, { x: 100, y: 60 }, 'ba');
    return bonesLayer(doc, rid, { bones: [a, b] }, [{ start: 0, length: 4, pose: {}, tween: { ease: 'linear' } }, { start: 4, length: 4, pose: { ba: { r: ang }, bb: { r: ang * 2 } } }]);
  };
  const symLayers = [mk('rig', 30), vlayer('arm', [cel(0, 8, vdraw(doc, [fillShape(20, 55, 80, 10, '#cc4444')]).id)], { id: 'limb', bind: { rig: 'rig', bone: 'bb' } })];
  const stageLayers = [mk('rig', -30), vlayer('arm', [cel(0, 12, vdraw(doc, [fillShape(20, 55, 80, 10, '#4444cc')]).id)], { id: 'limb', bind: { rig: 'rig', bone: 'bb' } })];
  doc.symbols = { puppet: { id: 'puppet', name: 'Puppet', layers: symLayers, length: 8, origin: { x: 0, y: 0 } } };
  doc.layers = [...stageLayers, vlayer('puppet host', [cel(0, 12, vdraw(doc, [inst('puppet', 30, 10)]).id)])];
  // The same stage layers again with the ids doubled up: two layers with one id in a list (the first one answers).
  doc.layers.push(vlayer('dup', [cel(0, 12, vdraw(doc, [fillShape(0, 0, 8, 8)]).id)], { id: 'limb', bind: { rig: 'rig', bone: 'ba' } }));
  return doc;
}
