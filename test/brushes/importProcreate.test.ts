// Procreate .brush and .brushset: the binary plist reader against known values, each real file's mapping, the settings that
// have no real file (built to the layout), and the refusals for damaged and hostile files. The real files are in
// test/fixtures/brushes/procreate (NOTICE.txt says where each is from).
import { readFileSync } from 'node:fs';
import { unzipSync, zipSync } from 'fflate';
import { describe, expect, it } from 'vitest';
import { parseBplist, parsePlist, parsePlistXml, PLIST_LIMITS, PlistDate, Uid, unarchive, type PlistValue } from '../../src/brushes/import/bplist';
import { readBrushFile, sniff } from '../../src/brushes/import';
import { applyLoadRules, isBlankBuiltIn } from '../../src/brushes/import/loadRules';
import { blendNumber, Budget, brushFromArchive, PIXELS_PER_SIZE, rowPeriod, stampCount, WIDE_FACTOR } from '../../src/brushes/import/procreate';
import { bufferSurface, DabStroke } from '../../src/dab/stroke';
import { decodePng, encodePng } from '../../src/io/png';

const fx = (n: string): Uint8Array => new Uint8Array(readFileSync(new URL(`../fixtures/brushes/procreate/${n}`, import.meta.url)));
const text = (s: string): Uint8Array => new TextEncoder().encode(s);

// ---------------------------------------------------------------- a small writer, to build files to the layout

