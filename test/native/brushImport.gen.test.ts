/**
 * Reference runs for native/crates/fl-import `brushes`: today's brush file readers (GIMP, Photoshop, Krita, Procreate) run on the
 * sample files the TypeScript tests use and on a set built right here, with what they make written beside the bytes that made it, so
 * the native app can be held to the very same brushes, notes and messages.
 *
 * A brush is its saved JSON (`cleanDab`'s result). A picture tip's cells and a texture picture's bytes become { n, fnv } (the packed
 * text itself differs from one deflater to the next; the bytes it holds do not). The user's own Procreate brushes (the lab folder,
 * read only, never copied) are held the same way, as results only.
 *
 *   NATIVE_GOLDENS=1 npx vitest run test/native/brushImport.gen.test.ts
 */
import { existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync, zipSync, zlibSync } from 'fflate';
import { describe, expect, it } from 'vitest';
import { readBrushFile } from '../../src/brushes/import';
import { unpackBytes } from '../../src/dab/texturePicture';
import { encodePng, makeChunk } from '../../src/io/png';

const OUT = join(__dirname, '../../native/goldens/brushes');
const FIX = join(__dirname, '../fixtures/brushes');
const LAB = '/mnt/109313D2109313D2/projects/frameling-wt/procreate-lab';
const run = process.env.NATIVE_GOLDENS === '1';

function fnv(bytes: ArrayLike<number>): string {
  let h = 0x811c9dc5;
  for (let i = 0; i < bytes.length; i++) {
    h ^= bytes[i];
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return h.toString(16).padStart(8, '0');
}
const text = (s: string): Uint8Array => new TextEncoder().encode(s);

/** The saved JSON with every picture's bytes folded to { n, fnv }. */
function fold(v: unknown): unknown {
  const j = JSON.parse(JSON.stringify(v));
  const walk = (x: any): any => {
    if (Array.isArray(x)) return x.map(walk);
    if (x && typeof x === 'object') {
      if (typeof x.w === 'number' && typeof x.h === 'number' && Array.isArray(x.colours) && x.cells !== undefined) {
        const cells: number[] = typeof x.cells === 'string' ? Array.from(unpackBytes(x.cells, x.w * x.h) ?? []) : x.cells;
        return { ...x, cells: { n: cells.length, fnv: fnv(text(cells.join(','))) } };
      }
      if (typeof x.side === 'number' && typeof x.data === 'string') {
        const bytes = x.data.startsWith('z1:') ? unpackBytes(x.data, x.side * x.side) : Uint8Array.from(atob(x.data), (c) => c.charCodeAt(0));
        return { side: x.side, data: { n: bytes?.length ?? -1, fnv: bytes ? fnv(bytes) : '' } };
      }
      return Object.fromEntries(Object.entries(x).map(([k, y]) => [k, walk(y)]));
    }
    return x;
  };
  return walk(j);
}

function outcome(bytes: Uint8Array, name: string) {
  const r = readBrushFile(bytes, name);
  if (!r.ok) return { ok: false, format: r.format ?? null, error: r.error };
  return {
    ok: true,
    format: r.format,
    setName: r.setName,
    notes: r.notes,
    brushes: r.brushes.map((b) => ({ name: b.name, dropped: b.dropped, changed: b.changed, dab: fold(b.dab) })),
  };
}

// ---------------------------------------------------------------- builders (the same layouts the TypeScript tests use)

const cat = (...parts: number[][]): number[] => parts.flat();
const u16 = (n: number): number[] => [(n >> 8) & 255, n & 255];
const u32 = (n: number): number[] => [(n >>> 24) & 255, (n >> 16) & 255, (n >> 8) & 255, n & 255];
const ascii = (s: string): number[] => [...s].map((c) => c.charCodeAt(0));

/** A GIMP .gbr (version 1 or 2). */
function gbr(w: number, h: number, bytes: 1 | 2 | 3 | 4, px: (x: number, y: number, k: number) => number, name = 'Test', version: 1 | 2 = 2, spacing = 25): number[] {
  const nm = [...text(name), 0];
  const fixed = version === 1 ? 20 : 28;
  const head = cat(u32(fixed + nm.length), u32(version), u32(w), u32(h), u32(bytes), version === 2 ? cat(ascii('GIMP'), u32(spacing)) : [], nm);
  const data: number[] = [];
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) for (let k = 0; k < bytes; k++) data.push(px(x, y, k) & 255);
  return cat(head, data);
}
const blob = (w: number, h: number) => (x: number, y: number, k: number): number => {
  const d = Math.hypot(x - w / 2 + 0.5, y - h / 2 + 0.5) / (Math.min(w, h) / 2);
  const v = Math.max(0, Math.min(255, Math.round(255 * (1 - d))));
  return k === 3 ? v : k === 0 ? 255 - v : k === 1 ? v : 90;
};

/** A binary property list: two byte references, four byte offsets. */
type PV = null | boolean | number | string | Uint8Array | { uid: number } | PV[] | { [k: string]: PV };
function bplist(root: PV): Uint8Array {
  const objs: number[][] = [];
  const be = (v: number, n: number): number[] => Array.from({ length: n }, (_, i) => Math.floor(v / 2 ** (8 * (n - 1 - i))) & 255);
  const head = (hi: number, len: number): number[] => (len < 15 ? [(hi << 4) | len] : [(hi << 4) | 15, 0x11, ...be(len, 2)]);
  const add = (v: PV): number => {
    const at = objs.length;
    objs.push([]);
    if (v === null) objs[at] = [0x00];
    else if (typeof v === 'boolean') objs[at] = [v ? 0x09 : 0x08];
    else if (typeof v === 'number') {
      if (Number.isInteger(v) && v >= 0 && v < 2 ** 31) objs[at] = [0x12, ...be(v, 4)];
      else {
        const b = new Uint8Array(8);
        new DataView(b.buffer).setFloat64(0, v, false);
        objs[at] = [0x23, ...b];
      }
    } else if (typeof v === 'string') {
      if (/^[\x00-\x7f]*$/.test(v)) objs[at] = [...head(5, v.length), ...Array.from(v, (c) => c.charCodeAt(0))];
      else objs[at] = [...head(6, v.length), ...Array.from(v).flatMap((c) => be(c.charCodeAt(0), 2))];
    } else if (v instanceof Uint8Array) objs[at] = [...head(4, v.length), ...v];
    else if (!Array.isArray(v) && 'uid' in v && typeof v.uid === 'number') objs[at] = [0x80, v.uid];
    else if (Array.isArray(v)) {
      const refs = v.map(add);
      objs[at] = [...head(0xa, refs.length), ...refs.flatMap((r) => be(r, 2))];
    } else {
      const keys = Object.keys(v);
      const kr = keys.map(add);
      const vr = keys.map((k) => add((v as Record<string, PV>)[k]));
      objs[at] = [...head(0xd, keys.length), ...kr.flatMap((r) => be(r, 2)), ...vr.flatMap((r) => be(r, 2))];
    }
    return at;
  };
  add(root);
  const out: number[] = [...text('bplist00')];
  const offsets = objs.map((o) => {
    const at = out.length;
    out.push(...o);
    return at;
  });
  const table = out.length;
  for (const o of offsets) out.push(...be(o, 4));
  const trailer = new Uint8Array(32);
  trailer[6] = 4;
  trailer[7] = 2;
  trailer.set(be(objs.length, 8), 8);
  trailer.set(be(0, 8), 16);
  trailer.set(be(table, 8), 24);
  return new Uint8Array([...out, ...trailer]);
}

