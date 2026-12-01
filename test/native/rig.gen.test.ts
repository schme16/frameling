/**
 * Reference files for native/crates/fl-doc (rig.rs: the posing half of src/rig/, math.ts and pose.ts) and for what fl-render draws
 * of a rig: today's TypeScript run over skeletons and the layers that follow them, written to native/goldens/rig/.
 *
 * - doc-<name>.json.gz: a document and, for every layer at every frame, what `poseAt` gives with the real layer binder registered
 *   (the drawing moved by its bone or bent through its mesh, as a drawing holding one posed group), where every bone is for a bones
 *   layer, and the matrices and points the tools and overlays ask for.
 * - pure.json.gz: one case per call ({ fn, a: arguments, out }) for the maths on its own, over random poses and meshes.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/rig.gen.test.ts
 */
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, it, vi } from 'vitest';
import type { Doc, Layer } from '../../src/core/format';
import { kitchenSinkDoc } from '../../src/export/kitchenSink';
import { TEMPLATES } from '../../src/templates';
import { setUidSource } from '../../src/core/doc';
import { setGeometryDoc } from '../../src/canvas/geometry';
import * as sym from '../../src/core/symbols';
import { bindMatrixAt, bindRig, isRigLayer, layerMatrix, meshAt, overlayMatrix, placementAt, rigPoseAt, rigStateAt, toLayerSpace } from '../../src/rig/pose';
import { aimBone, applyPins, autoWeights, boneBetween, boneForBox, capturePins, childrenOf, chainPoints, deformMesh, descendants, distanceToSegment, gridMesh, ikChain, mirrorName, mirrorPose, moveBone, nearestBone, nextBoneFrom, restTip, rigState, setStretch, skinMesh, solveIK, solvePoints, stepBone, stretchBone, swapSides, triangleTransform, unposeOnMesh, wrapAngle } from '../../src/rig/math';
import { boneWeights, brushFalloff, denseWeights, heatColour, meshNeighbours, normaliseWeights, paintWeights, smoothWeights, sparseWeights, withBone } from '../../src/rig/weights';
import { seeded } from './geomShared';
import { resetIds } from './poseCases';
import { docChain, docRigSymbol } from './rigCases';

const OUT = join(__dirname, '../../native/goldens/rig');
let counter = 0;
const run = process.env.NATIVE_GOLDENS === '1';

