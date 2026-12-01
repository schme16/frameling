/**
 * Reference files for the native pen's mapping through the look-through camera: for cameras with pan, zoom and turn
 * (and a fitted one), layers at other depths, stage tools and drawing tools, today's `overlayCamera` run on a real
 * store and what `engine.toDocPoint` does with it: the page point under the pen in, the art point out. Written to
 * native/goldens/camera-pointer/cases.json.gz and read by native/crates/fl-doc/tests/camera_pointer.rs.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/camera-pointer.gen.test.ts
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, it } from 'vitest';
import { newDoc } from '../../src/core/doc';
import type { CameraView, Doc } from '../../src/core/format';
import { resetStore, store } from '../../src/core/store';
import { addCamera, overlayCamera, setDepth, setView, toggleThroughCamera } from '../../src/camera/ops';
import { setViewSettings } from '../../src/canvas/viewSettings';
import { applyMat, invert } from '../../src/core/symbols';
import { STAGE_TOOLS } from '../../src/rig/pose';

const run = process.env.NATIVE_GOLDENS === '1';
const OUT = join(__dirname, '../../native/goldens/camera-pointer');

const views: Partial<CameraView>[] = [
  { x: 100, y: 50, zoom: 1, rotation: 0 },
  { x: 140, y: 30, zoom: 1, rotation: 0 },
  { x: 100, y: 50, zoom: 2, rotation: 0 },
  { x: 100, y: 50, zoom: 1, rotation: 90 },
  { x: 120, y: 40, zoom: 2, rotation: 20 },
  { x: 60, y: 70, zoom: 0.5, rotation: -35 },
  { x: 100, y: 50, zoom: 3.5, rotation: 180 },
  { x: 90, y: 60, zoom: 1.25, rotation: 12.5, fit: { k: 0.8, w: 160, h: 90 } },
];

const points = [[0, 0], [200, 0], [200, 100], [0, 100], [100, 50], [13.5, 77.25], [150.125, 8], [-30, 140], [250.5, -12]];

describe.skipIf(!run)('camera pointer goldens', () => {
  it('writes them', () => {
    const cases: unknown[] = [];
    for (const depth of [0, 1, -0.5]) {
      for (const v of views) {
        const doc = newDoc({ width: 200, height: 100, length: 10 });
        resetStore(doc);
        setViewSettings({ throughCamera: false, cameraWhilePlaying: true });
        const layerId = store().get().doc.layers[0].id;
        setDepth(layerId, depth);
        addCamera();
        setView(v);
        const camId = store().get().doc.layers.find((l) => l.kind === 'camera')!.id;
        for (const through of [true, false]) {
          toggleThroughCamera(through);
          for (const [picked, pickedId] of [['layer', layerId], ['camera', camId], ['none', null]] as const) {
            store().setUi({ activeLayerId: pickedId });
            for (const tool of ['brush', 'eyedropper', 'bone']) {
              const stage = STAGE_TOOLS.has(tool);
              const m = overlayCamera(stage);
              const doc2: Doc = store().get().doc;
              cases.push({
                doc: { width: doc2.width, height: doc2.height, layers: doc2.layers, drawings: doc2.drawings },
                frame: store().get().ui.frame,
                depth, through, picked, layerId: pickedId, tool, stage,
                matrix: m,
                points: points.map(([x, y]) => ({ x, y, art: m ? applyMat(invert(m), x, y) : { x, y } })),
              });
            }
          }
        }
      }
    }
    // Hidden camera and editing a symbol: no mapping at all.
    {
      resetStore(newDoc({ width: 200, height: 100, length: 10 }));
      setViewSettings({ throughCamera: false, cameraWhilePlaying: true });
      addCamera();
      setView({ x: 120, y: 40, zoom: 2, rotation: 20 });
      toggleThroughCamera(true);
      store().update('Hide camera', (d) => {
        (d.layers.find((l) => l.kind === 'camera') as { visible: boolean }).visible = false;
      });
      const doc2: Doc = store().get().doc;
      cases.push({ doc: { width: doc2.width, height: doc2.height, layers: doc2.layers, drawings: doc2.drawings }, frame: 0, depth: 0, through: true, picked: 'none', layerId: null, tool: 'brush', stage: false, hidden: true, matrix: overlayCamera(false), points: points.map(([x, y]) => ({ x, y, art: { x, y } })) });
    }
    mkdirSync(OUT, { recursive: true });
    const text = JSON.stringify({ cases }, (_k, x) => (typeof x === 'number' && !Number.isFinite(x) ? String(x) : x));
    writeFileSync(join(OUT, 'cases.json.gz'), gzipSync(text + '\n', { level: 9 }));
  });
});