type Plain = number | boolean | string | null | Plain[] | { [k: string]: Plain };
/** A Procreate `Brush.archive`: a keyed archive whose root is a SilicaBrush made of these settings. */
function archive(settings: Record<string, Plain>): Uint8Array {
  const objects: PV[] = ['$null'];
  const put = (v: PV): { uid: number } => {
    objects.push(v);
    return { uid: objects.length - 1 };
  };
  const klass = (name: string) => put({ $classname: name, $classes: [name, 'NSObject'] });
  const cBrush = klass('SilicaBrush');
  const cArray = klass('NSArray');
  const cCurve = klass('ValkyrieMagnitudinalCurve');
  const conv = (v: Plain): PV => {
    if (typeof v === 'number' || typeof v === 'boolean') return v;
    if (v === null) return { uid: 0 };
    if (typeof v === 'string') return put(v);
    if (Array.isArray(v)) return put({ 'NS.objects': v.map(conv), $class: cArray });
    return put({ ...Object.fromEntries(Object.entries(v).map(([k, x]) => [k, conv(x)])), $class: cCurve });
  };
  const root: Record<string, PV> = { $class: cBrush };
  for (const [k, v] of Object.entries(settings)) root[k] = conv(v);
  const at = put(root);
  return bplist({ $archiver: 'NSKeyedArchiver', $version: 100000, $top: { root: at }, $objects: objects });
}

const flat = (n: string, pts: [number, number][] = [[0, 0], [1, 1]]) => ({ [n]: { points: pts.map(([x, y]) => `{${x.toFixed(6)}, ${y.toFixed(6)}}`) } });

function png(w: number, h: number, f: (x: number, y: number) => [number, number, number, number]): Uint8Array {
  const px = new Uint8ClampedArray(w * h * 4);
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) px.set(f(x, y), (y * w + x) * 4);
  return encodePng({ width: w, height: h, pixels: px });
}
const discPng = (side: number, ink: number, ground: number, alpha = 255): Uint8Array =>
  png(side, side, (x, y) => {
    const v = Math.hypot(x - side / 2 + 0.5, y - side / 2 + 0.5) < side * 0.35 ? ink : ground;
    return [v, v, v, alpha];
  });
const softPng = (side: number): Uint8Array =>
  png(side, side, (x, y) => {
    const d = Math.hypot(x - side / 2 + 0.5, y - side / 2 + 0.5) / (side / 2);
    const v = Math.max(0, Math.min(255, Math.round(255 * (1 - d) * (0.8 + 0.2 * Math.sin(x * 0.9 + y * 0.7)))));
    return [v, v, v, 255];
  });
const strokePng = (w: number, h: number, wide: number, gapEvery = 0): Uint8Array =>
  png(w, h, (x, y) => {
    const mid = h / 2;
    const on = y >= mid - wide / 2 && y < mid + wide / 2 && x > 4 && x < w - 5 && !(gapEvery && x % gapEvery >= gapEvery - 2);
    return on ? [0, 0, 0, 255] : [0, 0, 0, 0];
  });
const hazyPng = (side: number): Uint8Array =>
  png(side, side, (x, y) => {
    const r = Math.hypot(x - side / 2 + 0.5, y - side / 2 + 0.5);
    const square = Math.max(Math.abs(x - side / 2 + 0.5), Math.abs(y - side / 2 + 0.5)) < side * 0.4;
    const v = r < side * 0.1 ? 255 : square && (x + y) % 2 === 0 ? 51 : 0;
    return [v, v, v, 255];
  });
const grainPng = (side: number, seed = 1): Uint8Array =>
  png(side, side, (x, y) => {
    const v = (Math.imul(x * 73856093 ^ y * 19349663 ^ seed * 83492791, 2654435761) >>> 24) & 255;
    return [v, v, v, 255];
  });

const brushZip = (settings: Record<string, Plain>, files: Record<string, Uint8Array> = {}, withShape: Uint8Array | null = discPng(64, 255, 0)): Uint8Array =>
  zipSync({ 'Brush.archive': archive({ name: 'Built', paintSize: 0.3, plotSpacing: 0.2, ...settings }), ...(withShape ? { 'Shape.png': withShape } : {}), ...files });

// ---------------------------------------------------------------- Krita builders

function kpp(xml: string, how: 'tEXt' | 'zTXt' | 'iTXt' = 'tEXt'): Uint8Array {
  const base = encodePng({ width: 1, height: 1, pixels: new Uint8ClampedArray([0, 0, 0, 255]) });
  const data =
    how === 'tEXt' ? new Uint8Array([...text('preset\0'), ...text(xml)])
    : how === 'zTXt' ? new Uint8Array([...text('preset\0\0'), ...zlibSync(text(xml))])
    : new Uint8Array([...text('preset\0'), 1, 0, 0, 0, ...zlibSync(text(xml))]);
  const chunk = makeChunk(how, data);
  const out = new Uint8Array(base.length + chunk.length);
  out.set(base.subarray(0, 33));
  out.set(chunk, 33);
  out.set(base.subarray(33), 33 + chunk.length);
  return out;
}
const param = (name: string, value: string): string => `<param name="${name}" type="string"><![CDATA[${value}]]></param>`;
const auto = (mg = 'diameter="30" ratio="1" hfade="1" vfade="1" id="default" type="circle" spikes="2" antialiasEdges="1"', extra = ''): string =>
  `<Brush type="auto_brush" spacing="0.1" angle="0" density="1" randomness="0" ${extra}><MaskGenerator ${mg}/></Brush>`;
