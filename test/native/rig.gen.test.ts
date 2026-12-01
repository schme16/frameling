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
import { deformMesh, rigState, triangleTransform, unposeOnMesh } from '../../src/rig/math';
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
    write('pure', cases);
    console.log(`rig goldens: ${cases.length} pure cases`);
    setGeometryDoc(null);
    setUidSource(null);
    vi.restoreAllMocks();
  });
});