/** Writes a binary property list: two byte references, four byte offsets. Objects are numbered as they are met. */
function bplist(root: PlistValue | { date: number }): Uint8Array {
  const objs: number[][] = [];
  const be = (v: number, n: number): number[] => Array.from({ length: n }, (_, i) => Math.floor(v / 2 ** (8 * (n - 1 - i))) & 255);
  const head = (hi: number, len: number): number[] => (len < 15 ? [(hi << 4) | len] : [(hi << 4) | 15, 0x11, ...be(len, 2)]);
  const add = (v: PlistValue | { date: number }): number => {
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
    else if (v instanceof Uid) objs[at] = [0x80 | 0, v.n];
    else if (v instanceof PlistDate || (typeof v === 'object' && v !== null && 'date' in v)) {
      const b = new Uint8Array(8);
      new DataView(b.buffer).setFloat64(0, (v as { date: number }).date ?? (v as PlistDate).seconds, false);
      objs[at] = [0x33, ...b];
    } else if (Array.isArray(v)) {
      const refs = v.map(add);
      objs[at] = [...head(0xa, refs.length), ...refs.flatMap((r) => be(r, 2))];
    } else {
      const keys = Object.keys(v);
      const kr = keys.map(add);
      const vr = keys.map((k) => add((v as Record<string, PlistValue>)[k]));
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
  // The trailer is 32 bytes: 5 spare, sort version, offset size, reference size, object count, top object, table position.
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
  const objects: PlistValue[] = ['$null'];
  const put = (v: PlistValue): Uid => {
    objects.push(v);
    return new Uid(objects.length - 1);
  };
  const klass = (name: string): Uid => put({ $classname: name, $classes: [name, 'NSObject'] });
  const cBrush = klass('SilicaBrush');
  const cArray = klass('NSArray');
  const cCurve = klass('ValkyrieMagnitudinalCurve');
  const conv = (v: Plain): PlistValue => {
    if (typeof v === 'number' || typeof v === 'boolean') return v;
    if (v === null) return new Uid(0);
    if (typeof v === 'string') return put(v);
    if (Array.isArray(v)) return put({ 'NS.objects': v.map(conv), $class: cArray });
    return put({ ...Object.fromEntries(Object.entries(v).map(([k, x]) => [k, conv(x)])), $class: cCurve });
  };
  const root: Record<string, PlistValue> = { $class: cBrush };
  for (const [k, v] of Object.entries(settings)) root[k] = conv(v);
  const at = put(root);
  return bplist({ $archiver: 'NSKeyedArchiver', $version: 100000, $top: { root: at }, $objects: objects });
}

const flat = (n: string, pts: [number, number][] = [[0, 0], [1, 1]]) => ({ [n]: { points: pts.map(([x, y]) => `{${x.toFixed(6)}, ${y.toFixed(6)}}`) } });

/** A disc, grey, as a PNG: `ink` is what it is drawn in (255 is white) on the other grey. */
function discPng(side: number, ink: number, ground: number, alpha = 255): Uint8Array {
  const px = new Uint8ClampedArray(side * side * 4);
  for (let y = 0; y < side; y++)
    for (let x = 0; x < side; x++) {
      const inside = Math.hypot(x - side / 2 + 0.5, y - side / 2 + 0.5) < side * 0.35;
      const v = inside ? ink : ground;
      px.set([v, v, v, alpha], (y * side + x) * 4);
    }
  return encodePng({ width: side, height: side, pixels: px });
}

/**
 * Procreate's own picture of a stroke, as a .brush carries it: a straight bar `wide` pixels thick on clear, with a gap
 * in it every so often so the measuring sees separate dabs, the way a scattered brush's picture does.
 */
function strokePng(w: number, h: number, wide: number, gapEvery = 0): Uint8Array {
  const px = new Uint8ClampedArray(w * h * 4);
  const mid = h / 2;
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w; x++) {
      const on = y >= mid - wide / 2 && y < mid + wide / 2 && x > 4 && x < w - 5 && !(gapEvery && x % gapEvery >= gapEvery - 2);
      if (on) px.set([0, 0, 0, 255], (y * w + x) * 4);
    }
  return encodePng({ width: w, height: h, pixels: px });
}

/** A solid little core with a faint speckle of dust out to the corners of a square round it, the way Velvet int's claw has dust far from its strokes. */
// Twice the side a soft tip is kept at, so the faint checker is averaged as a real 2048 pixel tip is.
function hazyPng(side: number): Uint8Array {
  const px = new Uint8ClampedArray(side * side * 4);
  for (let y = 0; y < side; y++)
    for (let x = 0; x < side; x++) {
      const r = Math.hypot(x - side / 2 + 0.5, y - side / 2 + 0.5);
      const square = Math.max(Math.abs(x - side / 2 + 0.5), Math.abs(y - side / 2 + 0.5)) < side * 0.4;
      const v = r < side * 0.1 ? 255 : square && (x + y) % 2 === 0 ? 51 : 0;
      px.set([v, v, v, 255], (y * side + x) * 4);
    }
  return encodePng({ width: side, height: side, pixels: px });
}

/** A .brush built by hand. */
function brush(settings: Record<string, Plain>, files: Record<string, Uint8Array> = {}, withShape = true): Uint8Array {
  return zipSync({ 'Brush.archive': archive({ name: 'Built', paintSize: 0.3, plotSpacing: 0.2, ...settings }), ...(withShape ? { 'Shape.png': discPng(64, 255, 0) } : {}), ...files });
}

const one = (zip: Uint8Array, name = 'x.brush') => {
  const r = readBrushFile(zip, name);
  if (!r.ok) throw new Error(r.error);
  return r.brushes[0];
};

// ---------------------------------------------------------------- the reader

describe('binary property list reader', () => {
  it('reads every kind of value, including both string widths', () => {
    const v = parseBplist(bplist({ n: 7, big: 70000, neg: -2.5, t: true, f: false, z: null, s: 'plain', u: 'café ☃', d: new Uint8Array([1, 2, 3]), when: { date: 1234.5 }, list: [1, 'two', [3]], deep: { a: { b: 4 } } })) as Record<string, unknown>;
    expect(v).toMatchObject({ n: 7, big: 70000, neg: -2.5, t: true, f: false, z: null, s: 'plain', u: 'café ☃', list: [1, 'two', [3]], deep: { a: { b: 4 } } });
    expect(Array.from(v.d as Uint8Array)).toEqual([1, 2, 3]);
    expect((v.when as PlistDate).seconds).toBe(1234.5);
  });

  it('reads long strings, arrays and data (a length of 15 or more is its own number)', () => {
    const long = 'x'.repeat(300);
    const v = parseBplist(bplist({ long, many: Array.from({ length: 40 }, (_, i) => i), raw: new Uint8Array(200).fill(9) })) as Record<string, unknown>;
    expect(v.long).toBe(long);
    expect((v.many as number[]).length).toBe(40);
    expect((v.raw as Uint8Array).length).toBe(200);
  });

  it('a key called __proto__ is only a key', () => {
    const v = parseBplist(bplist(JSON.parse('{"__proto__": 1, "ok": 2}'))) as Record<string, unknown>;
    expect(v.ok).toBe(2);
    expect(Object.getPrototypeOf(v)).toBe(null);
    expect(({} as Record<string, unknown>).polluted).toBeUndefined();
  });

  describe('a real Brush.archive', () => {
    const seed = parsePlist(unzipSync(fx('Seed.brush'))['Brush.archive']);
    const root = unarchive(seed) as Record<string, unknown>;
    it('is unwrapped from its keyed archive into plain values', () => {
      expect(root.$classname).toBe('SilicaBrush');
      expect(root.name).toBe('Seed');
      expect(root.paintSize).toBe(1);
      expect(root.plotSpacing).toBeCloseTo(0.0025825779885053635, 12);
      expect(root.plotSpacingVersion).toBe(1);
      expect(root.shapeInverted).toBe(false);
      expect(root.bundledGrainPath).toBe('Brush-Preset-Blank.png');
      expect(root.bundledShapePath).toBe(null);
      expect(root.savedPaintSizes).toEqual([]);
      expect(root.creationDate).toBeInstanceOf(PlistDate);
      expect(root.dynamicsPressureSizeCurve).toMatchObject({ points: ['{0.000000, 0.000000}', '{1.000000, 1.000000}'] });
      expect(Object.keys(root).length).toBeGreaterThan(200);
    });
    it('the older, smaller files read too (44 settings)', () => {
      const o = unarchive(parsePlist(unzipSync(fx('Plain_Stitch.brush'))['Brush.archive'])) as Record<string, unknown>;
      expect(o.name).toBe('Plain Stitch');
      expect(o.plotSpacing).toBeCloseTo(0.5507699847221375, 12);
      expect(o.shapeRotation).toBe(1);
      expect(o.dynamicsLoad).toBeCloseTo(0.41532257199287415, 12);
      expect(Object.keys(o).length).toBeLessThan(60);
    });
  });

  describe('keyed archives', () => {
    it('0 means nothing, NS.objects is an array, NS.time is a date, NS.keys makes a dictionary', () => {
      const a = bplist({
        $archiver: 'NSKeyedArchiver',
        $top: { root: new Uid(1) },
        $objects: ['$null', { a: new Uid(0), list: new Uid(2), when: new Uid(3), map: new Uid(4), $class: new Uid(6) }, { 'NS.objects': [new Uid(5), 7] }, { 'NS.time': 99 }, { 'NS.keys': [new Uid(5)], 'NS.objects': [new Uid(2)] }, 'word', { $classname: 'Thing' }],
      });
      const v = unarchive(parseBplist(a)) as Record<string, unknown>;
      expect(v.a).toBe(null);
      expect(v.list).toEqual(['word', 7]);
      expect((v.when as PlistDate).seconds).toBe(99);
      expect(v.map).toEqual({ word: ['word', 7] });
      expect(v.$classname).toBe('Thing');
    });
    it('an archive that points back at itself ends, as nothing, not forever', () => {
      const a = bplist({ $archiver: 'NSKeyedArchiver', $top: { root: new Uid(1) }, $objects: ['$null', { me: new Uid(1), kid: new Uid(2) }, { up: new Uid(1) }] });
      const v = unarchive(parseBplist(a)) as Record<string, unknown>;
      expect(v.me).toBe(null);
      expect(v.kid).toEqual({ up: null });
    });
    it('a pointer past the list is refused', () => {
      const a = bplist({ $archiver: 'NSKeyedArchiver', $top: { root: new Uid(1) }, $objects: ['$null', { x: new Uid(99) }] });
      expect(() => unarchive(parseBplist(a))).toThrow(/damaged/);
    });
    it('something that is not a keyed archive gives null', () => {
      expect(unarchive(parseBplist(bplist({ a: 1 })))).toBe(null);
      expect(unarchive(parseBplist(bplist([1, 2])))).toBe(null);
    });
  });

  describe('refuses what is damaged or hostile, in plain words', () => {
    const good = bplist({ a: [1, 2, 3], b: 'text' });
    const patch = (f: (b: Uint8Array, dv: DataView) => void): Uint8Array => {
      const b = good.slice();
      f(b, new DataView(b.buffer));
      return b;
    };
    const trailerAt = good.length - 32;
    it('is not a plist at all', () => {
      expect(() => parseBplist(text('not a plist, just words, and a bit longer than forty bytes of it'))).toThrow(/damaged/);
      expect(() => parseBplist(new Uint8Array(0))).toThrow();
    });
    it('cut short', () => {
      for (const n of [8, 20, 39, good.length - 33, good.length - 1]) expect(() => parseBplist(good.subarray(0, n))).toThrow();
    });
    it('an absurd object count', () => {
      const b = patch((_, dv) => dv.setUint32(trailerAt + 12, 0x7fffffff, false));
      expect(() => parseBplist(b)).toThrow(/far bigger/);
      const c = patch((_, dv) => dv.setUint32(trailerAt + 12, PLIST_LIMITS.objects + 1, false));
      expect(() => parseBplist(c)).toThrow(/far bigger/);
    });
    it('an offset table that does not fit in the file', () => {
      expect(() => parseBplist(patch((_, dv) => dv.setUint32(trailerAt + 28, good.length * 4, false)))).toThrow(/damaged/);
    });
    it('a top object that does not exist, or reference and offset sizes that make no sense', () => {
      expect(() => parseBplist(patch((_, dv) => dv.setUint32(trailerAt + 20, 9999, false)))).toThrow(/damaged/);
      expect(() => parseBplist(patch((b) => (b[trailerAt + 7] = 0)))).toThrow(/damaged/);
      expect(() => parseBplist(patch((b) => (b[trailerAt + 6] = 99)))).toThrow(/damaged/);
    });
    it('an offset that points outside the objects', () => {
      const table = new DataView(good.buffer).getUint32(trailerAt + 28, false);
      expect(() => parseBplist(patch((_, dv) => dv.setUint32(table, 0xffffff, false)))).toThrow(/damaged/);
    });
    it('nesting that is far too deep', () => {
      let v: PlistValue = 1;
      for (let i = 0; i < PLIST_LIMITS.depth + 20; i++) v = [v];
      expect(() => parseBplist(bplist(v))).toThrow(/far bigger/);
    });
    it('a string that claims to be very long', () => {
      expect(() => parseBplist(bplist('y'.repeat(PLIST_LIMITS.string + 1)))).toThrow(/far bigger/);
      // A claimed length bigger than the file, with the data not there.
      const b = bplist('hello');
      const t = b.length - 32;
      const off = new DataView(b.buffer).getUint32(t + 28, false);
      const at = new DataView(b.buffer).getUint32(off, false);
      b[at] = 0x5f;
      b[at + 1] = 0x12;
      new DataView(b.buffer).setUint32(at + 2, 0x7fffffff, false);
      expect(() => parseBplist(b)).toThrow();
    });
    it('an object that contains itself', () => {
      const b = bplist([[1]]);
      const t = b.length - 32;
      const table = new DataView(b.buffer).getUint32(t + 28, false);
      // Object 1 (the inner array) is made to name object 0 (the outer one) as its only item.
      const at = new DataView(b.buffer).getUint32(table + 4, false);
      b[at + 1] = 0;
      b[at + 2] = 0;
      expect(() => parseBplist(b)).toThrow(/damaged/);
    });
    it('an array that names the same array twice, level after level (a bomb of shared objects)', () => {
      // Thirty levels, each holding the one below twice: read out in full it is a billion steps, from a file of 150 bytes.
      const levels = 30;
      const objs: number[][] = [[0x10, 7]];
      for (let i = 1; i <= levels; i++) objs.push([0xa2, i - 1, i - 1]);
      const out: number[] = [...text('bplist00')];
      const offs = objs.map((o) => {
        const at = out.length;
        out.push(...o);
        return at;
      });
      const table = out.length;
      out.push(...offs);
      const tr = new Uint8Array(32);
      tr[6] = 1;
      tr[7] = 1;
      new DataView(tr.buffer).setUint32(12, objs.length, false);
      new DataView(tr.buffer).setUint32(20, levels, false);
      new DataView(tr.buffer).setUint32(28, table, false);
      const bytes = new Uint8Array([...out, ...tr]);
      expect(bytes.length).toBeLessThan(200);
      expect(() => parseBplist(bytes)).toThrow(/far bigger/);
    });
  });

  describe('XML property lists (a brush set list may be one)', () => {
    it('reads dictionaries, arrays, strings, numbers and booleans', () => {
      const v = parsePlistXml(`<?xml version="1.0" encoding="UTF-8"?><!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd"><plist version="1.0"><dict><key>name</key><string>My set</string><key>brushes</key><array><string>A1</string><string>B2</string></array><key>n</key><integer>3</integer><key>r</key><real>0.5</real><key>ok</key><true/></dict></plist>`);
      expect(v).toMatchObject({ name: 'My set', brushes: ['A1', 'B2'], n: 3, r: 0.5, ok: true });
    });
    it('anything else is refused', () => {
      expect(() => parsePlistXml('<html></html>')).toThrow();
      expect(() => parsePlist(text('just some words, not a list'))).toThrow();
    });
  });
});

// ---------------------------------------------------------------- the real files

describe('the real Procreate brushes', () => {
  const read = (n: string) => {
    const r = readBrushFile(fx(n), n);
    if (!r.ok) throw new Error(r.error);
    expect(r.format).toBe('procreate');
    expect(r.brushes).toHaveLength(1);
    return r.brushes[0];
  };
  const meanRow = (px: Uint8ClampedArray, W: number, H: number, y: number) => px.slice((y * W) * 4, (y * W + W) * 4).reduce((a, v, i) => a + (i % 4 === 3 ? v : 0), 0) / W;

  it('Sequins: a soft picture tip, the inverted shape, scatter, spacing past one', () => {
    const b = read('Sequins.brush');
    expect(b.name).toBe('Sequins');
    const d = b.dab;
    expect(d.tip).toBe('picture');
    expect(d.picture?.soft).toBe(true);
    // The picture is the dark sequin on white (shapeInverted), so the part that paints is the round sequin, not the square.
    expect(d.picture!.w).toBeGreaterThanOrEqual(28);
    expect(d.picture!.cells.filter((c) => c === 0).length).toBeGreaterThan(20);
    // The size is measured off Procreate's own picture of the stroke: one sequin is 57 pixels across there, which is
    // what the dab was measured at by hand when the scatter was settled.
    expect(d.size).toBe(57);
    // Spacing 1.006 and scatter 0.877 are counted in the whole picture; here in the part you see (about 93% of it).
    expect(d.spacing).toBeCloseTo(1.006 / 0.93, 1);
    expect(d.scatter).toBeCloseTo(0.877 / 0.93, 1);
    expect(d.follow).toBe(false);
    expect(d.dynamics).toEqual([]);
    expect(d.grain).toBe(null);
    expect(b.dropped).toEqual([]);
    // Its tip is under 256 across in the file, so it is kept whole.
    expect(b.changed.join(' ')).not.toMatch(/shrunk/);
  });

  it('Plain Stitch: a thin stitch that turns along the line, spacing counted in the stitch', () => {
    const b = read('Plain_Stitch.brush');
    expect(b.name).toBe('Plain Stitch');
    const d = b.dab;
    expect(d.tip).toBe('picture');
    expect(d.follow).toBe(true);
    // The stitch is a long thin shape: about half the picture wide and a seventh of that tall.
    expect(d.picture!.w).toBeGreaterThan(d.picture!.h * 2);
    // Measured off Procreate's picture, down the quarter-way column because most columns cut a turned stitch on the
    // slant (the middle one gave 39, a seventh too long against the picture). A stitch read off the picture by hand is 34 long.
    expect(d.size).toBe(34);
    // 0.551 of the whole picture is nearly one stitch length (0.54 of the picture), so the stitches sit end to end with a gap.
    expect(d.spacing).toBeGreaterThan(0.9);
    expect(d.spacing).toBeLessThan(1.1);
    expect(d.scatter).toBe(0);
    expect(b.dropped).toEqual([]);
  });

  // How big Procreate's own picture of the stroke shows each dab (the picture inside the file, 440 wide, drawn at one pixel to one),
  // against the same dab drawn at the size the import chose: separate marks cut out at half the strongest paint, no ground to guess.
  const marksOf = (alpha: Float32Array, W: number, H: number, cut = 0.5): { w: number; h: number; area: number; edge: boolean }[] => {
    const top = alpha.reduce((a, v) => Math.max(a, v), 0);
    const on = (i: number) => alpha[i] >= top * cut;
    const seen = new Uint8Array(W * H);
    const out: { w: number; h: number; area: number; edge: boolean }[] = [];
    for (let i0 = 0; i0 < W * H; i0++) {
      if (seen[i0] || !on(i0)) continue;
      const q = [i0];
      seen[i0] = 1;
      let x0 = W, x1 = 0, y0 = H, y1 = 0, area = 0;
      while (q.length) {
        const i = q.pop()!;
        const x = i % W, y = (i - x) / W;
        area++;
        x0 = Math.min(x0, x); x1 = Math.max(x1, x); y0 = Math.min(y0, y); y1 = Math.max(y1, y);
        for (const [dx, dy] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) {
          const nx = x + dx, ny = y + dy;
          if (nx < 0 || ny < 0 || nx >= W || ny >= H) continue;
          const j = ny * W + nx;
          if (!seen[j] && on(j)) { seen[j] = 1; q.push(j); }
        }
      }
      if (area >= 100) out.push({ w: x1 - x0 + 1, h: y1 - y0 + 1, area, edge: x0 === 0 || y0 === 0 || x1 === W - 1 || y1 === H - 1 });
    }
    return out.filter((m) => !m.edge);
  };
  const thumbMarks = (n: string, cut = 0.5) => {
    const t = decodePng(unzipSync(fx(n))['QuickLook/Thumbnail.png']);
    return marksOf(Float32Array.from({ length: t.width * t.height }, (_, i) => t.pixels[i * 4 + 3] / 255), t.width, t.height, cut);
  };
  const drawnMarks = (d: ReturnType<typeof read>['dab'], pts: number[][], cut = 0.5) => {
    const W = 440, H = 276;
    const px = new Uint8ClampedArray(W * H * 4);
    const s = new DabStroke(bufferSurface(px, W, H), { brush: d, color: [0, 0, 0, 255], edge: 'smooth', seed: 1 });
    for (const [x, y] of pts) s.moveTo({ x, y }, d.size, 1, { pressure: 1, speed: 0.4 });
    s.finish();
    return marksOf(Float32Array.from({ length: W * H }, (_, i) => px[i * 4 + 3] / 255), W, H, cut);
  };
  const median = (v: number[]) => [...v].sort((a, b) => a - b)[Math.floor(v.length / 2)];

  it('Sequins drawn: one sequin as wide as Procreate\'s own picture shows it', () => {
    const procreate = median(thumbMarks('Sequins.brush', 0.15).filter((m) => m.area > 1000).map((m) => m.w));
    expect(procreate).toBeGreaterThan(50);
    const ours = drawnMarks(read('Sequins.brush').dab, [[220, 138]], 0.15);
    expect(ours).toHaveLength(1);
    expect(ours[0].w / procreate).toBeGreaterThan(0.93);
    expect(ours[0].w / procreate).toBeLessThan(1.07);
  });

  it('Plain Stitch drawn: one stitch as long and as thick as Procreate\'s own picture shows it', () => {
    // The stitches that lie nearly level in Procreate's picture: their width is their length.
    const level = thumbMarks('Plain_Stitch.brush').filter((m) => m.h <= 12);
    expect(level.length).toBeGreaterThanOrEqual(4);
    const length = median(level.map((m) => m.w));
    const thick = median(level.map((m) => m.h));
    const line: number[][] = [];
    for (let x = 20; x <= 420; x += 2) line.push([x, 138]);
    const ours = drawnMarks(read('Plain_Stitch.brush').dab, line).filter((m) => m.w > 15);
    expect(ours.length).toBeGreaterThan(5);
    expect(median(ours.map((m) => m.w)) / length).toBeGreaterThan(0.92);
    expect(median(ours.map((m) => m.w)) / length).toBeLessThan(1.08);
    // The thickness is a few pixels either way (the stitches in Procreate's picture lie a little slanted), so only a loose check.
    expect(median(ours.map((m) => m.h)) / thick).toBeGreaterThan(0.6);
    expect(median(ours.map((m) => m.h)) / thick).toBeLessThan(1.4);
  });

  it('Plain Stitch drawn: separate stitches, not a solid line', () => {
    const d = read('Plain_Stitch.brush').dab;
    const W = 600;
    const H = 90;
    const px = new Uint8ClampedArray(W * H * 4);
    const s = new DabStroke(bufferSurface(px, W, H), { brush: d, color: [0, 0, 0, 255], edge: 'smooth', seed: 1 });
    for (let x = 30; x < 570; x++) s.moveTo({ x, y: 45 }, d.size, 1, { pressure: 1, speed: 0.4 });
    s.finish();
    // Walk along the middle row: the paint thins between one stitch and the next rather than running solid.
    const row: number[] = [];
    for (let x = 60; x < 540; x++) row.push(px[(45 * W + x) * 4 + 3]);
    const peak = Math.max(...row);
    let gaps = 0;
    let inGap = false;
    for (const a of row) {
      if (a < peak * 0.6 && !inGap) (gaps++, (inGap = true));
      if (a > peak * 0.9) inGap = false;
    }
    expect(gaps).toBeGreaterThanOrEqual(5);
    void meanRow;
  });

  it('Seed: a plain square, size off its stroke picture, the press on opacity, nothing else', () => {
    const b = read('Seed.brush');
    const d = b.dab;
    expect(d.tip).toBe('square');
    // Procreate's picture of this stroke is a 219 pixel ribbon; paintSize is 1, which would have said 100.
    expect(d.size).toBe(219);
    expect(b.changed.join(' ')).toMatch(/measured off Procreate's own picture/);
    // plotSpacing 0.0026 is closer than Frameling's closest, which is 1%.
    expect(d.spacing).toBe(0.01);
    // The pressure on opacity is a straight line (Procreate's pictures show half strength at the ends of the stroke, not a sixth).
    expect(d.dynamics).toEqual([{ from: 'pressure', to: 'opacity', amount: 1, invert: false }]);
    // grainDepth is 1, but the grain is Procreate's blank one, which catches nothing: so there is no grain.
    expect(d.grain).toBe(null);
    expect(d.dual).toBe(null);
    expect(d.wet).toBe(0);
    expect(b.dropped).toEqual([]);
    expect(b.changed.join(' ')).toMatch(/read by their names only/);
  });

  it('is found by the file ending, and by what is inside when the ending says nothing', () => {
    expect(sniff(fx('Seed.brush'), 'Seed.brush')).toBe('procreate');
    expect(sniff(fx('Seed.brush'), 'download')).toBe('procreate');
    expect(sniff(fx('Plain_Stitch.brush'), 'a.zip')).toBe('procreate');
    expect(readBrushFile(fx('Seed.brush'), 'whatever')).toMatchObject({ ok: true, format: 'procreate' });
  });
});

// ---------------------------------------------------------------- settings with no real file: built to the layout

describe('settings, built to the layout', () => {
  it('size, opacity and roundness', () => {
    // No stroke picture in this made up file, so the size falls back to paintSize.
    const b = one(brush({ paintSize: 0.5, paintOpacity: 0.6, shapeRoundness: 0.4 }));
    const d = b.dab;
    expect(d.size).toBeCloseTo(0.5 * PIXELS_PER_SIZE * 0.7, -1);
    // paintOpacity is where the slider was left, like paintSize: Procreate's own picture of the stroke is drawn at
    // full strength whatever it says. So the brush comes at full strength and says where the slider was.
    expect(d.opacity).toBe(1);
    expect(b.changed.join(' ')).toMatch(/opacity slider at 60%/);
    expect(d.roundness).toBe(0.4);
  });

  it('white paints, and shapeInverted flips it', () => {
    // A white disc on black: the disc paints. The same flag on a black disc on white: the disc paints again.
    const white = one(brush({}, { 'Shape.png': discPng(64, 255, 0) })).dab;
    const inverted = one(brush({ shapeInverted: true }, { 'Shape.png': discPng(64, 0, 255) })).dab;
    expect(white.tip).toBe('picture');
    expect(inverted.tip).toBe('picture');
    expect(inverted.picture!.cells.join()).toBe(white.picture!.cells.join());
    // The wrong way round paints the corners and not the disc.
    const wrong = one(brush({ shapeInverted: true }, { 'Shape.png': discPng(64, 255, 0) })).dab;
    expect(wrong.picture!.cells.join()).not.toBe(white.picture!.cells.join());
  });

  it('the tip is read as light, not as the number in the file: a dark grey haze is next to nothing', () => {
    // Graphite ink and Velvet int are 20 in 255 all over where they look black. As the plain number that is 8% of
    // paint on every dab, which piled up into a solid band; as light it is under half a percent, and is trimmed away.
    const hazy = one(brush({}, { 'Shape.png': discPng(64, 255, 20) })).dab;
    const clean = one(brush({}, { 'Shape.png': discPng(64, 255, 0) })).dab;
    expect(hazy.picture!.w).toBe(clean.picture!.w);
    expect(hazy.picture!.cells.join()).toBe(clean.picture!.cells.join());
    // A mid grey lays down about a fifth of the paint, not half.
    const mid = one(brush({}, { 'Shape.png': discPng(64, 128, 0) })).dab;
    const alpha = parseInt(mid.picture!.colours[mid.picture!.cells[Math.floor(mid.picture!.cells.length / 2)] - 1].slice(7, 9), 16) / 255;
    expect(alpha).toBeGreaterThan(0.15);
    expect(alpha).toBeLessThan(0.3);
  });

  it('a big tip keeps up to 1024 pixels across, so scratches and bristles survive', () => {
    const d = one(brush({}, { 'Shape.png': discPng(2048, 255, 0) })).dab;
    expect(d.picture!.soft).toBe(true);
    expect(Math.max(d.picture!.w, d.picture!.h)).toBeGreaterThan(64);
    expect(Math.max(d.picture!.w, d.picture!.h)).toBeLessThanOrEqual(1024);
    expect(Math.max(d.picture!.w, d.picture!.h)).toBeGreaterThan(512);
  });

  it('a shape that is all see-through has nothing to paint with, so it is refused', () => {
    const r = readBrushFile(brush({}, { 'Shape.png': discPng(64, 255, 255, 0) }), 'x.brush');
    expect(r.ok).toBe(false);
  });

  it('a tip with nothing in it is refused', () => {
    const r = readBrushFile(brush({}, { 'Shape.png': discPng(32, 0, 0) }), 'x.brush');
    expect(r.ok).toBe(false);
    if (!r.ok) expect(r.error).toMatch(/empty/);
  });

  it('no Shape.png (a built in shape) is a round tip, and says so', () => {
    const b = one(brush({ bundledShapePath: 'Brush-Preset-Soft.png' }, {}, false));
    expect(b.dab.tip).toBe('round');
    expect(b.changed.join(' ')).toMatch(/Brush-Preset-Soft\.png.*round tip/);
  });

  it('Procreate\'s Blotch and Brick shapes are drawn here as picture tips; any other built in shape stays round', () => {
    // Under a soft paper the blotch is soft and frayed; under anything else (the inking pens) it is a rough clean line.
    const soft = one(brush({ bundledShapePath: 'Brush-Preset-Blotch.jpg', bundledGrainPath: 'Brush-Preset-Pastel-Paper.jpg' }, {}, false));
    const pen = one(brush({ bundledShapePath: 'Brush-Preset-Blotch.jpg', bundledGrainPath: 'Brush-Artery-Splatters.png' }, {}, false));
    expect(soft.dab.tip).toBe('picture');
    expect(pen.dab.tip).toBe('picture');
    expect(soft.dab.picture!.cells.join()).not.toBe(pen.dab.picture!.cells.join());
    expect(soft.changed.join(' ')).toMatch(/Brush-Preset-Blotch\.jpg.*ragged soft edge/);
    const brick = one(brush({ bundledShapePath: 'Brush-Pocket-Brick.png', bundledGrainPath: 'Brush-Artery-Charcoal-Corse.jpg' }, {}, false));
    expect(brick.dab.tip).toBe('picture');
    expect(brick.changed.join(' ')).toMatch(/Brush-Pocket-Brick\.png.*rough edge/);
    expect(one(brush({ bundledShapePath: 'Brush-Preset-Ultra-Soft.jpg' }, {}, false)).dab.tip).toBe('round');
    // Mess is bristles lying along the line, so its tip is a picture and it is not turned at random however the file asks.
    const mess = one(brush({ bundledShapePath: 'Brush-Preset-Mess.jpg', shapeRandomise: true }, {}, false));
    expect(mess.dab.tip).toBe('picture');
    expect(mess.dab.angleJitter).toBe(0);
    expect(mess.changed.join(' ')).toMatch(/Brush-Preset-Mess\.jpg.*bristles/);
    // Oval is only a torn edge under a soft paper.
    expect(one(brush({ bundledShapePath: 'Brush-Preset-Oval.png' }, {}, false)).dab.tip).toBe('round');
    expect(one(brush({ bundledShapePath: 'Brush-Preset-Oval.png', bundledGrainPath: 'Pastel-Board-Fine.jpg' }, {}, false)).dab.tip).toBe('picture');
  });

  it('Procreate\'s Ink2 shape is a round with a fringe of specks, sampled as it is and drawn a little bigger', () => {
    const plain = one(brush({ bundledShapePath: 'Brush-Preset-Hard.png' }, {}, false));
    const ink = one(brush({ bundledShapePath: 'Brush-Preset-Ink2.jpg' }, {}, false));
    expect(ink.dab.tip).toBe('picture');
    expect(ink.dab.sharp).toBe(true);
    expect(ink.changed.join(' ')).toMatch(/Brush-Preset-Ink2\.jpg.*ragged fringe of specks/);
    expect(ink.dab.size).toBeGreaterThan(plain.dab.size);
    // A solid middle, and a rim that is mostly empty with specks in it.
    const st = ink.dab.picture!;
    const mid = st.cells[Math.floor(st.h / 2) * st.w + Math.floor(st.w / 2)];
    expect(mid).toBeGreaterThan(0);
    const rim = st.cells.slice(0, st.w * 3).filter((c) => c > 0).length;
    expect(rim).toBeLessThan(st.w * 3 * 0.2);
  });

  it('jitter throws the dabs, scatter turns the tip, rotation follows the line', () => {
    const b = one(brush({ shapeCount: 0, shapeScatter: 0.3, plotJitter: 1, plotSpacing: 1, shapeRotation: 1 }));
    // About a fifth of the width for a jitter of 1 (in the part of the tip you can see), whatever the spacing.
    expect(b.dab.scatter).toBeGreaterThan(0.18);
    expect(b.dab.scatter).toBeLessThan(0.5);
    // The throw grows faster than the slider: a jitter three times as big throws more than five times as far, so Basic
    // 01's 1.67 is a ragged edge but Graphite ink's 0.54 throws only a little, where a straight line from the first had
    // it a loose, splattered cloud.
    const at = (plotJitter: number) => one(brush({ shapeCount: 0, plotJitter, plotSpacing: 0 })).dab.scatter;
    expect(at(1.67) / at(0.54)).toBeGreaterThan(5);
    expect(at(0.54)).toBeLessThan(0.15);
    expect(at(0.54)).toBeGreaterThan(0.03);
    expect(at(0.15)).toBeLessThan(0.03);
    expect(one(brush({ shapeCount: 0, plotJitter: 1, plotSpacing: 0 })).dab.scatter).toBe(b.dab.scatter);
    expect(b.dab.follow).toBe(true);
    expect(b.dab.angleJitter).toBe(0.3);
    expect(b.changed.join(' ')).toMatch(/jitter came as scatter/);
    expect(one(brush({ shapeCount: 0, shapeRandomise: true })).dab.angleJitter).toBe(1);
  });

  // The finding that fixed Graphite ink and the inking pens together. In a file from Procreate 5 on, scatter (Shape) is
  // how far the tip is turned at random and jitter (Stroke path) is how far a dab is thrown off the line. Dry Ink v2
  // has scatter 1 and jitter 0 and draws a clean line; Graphite ink has jitter 0.54 and draws a cloud.
  it('in a newer file scatter never throws a dab, however far apart the dabs are', () => {
    const d = one(brush({ shapeCount: 0, shapeScatter: 1, plotSpacing: 1 })).dab;
    expect(d.scatter).toBe(0);
    expect(d.angleJitter).toBe(1);
    expect(one(brush({ shapeCount: 0, shapeScatter: 0, plotSpacing: 1 })).dab.angleJitter).toBe(0);
  });

  // Files from before Procreate 5 have no `shapeCount`, and one scatter that threw the tip as well as turning it:
  // Sequins (2015) has scatter 0.877, no jitter, and its sequins sit above and below the line. There the throw goes
  // with the spacing.
  it('in an older file scatter throws the dabs too, and goes with the spacing', () => {
    const stamped = one(brush({ shapeScatter: 1, plotSpacing: 1 }));
    const solid = one(brush({ shapeScatter: 1, plotSpacing: 0 }));
    expect(stamped.dab.scatter).toBeGreaterThan(0.8);
    expect(solid.dab.scatter).toBe(0);
    expect(stamped.dab.angleJitter).toBe(1);
  });

  it('count is that many times more dabs: the steps come that much closer', () => {
    const one1 = one(brush({ shapeCount: 0, plotSpacing: 0.8 })).dab;
    const many = one(brush({ shapeCount: 1, plotSpacing: 0.8 })).dab;
    expect(many.spacing).toBeCloseTo(one1.spacing / 16, 2);
    expect(one(brush({ shapeCount: 7 / 16, plotSpacing: 0.8 })).dab.spacing).toBeCloseTo(one1.spacing / 7, 2);
  });

  it('a scatter or spacing past what Frameling goes is held, and says so', () => {
    const b = one(brush({ shapeScatter: 5, plotSpacing: 9 }));
    expect(b.dab.scatter).toBe(2);
    expect(b.dab.spacing).toBe(4);
    expect(b.changed.join(' ')).toMatch(/most, 200%/);
    expect(b.changed.join(' ')).toMatch(/widest, 400%/);
  });

  it('a newer file with a wide spacing says how it was read; a close one does not', () => {
    expect(one(brush({ plotSpacing: 0.5, plotSpacingVersion: 1 })).changed.join(' ')).toMatch(/newer Procreate/);
    expect(one(brush({ plotSpacing: 0.01, plotSpacingVersion: 1 })).changed.join(' ')).not.toMatch(/newer Procreate/);
  });

  it('pen controls become routes, with their curves, and a negative one is turned over', () => {
    const b = one(brush({ dynamicsPressureSize: 0.6, ...flat('dynamicsPressureSizeCurve', [[0, 0], [0.3, 0.7], [1, 1]]), dynamicsTiltOpacity: -0.5, dynamicsSpeedHue: 0.3, dynamicsRollSize: 0.01 }));
    const r = b.dab.dynamics;
    expect(r.find((x) => x.from === 'pressure' && x.to === 'size')).toMatchObject({ amount: 0.6, invert: false });
    expect(r.find((x) => x.from === 'pressure' && x.to === 'size')?.curve).toBeTruthy();
    // Opacity comes as opacity: a light touch stays faint however closely the dabs sit.
    expect(r.find((x) => x.from === 'tilt' && x.to === 'opacity')).toMatchObject({ amount: 0.5, invert: true });
    // Speed runs the other way from pressure in Procreate: a positive number fades the line as the hand goes faster.
    expect(r.find((x) => x.from === 'speed' && x.to === 'hue')).toMatchObject({ invert: true });
    expect(one(brush({ dynamicsSpeedSize: -0.4 })).dab.dynamics[0]).toMatchObject({ from: 'speed', to: 'size', invert: false });
    expect(r.find((x) => x.from === 'twist')).toBeUndefined();
    expect(b.changed.join(' ')).toMatch(/pressure on size, tilt on opacity, speed on hue/);
  });

  it('a tip stamped sixteen times a step ignores the pressure on opacity: Lineart stays solid to its ends', () => {
    const lineart = one(brush({ shapeCount: 0.9984, dynamicsPressureOpacity: 0.95, dynamicsPressureOpacityTransfer: 0.76 })).dab;
    expect(lineart.dynamics!.some((r) => r.from === 'pressure' && r.to === 'opacity')).toBe(false);
    expect(lineart.dynamics!.some((r) => r.from === 'pressure' && r.to === 'flow')).toBe(true);
    // A few stamps a step still fade with the pen.
    const few = one(brush({ shapeCount: 0.27, dynamicsPressureOpacity: 0.95 })).dab;
    expect(few.dynamics!.some((r) => r.from === 'pressure' && r.to === 'opacity')).toBe(true);
  });

  it('jitters: size is size jitter, the others are random routes', () => {
    const d = one(brush({ dynamicsJitterSize: 0.4, dynamicsJitterOpacity: 0.5, dynamicsJitterHue: 0.2 })).dab;
    expect(d.sizeJitter).toBe(0.4);
    expect(d.dynamics).toEqual(
      expect.arrayContaining([
        { from: 'random', to: 'flow', amount: 0.5, invert: false },
        { from: 'random', to: 'hue', amount: 0.2, invert: false },
      ]),
    );
  });

  it('more pen controls than a brush may hold are cut, with a note', () => {
    const all: Record<string, number> = {};
    for (const s of ['Pressure', 'Tilt', 'Speed', 'Roll']) for (const t of ['Size', 'Opacity', 'Hue', 'Saturation', 'Brightness']) all[`dynamics${s}${t}`] = 0.5;
    const b = one(brush(all));
    expect(b.dab.dynamics.length).toBeLessThanOrEqual(16);
    expect(b.dropped.join(' ')).toMatch(/at most 16 pen controls/);
  });

  it('a brush that builds up dab by dab under a plain stand in paper takes its opacity controls as flow (tips 4)', () => {
    const route = (extra: Record<string, unknown>) =>
      one(brush({ bundledGrainPath: 'Brush-Pocket-Recycled-Paper.jpg', dynamicsPressureOpacity: 1, ...extra }, {}, false)).dab.dynamics.find((r) => r.from === 'pressure' && (r.to === 'flow' || r.to === 'opacity'))?.to;
    // Triangle and Circle Paint Brush: their ends come apart along the bristles in Procreate's pictures, not one even grey.
    expect(route({})).toBe('flow');
    // A glazed brush keeps its ceiling (Dry Brush Pen is a flat grey in Procreate's picture).
    expect(route({ renderingModulatedTransfer: true })).toBe('opacity');
    expect(route({ dynamicsGlazedFlow: 0.35 })).toBe('opacity');
  });

  it("Dry Acrylic Wash rides along with each dab, so Messy Flat Oil's middle is solid paint, not mottled", () => {
    const g = one(brush({ bundledGrainPath: 'Dry-Acrylic-Wash', textureMovement: 1 }, {}, false)).dab.grain;
    expect(g?.moving).toBe(true);
  });

  it("a classic taper that only fades is read at least 220 and 260 pixels long, and lets the pressure down only as far as the pressure moves the size (tips 5)", () => {
    const fade = { taperVersion: 0, pencilTaperStartLength: 0.19, pencilTaperEndLength: 0.09, pencilTaperSize: 0, pencilTaperOpacity: 1, taperPressure: 1 };
    // Dirty Old Sponge and Messy Flat Oil: lengths of 100 and 50 pixels, pressure on size 9%.
    const sponge = one(brush({ ...fade, dynamicsPressureSize: 0.088 })).dab;
    expect(sponge.taper!.start * sponge.size).toBeCloseTo(220, 0);
    expect(sponge.taper!.end * sponge.size).toBeCloseTo(260, 0);
    expect(sponge.taper!.pressure).toBeCloseTo(0.088, 3);
    // A long fade (Background's 530) is left as it was, and a pen whose size follows the pressure keeps the taper's pressure.
    const long = one(brush({ ...fade, pencilTaperEndLength: 1, dynamicsPressureSize: 1 })).dab;
    expect(long.taper!.end * long.size).toBeCloseTo(530, 0);
    expect(long.taper!.pressure).toBeCloseTo(1, 2);
    // A newer taper (version 1, stacked) is not stretched.
    const newer = one(brush({ ...fade, taperVersion: 1, pencilTaperStartLength: 0.19, pencilTaperEndLength: 0.09 })).dab;
    expect(newer.taper!.end * newer.size).toBeCloseTo(0.09 * 530, 0);
  });

  it("Artery Clay, the paper under Dirty Old Sponge, is laid through each dab, so its streaks run along the stroke (tips 5)", () => {
    const g = one(brush({ bundledGrainPath: 'Brush-Artery-Clay.jpg', textureMovement: 0.5, textureScale: 0.72, textureZoom: 1 }, {}, false)).dab.grain;
    expect(g?.picture).toBeTruthy();
    expect(g?.place).toMatchObject({ drift: 0.5, zoom: 1 });
    expect(g?.thin).not.toBe(true);
  });

  it('taper comes across: the pen one, in brush widths, thinning only', () => {
    // A taper of 1 is 530 pixels of Procreate's own picture, whatever the brush's size. This made up brush has no
    // picture, so it comes in at 0.3 x 100 x 0.7 of its tip = 21 pixels.
    const b = one(brush({ taperVersion: 1, pencilTaperStartLength: 0.2, pencilTaperEndLength: 0.4, pencilTaperSize: 1, pencilTaperOpacity: 1, taperStartLength: 0.9 }));
    const size = b.dab.size;
    expect(b.dab.taper!.start).toBeCloseTo((0.2 * 530) / size, 1);
    expect(b.dab.taper!.end).toBeCloseTo((0.4 * 530) / size, 1);
    // A taper that thins all the way to a point has no fade: Procreate's own pictures of the 6B Pencil and Dry Ink 1
    // are as dark at the tip as in the middle.
    expect(b.dab.taper).toMatchObject({ size: 1, opacity: 0 });
    expect(b.changed.join(' ')).toMatch(/taper came across/);
    expect(b.dropped.join(' ')).toMatch(/taper's fade/);
    // An older file with a start of nothing has no start taper: the line begins blunt, as Procreate's pictures of the 6B Pencil do.
    const old = one(brush({ pencilTaperStartLength: 0.01, pencilTaperEndLength: 0.4, pencilTaperSize: 1 })).dab.taper!;
    expect(old.start).toBe(0);
    expect(old.end).toBeGreaterThan(0);
    // An older file whose pen has no start taper still shows the finger's in Procreate's picture (Inking Pen starts faint and thin); a newer file keeps the pen's none.
    const finger = one(brush({ pencilTaperStartLength: 0, pencilTaperEndLength: 0.4, pencilTaperSize: 1, taperStartLength: 0.1 })).dab.taper!;
    expect(finger.start).toBeGreaterThan(0);
    const newer = one(brush({ taperVersion: 1, pencilTaperStartLength: 0, pencilTaperEndLength: 0.4, pencilTaperSize: 1, taperStartLength: 0.1 })).dab.taper!;
    expect(newer.start).toBe(0);
    // A taper that only fades (size 0) fades the line: Procreate's pictures of Messy Flat Oil, Flat Oil and Dirty Old Sponge come
    // apart toward their ends with no thinning at all.
    const fadeOnly = one(brush({ taperVersion: 1, pencilTaperEndLength: 0.4, pencilTaperSize: 0, pencilTaperOpacity: 1 }));
    expect(fadeOnly.dab.taper).toMatchObject({ size: 0, opacity: 1, fade: 2.5 });
    expect(fadeOnly.dropped.join(' ')).not.toMatch(/taper's fade/);
    // One that thins and leaves a tip fades that tip (Inking Pen, Dry Ink v2: size 0.829, a grey end), by Procreate's power of 2.5.
    const pen = one(brush({ taperVersion: 1, pencilTaperStartLength: 0.2, pencilTaperEndLength: 0.4, pencilTaperSize: 0.8, pencilTaperOpacity: 1 })).dab.taper!;
    expect(pen.opacity).toBeCloseTo(1, 2);
    expect(pen.fade).toBe(2.5);
    const half = one(brush({ taperVersion: 1, pencilTaperStartLength: 0.2, pencilTaperEndLength: 0.4, pencilTaperSize: 0.8, pencilTaperOpacity: 0.5 })).dab.taper!;
    expect(half.opacity).toBeCloseTo(0.177, 2);
    // The fade can only go as far as the opacity range allows (Coloring brush keeps 79% at the least).
    const ranged = one(brush({ taperVersion: 1, pencilTaperStartLength: 0.2, pencilTaperEndLength: 0.4, pencilTaperSize: 0.8, pencilTaperOpacity: 1, minOpacity: 0.79 })).dab.taper!;
    expect(ranged.opacity).toBeCloseTo(0.21, 2);
    expect(pen.startOpacity).toBeUndefined();
    // A start the file does not give is no start taper (it is not borrowed from the end), and only the end fades.
    const dv2 = one(brush({ pencilTaperStartLength: 0, pencilTaperEndLength: 0.4, pencilTaperSize: 0.8, pencilTaperOpacity: 1 })).dab.taper!;
    expect(dv2.start).toBe(0);
    expect(dv2.end).toBeGreaterThan(0);
    expect(dv2.opacity).toBeCloseTo(1, 2);
    expect(dv2.startOpacity).toBeUndefined();
    // A tip shape is the power the taper climbs by (Procreate's `taperShapePower`): sharp (positive) under 1, blunt (negative) over 1.
    const taperOf = (extra: Record<string, number>) => one(brush({ taperVersion: 1, pencilTaperStartLength: 0.2, pencilTaperEndLength: 0.4, pencilTaperSize: 1, ...extra })).dab.taper!;
    expect(taperOf({}).shape).toBeUndefined();
    expect(taperOf({ pencilTaperShape: 0.533 }).shape).toBeCloseTo(0.475, 2);
    expect(taperOf({ pencilTaperShape: 1 }).shape).toBe(0.05); // the engine keeps a power no lower than 0.05
    expect(taperOf({ pencilTaperShape: -1 }).shape).toBeCloseTo(3, 2);
    // Its pressure comes along only where the line's width follows the pressure (pressure on size).
    expect(taperOf({ taperPressure: 0.6 }).pressure).toBeUndefined();
    const onSize = one(brush({ taperVersion: 0, pencilTaperStartLength: 0.2, pencilTaperEndLength: 0.4, pencilTaperSize: 1, taperPressure: 0.6, dynamicsPressureSize: 1 })).dab.taper!;
    expect(onSize.pressure).toBeCloseTo(0.6, 2);
    // A newer (version 1) file leaves it out: its full 1 pinched the ends of Smudge brush and Dry Ink 1.
    expect(one(brush({ taperVersion: 1, pencilTaperStartLength: 0.2, pencilTaperEndLength: 0.4, pencilTaperSize: 1, taperPressure: 1, dynamicsPressureSize: 1 })).dab.taper!.pressure).toBeUndefined();
    // No taper, or one that thins nothing, is no taper.
    expect(one(brush({})).dab.taper).toBeUndefined();
    expect(one(brush({ taperVersion: 1, pencilTaperEndLength: 0.4, pencilTaperSize: 0 })).dab.taper).toBeUndefined();
  });

  it('a newer file with both tapers stacks them, as its picture shows; an older one, or one with one taper, does not', () => {
    const both = { pencilTaperStartLength: 0.2, pencilTaperEndLength: 0.4, pencilTaperSize: 1, pencilTaperOpacity: 1 };
    expect(one(brush({ taperVersion: 1, ...both })).dab.taper!.stack).toBe(true);
    expect(one(brush({ taperVersion: 0, ...both })).dab.taper!.stack).toBeUndefined();
    expect(one(brush({ taperVersion: 1, pencilTaperEndLength: 0.4, pencilTaperSize: 1, pencilTaperOpacity: 1 })).dab.taper!.stack).toBeUndefined();
  });

  it('what has no equivalent is named, only when the brush really uses it', () => {
    const plain = one(brush({}));
    expect(plain.dropped).toEqual([]);
    const b = one(brush({ plotSmoothing: 0.4, metallicAmount: 0.7, burntEdgesAmount: 0.2, wetEdgesAmount: 0.3, dynamicsGlaze: true, dynamicsBlur: 0.5, shapeAzimuth: true }));
    const said = b.dropped.join(' | ');
    for (const w of [/smoothing/, /metallic/, /burnt edges/, /wet edges/, /glazing/, /bleed and blur/, /direction or roll/]) expect(said).toMatch(w);
  });

  it('the other wet mix settings are named as unused, but only for a brush that has Dilution', () => {
    const wet = one(brush({ dynamicsMix: 0.4, dynamicsLoad: 0.5, dynamicsPressureMix: 0.3, dynamicsWetAccumulation: 0.75, dynamicsMixSoftening: -0.24, dynamicsWetnessJitter: 0.2 }));
    expect(wet.dab.wet).toBe(0.4);
    expect(wet.dropped.join(' ')).toMatch(/other wet mix settings \(Charge 50%, Attack 30%, Pull 75%, Grade -24%, Wetness Jitter 20%\) are not used/);
    // An older file keeps the Pull under the smudge's name.
    expect(one(brush({ dynamicsMix: 0.4, dynamicsSmudgeAccumulation: 0.5 })).dropped.join(' ')).toMatch(/\(Pull 50%\)/);
    // Without Dilution the others do nothing, so a brush that only sets them (most of Procreate's own) is not told about them.
    const dry = one(brush({ dynamicsLoad: 0.5, dynamicsWetAccumulation: 0.75 }));
    expect(dry.dab.wet).toBe(0);
    expect(dry.dropped.join(' ')).not.toMatch(/wet mix/);
    // Only the ones the brush sets are named.
    expect(one(brush({ dynamicsMix: 0.4 })).dropped.join(' ')).not.toMatch(/Charge|Attack|Grade|Jitter/);
  });

  it('the wet mix is kept, and a dual brush is a laid second tip', () => {
    const files = { 'Sub01/Brush.archive': archive({ name: 'Second' }), 'Sub01/Shape.png': discPng(32, 255, 0) };
    const b = one(brush({ blendMode: 11, dynamicsMix: 0.6 }, files));
    expect(b.dropped.join(' ')).not.toMatch(/dual brush/);
    expect(b.changed.join(' ')).toMatch(/dual brush/);
    expect(b.dab.dual?.laid).toBeDefined();
    expect(b.dab.wet).toBe(0.6);
    // Procreate's inner brush is not a brush of its own in a set.
    const r = readBrushFile(brush({}, files), 'x.brush');
    expect(r.ok && r.brushes).toHaveLength(1);
  });

  describe('blend modes', () => {
    it('the numbers Frameling has a blend for come across as that blend', () => {
      const want: Record<number, string> = { 1: 'multiply', 2: 'screen', 3: 'linear-dodge', 4: 'lighten', 5: 'exclusion', 6: 'difference', 7: 'subtract', 9: 'color-dodge', 10: 'color-burn', 11: 'overlay', 12: 'hard-light', 13: 'color', 14: 'luminosity', 15: 'hue', 16: 'saturation', 17: 'soft-light', 19: 'darken', 26: 'divide' };
      for (const [n, mode] of Object.entries(want)) {
        const b = one(brush({ blendMode: Number(n) }));
        expect(b.dab.blend, `number ${n}`).toBe(mode);
        expect(b.dropped.join(' ')).not.toMatch(/blend mode/);
        expect(b.changed.join(' ')).toMatch(/blend mode \(/);
      }
    });

    it('13 is Colour and 14 is Luminosity (one reader swaps them; two others and the decoder agree on this)', () => {
      expect(one(brush({ blendMode: 13 })).dab.blend).toBe('color');
      expect(one(brush({ blendMode: 14 })).dab.blend).toBe('luminosity');
    });

    it('the newer keys hold the modes the older one has no room for, and win over it', () => {
      expect(blendNumber(0, 20, 0)).toBe(20);
      expect(blendNumber(0, 0, 24)).toBe(24);
      expect(blendNumber(19, 34, 0)).toBe(34);
      expect(blendNumber(1, 1, 1)).toBe(1);
      expect(blendNumber(0, 0, 0)).toBe(0);
      expect(one(brush({ blendMode: 19, extendedBlend: 34 })).dab.blend).toBe('darken');
      expect(one(brush({ blendMode: 0, extendedBlend2: 1 })).dab.blend).toBe('multiply');
    });

    it('a mode Frameling has no blend for is named and left out; the normal one says nothing', () => {
      for (const [n, term] of [[8, 'Linear burn'], [18, 'Behind'], [20, 'Hard mix'], [21, 'Vivid light'], [22, 'Linear light'], [23, 'Pin light'], [24, 'Lighter colour'], [25, 'Darker colour']] as const) {
        const b = one(brush({ extendedBlend: n }));
        expect(b.dab.blend).toBe('normal');
        expect(b.dropped.join(' ')).toContain(`blend mode (${term})`);
      }
      expect(one(brush({ blendMode: 99 })).dropped.join(' ')).toMatch(/blend mode \(number 99\)/);
      const plain = one(brush({ blendMode: 0, extendedBlend: 0 }));
      expect(plain.dab.blend).toBe('normal');
      expect(plain.dropped.concat(plain.changed).join(' ')).not.toMatch(/blend mode/);
    });
  });

  describe('fixed tip angle', () => {
    it('is in radians, and turns the tip anticlockwise (Frameling turns clockwise)', () => {
      expect(one(brush({ shapeAngle: Math.PI / 2 })).dab.angle).toBe(270);
      expect(one(brush({ shapeAngle: -Math.PI / 2 })).dab.angle).toBe(90);
      expect(one(brush({ shapeAngle: Math.PI })).dab.angle).toBe(180);
      expect(one(brush({ shapeAngle: -2 * Math.PI })).dab.angle).toBe(0);
      expect(one(brush({ shapeAngle: -4.719 })).dab.angle).toBe(Math.round(((4.719 * 180) / Math.PI) % 360));
    });

    it('says so, and says the direction was not checked; no angle says nothing', () => {
      const b = one(brush({ shapeAngle: 0.788 }));
      expect(b.changed.join(' ')).toMatch(/fixed tip angle came across \(45 degrees/);
      expect(b.changed.join(' ')).toMatch(/has not been checked/);
      expect(b.dropped.join(' ')).not.toMatch(/angle/);
      expect(one(brush({ shapeAngle: 0.0004 })).dab.angle).toBe(0);
      expect(one(brush({})).changed.join(' ')).not.toMatch(/fixed tip angle/);
    });
  });

  describe('tip count', () => {
    it('is the file value over sixteen, at least one', () => {
      expect(stampCount(0)).toBe(1);
      expect(stampCount(1 / 16)).toBe(1);
      expect(stampCount(2 / 16)).toBe(2);
      expect(stampCount(3 / 16)).toBe(3);
      expect(stampCount(0.0784)).toBe(1);
      expect(stampCount(0.5)).toBe(8);
      expect(stampCount(0.9984)).toBe(16);
      expect(stampCount(1)).toBe(16);
      expect(stampCount(7)).toBe(16);
      expect(stampCount(-1)).toBe(1);
    });

    it('a count of 1 saved the way Procreate saves it (one sixteenth) does not halve the steps', () => {
      const none = one(brush({ shapeCount: 0, plotSpacing: 0.8 })).dab;
      const sixteenth = one(brush({ shapeCount: 1 / 16, plotSpacing: 0.8 })).dab;
      expect(sixteenth.spacing).toBe(none.spacing);
      expect(one(brush({ shapeCount: 3 / 16, plotSpacing: 0.8 })).changed.join(' ')).toMatch(/stamps its tip 3 times/);
    });
  });

  describe('newer spacing', () => {
    it('a file with spacing version 1 keeps the plain number, as an older one does, and says how it was looked at', () => {
      const old = one(brush({ plotSpacing: 0.5, plotSpacingVersion: 0 })).dab;
      const newer = one(brush({ plotSpacing: 0.5, plotSpacingVersion: 1 }));
      expect(newer.dab.spacing).toBe(old.spacing);
      expect(newer.changed.join(' ')).toMatch(/1\.4 to 1\.75 times/);
    });
  });

  describe('pressure on opacity and flow', () => {
    const routes = (settings: Record<string, Plain>) => one(brush(settings)).dab.dynamics;
    it('the first setting is opacity, as before', () => {
      expect(routes({ dynamicsPressureOpacity: 0.6 })).toEqual([expect.objectContaining({ from: 'pressure', to: 'opacity', amount: 0.6, invert: false })]);
    });

    it('the second setting is flow, and says so', () => {
      const b = one(brush({ dynamicsPressureOpacityTransfer: 1 }));
      expect(b.dab.dynamics).toEqual([expect.objectContaining({ from: 'pressure', to: 'flow', amount: 1, invert: false })]);
      expect(b.changed.join(' ')).toMatch(/pressure on flow/);
      expect(routes({ dynamicsPressureOpacityTransfer: 0 })).toEqual([]);
      expect(routes({ dynamicsPressureOpacityTransfer: -0.5 })).toEqual([expect.objectContaining({ to: 'flow', amount: 0.5, invert: true })]);
    });

    it('both together are two routes', () => {
      expect(routes({ dynamicsPressureOpacity: 0.5, dynamicsPressureOpacityTransfer: 1 })).toEqual([expect.objectContaining({ to: 'opacity' }), expect.objectContaining({ to: 'flow' })]);
    });
  });

  describe('a dual brush (Sub01)', () => {
    /** A plus sign: not a disc, so the second tip stays a picture. */
    const plusPng = (side: number): Uint8Array => {
      const px = new Uint8ClampedArray(side * side * 4);
      for (let y = 0; y < side; y++)
        for (let x = 0; x < side; x++) {
          const on = Math.abs(x - side / 2) < side * 0.08 || Math.abs(y - side / 2) < side * 0.08;
          px.set([on ? 255 : 0, on ? 255 : 0, on ? 255 : 0, 255], (y * side + x) * 4);
        }
      return encodePng({ width: side, height: side, pixels: px });
    };
    const sub = (settings: Record<string, Plain>, shape: Uint8Array | null = discPng(64, 255, 0)) => ({
      'Sub01/Brush.archive': archive({ name: 'Second', ...settings }),
      ...(shape ? { 'Sub01/Shape.png': shape } : {}),
    });
    const main = { paintSize: 0.4, maxSize: 1, plotSpacing: 0.1 };
    const plain = one(brush(main));

    it('is read: its tip, its size against the first, its spacing and scatter', () => {
      const b = one(brush(main, sub({ paintSize: 0.2, maxSize: 1, plotSpacing: 0.25, plotJitter: 0.5, shapeScatter: 0.3 })));
      const l = b.dab.dual?.laid;
      expect(l).toBeDefined();
      // Its tip is a picture (a disc's too); its picture drawn as big as the first's whatever the second brush's own paintSize says;
      // spacing counted in what shows of the tip (a disc fills 70% of its picture).
      expect(l?.tip).toBe('picture');
      expect(l?.each).toBeUndefined();
      expect(l?.size).toBeCloseTo(1, 1);
      expect(l?.spacing).toBeGreaterThan(0.3);
      expect(l?.spacing).toBeLessThan(0.45);
      expect(l?.scatter).toBeGreaterThan(0);
      expect(l?.angleJitter).toBeCloseTo(0.3, 2);
      const said = b.changed.join(' | ');
      expect(said).toMatch(/dual brush \(a second brush the first is painted through\) came across: the line is laid only where the second brush's own stroke goes/);
      expect(said).toMatch(/as big as the first's/);
      expect(b.dropped.join(' ')).not.toMatch(/dual/);
    });

    it('a textured second tip is kept as a picture, read light with the same gamma as the first', () => {
      const b = one(brush(main, sub({ paintSize: 0.2, maxSize: 1 }, plusPng(64))));
      const l = b.dab.dual?.laid;
      expect(l?.tip).toBe('picture');
      expect(l?.picture?.w).toBeGreaterThan(8);
      // The plus has paint in its arms and none in its corners (white paints).
      const st = l!.picture!;
      expect(st.cells[Math.floor(st.h / 2) * st.w + Math.floor(st.w / 2)]).not.toBe(0);
      expect(st.cells[0]).toBe(0);
    });

    it('an inverted second tip paints where it is dark', () => {
      const a = one(brush(main, sub({ paintSize: 0.2, maxSize: 1 }, plusPng(64)))).dab.dual?.laid?.picture;
      const b = one(brush(main, sub({ paintSize: 0.2, maxSize: 1, shapeInverted: true }, plusPng(64)))).dab.dual?.laid?.picture;
      expect(a && b).toBeTruthy();
      expect(a!.cells[0]).toBe(0);
      expect(b!.cells[0]).not.toBe(0);
    });

    it('count and spacing go together, as they do for the first brush', () => {
      const one1 = one(brush(main, sub({ paintSize: 0.2, plotSpacing: 0.8 }))).dab.dual!.laid!;
      const five = one(brush(main, sub({ paintSize: 0.2, plotSpacing: 0.8, shapeCount: 5 / 16 }))).dab.dual!.laid!;
      expect(five.spacing).toBeCloseTo(one1.spacing / 5, 1);
    });

    it('the second brush\'s own paintSize is only where its slider was left: it does not change the width', () => {
      const small = one(brush(main, sub({ paintSize: 0.01, maxSize: 1 }))).dab.dual?.laid;
      const big = one(brush(main, sub({ paintSize: 0.9, maxSize: 1 }))).dab.dual?.laid;
      expect(small?.size).toBeCloseTo(1, 1);
      expect(big?.size).toBeCloseTo(1, 1);
    });

    it('with no size of its own to go by, the two are taken as the same width', () => {
      const l = one(brush({ paintSize: 0.3 }, sub({}))).dab.dual?.laid;
      expect(l?.size).toBeCloseTo(1, 1);
    });

    it('a blend mode other than the plain one is kept on the laid tip and named', () => {
      const ten = one(brush({ ...main, dualBlendMode: 10 }, sub({ paintSize: 0.2 })));
      expect(ten.dab.dual?.laid?.blend).toBe(10);
      expect(ten.changed.join(' ')).toMatch(/combined in Colour burn mode/);
      for (const plain of [0, 1, 3]) {
        const b = one(brush({ ...main, dualBlendMode: plain }, sub({ paintSize: 0.2 })));
        expect(b.dab.dual?.laid).not.toHaveProperty('blend');
        expect(b.changed.join(' ')).not.toMatch(/combined in/);
      }
    });

    it('a second brush with one of Procreate\'s own splatter tips is drawn, and laid afresh through each dab', () => {
      const b = one(brush(main, sub({ paintSize: 0.2, maxSize: 1, bundledShapePath: 'Brush-Preset-Gouache-Splatter.jpg' }, null)));
      const l = b.dab.dual?.laid;
      expect(l?.tip).toBe('picture');
      expect(l?.each).toBe(true);
      expect(l?.scatter).toBe(1);
      expect(b.changed.join(' ')).toMatch(/dual brush's tip is one of Procreate's own built in shapes \("Brush-Preset-Gouache-Splatter.jpg"\)/);
    });

    it('a second brush with a built in tip that is not drawn is left out, with a note', () => {
      const b = one(brush(main, sub({ paintSize: 0.2, maxSize: 1, bundledShapePath: 'Brush-Preset-Nothing-Like-It.jpg' }, null)));
      expect(b.dab.dual).toBeNull();
      expect(b.changed.join(' ')).toMatch(/dual brush \(a second brush the first is painted through\) was left out: its tip is a plain shape the file does not carry/);
    });

    it('a second brush that has its own picture of a stroke is measured off that, as a share of the first\'s width', () => {
      // A 1060 wide picture of a stroke 20 pixels across, the first brush at 40: 2.7 times 20 over 40.
      const thumb = strokePng(1060, 324, 20);
      const b = one(brush({ ...main, paintSize: 0.4 }, { ...sub({ paintSize: 0.2, maxSize: 1 }, plusPng(64)), 'Sub01/QuickLook/Thumbnail.png': thumb }));
      const l = b.dab.dual?.laid;
      expect(l).toBeDefined();
      expect(b.changed.join(' ')).toMatch(/measured off the second brush's own picture of a stroke in the file/);
      expect(l!.size).toBeGreaterThan(0.05);
    });

    it('under a speckled second brush the opacity controls are left out, and a faint paper is a ripple', () => {
      const thumb = strokePng(1060, 324, 20);
      const faint = new Uint8ClampedArray(64 * 64 * 4);
      for (let i = 0; i < 64 * 64; i++) faint.set([128 + (i % 7), 128 + (i % 5), 128, 255], i * 4);
      const files = { ...sub({ paintSize: 0.2, maxSize: 1 }, plusPng(64)), 'Sub01/QuickLook/Thumbnail.png': thumb, 'Grain.png': encodePng({ width: 64, height: 64, pixels: faint }) };
      const b = one(brush({ ...main, dynamicsPressureOpacity: 0.8, grainDepth: 1 }, files));
      expect(b.dropped.join(' ')).toMatch(/pressure control of opacity: under a speckled second brush/);
      expect(b.dab.dynamics.some((r) => r.to === 'opacity')).toBe(false);
      expect(b.dab.grain).toBeNull();
      expect(b.changed.join(' ')).toMatch(/paper picture is a faint ripple under a speckled second brush/);
    });

    it('a second brush that is not readable costs only the dual brush', () => {
      for (const files of [
        { 'Sub01/Brush.archive': text('not a property list at all'), 'Sub01/Shape.png': discPng(32, 255, 0) },
        { 'Sub01/Brush.archive': bplist({ hello: 'world' }) },
        sub({ paintSize: 0.2 }, text('not a png')),
        sub({ paintSize: 0.2 }, (() => {
          const head = discPng(8, 255, 0).slice();
          new DataView(head.buffer).setUint32(16, 100000, false);
          new DataView(head.buffer).setUint32(20, 100000, false);
          return head;
        })()),
      ]) {
        const b = one(brush(main, files));
        expect(b.dab.dual).toBeNull();
        expect(b.dropped.join(' ')).toMatch(/dual brush/);
        // The first brush is exactly what it was without a second one.
        expect(b.dab).toEqual(plain.dab);
      }
    });

    it('a second brush that is not there at all (a Sub01 folder holding only a picture) costs only the dual brush', () => {
      const b = one(brush(main, { 'Sub01/Brush.archive': archive({ name: 'Second' }).slice(0, 0) }));
      expect(b.dab.dual).toBeNull();
      expect(b.dab).toEqual(plain.dab);
    });

    it('a brush with no Sub01 is unchanged, and keeps no dual', () => {
      expect(plain.dab.dual).toBeNull();
      expect(plain.changed.join(' ')).not.toMatch(/dual/);
      expect(plain.dropped.join(' ')).not.toMatch(/dual/);
    });

    it('the first brush is the same with a second one as without it (only the dual is added)', () => {
      const b = one(brush(main, sub({ paintSize: 0.2 })));
      expect({ ...b.dab, dual: null }).toEqual({ ...plain.dab, dual: null });
    });

    it('the second tip counts against the file\'s pixel budget; running out costs only the dual brush', () => {
      const first = readBrushFile(brush(main, sub({ paintSize: 0.2 })), 'x.brush');
      expect(first.ok).toBe(true);
      const budget = new Budget();
      budget.left = 64 * 64 + 100;
      const b = brushFromArchive(
        archive({ name: 'Built', ...main }),
        { shape: discPng(64, 255, 0), grain: null, thumb: null, sub: true, subArchive: archive({ name: 'Second', paintSize: 0.2 }), subShape: discPng(64, 255, 0) },
        'x',
        budget,
      );
      expect(b.dab.dual).toBeNull();
      expect(b.dropped.join(' ')).toMatch(/dual brush \(a second brush the first is painted through\): That file has more tip pictures/);
      expect(b.dab.tip).toBe('picture');
    });

    it('a zip bomb as the second tip still ends the file, as it does for the first', () => {
      const z = zipSync({ 'Brush.archive': archive({ name: 'B' }), 'Sub01/Brush.archive': archive({ name: 'S' }), 'Sub01/Shape.png': new Uint8Array(60 * 1024 * 1024) }, { level: 9 });
      const r = readBrushFile(z, 'x.brush');
      expect(r.ok).toBe(false);
      expect(!r.ok && r.error).toMatch(/far more than/);
    });

    it('its second brush is laid in a real stroke: paint stays near the line', () => {
      const imported = one(brush({ paintSize: 0.3, maxSize: 1, plotSpacing: 0.1 }, sub({ paintSize: 0.1, maxSize: 1, plotSpacing: 0.05 })));
      expect(imported.dab.dual?.laid).toBeDefined();
      // A second brush a third as wide as the first (the import draws it as wide as the first), so paint stays near the line.
      const b: typeof imported = { ...imported, dab: { ...imported.dab, dual: { ...imported.dab.dual!, laid: { ...imported.dab.dual!.laid!, size: 0.3 } } } };
      const W = 200;
      const H = 140;
      const run = (dab: typeof imported.dab): number => {
        const px = new Uint8ClampedArray(W * H * 4).fill(255);
        const s = new DabStroke(bufferSurface(px, W, H), { brush: { ...dab, size: 40, dynamics: [], taper: null }, color: [0, 0, 0, 255], edge: 'smooth', seed: 3 });
        for (let i = 0; i <= 10; i++) s.moveTo({ x: 30 + i * 14, y: 70 }, 40, 1);
        s.finish();
        let far = 0;
        for (let y = 0; y < H; y++) for (let x = 0; x < W; x++) if (Math.abs(y - 70) > 14 && px[(y * W + x) * 4] < 200) far++;
        return far;
      };
      expect(run({ ...b.dab, dual: null })).toBeGreaterThan(0);
      expect(run(b.dab)).toBe(0);
    });
  });

  it('a grain picture becomes the paper, with a note; a named built in grain is left out; the blank one is no grain', () => {
    const noise = new Uint8ClampedArray(64 * 64 * 4);
    for (let i = 0; i < 64 * 64; i++) noise.set([(i * 97) % 256, (i * 97) % 256, (i * 97) % 256, 255], i * 4);
    const grainPng = encodePng({ width: 64, height: 64, pixels: noise });
    const withPicture = one(brush({ grainDepth: 0.5, textureScale: 2, textureMovement: 1, textureInverted: true }, { 'Grain.png': grainPng })).dab;
    // The depth is the file's own, and the paper thins the paint the way Procreate's does. Movement runs from stamped
    // (0) to rolling (1), and rolling is a paper that stays put.
    // Its size is Procreate's textureScale of a 1500 pixel preview canvas, shrunk to the picture's 1060 (none here): 2 x 1060 / 1500.
    expect(withPicture.grain).toMatchObject({ scale: 1.413, smooth: true, moving: false, thin: true, depth: 0.5 });
    // The flip is baked into the picture before brightness and contrast (Procreate flips first), so no flag is left.
    expect(withPicture.grain?.invert).toBeUndefined();
    // A moving grain (Procreate's default) is laid by its own rules, in Procreate's own numbers.
    expect(withPicture.grain?.place).toMatchObject({ scale: 2, zoom: 0, drift: 1, crisp: true, jitter: false });
    // The picture's width does not matter: sizes are on the 1060 wide canvas whatever the file's picture is (the Triumvirate and Pixel Perfect sets are 327 wide), and a 512 pixel
    // grain is now kept whole (up to 1024 across), so its pixels are the kept ones. The note says what Zoom may mean when it is not 0.
    const small = new Uint8ClampedArray(327 * 100 * 4);
    small.fill(255);
    const wideGrain = new Uint8ClampedArray(512 * 512 * 4);
    for (let i = 0; i < 512 * 512; i++) wideGrain.set([(i * 97) % 256, (i * 97) % 256, (i * 97) % 256, 255], i * 4);
    const lace = one(brush({ textureScale: 1, textureZoom: 1 }, { 'Grain.png': encodePng({ width: 512, height: 512, pixels: wideGrain }), 'QuickLook/Thumbnail.png': encodePng({ width: 327, height: 100, pixels: small }) }));
    expect(lace.dab.grain?.scale).toBeCloseTo(1060 / 1500, 3);
    expect(lace.changed.join(' ')).toMatch(/Zoom for the paper is 100%.*keeps its size/);
    expect(one(brush({ textureScale: 2, textureZoom: 0 }, { 'Grain.png': grainPng })).changed.join(' ')).not.toMatch(/Zoom/);
    // A grain picture stays put whatever its movement says: Barely There is nearly stamped (0.16) and its picture is
    // a sparse wisp, which only a paper that stays put and holds the stroke back gives.
    expect(one(brush({ textureMovement: 0.1 }, { 'Grain.png': grainPng })).dab.grain).toMatchObject({ moving: false });
    // A grain this shallow (Graphite ink's is 0.16) is left out, with a note: Procreate's own picture shows none of it
    // and Frameling's paper at that depth held the whole stroke back, so a black line came grey.
    const shallow = one(brush({ grainDepth: 0.16 }, { 'Grain.png': grainPng }));
    expect(shallow.dab.grain).toBe(null);
    expect(shallow.changed.join(' ')).toMatch(/only 16% deep/);
    expect(one(brush({ grainDepth: 0.3 }, { 'Grain.png': grainPng })).dab.grain).toMatchObject({ depth: 0.3 });
    // A blend other than Multiply, Height and Linear height is kept as Procreate's number (Subtract and Linear burn make crisp dots).
    const rise = (n: number) => one(brush({ grainBlendMode: n }, { 'Grain.png': grainPng })).dab.grain?.rise;
    expect(rise(7)).toBe(7);
    expect(rise(8)).toBe(8);
    expect(rise(27)).toBe('height');
    expect(rise(28)).toBe('linear');
    expect(rise(1)).toBeUndefined();
    // It keeps up to the whole tile, 256 across, so its fine tooth survives.
    const fine = new Uint8ClampedArray(512 * 512 * 4);
    for (let i = 0; i < 512 * 512; i++) fine.set([(i * 97) % 256, (i * 97) % 256, (i * 97) % 256, 255], i * 4);
    // A grain of 512 across is kept whole now (the most is 1024).
    expect(one(brush({}, { 'Grain.png': encodePng({ width: 512, height: 512, pixels: fine }) })).dab.grain?.picture?.side).toBe(512);
    expect(withPicture.grain?.picture?.side).toBeGreaterThanOrEqual(8);
    // Texturized grain (application 1) is a paper under the page: no placing. Height blends (27, 28) come as a rise.
    expect(one(brush({ textureApplication: 1 }, { 'Grain.png': grainPng })).dab.grain?.place).toBeUndefined();
    expect(one(brush({ grainBlendMode: 27 }, { 'Grain.png': grainPng })).dab.grain?.rise).toBe('height');
    expect(one(brush({ grainBlendMode: 28 }, { 'Grain.png': grainPng })).dab.grain?.rise).toBe('linear');
    expect(one(brush({}, { 'Grain.png': grainPng })).dab.grain?.rise).toBeUndefined();
    // The grain's brightness is baked into the picture: lifted all the way, there is nothing left to catch on.
    expect(one(brush({ textureBrightness: 1 }, { 'Grain.png': grainPng })).dab.grain).toBe(null);
    // Procreate's own papers are not in the file, only named. A name that says what tooth it has gets the nearest
    // paper Frameling draws itself, so a pencil arrives gritty rather than smooth, and the brush says which stood in.
    const named = one(brush({ bundledGrainPath: 'Brush-Artery-Charcoal-Corse.jpg', grainDepth: 1, dynamicsPressureOpacity: 0.5 }));
    // Charcoal paper is drawn here (standInGrit.ts). It keeps Frameling's own way with paper (specks on the peaks
    // first) and holds the whole stroke back only a little, so a firm stroke fills in nearly solid with pin holes.
    // Under it, opacity controls come as flow.
    expect(named.dab.grain).toMatchObject({ moving: false, depth: 0.7, hold: 0.15, scale: 0.25, smooth: true, fine: true });
    expect(named.dab.grain!.picture!.side).toBe(256);
    expect(named.dab.grain!.paper).toBeUndefined();
    expect(named.dab.grain!.thin).toBeUndefined();
    expect(named.dab.dynamics).toEqual([{ from: 'pressure', to: 'flow', amount: 0.5, invert: false, power: 2 }]);
    // A pencil's stand in tip fades at the edge, which is where the paper shows through.
    expect(one(brush({ bundledGrainPath: 'Brush-Artery-Charcoal-Corse.jpg' }, {}, false)).dab.hardness).toBe(0.65);
    expect(named.changed.join(' ')).toMatch(/Charcoal-Corse\.jpg.*charcoal paper/);
    // A weave thins the paint, at 0.7 of the depth, and is drawn here as a canvas, not a ruled grid.
    const canvas = one(brush({ bundledGrainPath: 'Brush-Preset-Canvas.jpg', grainDepth: 1, textureScale: 3 })).dab.grain;
    expect(canvas).toMatchObject({ thin: true, depth: 0.7, scale: 1.25, smooth: true });
    expect(canvas!.picture!.side).toBe(256);
    // Laid paper (ruled by name) keeps Frameling's own laid paper.
    expect(one(brush({ bundledGrainPath: 'Brush-Preset-Laid.jpg', grainDepth: 1 })).dab.grain).toMatchObject({ paper: 'laid', thin: true, depth: 0.7 });
    // A soft paper (pastel, watercolour) is drawn from a recipe, fibres and a tooth, because no tidy paper looks like one.
    const soft = one(brush({ bundledGrainPath: 'Brush-Preset-Pastel-Paper.jpg', grainDepth: 1 }, {}, false));
    expect(soft.dab.grain).toMatchObject({ thin: true, depth: 1, scale: 1 });
    expect(soft.dab.grain!.picture!.side).toBe(256);
    expect(soft.dab.grain!.paper).toBeUndefined();
    expect(soft.dab.hardness).toBe(0.3);
    expect(soft.changed.join(' ')).toMatch(/fine toothed paper/);
    // A name that says nothing about tooth gets no stand in, and says so.
    const vague = one(brush({ bundledGrainPath: 'Brush-Artery-Ribbons.png', grainDepth: 0.7 }));
    expect(vague.dab.grain).toBe(null);
    expect(vague.dropped.join(' ')).toMatch(/Brush-Artery-Ribbons\.png.*no paper/);
    // Splatters is grit. Shenbot's Inking Pen names it and draws a smooth line, which looked like a reason to leave it
    // out, but the pen is smooth because its grain is stamped (movement 0.04): every dab finds new paper and they fill
    // each other in. Dry Ink 1 names the same paper with the grain rolling, and its stroke is rough all through.
    expect(one(brush({ bundledGrainPath: 'Brush-Artery-Splatters.png', textureMovement: 0.04 })).dab.grain).toMatchObject({ moving: true });
    expect(one(brush({ bundledGrainPath: 'Brush-Artery-Splatters.png', textureMovement: 1 })).dab.grain).toMatchObject({ moving: false });
    expect(one(brush({ bundledGrainPath: 'Brush-Artery-Splatters.png', textureMovement: 1 })).dab.grain!.picture!.side).toBe(256);
    // A brush that filters its paper smooths the pin pricks away (Inking Pen 1 is solid in Procreate's picture), so it
    // keeps the plain grit and not the pricked picture.
    expect(one(brush({ bundledGrainPath: 'Brush-Artery-Splatters.png', textureMovement: 1, textureFilter: true })).dab.grain!.picture).toBeUndefined();
    expect(one(brush({ bundledGrainPath: 'Brush-Preset-Blank.png', grainDepth: 1 })).dab.grain).toBe(null);
    // A grain picture with nothing in it (flat grey) catches nothing, so there is no grain.
    const flatPng = encodePng({ width: 32, height: 32, pixels: new Uint8ClampedArray(32 * 32 * 4).fill(128) });
    expect(one(brush({}, { 'Grain.png': flatPng })).dab.grain).toBe(null);
  });

  it('a missing setting takes its default, and nothing the file says goes outside what a brush can be', () => {
    const d = one(brush({ paintSize: 9e9, paintOpacity: -4, shapeRoundness: 0, plotSpacing: -1, shapeScatter: NaN as unknown as number })).dab;
    expect(d.size).toBeLessThanOrEqual(300);
    expect(d.opacity).toBeGreaterThanOrEqual(0.05);
    expect(d.roundness).toBeGreaterThanOrEqual(0.05);
    expect(d.spacing).toBeGreaterThanOrEqual(0.01);
    expect(d.scatter).toBeGreaterThanOrEqual(0);
  });

  it('a brush with no name takes the file name', () => {
    const z = zipSync({ 'Brush.archive': archive({ paintSize: 0.2 }), 'Shape.png': discPng(32, 255, 0) });
    const r = readBrushFile(z, 'My_Cool_Brush.brush');
    expect(r.ok && r.brushes[0].name).toBe('My Cool Brush');
  });
});

// ---------------------------------------------------------------- sets

describe('a .brushset', () => {
  const ARCH = (name: string) => archive({ name, paintSize: 0.3, plotSpacing: 0.3 });
  const folder = (id: string, name: string, extra: Record<string, Uint8Array> = {}) => ({ [`${id}/Brush.archive`]: ARCH(name), [`${id}/Shape.png`]: discPng(32, 255, 0), ...extra });
  const listXml = (name: string, ids: string[]) => text(`<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>name</key><string>${name}</string><key>brushes</key><array>${ids.map((i) => `<string>${i}</string>`).join('')}</array></dict></plist>`);
  const set = (list: Uint8Array | null) => zipSync({ ...(list ? { 'brushset.plist': list } : {}), ...folder('AAAA-1', 'First'), ...folder('BBBB-2', 'Second'), ...folder('CCCC-3', 'Third') });

  it('reads the set name and the brush order from an XML list', () => {
    const r = readBrushFile(set(listXml('Inkers', ['CCCC-3', 'AAAA-1', 'BBBB-2'])), 'pack.brushset');
    expect(r).toMatchObject({ ok: true, format: 'procreate', setName: 'Inkers' });
    if (r.ok) {
      expect(r.brushes.map((b) => b.name)).toEqual(['Third', 'First', 'Second']);
      expect(r.notes).toEqual([]);
    }
  });

  it('reads the same list as a binary plist', () => {
    const r = readBrushFile(set(bplist({ name: 'Binary set', brushes: ['BBBB-2', 'AAAA-1'] })), 'pack.brushset');
    expect(r).toMatchObject({ ok: true, setName: 'Binary set' });
    if (r.ok) expect(r.brushes.map((b) => b.name)).toEqual(['Second', 'First', 'Third']);
  });

  it('a list that names brushes that are not there is skipped, and the rest follow in name order', () => {
    const r = readBrushFile(set(listXml('Half', ['NOPE', 'CCCC-3'])), 'pack.brushset');
    if (!r.ok) throw new Error(r.error);
    expect(r.brushes.map((b) => b.name)).toEqual(['Third', 'First', 'Second']);
  });

  it('no list, or a broken one: every folder with a Brush.archive, in name order, with a note', () => {
    for (const list of [null, text('<plist><dict><key>name'), bplist({ unrelated: 1 }), new Uint8Array(50).fill(7)]) {
      const r = readBrushFile(set(list), 'My_Set.brushset');
      if (!r.ok) throw new Error(r.error);
      expect(r.brushes.map((b) => b.name)).toEqual(['First', 'Second', 'Third']);
      expect(r.setName).toBe('My Set');
      expect(r.notes.join(' ')).toMatch(/list of brushes could not be read/);
    }
  });

  it('a brush that is damaged is left out and counted, the others come in', () => {
    const z = zipSync({ ...folder('A-1', 'Good'), 'B-2/Brush.archive': text('not a plist at all, but long enough to be looked at'), 'B-2/Shape.png': discPng(32, 255, 0), ...folder('C-3', 'Also good') });
    const r = readBrushFile(z, 'x.brushset');
    if (!r.ok) throw new Error(r.error);
    expect(r.brushes.map((b) => b.name)).toEqual(['Good', 'Also good']);
    expect(r.notes.join(' ')).toMatch(/1 brush could not be read/);
  });

  it('each brush finds its own pictures in its own folder', () => {
    const z = zipSync({ ...folder('A-1', 'Round', { 'A-1/Shape.png': discPng(64, 255, 0) }), ...folder('B-2', 'Square', { 'B-2/Shape.png': encodePng({ width: 32, height: 32, pixels: new Uint8ClampedArray(32 * 32 * 4).fill(255) }) }) });
    const r = readBrushFile(z, 'x.brushset');
    if (!r.ok) throw new Error(r.error);
    expect(r.brushes.map((b) => b.dab.tip)).toEqual(['picture', 'square']);
  });

  it('a set renamed .brush is still read as a set, and a single brush as a .brushset is one brush', () => {
    expect(readBrushFile(set(null), 'x.brush')).toMatchObject({ ok: true });
    const r = readBrushFile(fx('Seed.brush'), 'x.brushset');
    expect(r.ok && r.brushes.length).toBe(1);
  });
});

// ---------------------------------------------------------------- refusals

describe('a damaged or hostile Procreate file is refused in plain words, and nothing throws', () => {
  const seed = fx('Seed.brush');
  const refused = (bytes: Uint8Array, name = 'x.brush') => {
    let r: ReturnType<typeof readBrushFile> | undefined;
    expect(() => (r = readBrushFile(bytes, name))).not.toThrow();
    expect(r).toMatchObject({ ok: false });
    return r as { ok: false; error: string };
  };

  it('a truncated zip', () => {
    for (const n of [seed.length - 5, seed.length - 200, Math.floor(seed.length / 2), 100, 30]) refused(seed.subarray(0, n));
  });

  it('a zip with no Brush.archive', () => {
    const r = refused(zipSync({ 'Shape.png': discPng(32, 255, 0), 'readme.txt': text('hello') }));
    expect(r.error).toMatch(/no brush in it/);
  });

  it('a Brush.archive that is not a plist, or is a plist of something else', () => {
    expect(refused(zipSync({ 'Brush.archive': text('this is not a property list, it is only words') })).error).toMatch(/damaged|does not look like/);
    expect(refused(zipSync({ 'Brush.archive': bplist({ hello: 'world' }) })).error).toMatch(/does not look like a Procreate brush/);
    expect(refused(zipSync({ 'Brush.archive': archive({ unrelated: 1 }).slice(0, 60) })).error).toBeTruthy();
    // A keyed archive that is not a brush.
    const other = bplist({ $archiver: 'NSKeyedArchiver', $top: { root: new Uid(1) }, $objects: ['$null', { colour: 'red' }] });
    expect(refused(zipSync({ 'Brush.archive': other })).error).toMatch(/none of the settings a brush has/);
  });

  it('a zip bomb: a Brush.archive that unpacks to far more than any brush', () => {
    const z = zipSync({ 'Brush.archive': new Uint8Array(40 * 1024 * 1024), 'Shape.png': discPng(8, 255, 0) }, { level: 9 });
    expect(z.length).toBeLessThan(100000);
    expect(refused(z).error).toMatch(/far more than/);
  });

  it('a Shape.png that is a zip bomb, or says it is enormous', () => {
    const bomb = zipSync({ 'Brush.archive': archive({ name: 'B' }), 'Shape.png': new Uint8Array(60 * 1024 * 1024) }, { level: 9 });
    expect(refused(bomb).error).toMatch(/far more than/);
    const head = discPng(8, 255, 0).slice();
    new DataView(head.buffer).setUint32(16, 100000, false);
    new DataView(head.buffer).setUint32(20, 100000, false);
    expect(refused(zipSync({ 'Brush.archive': archive({ name: 'B' }), 'Shape.png': head })).error).toMatch(/will not open|damaged/);
    expect(refused(zipSync({ 'Brush.archive': archive({ name: 'B' }), 'Shape.png': text('not a png') })).error).toBeTruthy();
  });

  it('a plist with an absurd object count, inside a good zip', () => {
    const b = bplist({ a: 1 });
    new DataView(b.buffer).setUint32(b.length - 32 + 12, 0x7fffffff, false);
    expect(refused(zipSync({ 'Brush.archive': b })).error).toMatch(/far bigger/);
  });

  it('a plist nested far too deep, inside a good zip', () => {
    let v: PlistValue = 1;
    for (let i = 0; i < 100; i++) v = [v];
    expect(refused(zipSync({ 'Brush.archive': bplist(v) })).error).toMatch(/far bigger/);
  });

  it('a set whose list is hostile still reads (the list is only for the order)', () => {
    const b = bplist({ name: 'x' });
    new DataView(b.buffer).setUint32(b.length - 32 + 12, 0x7fffffff, false);
    const z = zipSync({ 'brushset.plist': b, 'A-1/Brush.archive': archive({ name: 'One' }), 'A-1/Shape.png': discPng(32, 255, 0) });
    const r = readBrushFile(z, 'x.brushset');
    expect(r.ok && r.brushes).toHaveLength(1);
  });

  it('a list of contents that points outside the file, and one that claims thousands of files', () => {
    const z = new Uint8Array(zipSync({ 'Brush.archive': archive({ name: 'a' }) }));
    const dv = new DataView(z.buffer);
    const e = z.length - 22;
    dv.setUint32(dv.getUint32(e + 16, true) + 42, 0x7ffffff0, true);
    refused(z);
    const y = new Uint8Array(zipSync({ 'Brush.archive': archive({ name: 'a' }) }));
    const dy = new DataView(y.buffer);
    dy.setUint16(y.length - 22 + 8, 60000, true);
    dy.setUint16(y.length - 22 + 10, 60000, true);
    expect(refused(y).error).toMatch(/far more than a brush set holds/);
  });

  it('is not a zip at all', () => {
    refused(new Uint8Array(3000).fill(0x50));
    refused(text('hello, I am not a brush at all, honest'));
  });

  it('bytes flipped anywhere in a real file never throw', () => {
    for (const name of ['Seed.brush', 'Plain_Stitch.brush', 'Sequins.brush']) {
      const f = fx(name);
      for (let k = 0; k < 120; k++) {
        const b = f.slice();
        const at = (k * 2654435761) % b.length;
        b[at] ^= 0xff;
        b[(at + 7) % b.length] ^= 0x55;
        expect(() => readBrushFile(b, name)).not.toThrow();
      }
      for (const cut of [1, 17, 333, Math.floor(f.length * 0.7)]) expect(() => readBrushFile(f.subarray(0, f.length - cut), name)).not.toThrow();
    }
  });

  it('bytes flipped inside the unpacked plist and picture never throw either', () => {
    const inner = unzipSync(fx('Plain_Stitch.brush'));
    for (let k = 0; k < 150; k++) {
      const arch = inner['Brush.archive'].slice();
      arch[8 + ((k * 7919) % (arch.length - 8))] ^= 0xff;
      const shape = inner['Shape.png'].slice();
      shape[(k * 104729) % shape.length] ^= 0xff;
      const z = zipSync({ 'Brush.archive': arch, 'Shape.png': k % 2 ? shape : inner['Shape.png'] });
      expect(() => readBrushFile(z, 'x.brush')).not.toThrow();
    }
  });
});

// ---------------------------------------------------------------- the size, off Procreate's own stroke picture

describe('a faint haze round a tip (the soft cloud of Velvet int)', () => {
  const settings = { paintSize: 0.3, shapeScatter: 1, shapeCount: 0, plotSpacing: 0.05 };
  it('is kept on a wide brush, and the size comes down by how much further out the tip now reaches', () => {
    const wide = one(brush(settings, { 'Shape.png': hazyPng(2048), 'QuickLook/Thumbnail.png': strokePng(600, 200, 80) })).dab;
    const core = one(brush(settings, { 'Shape.png': hazyPng(2048), 'QuickLook/Thumbnail.png': strokePng(600, 200, 30) })).dab;
    // The haze is in the tip: it is a lot bigger than the core alone (a thin brush keeps the core only, below).
    expect(wide.picture!.w).toBeGreaterThan(core.picture!.w * 2);
    // A tip that turns at random sweeps its reach, so the same cloud in the picture needs a smaller brush.
    expect(wide.size).toBeLessThan(80);
    expect(wide.size).toBeGreaterThan(10);
  });

  it('is left out on a thin brush (under a pixel wide there) and on a tip with no haze', () => {
    const thin = one(brush(settings, { 'Shape.png': hazyPng(2048), 'QuickLook/Thumbnail.png': strokePng(600, 200, 20) })).dab;
    const wide = one(brush(settings, { 'Shape.png': hazyPng(2048), 'QuickLook/Thumbnail.png': strokePng(600, 200, 80) })).dab;
    expect(thin.picture!.w).toBeLessThan(wide.picture!.w);
    const disc = one(brush(settings, { 'Shape.png': discPng(128, 255, 0), 'QuickLook/Thumbnail.png': strokePng(600, 200, 80) })).dab;
    expect(disc.size).toBe(80);
  });

  it('does not shrink a tip that does not turn', () => {
    const still = one(brush({ ...settings, shapeScatter: 0 }, { 'Shape.png': hazyPng(2048), 'QuickLook/Thumbnail.png': strokePng(600, 200, 80) })).dab;
    expect(still.size).toBe(80);
  });
});

describe("size from Procreate's own picture of the stroke", () => {
  it('takes the width of one dab across the line, not paintSize', () => {
    // paintSize 0.3 would say 30 pixels (and 21 after the disc's share of the picture); the picture says 40.
    const b = one(brush({ paintSize: 0.3 }, { 'QuickLook/Thumbnail.png': strokePng(1060, 324, 40) }));
    expect(b.dab.size).toBe(40);
    expect(b.changed.join(' ')).toMatch(/40 pixels across, measured off Procreate's own picture/);
  });

  it('a gap between scattered dabs does not widen it', () => {
    const solid = one(brush({ paintSize: 0.3 }, { 'QuickLook/Thumbnail.png': strokePng(1060, 324, 30) })).dab.size;
    const dashed = one(brush({ paintSize: 0.3 }, { 'QuickLook/Thumbnail.png': strokePng(1060, 324, 30, 20) })).dab.size;
    expect(solid).toBe(30);
    expect(dashed).toBe(30);
  });

  it('a squashed tip is measured across the line, so the brush comes in wider than the mark', () => {
    const d = one(brush({ paintSize: 0.3, shapeRoundness: 0.5 }, { 'QuickLook/Thumbnail.png': strokePng(1060, 324, 30) })).dab;
    expect(d.roundness).toBe(0.5);
    expect(d.size).toBe(60);
  });

  it('with no picture to measure, the size comes from the numbers at the preview slider: 256 pixels across at a maxSize of 1', () => {
    const b = one(brush({ paintSize: 0.1, maxSize: 1, minSize: 0, previewSize: 1, plotSpacing: 0.3, plotSpacingVersion: 1 }));
    expect(b.dab.size).toBeGreaterThan(150);
    expect(b.changed.join(' ')).toMatch(/worked out from the size settings/);
  });

  it('stamps that stand apart sit a third further apart in a newer file, close spacing does not move', () => {
    const wide = (v: number, sp: number) => one(brush({ maxSize: 1, previewSize: 1, plotSpacing: sp, plotSpacingVersion: v })).dab.spacing;
    expect(wide(1, 0.8) / wide(0, 0.8)).toBeCloseTo(WIDE_FACTOR, 3);
    expect(wide(1, 0.05)).toBeCloseTo(wide(0, 0.05), 3);
  });

  it('between a tenth and half the spacing, a newer file sits half as far apart again (Square Target)', () => {
    const wide = (v: number, sp: number) => one(brush({ maxSize: 1, previewSize: 1, plotSpacing: sp, plotSpacingVersion: v })).dab.spacing;
    expect(wide(1, 0.2) / wide(0, 0.2)).toBeCloseTo(1.5, 2);
  });

  it('a pattern tip drawn far bigger than a brush can be keeps only its middle, at the biggest size', () => {
    // A tip with marks 20 pixels apart across 400, in Procreate's picture of the stroke (1060 across, filled top to bottom) marks 160 apart:
    // 8 times as big, 3200 pixels: the brush takes the middle of the tip at 2000, as Procreate's picture of it shows.
    const tip = new Uint8ClampedArray(400 * 400 * 4);
    for (let y = 0; y < 400; y++) for (let x = 0; x < 400; x++) tip.set(x % 20 < 6 && y % 20 < 6 ? [255, 255, 255, 255] : [0, 0, 0, 255], (y * 400 + x) * 4);
    const thumb = new Uint8ClampedArray(1060 * 324 * 4);
    for (let y = 0; y < 324; y++) for (let x = 0; x < 1060; x++) thumb.set([0, 0, 0, x % 160 < 60 ? 255 : 0], (y * 1060 + x) * 4);
    const files = { 'Shape.png': encodePng({ width: 400, height: 400, pixels: tip }), 'QuickLook/Thumbnail.png': encodePng({ width: 1060, height: 324, pixels: thumb }) };
    const b = one(brush({ paintSize: 0.5, maxSize: 1, plotSpacing: 0.7 }, files));
    expect(b.dab.size).toBe(2000);
    expect(b.changed.join(' ')).toMatch(/as big as the page/);
    expect(b.changed.join(' ')).toMatch(/with only the middle \d+% of the tip/);
    // Its spacing is counted in the part of the tip that shows.
    expect(b.dab.spacing).toBeGreaterThan(0.7);
    // Without Procreate's picture to measure by, a pattern is not sized at all.
    const plain = one(brush({ paintSize: 0.5, maxSize: 1, plotSpacing: 0.7 }, { 'Shape.png': files['Shape.png'] }));
    expect(plain.dab.size).toBeLessThan(300);
    expect(plain.changed.join(' ')).not.toMatch(/as big as the page/);
  });

  it('the repeat in a row of dots is found, and a flat row has none', () => {
    const w = 200;
    const h = 10;
    const a = new Float32Array(w * h);
    for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) a[y * w + x] = x % 12 < 4 ? 1 : 0;
    expect(rowPeriod(a, w, 0, w, 0, h, 3, 100)).toBe(12);
    expect(rowPeriod(new Float32Array(w * h).fill(0.5), w, 0, w, 0, h, 3, 100)).toBeNull();
  });

  it('a 327 wide picture shows the brush 3.24 times smaller, so its size is taken to a 1060 wide picture', () => {
    const b = one(brush({ paintSize: 0.3 }, { 'QuickLook/Thumbnail.png': strokePng(327, 100, 12) }));
    expect(b.dab.size).toBe(39);
    expect(one(brush({ paintSize: 0.3 }, { 'QuickLook/Thumbnail.png': strokePng(1060, 324, 39) })).dab.size).toBe(39);
  });

  it('falls back to paintSize when there is no picture, or when the picture cannot say', () => {
    expect(one(brush({ paintSize: 0.5 })).dab.size).toBeCloseTo(0.5 * PIXELS_PER_SIZE * 0.7, -1);
  });

  it('a stroke that fills the picture top to bottom is at least as big as the picture, and says so', () => {
    // It was drawn bigger than the picture, so the picture's height is the least it can be (a 400 wide picture counted up to 1060).
    const full = one(brush({ paintSize: 0.1 }, { 'QuickLook/Thumbnail.png': strokePng(1060, 100, 200) }));
    expect(full.dab.size).toBe(100);
    expect(full.changed.join(' ')).toMatch(/fills Procreate's own picture from top to bottom, so the brush is at least as big as the picture, which is 100 pixels/);
    expect(full.changed.join(' ')).not.toMatch(/measured off/);
  });

  it('a picture too small to measure is ignored rather than trusted', () => {
    expect(one(brush({ paintSize: 0.5 }, { 'QuickLook/Thumbnail.png': strokePng(6, 6, 2) })).dab.size).toBeCloseTo(0.5 * PIXELS_PER_SIZE * 0.7, -1);
  });

  it('never comes in smaller than the smallest or wider than the widest', () => {
    // A hairline comes in as thin as it measures (the floor is one pixel, not six).
    expect(one(brush({ paintSize: 0.3 }, { 'QuickLook/Thumbnail.png': strokePng(400, 120, 2) })).dab.size).toBe(5);
    expect(one(brush({ paintSize: 0.3 }, { 'QuickLook/Thumbnail.png': strokePng(1060, 324, 1) })).dab.size).toBeLessThan(2);
    expect(one(brush({ paintSize: 0.3 }, { 'QuickLook/Thumbnail.png': strokePng(900, 800, 700) })).dab.size).toBe(300);
  });
});

// ---------------------------------------------------------------- a tip of a few specks (Graphite ink)

describe('a tip that is a few specks is sampled as it is', () => {
  /** A page of little white specks on black: a speck every 16 pixels, 3 across, so about 4% of the page. */
  function specksPng(side: number): Uint8Array {
    const px = new Uint8ClampedArray(side * side * 4);
    for (let y = 0; y < side; y++)
      for (let x = 0; x < side; x++) {
        const v = x % 16 < 3 && y % 16 < 3 ? 255 : 0;
        px.set([v, v, v, 255], (y * side + x) * 4);
      }
    return encodePng({ width: side, height: side, pixels: px });
  }
  it('keeps its specks crisp (sharp), where a solid or soft tip is smoothed as before', () => {
    expect(one(brush({}, { 'Shape.png': specksPng(256) })).dab.sharp).toBe(true);
    expect(one(brush({}, { 'Shape.png': discPng(64, 255, 0) })).dab.sharp).toBeUndefined();
  });
  it('a tip from a recipe (a stand in) is not switched', () => {
    expect(one(brush({}, {}, false)).dab.sharp).toBeUndefined();
  });
});

// ---------------------------------------------------------------- what Procreate does as it opens a file

describe('the load rules (what initWithCoder does to the settings)', () => {
  const rules = (o: Record<string, unknown>) => applyLoadRules(o as never) as Record<string, unknown>;

  it('1: extendedBlend is the blend mode when the file has it, even a 0; blendMode only when it does not', () => {
    expect(rules({ blendMode: 5, extendedBlend: 24 }).blendMode).toBe(24);
    expect(rules({ blendMode: 5, extendedBlend: 0 }).blendMode).toBe(0);
    expect(rules({ blendMode: 5 }).blendMode).toBe(5);
    // And the brush comes out the way the migrated number says.
    expect(one(brush({ blendMode: 1, extendedBlend: 0 })).dab.blend).toBe('normal');
    expect(one(brush({ blendMode: 0, extendedBlend: 1 })).dab.blend).toBe('multiply');
    expect(one(brush({ blendMode: 1 })).dab.blend).toBe('multiply');
  });

  it('2: a dual blend mode of 3 (Add) becomes 0 (Normal); others stay', () => {
    expect(rules({ dualBlendMode: 3 }).dualBlendMode).toBe(0);
    expect(rules({ dualBlendMode: 10 }).dualBlendMode).toBe(10);
    expect(rules({}).dualBlendMode).toBeUndefined();
  });

  it('3: a missing textureOrientation is read from grainOrientation, and one that is there is kept', () => {
    expect(rules({ grainOrientation: 1 }).textureOrientation).toBe(1);
    expect(rules({ grainOrientation: 1, textureOrientation: 0 }).textureOrientation).toBe(0);
    expect(rules({}).textureOrientation).toBeUndefined();
  });

  it('4: each pencil taper setting that is missing is read from its finger taper twin, one by one', () => {
    const r = rules({ taperStartLength: 0.2, taperEndLength: 0.3, taperShape: 0.4, taperOpacity: 1, taperSize: 0.6, taperSizeLinked: true, pencilTaperEndLength: 0.9 });
    expect(r).toMatchObject({ pencilTaperStartLength: 0.2, pencilTaperEndLength: 0.9, pencilTaperShape: 0.4, pencilTaperOpacity: 1, pencilTaperSize: 0.6, pencilTaperSizeLinked: true });
    expect(rules({ taperSize: 0.5 }).pencilTaperStartLength).toBeUndefined();
  });

  it('5: dynamicsWetAccumulation falls back to dynamicsSmudgeAccumulation, then to 0.5', () => {
    expect(rules({ dynamicsSmudgeAccumulation: 0.2 }).dynamicsWetAccumulation).toBe(0.2);
    expect(rules({ dynamicsSmudgeAccumulation: 0.2, dynamicsWetAccumulation: 0.8 }).dynamicsWetAccumulation).toBe(0.8);
    expect(rules({}).dynamicsWetAccumulation).toBe(0.5);
  });

  it('6: an old dynamicsPressureSpeed sets the four response settings the file leaves out', () => {
    const r = rules({ dynamicsPressureSpeed: 0.7, dynamicsPressureSizeSpeed: 0.1 });
    expect(r).toMatchObject({ dynamicsPressureResponse: 0.7, dynamicsPressureOpacitySpeed: 0.7, dynamicsPressureSizeSpeed: 0.1, dynamicsPressureBleedSpeed: 0.7 });
    expect(rules({}).dynamicsPressureResponse).toBeUndefined();
  });

  it('the rules work on a copy: the file settings are left alone', () => {
    const src = { dualBlendMode: 3 };
    rules(src);
    expect(src.dualBlendMode).toBe(3);
  });

  it('7: Brush-Preset-Blank.png as a tip is a solid white square; as a paper it is no paper', () => {
    expect(isBlankBuiltIn('Brush-Preset-Blank.png')).toBe(true);
    expect(isBlankBuiltIn('Brushes/Brush-Preset-blank.png')).toBe(true);
    expect(isBlankBuiltIn('Brush-Preset-Soft.png')).toBe(false);
    expect(isBlankBuiltIn(undefined)).toBe(false);
    expect(one(brush({ bundledShapePath: 'Brush-Preset-Blank.png' }, {}, false)).dab.tip).toBe('square');
    // A named shape that is not blank still comes as the plain round stand in.
    expect(one(brush({ bundledShapePath: 'Brush-Preset-Soft.png' }, {}, false)).dab.tip).toBe('round');
    const g = one(brush({ bundledGrainPath: 'Brush-Preset-Blank.png', textureDepth: 1 }));
    expect(g.dab.grain).toBeFalsy();
  });

  it('8: a Reset/ folder (the factory copy) is never a brush, in a set or in a single .brush', () => {
    const arch = (name: string) => archive({ name, paintSize: 0.3, plotSpacing: 0.3 });
    const shape = discPng(32, 255, 0);
    const set = zipSync({ 'A-1/Brush.archive': arch('Real'), 'A-1/Shape.png': shape, 'A-1/Reset/Brush.archive': arch('Factory'), 'A-1/Reset/Shape.png': shape, 'A-1/Sub01/Brush.archive': arch('Second'), 'A-1/Sub01/Shape.png': shape });
    const r = readBrushFile(set, 'pack.brushset');
    if (!r.ok) throw new Error(r.error);
    expect(r.brushes.map((b) => b.name)).toEqual(['Real']);
    const single = zipSync({ 'Brush.archive': arch('Real'), 'Shape.png': shape, 'Reset/Brush.archive': arch('Factory'), 'Reset/Shape.png': shape });
    const s = readBrushFile(single, 'one.brush');
    if (!s.ok) throw new Error(s.error);
    expect(s.brushes.map((b) => b.name)).toEqual(['Real']);
  });
});

// ---------------------------------------------------------------- tips 3: pen controls and stand in papers read against Procreate's pictures

describe('pen controls and papers, third round', () => {
  const routes = (settings: Record<string, Plain>) => one(brush(settings)).dab.dynamics;

  it('pressure on opacity is a straight line, and a gritty paper keeps its squared flow', () => {
    expect(routes({ dynamicsPressureOpacity: 1 })).toEqual([{ from: 'pressure', to: 'opacity', amount: 1, invert: false }]);
    const grit = one(brush({ bundledGrainPath: 'Brush-Artery-Charcoal-Corse.jpg', dynamicsPressureOpacity: 1 }));
    expect(grit.dab.dynamics).toEqual([{ from: 'pressure', to: 'flow', amount: 1, invert: false, power: 2 }]);
  });

  it('speed on opacity is left out unless a gritty paper holds it, since the dry brushes are solid to the middle', () => {
    expect(routes({ dynamicsSpeedOpacity: 0.44 })).toEqual([]);
    const grit = one(brush({ bundledGrainPath: 'Brush-Artery-Charcoal-Corse.jpg', dynamicsSpeedOpacity: 0.44 }));
    expect(grit.dab.dynamics.some((r) => r.from === 'speed')).toBe(true);
  });

  it('a transfer control on a densely stamped tip is a ceiling, and elsewhere a flow', () => {
    // With a pressure on size as well, as Streaky Marker has (a lone transfer on a picture tip builds up instead).
    const only = (spacing: number) => routes({ dynamicsPressureOpacityTransfer: 1, dynamicsPressureSize: 0.8, plotSpacing: spacing }).filter((r) => r.to !== 'size');
    expect(only(0.004)).toEqual([{ from: 'pressure', to: 'opacity', amount: 1, invert: false, power: 2 }]);
    expect(only(0.05).map((r) => r.to)).toEqual(['flow']);
    // Spacing 0 means none was set: those pens stay solid as flow.
    expect(only(0).map((r) => r.to)).toEqual(['flow']);
    expect(only(0.0005).map((r) => r.to)).toEqual(['flow']);
  });

  it('a named paper made here follows the brush\'s blend of paint and paper', () => {
    const rise = (paper: string, blend: number) => one(brush({ bundledGrainPath: paper, grainDepth: 1, grainBlendMode: blend })).dab.grain?.rise;
    // Color burn (10) and Hard mix (20) keep Procreate's dry brushes solid between their streaks.
    expect(rise('Pastel-Board-Fine.jpg', 10)).toBe(10);
    expect(rise('Brush-Artery-Charcoal-Corse.jpg', 20)).toBe(20);
    // Multiply, the plain default, and the height blends are left as they were.
    expect(rise('Pastel-Board-Fine.jpg', 1)).toBeUndefined();
    expect(rise('Pastel-Board-Fine.jpg', 27)).toBeUndefined();
  });

  it('Dry Acrylic Wash barely holds paint back, and Grunge is the gritty charcoal recipe', () => {
    const wash = one(brush({ bundledGrainPath: 'Dry-Acrylic-Wash', grainDepth: 1 }));
    expect(wash.dab.grain?.depth).toBe(0.25);
    expect(wash.changed.join(' ')).toMatch(/barely holds the paint back/);
    const grunge = one(brush({ bundledGrainPath: 'Brush-Preset-Grunge.jpg', grainDepth: 1 }));
    expect(grunge.dab.grain).toMatchObject({ depth: 0.7, hold: 0.15, scale: 0.25, fine: true });
    // Clay has a paper now (tips 5): a rough one, laid through each dab.
    expect(one(brush({ bundledGrainPath: 'Brush-Artery-Clay.jpg', grainDepth: 1 })).dab.grain).toMatchObject({ depth: 1, moving: true });
  });
});