const preset = (o: { name?: string; engine?: string; brush?: string; params?: string[] }): string =>
  `<Preset name="${o.name ?? 'Test'}" paintopid="${o.engine ?? 'paintbrush'}">${param('brush_definition', o.brush ?? auto())}${(o.params ?? []).join('')}</Preset>`;
const sensor = (id: string, curve = '0,0;1,1;', extra = ''): string => `<!DOCTYPE params> <params id="${id}" ${extra}> <curve>${curve}</curve> </params>`;
const on = (...names: string[]): string[] => names.map((n) => param(n, 'true'));

// ---------------------------------------------------------------- Photoshop builders

const f64 = (v: number): number[] => [...new Uint8Array(new Float64Array([v]).buffer)].reverse();
const uni = (s: string): number[] => cat(u32(s.length + 1), ...[...s].map((c) => u16(c.charCodeAt(0))), u16(0));
const key = (k: string): number[] => (k.length === 4 ? cat(u32(0), ascii(k)) : cat(u32(k.length), ascii(k)));
type V = number[];
const unit = (u: string, v: number): V => cat(ascii('UntF'), ascii(u), f64(v));
const bool = (b: boolean): V => cat(ascii('bool'), [b ? 1 : 0]);
const long = (n: number): V => cat(ascii('long'), u32(n));
const tx = (s: string): V => cat(ascii('TEXT'), uni(s));
const en = (t: string, v: string): V => cat(ascii('enum'), key(t), key(v));
const obj = (cls: string, items: Record<string, V>): V => cat(ascii('Objc'), uni(''), key(cls), u32(Object.keys(items).length), ...Object.entries(items).map(([k, v]) => cat(key(k), v)));
const list = (vs: V[]): V => cat(ascii('VlLs'), u32(vs.length), ...vs);
const dyn = (code: number, jitter = 0, min = 0, steps = 25): V => obj('brVr', { bVTy: long(code), fStp: long(steps), jitter: unit('#Prc', jitter), 'Mnm ': unit('#Prc', min) });
const round = (items: Record<string, V> = {}, tip: Record<string, V> = {}): V =>
  obj('brushPreset', {
    'Nm  ': tx('Test brush'),
    Brsh: obj('computedBrush', { Dmtr: unit('#Pxl', 20), Hrdn: unit('#Prc', 50), Angl: unit('#Ang', 0), Rndn: unit('#Prc', 100), Spcn: unit('#Prc', 30), Intr: bool(true), ...tip }),
    ...items,
  });
const section = (key4: string, body: number[]): number[] => cat(ascii('8BIM'), ascii(key4), u32(body.length), body, new Array((4 - (body.length % 4)) % 4).fill(0));
const abr = (presets: V[], samp: number[] = []): Uint8Array => new Uint8Array(cat(u16(6), u16(2), section('samp', samp), section('patt', []), section('desc', cat(u32(16), cat(ascii('Objc'), uni(''), key('null'), u32(1), key('Brsh'), list(presets)).slice(4)))));
const abrTip = (id: string, w: number, h: number, px: (x: number, y: number) => number, packed = false): number[] => {
  const rows: number[][] = [];
  for (let y = 0; y < h; y++) rows.push(Array.from({ length: w }, (_, x) => px(x, y)));
  let data: number[];
  if (packed) {
    const enc = rows.map((r) => cat([r.length - 1], r));
    data = cat(...enc.map((e) => u16(e.length)), ...enc);
  } else data = rows.flat();
  const body = cat([id.length], ascii(id), new Array(264).fill(0), u32(0), u32(0), u32(h), u32(w), u16(8), [packed ? 1 : 0], data);
  return cat(u32(body.length), body, new Array((4 - (body.length % 4)) % 4).fill(0));
};
const sampled = (id: string, items: Record<string, V> = {}, dm = 20): V =>
  obj('brushPreset', { 'Nm  ': tx('Sampled'), Brsh: obj('sampledBrush', { Dmtr: unit('#Pxl', dm), Angl: unit('#Ang', 0), Rndn: unit('#Prc', 100), Spcn: unit('#Prc', 25), Intr: bool(true), sampledData: tx(id) }), ...items });
/** A version 1 or 2 file with a computed brush and a sampled one. */
function abrLegacy(version: 1 | 2): Uint8Array {
  const computed = cat(u32(0), u16(25), u16(30), u16(80), u16(45), u16(60));
  const w = 20;
  const h = 12;
  const px = Array.from({ length: w * h }, (_, i) => ((i % w) * 12 + Math.floor(i / w) * 5) & 255);
  const name = [...'Legacy tip'].flatMap((c) => u16(c.charCodeAt(0)));
  const sampledBody = cat(u32(0), u16(30), version === 2 ? cat(u32(10), name) : [], [0], new Array(8).fill(0), u32(0), u32(0), u32(h), u32(w), u16(8), [0], px);
  return new Uint8Array(cat(u16(version), u16(2), u16(1), u32(computed.length), computed, u16(2), u32(sampledBody.length), sampledBody));
}

// ---------------------------------------------------------------- the cases

interface Case {
  name: string;
  bytes: Uint8Array;
}
const cases: Case[] = [];
const add = (name: string, fileName: string, bytes: Uint8Array | number[]) => cases.push({ name: `${name}|${fileName}`, bytes: bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes) });