function fnv(bytes: ArrayLike<number>): string {
  let h = 0x811c9dc5;
  for (let i = 0; i < bytes.length; i++) {
    h ^= bytes[i];
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return h.toString(16).padStart(8, '0');
}

/** What a value is as plain JSON: byte arrays become { bytes, fnv }, a Map its entries as an object. */
function plain<T>(v: T): any {
  const text = JSON.stringify(v, (_k, x) => {
    if (x instanceof Map) return Object.fromEntries(x);
    if (x instanceof Uint8Array || x instanceof Uint8ClampedArray) return { bytes: x.length, fnv: fnv(x) };
    if (x instanceof Float32Array || x instanceof Int32Array || x instanceof Uint32Array) return Array.from(x);
    return typeof x === 'number' && !Number.isFinite(x) ? { nan: String(x) } : x;
  });
  return text === undefined ? null : JSON.parse(text);
}

function write(name: string, value: unknown): void {
  mkdirSync(OUT, { recursive: true });
  writeFileSync(join(OUT, `${name}.json.gz`), gzipSync(JSON.stringify(value) + '\n', { level: 9 }));
}

function frameList(length: number): number[] {
  const all = Array.from({ length }, (_, i) => i);
  return [...all, -1, length, length + 5];
}

const stateOf = (doc: Doc, layer: Layer, frame: number) => [...rigStateAt(doc, layer as any, frame).values()].map(({ bone, ...r }) => ({ id: bone.id, ...r }));

/** The records for one document: for every layer at every frame, what the rig functions say. */
function docRecords(name: string, doc: Doc): any {
  setGeometryDoc(() => doc);
  const queries: any[] = [];
  const lists: { path: (string | number)[]; layers: Layer[]; length: number }[] = [{ path: ['stage'], layers: doc.layers, length: doc.length }];
  for (const s of Object.values(doc.symbols ?? {})) lists.push({ path: ['symbol', s.id], layers: s.layers, length: s.length });
  const outer = [[1, 0, 0, 1, 0, 0], [0.5, 0.25, -0.25, 2, 7, -3]];
  for (const l of lists) {
    l.layers.forEach((layer, li) => {
      for (const frame of frameList(l.length)) {
        const cel = layer.cels.find((c) => frame >= c.start && frame < c.start + c.length);
        const stored = cel ? doc.drawings[cel.drawingId] : undefined;
        const d = sym.poseAt(doc, layer, frame);
        const rec: any = { path: l.path, li, frame, pose: d === stored ? 'same' : plain(d) };
        if (isRigLayer(layer)) {
          rec.state = plain(stateOf(doc, layer, frame));
          rec.rigPose = plain(rigPoseAt(doc, layer, frame));
        }
        if (layer.bind) {
          rec.bindRig = bindRig(doc, layer)?.id ?? null;
          rec.bindMatrix = plain(bindMatrixAt(doc, layer, frame));
          rec.mesh = plain(meshAt(doc, layer, frame));
          rec.placement = plain(placementAt(doc, layer, frame));
          rec.layerMatrix = outer.map((o) => plain(layerMatrix(doc, layer, frame, o as any)));
        } else if (sym.celOffsetAt(layer, frame)) {
          rec.placement = plain(placementAt(doc, layer, frame));
        }
        queries.push(rec);
      }
    });
  }
  // Pointers: the stage's layers, a few tools, a few points.
  const spots: any[] = [];
  const pts = [{ x: 0, y: 0 }, { x: 60, y: 60 }, { x: 70.5, y: 95.25 }, { x: 120, y: 90 }, { x: 45, y: 30 }, { x: -20, y: 400 }];
  for (const layer of doc.layers) {
    for (const frame of [0, 3, 6, 9, 12, 15, 21, 30]) {
      for (const tool of ['pen', 'select', 'bone', 'weights']) {
        for (const p of pts) spots.push({ layer: layer.id, frame, tool, p, to: plain(toLayerSpace(doc, layer.id, frame, tool, p)), overlay: plain(overlayMatrix(doc, layer.id, frame, tool)) });
      }
    }
  }
  spots.push({ layer: null, frame: 0, tool: 'pen', p: pts[1], to: plain(toLayerSpace(doc, null, 0, 'pen', pts[1])), overlay: plain(overlayMatrix(doc, null, 0, 'pen')) });
  spots.push({ layer: 'nope', frame: 0, tool: 'pen', p: pts[1], to: plain(toLayerSpace(doc, 'nope', 0, 'pen', pts[1])), overlay: plain(overlayMatrix(doc, 'nope', 0, 'pen')) });
  return { name, doc: plain(doc), queries, spots };
}

describe.skipIf(!run)('native rig goldens', () => {
  it('writes them', async () => {
    rmSync(OUT, { recursive: true, force: true });
    mkdirSync(OUT, { recursive: true });
    vi.spyOn(Math, 'random').mockImplementation(seeded(77));
    vi.spyOn(Date, 'now').mockReturnValue(new Date(Date.UTC(2026, 11, 1)).getTime());
    setUidSource((p) => `${p}#${++counter}`);
    const docs: { name: string; doc: Doc }[] = [];
    const mk = (name: string, f: () => Doc) => {
      resetIds();
      counter = 0;
      docs.push({ name, doc: f() });
    };
    mk('chain', docChain);
    mk('symbol', docRigSymbol);
    mk('kitchen-sink', kitchenSinkDoc);
    mk('template-puppet', () => TEMPLATES.find((t) => t.id === 'puppet')!.make());
    let total = 0;
    for (const { name, doc } of docs) {
      const rec = docRecords(name, doc);
      total += rec.queries.length;
      write(`doc-${name}`, rec);
    }
    console.log(`rig goldens: ${docs.length} documents, ${total} layer-frame queries`);

    // ------------------------------------------------ the maths on its own
    const rnd = seeded(31);
    const cases: any[] = [];
    const add = (fn: string, a: unknown, out: unknown) => cases.push({ fn, a: plain(a), out: plain(out) });
    const chain = docs[0].doc;
    const rigs = [chain.layers.find((l) => (l as any).rig)!, docs[2].doc.layers.find((l) => (l as any).rig)!, TEMPLATES.length ? docs[3].doc.layers.find((l) => (l as any).rig)! : undefined].filter(Boolean).map((l: any) => l.rig);
    const poseFor = (rig: any) => {
      const p: any = {};
      for (const b of rig.bones) {
        if (rnd() < 0.2) continue;
        const bp: any = { r: rnd() < 0.15 ? 0 : (rnd() - 0.5) * 400 };
        if (rnd() < 0.4) {
          bp.x = (rnd() - 0.5) * 40;
          bp.y = rnd() < 0.2 ? 0 : (rnd() - 0.5) * 40;
        }
        if (rnd() < 0.4) bp.s = rnd() < 0.2 ? (rnd() < 0.5 ? 9 : 0.01) : 0.3 + rnd() * 2.5;
        p[b.id] = bp;
      }
      if (rnd() < 0.1) p.ghost = { r: 30 };
      return p;
    };
    for (const rig of rigs) {
      for (let k = 0; k < 30; k++) {
        const pose = k === 0 ? {} : poseFor(rig);
        const st = rigState(rig, pose);
        add('rigState', [rig, pose], [...st.values()].map(({ bone, ...r }) => ({ id: bone.id, ...r })));
      }
    }
    // Meshes: every skinned layer in the documents, deformed in a few poses; and the way back through its triangles.
    for (const { doc } of docs) {
      for (const layer of doc.layers) {
        const mesh = layer.bind?.mesh;
        const r = bindRig(doc, layer);
        if (!mesh || !r) continue;
        for (let k = 0; k < 6; k++) {
          const pose = poseFor(r.rig);
          const st = rigState(r.rig, pose);
          const dst = deformMesh(mesh, st);
          add('deformMesh', [mesh, r.rig, pose], dst);
          for (let q = 0; q < 8; q++) {
            const i = Math.floor(rnd() * (dst.length / 2)) * 2;
            const p = q % 2 ? { x: dst[i] + (rnd() - 0.5) * 6, y: dst[i + 1] + (rnd() - 0.5) * 6 } : { x: dst[i], y: dst[i + 1] };
            add('unposeOnMesh', [mesh, dst, p], unposeOnMesh(mesh, dst, p) ?? null);
          }
        }
      }
    }
    for (let k = 0; k < 40; k++) {
      const src = Array.from({ length: 6 }, () => (rnd() - 0.5) * 100);
      const dst = Array.from({ length: 6 }, () => (rnd() - 0.5) * 100);
      if (k % 10 === 9) {
        src[2] = src[0];
        src[3] = src[1];
      }
      add('triangleTransform', [src, dst], triangleTransform(src, dst));
    }
    // ---------------------------------------------- the tools' maths (src/rig/math.ts past posing, weights.ts)
    const rp = (a: number, b: number) => a + rnd() * (b - a);
    const names = ['Left arm', 'Right arm', 'left leg', 'RIGHT LEG', 'arm.L', 'arm.R', 'L thigh', 'R thigh', 'Spine', 'Head', 'hand_L', 'Hand-R', 'leftover', 'Left right', 'LeFt foot', 'x L y', 'Bone 3', '', 'L', 'R', ' L', 'a-R-b', 'Rightarm', 'wing left.R'];
    for (const nm of names) add('mirrorName', [nm], mirrorName(nm) ?? null);
    for (const a of [-720, -541, -360, -181, -180, -179.5, -1e-9, 0, 90, 179, 180, 180.0001, 181, 360, 540, 1000.25]) add('wrapAngle', [a], wrapAngle(a));
    for (let k = 0; k < 30; k++) {
      const a = { x: rp(-50, 50), y: rp(-50, 50) };
      const b = k % 7 === 0 ? { ...a } : { x: rp(-50, 50), y: rp(-50, 50) };
      const q = { x: rp(-60, 60), y: rp(-60, 60) };
      add('distanceToSegment', [q, a, b], distanceToSegment(q, a, b));
    }
    for (let k = 0; k < 24; k++) {
      const n = 1 + (k % 5);
      const pts: any[] = [{ x: rp(-20, 20), y: rp(-20, 20) }];
      for (let i = 0; i < n; i++) pts.push({ x: pts[i].x + rp(-30, 30), y: pts[i].y + rp(-30, 30) });
      if (k % 6 === 5) pts[1] = { ...pts[0] };
      if (k % 8 === 7 && n >= 2) pts[2] = { x: pts[0].x + (pts[1].x - pts[0].x) * 2, y: pts[0].y + (pts[1].y - pts[0].y) * 2 };
      const target = k % 9 === 8 ? { ...pts[0] } : { x: rp(-80, 80), y: rp(-80, 80) };
      const hint = [0, 1, -1][k % 3];
      add('solvePoints', [pts, target, 24, hint], solvePoints(pts, target, 24, hint));
    }
    for (const rig of rigs) {
      const ids: string[] = rig.bones.map((b: any) => b.id);
      for (const id of ids) {
        add('ikChain', [rig, id, 3], ikChain(rig, id));
        add('ikChain', [rig, id, 5], ikChain(rig, id, 5));
        add('descendants', [rig, id], [...descendants(rig, id)]);
        add('childrenOf', [rig, id], childrenOf(rig, id).map((b: any) => b.id));
        add('stepBone', [rig, id, 'parent'], stepBone(rig, id, 'parent') ?? null);
        add('stepBone', [rig, id, 'child'], stepBone(rig, id, 'child') ?? null);
        add('restTip', [rig.bones.find((b: any) => b.id === id)], restTip(rig.bones.find((b: any) => b.id === id)));
      }
      add('childrenOf', [rig, null], childrenOf(rig, null).map((b: any) => b.id));
      add('stepBone', [rig, 'ghost', 'parent'], stepBone(rig, 'ghost', 'parent') ?? null);
      for (let k = 0; k < 40; k++) {
        const pose = k % 5 === 0 ? {} : poseFor(rig);
        const id = ids[Math.floor(rnd() * ids.length)];
        const target = { x: rp(-30, 200), y: rp(-30, 160) };
        const chain = ikChain(rig, id, k % 3 === 0 ? 2 : k % 3 === 1 ? 3 : 4);
        add('solveIK', [rig, pose, chain, target, null], solveIK(rig, pose, chain, target));
        const end = ids[Math.floor(rnd() * ids.length)];
        add('solveIK', [rig, pose, chain, target, end], solveIK(rig, pose, chain, target, (st) => st.get(end)!.base));
        const st = rigState(rig, pose);
        add('chainPoints', [rig, pose, chain, null], chainPoints(st, chain));
        const from = { x: rp(-30, 200), y: rp(-30, 160) };
        add('aimBone', [rig, pose, id, from, target], aimBone(rig, pose, id, from, target));
        const mx = rp(-40, 40);
        const my = rp(-40, 40);
        add('moveBone', [rig, pose, id, mx, my], moveBone(rig, pose, id, mx, my));
        add('stretchBone', [rig, pose, id, target], stretchBone(rig, pose, id, target));
        const sv = rp(0.05, 4);
        add('setStretch', [pose, id, sv], setStretch(pose, id, sv));
        add('swapSides', [rig, pose], swapSides(rig, pose));
        add('mirrorPose', [rig, pose], mirrorPose(rig, pose));
        add('nearestBone', [rig, target], nearestBone(rig, target)?.id ?? null);
        const box = { x: rp(0, 150), y: rp(0, 120), w: rp(1, 80), h: rp(1, 80) };
        add('boneForBox', [rig, box], boneForBox(rig, box)?.id ?? null);
      }
      // Pins: some bones pinned, then dragged by IK and put back.
      for (let k = 0; k < 24; k++) {
        const pinned = JSON.parse(JSON.stringify(rig));
        for (const b of pinned.bones) if (rnd() < 0.35) b.pin = true;
        const pose0 = k % 4 === 0 ? {} : poseFor(pinned);
        const holds = capturePins(pinned, pose0);
        const id = pinned.bones[Math.floor(rnd() * pinned.bones.length)].id;
        const chain = ikChain(pinned, id);
        const moved = solveIK(pinned, pose0, chain, { x: rp(-20, 200), y: rp(-20, 160) });
        const skip = k % 3 === 0 ? [...descendants(pinned, chain[0])] : [];
        add('capturePins', [pinned, pose0], holds);
        add('applyPins', [pinned, moved, Object.fromEntries(holds), skip], applyPins(pinned, moved, holds, new Set(skip)));
      }
    }
    // Weights, meshes and bones.
    for (const rig of rigs) {
      const rest = rigState(rig);
      const segs = [...rest.values()].map((s) => ({ base: s.base, tip: s.tip }));
      for (let k = 0; k < 30; k++) {
        const p = { x: rp(-20, 200), y: rp(-20, 160) };
        add('autoWeights', [p, segs, [4, 2, 1, 6][k % 4], [3, 2, 1.5][k % 3]], autoWeights(p, segs, [4, 2, 1, 6][k % 4], [3, 2, 1.5][k % 3]));
      }
      add('autoWeights', [{ x: 1, y: 2 }, [], 4, 3], autoWeights({ x: 1, y: 2 }, []));
      const keeps: Record<string, ((x: number, y: number, w: number, h: number) => boolean) | undefined> = {
        none: undefined,
        checker: (x, y, w, h) => (Math.floor(x / w) + Math.floor(y / h)) % 2 === 0,
        left: (x, _y, w) => x + w / 2 < 60,
        nothing: () => false,
      };
      for (let k = 0; k < 16; k++) {
        const box = { x: rp(0, 100), y: rp(0, 80), w: rp(2, 120), h: rp(2, 120) };
        const keepName = Object.keys(keeps)[k % 4];
        const cells = [12, 14, 5, 1, 30][k % 5];
        const grid = gridMesh(box, cells, keeps[keepName]);
        add('gridMesh', [box, cells, keepName], grid);
        add('skinMesh', [rig, grid, [4, 2][k % 2]], skinMesh(rig, grid, [4, 2][k % 2]));
      }
      add('gridMesh', [{ x: 0, y: 0, w: 0, h: 10 }, 12, 'none'], gridMesh({ x: 0, y: 0, w: 0, h: 10 }, 12));
      const a = { x: rp(0, 100), y: rp(0, 100) };
      const b2 = { x: rp(0, 100), y: rp(0, 100) };
      add('boneBetween', ['bX', 'Bone X', a, b2, null], boneBetween('bX', 'Bone X', a, b2, null));
      add('boneBetween', ['bY', 'Bone Y', a, a, 'bX'], boneBetween('bY', 'Bone Y', a, a, 'bX'));
      for (let k = 0; k < 10; k++) {
        const bs = [...rest.values()][k % rest.size];
        add('nextBoneFrom', [{ base: bs.base, tip: bs.tip }], nextBoneFrom(bs));
      }
      add('nextBoneFrom', [{ base: { x: 5, y: 5 }, tip: { x: 5, y: 5 } }], nextBoneFrom({ base: { x: 5, y: 5 }, tip: { x: 5, y: 5 } } as any));
    }
    // Painting: meshes from the documents and from fresh grids, dabs in every mode over posed positions.
    const meshes: { rig: any; mesh: any }[] = [];
    for (const { doc } of docs) for (const layer of doc.layers) {
      const r = bindRig(doc, layer);
      if (r && layer.bind?.mesh?.points.length) meshes.push({ rig: r.rig, mesh: layer.bind.mesh });
    }
    for (const rig of rigs) meshes.push({ rig, mesh: skinMesh(rig, gridMesh({ x: 20, y: 20, w: 90, h: 120 }, 9)) });
    for (const { rig, mesh } of meshes) {
      add('denseWeights', [mesh], denseWeights(mesh));
      add('sparseWeights', [denseWeights(mesh)], sparseWeights(denseWeights(mesh)));
      add('meshNeighbours', [mesh], meshNeighbours(mesh));
      for (const id of [...mesh.bones, 'nope-bone']) add('boneWeights', [mesh, id], boneWeights(mesh, id));
      add('normaliseWeights', [mesh, rig], normaliseWeights(mesh, rig));
      add('smoothWeights', [mesh, rig, 0.5], smoothWeights(mesh, rig));
      add('smoothWeights', [mesh, rig, 0.9], smoothWeights(mesh, rig, 0.9));
      const ids: string[] = rig.bones.map((b: any) => b.id);
      add('withBone', [mesh, 'extra'], withBone(mesh, 'extra'));
      let cur = mesh;
      for (let k = 0; k < 24; k++) {
        const pose = k % 3 === 0 ? {} : poseFor(rig);
        const st = rigState(rig, pose);
        const posed = deformMesh(cur, st);
        const i = Math.floor(rnd() * (posed.length / 2)) * 2;
        const dab = { at: k % 5 === 4 ? { x: -900, y: -900 } : { x: posed[i] + rp(-5, 5), y: posed[i + 1] + rp(-5, 5) }, radius: rp(5, 60), strength: [0.35, 1, 0.02, 0.7][k % 4], mode: (['more', 'less', 'smooth'] as const)[k % 3] };
        const id = k % 11 === 10 ? 'extra' : ids[Math.floor(rnd() * ids.length)];
        const next = paintWeights(cur, rig, id, posed, dab);
        add('paintWeights', [cur, rig, id, posed, dab], next === cur ? null : next);
        if (next !== cur) cur = next;
      }
    }
    for (const d of [-1, 0, 0.1, 5, 29.9, 30, 31]) add('brushFalloff', [d, 30], brushFalloff(d, 30));
    add('brushFalloff', [3, 0], brushFalloff(3, 0));
    for (const w of [-1, 0, 0.1, 0.25, 0.3, 0.5, 0.62, 0.75, 0.9, 1, 1.5]) add('heatColour', [w], heatColour(w));
    write('pure', cases);
    console.log(`rig goldens: ${cases.length} pure cases`);
    setGeometryDoc(null);
    setUidSource(null);
    vi.restoreAllMocks();
  });
});