// GIMP
add('gbr-grey-v2', 'grey.gbr', gbr(24, 24, 1, blob(24, 24), 'Soft grey'));
add('gbr-grey-v1', 'v1.gbr', gbr(10, 10, 1, blob(10, 10), 'Old one', 1));
add('gbr-grey-alpha', 'ga.gbr', gbr(16, 16, 2, blob(16, 16), 'Grey and alpha', 2, 40));
add('gbr-colour', 'colour.gbr', gbr(20, 20, 3, blob(20, 20), 'Colour'));
add('gbr-colour-alpha-big', 'big.gbr', gbr(80, 60, 4, blob(80, 60), 'Big colour', 2, 10));
add('gbr-no-name', 'no_name_here.gbr', gbr(8, 8, 1, blob(8, 8), ''));
add('gbr-empty', 'empty.gbr', gbr(8, 8, 1, () => 0, 'Empty'));
add('gbr-cut-short', 'short.gbr', gbr(8, 8, 1, blob(8, 8)).slice(0, 50));
add('gbr-cinepaint', 'cine.gbr', cat(u32(28), u32(3), u32(8), u32(8), u32(1), ascii('GIMP'), u32(20), new Array(64).fill(0)));
add('gbr-bad-header', 'bad.gbr', cat(u32(10), u32(2), new Array(40).fill(0)));
const pipe = (n: number, head = `Pipe\n${n} ncells:${n} step:20 dim:1 cols:${n} rows:1 rank0:${n} selection:incremental\n`): number[] => cat(ascii(head), ...Array.from({ length: n }, (_, i) => gbr(10 + i, 10, 1, blob(10 + i, 10), `p${i}`)));
add('gih-three', 'pipe.gih', pipe(3));
add('gih-angular', 'angle.gih', pipe(2, 'Turning pipe\n2 ncells:2 selection:angular\n'));
add('gih-short', 'liar.gih', cat(ascii('Liar\n4 ncells:4\n'), gbr(10, 10, 1, blob(10, 10), 'only')));
add('gih-no-count', 'nocount.gih', ascii('Name\nnot a number\n'));
add('vbr-1.0', 'plain.vbr', text('GIMP-VBR\n1.0\nRound one\n25\n6.5\n0.6\n1.5\n30\n'));
add('vbr-1.5-circle', 'circle.vbr', text('GIMP-VBR\n1.5\nCircle five\ncircle\n20\n12\n2\n0.4\n1\n0\n'));
add('vbr-1.5-square-spikes', 'sq.vbr', text('GIMP-VBR\n1.5\nSquare\nsquare\n20\n10\n5\n1\n1\n10\n'));
add('vbr-1.5-diamond', 'diamond.vbr', text('GIMP-VBR\n1.5\nDiamond\ndiamond\n20\n10\n2\n1\n1\n10\n'));
add('vbr-1.5-diamond-flat', 'diamondflat.vbr', text('GIMP-VBR\n1.5\nFlat diamond\ndiamond\n20\n10\n4\n1\n2\n10\n'));
add('vbr-1.5-star', 'star.vbr', text('GIMP-VBR\n1.5\nStar\nstar\n20\n200\n6\n1\n1\n0\n'));
add('vbr-bad-version', 'v9.vbr', text('GIMP-VBR\n9.9\nName\n'));
add('vbr-not', 'not.vbr', text('Not a brush at all, nothing like it'));
add('unknown', 'mystery.dat', text('this is nothing like a brush file, truly'));
add('too-small', 'tiny.gbr', [1, 2, 3]);
add('clip-studio', 'thing.sut', text('SQLite format 3 and then some more'));
add('affinity', 'pack.afbrushes', text('12345678901234567890'));

// Krita
add('kpp-default', 'a.kpp', kpp(preset({ name: 'a)_Soft_Round' })));
add('kpp-ztxt', 'z.kpp', kpp(preset({ name: 'a)_Soft_Round' }), 'zTXt'));
add('kpp-itxt', 'i.kpp', kpp(preset({ name: 'Compressed itxt' }), 'iTXt'));
add('kpp-gauss', 'gauss.kpp', kpp(preset({ brush: auto('diameter="50" ratio="0.5" hfade="0.2" vfade="0.2" id="gauss" type="circle" spikes="2"') })));
add('kpp-soft', 'soft.kpp', kpp(preset({ brush: auto('diameter="50" ratio="1" hfade="0.5" vfade="0.5" id="soft" type="rect" spikes="2"') })));
add('kpp-spikes-density', 'spiky.kpp', kpp(preset({ brush: auto('diameter="20" ratio="1" hfade="1" vfade="1" id="default" type="circle" spikes="5" antialiasEdges="0"', 'useAutoSpacing="1"').replace('density="1"', 'density="0.5"').replace('randomness="0"', 'randomness="0.3"') })));
add('kpp-hard-aliased', 'hard.kpp', kpp(preset({ brush: auto('diameter="12" ratio="1" hfade="1" vfade="1" id="default" type="circle" spikes="2" antialiasEdges="0"') })));
add('kpp-wide', 'wide.kpp', kpp(preset({ brush: auto('diameter="500" ratio="1" hfade="1" vfade="1" id="default" type="circle" spikes="2"') })));
add('kpp-pressure-size-curve', 'p.kpp', kpp(preset({ params: [...on('PressureSize', 'PressureFlow'), param('SizeSensor', sensor('pressure', '0,0;0.5,0.2;1,1;')), param('FlowSensor', sensor('pressure', '0,0.2;1,1;')), param('FlowValue', '0.8'), param('OpacityValue', '0.6')] })));
add('kpp-sensor-list', 'list.kpp', kpp(preset({ params: [...on('PressureSize'), param('SizeSensor', `<!DOCTYPE params><params id="sensorslist"><ChildSensor id="pressure"><curve>0,0;1,1;</curve></ChildSensor><ChildSensor id="speed"><curve>0,1;1,0;</curve></ChildSensor><ChildSensor id="xtilt"/><ChildSensor id="zzz"/></params>`)] })));
add('kpp-opacity-fade-rotation', 'fade.kpp', kpp(preset({ params: [...on('PressureOpacity', 'PressureRotation', 'PressureSize'), param('OpacityUseCurve', 'true'), param('OpacityValue', '0.9'), param('OpacitySensor', sensor('fade', '0,0;1,1;', 'length="200"')), param('RotationSensor', sensor('drawingangle')), param('SizeSensor', sensor('time')), param('SizeValue', '0.5')] })));
add('kpp-scatter', 'scatter.kpp', kpp(preset({ params: [...on('PressureScatter', 'PressureRatio', 'PressureSpacing'), param('ScatterValue', '3'), param('ScatterSensor', sensor('pressure', '0,0;1,1;'))] })));
add('kpp-tops-out', 'tops.kpp', kpp(preset({ params: [...on('PressureSize'), param('SizeSensor', sensor('pressure', '0,0.2;0.5,0.4;1,0.5;'))] })));
add('kpp-texture-etc', 'tex.kpp', kpp(preset({ engine: 'colorsmudge', params: [param('Texture/Pattern/Enabled', 'true'), param('Texture/Pattern/Strength', '0.7'), param('Texture/Pattern/Scale', '2.4'), param('Texture/Pattern/Name', 'folder/Paper_01.png'), param('Texture/Pattern/isRandomOffsetX', 'true'), param('MaskingBrush/Enabled', 'true'), param('EraserMode', 'true'), param('CompositeOp', 'multiply'), param('AirbrushOption/isAirbrushing', 'true')] })));
add('kpp-engine-skip', 'sketch.kpp', kpp(preset({ engine: 'sketchbrush' })));
add('kpp-engine-own', 'own.kpp', kpp(preset({ engine: 'strange' })));
add('kpp-no-def', 'nodef.kpp', kpp('<Preset name="x" paintopid="paintbrush"></Preset>'));
add('kpp-svg', 'svg.kpp', kpp(preset({ brush: '<Brush type="svg_brush" spacing="0.1"/>' })));
add('kpp-png-no-tips', 'pngbrush.kpp', kpp(preset({ brush: '<Brush type="png_brush" filename="tip.png" spacing="0.2" scale="1" angle="0.5"/>' })));
add('kpp-weird-type', 'weird.kpp', kpp(preset({ brush: '<Brush type="mystery" spacing="0.1"/>' })));
add('kpp-bad-xml', 'badxml.kpp', kpp('<Preset name="x"><oops></Preset>'));
add('kpp-not-preset', 'other.kpp', kpp('<Other/>'));
add('kpp-only-png', 'plain.kpp', encodePng({ width: 4, height: 4, pixels: new Uint8ClampedArray(64).fill(200) }));
const tipPng = png(40, 40, (x, y) => {
  const v = Math.max(0, 255 - Math.round(Math.hypot(x - 20, y - 20) * 12));
  return [v, v, v, 255];
});
const colourTipPng = png(30, 30, (x, y) => [x * 8, y * 8, 128, Math.hypot(x - 15, y - 15) < 14 ? 255 : 0]);
const lightOnClear = png(30, 30, (x, y) => [255, 255, 255, Math.hypot(x - 15, y - 15) < 12 ? 255 : 0]);
const bundle = (presets: Record<string, string>, tips: Record<string, Uint8Array> = {}): Uint8Array =>
  zipSync({ mimetype: text('application/x-krita-resourcebundle'), ...Object.fromEntries(Object.entries(presets).map(([n, x]) => [`paintoppresets/${n}.kpp`, kpp(x)])), ...Object.fromEntries(Object.entries(tips).map(([n, b]) => [`brushes/${n}`, b])) });
const gbrTip = new Uint8Array(gbr(24, 24, 1, blob(24, 24), 'tip'));
add(
  'bundle-mixed',
  'My_bundle.bundle',
  bundle(
    {
      one: preset({ name: 'b)_One', brush: '<Brush type="png_brush" filename="tip.png" spacing="0.2" scale="1.5" angle="0.5" BrightnessAdjustment="0.8"/>' }),
      two: preset({ name: 'Two', brush: '<Brush type="png_brush" filename="colour.png" spacing="0.2"/>' }),
      three: preset({ name: 'Three', brush: '<Brush type="png_brush" filename="light.png" spacing="0.2"/>' }),
      four: preset({ name: 'Four', brush: '<Brush type="gbr_brush" filename="shape.gbr" spacing="0.3"/>' }),
      five: preset({ name: 'Five', brush: '<Brush type="gbr_brush" filename="pipe.gih" spacing="0.3"/>' }),
      six: preset({ name: 'Six', brush: '<Brush type="png_brush" filename="missing.png" spacing="0.2"/>' }),
      seven: preset({ name: 'Seven', engine: 'spraybrush' }),
      eight: preset({ name: 'Eight', engine: 'whatever' }),
      nine: '<Preset broken',
      ten: preset({ name: 'Ten' }),
    },
    { 'tip.png': tipPng, 'colour.png': colourTipPng, 'light.png': lightOnClear, 'shape.gbr': gbrTip, 'pipe.gih': new Uint8Array(pipe(3)) },
  ),
);
add('bundle-empty', 'e.bundle', zipSync({ mimetype: text('x'), 'patterns/a.pat': text('abc') }));
add('bundle-all-skipped', 's.bundle', bundle({ a: preset({ engine: 'sketchbrush' }), b: preset({ engine: 'sketchbrush' }) }));

// Photoshop
add('abr-computed-all', 'dyn.abr', abr([round({ useTipDynamics: bool(true), szVr: dyn(2, 30, 20), angleDynamics: dyn(6, 10), roundnessDynamics: dyn(0, 20), flipX: bool(true), useScatter: bool(true), scatterDynamics: dyn(0, 250), 'Cnt ': long(3), useTexture: bool(true), textureDepth: unit('#Prc', 60), textureScale: unit('#Prc', 150), TxtC: bool(true), Txtr: obj('Txtr', { 'Nm  ': tx('$$$/Patterns=Wrinkles') }), usePaintDynamics: bool(true), opVr: dyn(2, 25), prVr: dyn(2, 0), mxVr: dyn(3, 10), wtVr: dyn(1), useColorDynamics: bool(true), Wtdg: bool(true), Nose: bool(true), 'Rpt ': bool(true), useBrushPose: bool(true), brushGroup: obj('x', { useBrushGroup: bool(true) }), toolOptions: obj('t', { brushPreset: bool(true), flow: unit('#Prc', 40), Opct: unit('#Prc', 80), smoothing: bool(true), smoothingValue: unit('#Prc', 30) }) })]));
add('abr-controls', 'controls.abr', abr([
  round({ useTipDynamics: bool(true), szVr: dyn(1, 0, 10, 40), angleDynamics: dyn(5) }),
  round({ useTipDynamics: bool(true), szVr: dyn(4), angleDynamics: dyn(7) }),
  round({ useTipDynamics: bool(true), szVr: dyn(9), angleDynamics: dyn(8, 20) }),
  round({ useTipDynamics: bool(true), szVr: dyn(3, 0, 50) }),
  round({ usePaintDynamics: bool(true), opVr: dyn(2), prVr: dyn(2) }),
]));
add('abr-tips', 'tips.abr', abr([round({}, { Hrdn: unit('#Prc', 0) }), obj('brushPreset', { 'Nm  ': tx('Bristle'), Brsh: obj('dBrush', { Dmtr: unit('#Pxl', 30), Spcn: unit('#Prc', 10) }) }), obj('brushPreset', { 'Nm  ': tx('Airbrush tip'), Brsh: obj('dTips', { Dmtr: unit('#Pxl', 30) }) }), obj('brushPreset', { 'Nm  ': tx('Odd'), Brsh: obj('somethingElse', {}) }), obj('brushPreset', { 'Nm  ': tx('No tip') }), round({}, { Intr: bool(false), Dmtr: unit('#Pxl', 900), Angl: unit('#Ang', 30), Rndn: unit('#Prc', 40) })]));
const sampPx = (x: number, y: number): number => Math.max(0, 255 - Math.round(Math.hypot(x - 15, y - 12) * 14));
add('abr-sampled', 'samp.abr', abr([sampled('tip-a', { useTipDynamics: bool(true), szVr: dyn(2, 10) }), sampled('tip-b', { useScatter: bool(true), scatterDynamics: dyn(0, 100) }), sampled('missing'), sampled('tip-c')], cat(abrTip('tip-a', 30, 24, sampPx), abrTip('tip-b', 40, 40, sampPx, true), abrTip('tip-c', 100, 80, (x, y) => (x + y) % 7 === 0 ? 255 : 0))));
add('abr-dual', 'dual.abr', abr([round({ useTexture: bool(false), dualBrush: obj('d', { useDualBrush: bool(true), Brsh: obj('computedBrush', { Dmtr: unit('#Pxl', 10) }), BlnM: en('BlnM', 'Mltp') }) }), sampled('tip-a', { dualBrush: obj('d', { useDualBrush: bool(true), Brsh: obj('sampledBrush', { Dmtr: unit('#Pxl', 200) }), 'Cnt ': long(4), BlnM: en('BlnM', 'Sbtr') }) })], abrTip('tip-a', 30, 24, sampPx)));
add('abr-v1', 'old1.abr', abrLegacy(1));
add('abr-v2', 'old2.abr', abrLegacy(2));
add('abr-only-samples', 'pics.abr', new Uint8Array(cat(u16(6), u16(2), section('samp', cat(abrTip('x1', 20, 20, sampPx), abrTip('x2', 70, 30, sampPx))))));
add('abr-none', 'none.abr', abr([]));
add('abr-bad-version', 'v3.abr', new Uint8Array(cat(u16(3), u16(1), new Array(20).fill(0))));
add('abr-bad-section', 'section.abr', new Uint8Array(cat(u16(6), u16(2), ascii('XXXX'), ascii('desc'), u32(4), [0, 0, 0, 0])));
add('abr-bad-descriptor', 'baddesc.abr', new Uint8Array(cat(u16(6), u16(2), section('desc', cat(u32(16), ascii('Objc'), uni(''), key('null'), u32(1), key('Brsh'), ascii('zzzz'))))));

// Procreate
const st = (s: Record<string, Plain>, files: Record<string, Uint8Array> = {}, shape: Uint8Array | null = discPng(64, 255, 0)) => brushZip(s, files, shape);
add('pro-plain', 'plain.brush', st({}));
add('pro-solid-square', 'square.brush', st({}, {}, png(16, 16, () => [255, 255, 255, 255])));
add('pro-no-shape', 'noshape.brush', st({}, {}, null));
add('pro-soft-tip', 'soft.brush', st({ paintSize: 0.5 }, {}, softPng(96)));
add('pro-inverted', 'inverted.brush', st({ shapeInverted: true }, {}, discPng(64, 0, 255)));
add('pro-roundness-follow', 'round.brush', st({ shapeRoundness: 0.4, shapeRotation: 0.7, shapeScatter: 0.5, shapeAngle: 0.3 }));
add('pro-count-spacing', 'count.brush', st({ shapeCount: 0.5, plotSpacing: 6, plotSpacingVersion: 1 }));
add('pro-old-scatter', 'old.brush', st({ shapeScatter: 0.877, plotSpacing: 0.9, paintSize: 0.02 }));
add('pro-jitter-thumb', 'jitter.brush', st({ plotJitter: 0.54, shapeCount: 0.2 }, { 'QuickLook/Thumbnail.png': strokePng(1060, 300, 60, 40) }, softPng(64)));
add('pro-thumb-width', 'thumb.brush', st({ paintSize: 0.9 }, { 'QuickLook/Thumbnail.png': strokePng(1060, 300, 90) }));
add('pro-thumb-slanted', 'slant.brush', st({ shapeRotation: 0.9, shapeRoundness: 0.3 }, { 'QuickLook/Thumbnail.png': strokePng(327, 100, 30) }, png(64, 16, (x, y) => (Math.abs(y - 8) < 5 ? [255, 255, 255, 255] : [0, 0, 0, 255]))));
add('pro-thumb-fills', 'fills.brush', st({}, { 'QuickLook/Thumbnail.png': strokePng(300, 100, 100) }));
add('pro-thumb-tiny', 'tiny.brush', st({ paintSize: 0.001 }, { 'QuickLook/Thumbnail.png': strokePng(300, 100, 1) }));
add('pro-thumb-taper', 'taper.brush', st({ taperVersion: 1, taperStartLength: 0.3, taperEndLength: 0.6, taperSize: 0.8, taperOpacity: 0.5 }, { 'QuickLook/Thumbnail.png': strokePng(1060, 300, 50) }));
add('pro-pencil-taper-old', 'ptaper.brush', st({ pencilTaperEndLength: 0.9, pencilTaperStartLength: 0.01, pencilTaperSize: 1, pencilTaperOpacity: 0.7 }, { 'QuickLook/Thumbnail.png': strokePng(1060, 300, 50) }));
add('pro-taper-fade-grey', 'tfade.brush', st({ taperEndLength: 0.4, taperStartLength: 0.5, taperVersion: 1, taperSize: 0.829, taperOpacity: 0.9 }));
add('pro-taper-dropped-fade', 'tdrop.brush', st({ taperEndLength: 0.4, taperSize: 1, taperOpacity: 0.9 }));
add('pro-hazy', 'hazy.brush', st({ paintSize: 0.4 }, { 'QuickLook/Thumbnail.png': strokePng(1060, 300, 110) }, hazyPng(128)));
add('pro-hazy-random', 'hazy2.brush', st({ paintSize: 0.4, shapeRandomise: true }, { 'QuickLook/Thumbnail.png': strokePng(1060, 300, 110) }, hazyPng(128)));
add('pro-dynamics', 'dyn.brush', st({ dynamicsPressureSize: 0.8, dynamicsPressureOpacity: -0.5, ...flat('dynamicsPressureSizeCurve', [[0, 0.1], [0.4, 0.6], [1, 1]]), dynamicsSpeedSize: 0.4, dynamicsTiltOpacity: 0.3, dynamicsRollHue: 0.5, dynamicsPressureBrightness: 0.6, dynamicsPressureLightness: 0.2, dynamicsJitterSize: 0.4, dynamicsJitterOpacity: 0.3, dynamicsJitterHue: 0.5, dynamicsJitterBrightness: 0.5, dynamicsJitterLightness: 0.4, dynamicsPressureShapeRoundness: 0.5, dynamicsPressureShapeRoundnessMinimum: 0.2, dynamicsTiltShapeRoundness: 0.5, dynamicsTiltShapeRoundnessMinimum: 0.4 }));
add('pro-dynamics-many', 'many.brush', st(Object.fromEntries(['Pressure', 'Tilt', 'Speed', 'Roll'].flatMap((s) => ['Size', 'Opacity', 'Hue', 'Saturation', 'Brightness'].map((t) => [`dynamics${s}${t}`, 0.5])))));
add('pro-wet-blend', 'wet.brush', st({ dynamicsMix: 0.6, blendMode: 5, extendedBlend: 2, paintOpacity: 0.5 }));
add('pro-drops', 'drops.brush', st({ shapeFlipXJitter: true, shapeAzimuth: true, plotSmoothing: 0.5, metallicAmount: 0.3, burntEdgesAmount: 0.2, wetEdgesAmount: 0.4, dynamicsGlaze: true, dynamicsPressureBleed: 0.3, jitterSecondary: 0.2, dynamicsJitterStrokeHue: 0.3, dynamicsJitterDarkness: 0.2 }));
for (const [i, g] of ['Brush-Artery-Charcoal-Corse.jpg', 'Splatters.jpg', 'Pastel-Paper.jpg', 'Canvas-Linen.jpg', 'Brush-Paper-Fibre.jpg', 'Graphite-Grain.png', 'Blank.png', 'Zebra.png', 'Wash/Cotton.jpg', 'Weave-Laid.png'].entries()) {
  add(`pro-paper-${i}`, `paper${i}.brush`, st({ bundledGrainPath: g, grainDepth: 0.7, textureMovement: i % 2 ? 0.2 : 0.9, textureFilter: i % 3 === 0 }, { 'QuickLook/Thumbnail.png': strokePng(1060, 300, 40) }));
}
add('pro-paper-filtered-splatter', 'splat.brush', st({ bundledGrainPath: 'Splatters', textureFilter: true }));
add('pro-paper-with-dynamics', 'pd.brush', st({ bundledGrainPath: 'Charcoal-Corse', dynamicsPressureOpacity: 0.7, dynamicsJitterOpacity: 0.5 }));
add('pro-paper-blank-dynamics', 'pb.brush', st({ bundledGrainPath: 'Blank', dynamicsPressureOpacity: 0.7 }));
add('pro-grain-file', 'grain.brush', st({ grainDepth: 0.9, textureScale: 0.8, textureZoom: 0.5, textureInverted: true, textureBrightness: 0.3, textureContrast: -0.2 }, { 'Grain.png': grainPng(300), 'QuickLook/Thumbnail.png': strokePng(327, 100, 20) }));
add('pro-grain-file-big', 'grainbig.brush', st({ grainDepth: 0.6 }, { 'Grain.png': grainPng(512, 3), 'QuickLook/Thumbnail.png': strokePng(1060, 300, 40) }));
add('pro-grain-flat', 'grainflat.brush', st({ grainDepth: 0.9 }, { 'Grain.png': png(64, 64, () => [120, 120, 120, 255]) }));
add('pro-grain-shallow', 'grainshallow.brush', st({ grainDepth: 0.1 }, { 'Grain.png': grainPng(64) }));
add('pro-grain-damaged', 'graindmg.brush', st({ grainDepth: 0.9 }, { 'Grain.png': text('not a picture at all, not even close, nope nope') }));
add('pro-shape-blotch-soft', 'blotch1.brush', st({ bundledShapePath: 'Brush-Preset-Blotch.jpg', bundledGrainPath: 'Pastel-Paper', paintSize: 0.5 }, {}, null));
add('pro-shape-blotch-rough', 'blotch2.brush', st({ bundledShapePath: 'Brush-Preset-Blotch.jpg', paintSize: 0.5, plotJitter: 0.3 }, {}, null));
add('pro-shape-brick', 'brick.brush', st({ bundledShapePath: 'Library/Brush-Pocket-Brick.png', paintSize: 0.4 }, {}, null));
add('pro-shape-unknown', 'unknownshape.brush', st({ bundledShapePath: 'Brush-Something.png', bundledGrainPath: 'Charcoal' }, {}, null));
const sub = (settings: Record<string, Plain>, shape: Uint8Array | null = discPng(32, 255, 0)): Record<string, Uint8Array> => ({ 'Sub01/Brush.archive': archive({ name: 'Sub', ...settings }), ...(shape ? { 'Sub01/Shape.png': shape } : {}) });
add('pro-dual-disc-small', 'dual1.brush', st({ paintSize: 0.5, maxSize: 1, dualBlendMode: 3 }, sub({ paintSize: 0.3, maxSize: 1, plotSpacing: 0.4 })));
add('pro-dual-wide', 'dual2.brush', st({ paintSize: 0.1, maxSize: 1 }, sub({ paintSize: 0.9, maxSize: 1 })));
add('pro-dual-picture', 'dual3.brush', st({ paintSize: 0.4, maxSize: 1 }, sub({ paintSize: 0.2, maxSize: 1, shapeRandomise: true, plotJitter: 0.4, shapeRotation: 0.8, shapeRoundness: 0.5, shapeCount: 0.3 }, softPng(64))));
add('pro-dual-noshape', 'dual4.brush', st({ paintSize: 0.4 }, sub({ paintSize: 0.2 }, null)));
add('pro-dual-square', 'dual5.brush', st({ paintSize: 0.4 }, sub({ paintSize: 0.1, maxSize: 1 }, png(16, 16, () => [255, 255, 255, 255]))));
add('pro-dual-bad-archive', 'dual6.brush', st({}, { 'Sub01/Brush.archive': text('junk junk junk junk junk junk junk junk junk junk junk junk') }));
add('pro-dual-ratio-clamp', 'dual7.brush', st({ paintSize: 0.01, maxSize: 0.1 }, sub({ paintSize: 1, maxSize: 1, plotSpacing: 0.01 }, discPng(32, 255, 0).slice(0)), discPng(64, 255, 0)));
add('pro-name-spaces', 'named.brush', st({ name: '  A   very\tspaced   name  ' }));
add('pro-name-long', 'longname.brush', st({ name: 'x'.repeat(200) }));
add('pro-not-silica', 'other.brush', zipSync({ 'Brush.archive': bplist({ $archiver: 'NSKeyedArchiver', $top: { root: { uid: 1 } }, $objects: ['$null', { $class: { uid: 2 }, hello: 'world' }, { $classname: 'Other' }] }) }));
add('pro-not-archive', 'junk.brush', zipSync({ 'Brush.archive': text('this is not a property list, not even a little bit of one') }));
add('pro-no-archive', 'noarch.brush', zipSync({ 'Shape.png': discPng(8, 255, 0) }));
add('pro-not-zip', 'notzip.brush', text('this is nothing like a zip file, no way at all'));
const folder = (id: string, name: string, extra: Record<string, Uint8Array> = {}) => ({ [`${id}/Brush.archive`]: archive({ name, paintSize: 0.3, plotSpacing: 0.3 }), [`${id}/Shape.png`]: discPng(32, 255, 0), ...extra });
const listXml = (name: string, ids: string[]) => text(`<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>name</key><string>${name}</string><key>brushes</key><array>${ids.map((i) => `<string>${i}</string>`).join('')}</array></dict></plist>`);
const setOf = (list: Uint8Array | null, extra: Record<string, Uint8Array> = {}) => zipSync({ ...(list ? { 'brushset.plist': list } : {}), ...folder('AAAA-1', 'First'), ...folder('BBBB-2', 'Second'), ...folder('CCCC-3', 'Third'), ...extra });
add('set-xml-order', 'pack.brushset', setOf(listXml('Inkers', ['CCCC-3', 'AAAA-1', 'BBBB-2'])));
add('set-xml-partial', 'partial.brushset', setOf(listXml('Partial', ['BBBB-2', 'missing'])));
add('set-binary-list', 'binary.brushset', setOf(bplist({ name: 'Binary set', brushes: ['BBBB-2', 'AAAA-1'] })));
add('set-no-list', 'my_set_name.brushset', setOf(null));
add('set-bad-list', 'badlist.brushset', setOf(text('nothing like a list at all')));
add('set-unrelated-list', 'unrelated.brushset', setOf(listXml('Nobody', ['x', 'y'])));
add('set-one-broken', 'broken.brushset', setOf(null, { 'DDDD-4/Brush.archive': text('broken broken broken broken broken broken broken broken') }));
add('set-with-subs-and-reset', 'subs.brushset', setOf(null, { 'AAAA-1/Reset/Brush.archive': archive({ name: 'Reset copy' }), '__MACOSX/AAAA-1/Brush.archive': text('junk') }));
add('set-mixed-case', 'case.brushset', zipSync({ ...folder('b-two', 'Bee'), ...folder('A-one', 'Ay'), ...folder('c-three', 'See'), ...folder('B-Two', 'Bee Upper') }));
add('set-nested-folder', 'nested.brushset', zipSync({ 'Set/brushset.plist': listXml('Nested', ['Set/X-1/', 'X-2']), ...Object.fromEntries(Object.entries(folder('X-1', 'Ex One')).map(([k, v]) => [`Set/${k}`, v])), ...Object.fromEntries(Object.entries(folder('X-2', 'Ex Two')).map(([k, v]) => [`Set/${k}`, v])) }));
add('set-renamed-as-brush', 'renamed.brush', setOf(listXml('Renamed', ['AAAA-1'])));
add('brush-in-brushset', 'single.brushset', st({ name: 'Lonely' }));

// ---------------------------------------------------------------- write

function listFixtures(dir: string, prefix = ''): string[] {
  return readdirSync(dir).flatMap((n) => {
    const p = join(dir, n);
    return statSync(p).isDirectory() ? listFixtures(p, `${prefix}${n}/`) : /NOTICE/.test(n) ? [] : [`${prefix}${n}`];
  });
}

describe('brush importer reference runs', () => {
  it('writes the goldens (NATIVE_GOLDENS=1)', () => {
    if (!run) return;
    mkdirSync(OUT, { recursive: true });
    const fixtures: Record<string, unknown> = {};
    for (const f of listFixtures(FIX)) fixtures[f] = outcome(new Uint8Array(readFileSync(join(FIX, f))), f.split('/').pop()!);
    const built: Record<string, unknown> = {};
    for (const c of cases) {
      const [, fileName] = c.name.split('|');
      built[c.name] = { bytes: Buffer.from(gzipSync(c.bytes)).toString('base64'), result: outcome(c.bytes, fileName) };
    }
    writeFileSync(join(OUT, 'cases.json.gz'), gzipSync(text(JSON.stringify({ fixtures, built }))));
    // The user's own files: results only, so nothing of theirs is kept here.
    const lab: Record<string, unknown> = {};
    if (existsSync(LAB)) {
      for (const dir of ['brushes', 'brushes2']) {
        const d = join(LAB, dir);
        if (!existsSync(d)) continue;
        for (const n of readdirSync(d).sort()) {
          if (!/\.(brush|brushset)$/i.test(n)) continue;
          const bytes = new Uint8Array(readFileSync(join(d, n)));
          lab[`${dir}/${n}`] = { size: bytes.length, fnv: fnv(bytes), result: outcome(bytes, n) };
        }
      }
    }
    writeFileSync(join(OUT, 'lab.json.gz'), gzipSync(text(JSON.stringify({ files: lab }))));
    expect(Object.keys(built).length).toBeGreaterThan(100);
  });

  it('every built case reads without throwing', () => {
    for (const c of cases) {
      const [, fileName] = c.name.split('|');
      expect(() => readBrushFile(c.bytes, fileName), c.name).not.toThrow();
    }
  });
});
