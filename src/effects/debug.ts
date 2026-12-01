// With ?debug, the renderer for scripts/e2e/effects.cjs, which checks compositing pixels in a real browser canvas.
import { renderFrameToCanvas } from '../core/render';
import { store } from '../core/store';
import { loadFile } from '../io/file';
import { nativeFilterWorks, setFilterOverride } from './filterSupport';
import { effectsGpuStats, setEffectsGpu } from './effectsGL';
import { blitPixelsGpu, gpuStats, setPixelBlendGpu } from './pixelBlendGL';
import { blendPixels, settleCanvasBytes } from './pixelBlend';
import { ctx2, makeCanvas } from './apply';
import type { BlendMode } from '../core/format';
import { setAddStyle } from './EffectsPanel';
import { toggleFolderCollapsed } from './rows';

if (typeof location !== 'undefined' && new URLSearchParams(location.search).has('debug')) {
  (window as unknown as { __framelingEffects: unknown }).__framelingEffects = {
    /** RGBA bytes of a frame rendered at 1:1 (or at `scale`). */
    pixels(doc: Parameters<typeof renderFrameToCanvas>[0], frame = 0, scale = 1) {
      const c = renderFrameToCanvas(doc, frame, scale);
      return Array.from(c.getContext('2d')!.getImageData(0, 0, c.width, c.height).data);
    },
    /**
     * A frame of a saved `.frameling` file (base64 bytes), read by the real loader and drawn by the single renderer, as straight
     * (not premultiplied) RGBA from getImageData: what the native goldens (scripts/native/render-goldens.cjs) are made of.
     */
    renderSaved(fileBase64: string, frame = 0, scale = 1, opts: { background?: boolean; includeHidden?: boolean; camera?: boolean } = {}) {
      const bin = atob(fileBase64);
      const bytes = new Uint8Array(bin.length);
      for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
      const c = renderFrameToCanvas(loadFile(bytes).doc, frame, scale, opts);
      const d = c.getContext('2d')!.getImageData(0, 0, c.width, c.height).data;
      let s = '';
      for (let i = 0; i < d.length; i += 0x8000) s += String.fromCharCode(...d.subarray(i, i + 0x8000));
      return { width: c.width, height: c.height, rgba: btoa(s) };
    },
    /**
     * Milliseconds to draw a frame of a saved `.frameling` file (base64 bytes): the first draw (which makes whatever is kept between
     * frames, like a bent layer's picture) and the average of `n` more of the same document at each of `frames` in turn.
     */
    renderSavedMs(fileBase64: string, frames: number[], n = 5, scale = 1) {
      const bin = atob(fileBase64);
      const bytes = new Uint8Array(bin.length);
      for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
      const doc = loadFile(bytes).doc;
      const once = (f: number) => {
        const c = renderFrameToCanvas(doc, f, scale);
        c.getContext('2d')!.getImageData(0, 0, 1, 1);
      };
      const t0 = performance.now();
      once(frames[0]);
      const first = performance.now() - t0;
      const t1 = performance.now();
      let count = 0;
      let best = Infinity;
      for (let i = 0; i < n; i++) {
        for (const f of frames) {
          const t = performance.now();
          once(f);
          best = Math.min(best, performance.now() - t);
          count++;
        }
      }
      return { first, warm: (performance.now() - t1) / count, best };
    },
    /**
     * Today's Lottie text and notes, and today's .ai (as base64), of a saved `.frameling` file, with a canvas, so the layers that need
     * pictures (effects Lottie has no word for, masks, clipping) are drawn by the renderer: what the native writers' pictures are held to
     * (scripts/native/export-pictures-goldens.cjs).
     */
    async exportsWithPictures(fileBase64: string, opts: { lottie: Record<string, unknown>[]; ai: { frames: number[]; scale: number; transparent: boolean }[] }) {
      const bin = atob(fileBase64);
      const bytes = new Uint8Array(bin.length);
      for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
      const [{ loadShapeExports }, { lottieExport }, { pdfFile }] = await Promise.all([import('../export/shapeExport'), import('../export/lottie'), import('../export/layered-run')]);
      await loadShapeExports();
      const doc = loadFile(bytes).doc;
      const lottie = opts.lottie.map((o) => {
        const r = lottieExport(doc, o as never);
        return { opts: o, json: JSON.stringify(r.data), notes: r.notes };
      });
      const ai = opts.ai.map((o) => {
        const out = pdfFile(doc, o.frames, o.scale, o.transparent, false, () => undefined, true, true);
        let s = '';
        for (let i = 0; i < out.length; i += 0x8000) s += String.fromCharCode(...out.subarray(i, i + 0x8000));
        return { opts: o, ai: btoa(s) };
      });
      return { lottie, ai };
    },
    /**
     * Today's PSD files (as base64) of a saved `.frameling` file, with a canvas, for each option set: what the native PSD writer is held to
     * (scripts/native/psd-goldens.cjs).
     */
    async psdFiles(fileBase64: string, opts: { frame: number; scale: number; background: 'doc' | 'white' | 'none' }[]) {
      const bin = atob(fileBase64);
      const bytes = new Uint8Array(bin.length);
      for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
      const [{ loadShapeExports }, { psdFile }] = await Promise.all([import('../export/shapeExport'), import('../export/layered-run')]);
      await loadShapeExports();
      const doc = loadFile(bytes).doc;
      return opts.filter((o) => o.frame < doc.length).map((o) => {
        const out = psdFile(doc, o.frame, o.scale, o.background, false);
        let s = '';
        for (let i = 0; i < out.length; i += 0x8000) s += String.fromCharCode(...out.subarray(i, i + 0x8000));
        return { opts: o, psd: btoa(s) };
      });
    },
    /** Loads the document into the editor and reads its canvas at document pixels [x, y] (RGBA), after it paints. */
    async editorPixels(doc: Parameters<typeof renderFrameToCanvas>[0], frame: number, points: [number, number][], activeLayerId?: string) {
      store().load(doc);
      store().setUi({ frame, ...(activeLayerId ? { activeLayerId } : {}) });
      for (let i = 0; i < 6; i++) await new Promise((r) => requestAnimationFrame(() => r(null)));
      await new Promise((r) => setTimeout(r, 300));
      const canvas = document.querySelector('canvas.cv-layer:not(.cv-overlay):not(.ab-underlay)') as HTMLCanvasElement;
      const stage = (document.querySelector('.cv-stage') as HTMLElement).getBoundingClientRect();
      const box = canvas.getBoundingClientRect();
      const k = canvas.width / box.width;
      const g = canvas.getContext('2d')!;
      return points.map(([x, y]) => {
        const cx = Math.floor((stage.left - box.left + ((x + 0.5) * stage.width) / doc.width) * k);
        const cy = Math.floor((stage.top - box.top + ((y + 0.5) * stage.height) / doc.height) * k);
        return Array.from(g.getImageData(cx, cy, 1, 1).data);
      });
    },
    /**
     * One pixel blend on exact straight RGBA bytes, both ways, each read back from a canvas as the compositor would:
     * the CPU path (settle, blend, put) and the GPU path (the shader). `gpu` is false when the GPU path declined.
     */
    blendBytes(w: number, h: number, back: number[], top: number[], mode: BlendMode, alpha: number) {
      const make = (bytes: number[]) => {
        const c = makeCanvas(w, h);
        const g = ctx2(c);
        g.putImageData(new ImageData(new Uint8ClampedArray(bytes), w, h), 0, 0);
        return { c, g };
      };
      const cpuB = make(back);
      const cpuT = make(top);
      const bd = cpuB.g.getImageData(0, 0, w, h);
      const td = cpuT.g.getImageData(0, 0, w, h);
      settleCanvasBytes(bd.data);
      settleCanvasBytes(td.data);
      blendPixels(bd.data, td.data, mode, alpha);
      cpuB.g.putImageData(bd, 0, 0);
      const cpu = Array.from(cpuB.g.getImageData(0, 0, w, h).data);
      const gpuB = make(back);
      const gpuT = make(top);
      const used = blitPixelsGpu(gpuB.g, gpuT.c, mode, alpha);
      const gpu = Array.from(gpuB.g.getImageData(0, 0, w, h).data);
      return { cpu, gpu, used };
    },
    /** Turns the GPU path of Linear dodge, Subtract and Divide on or off (the CPU path is the fallback), and counts GPU blits. */
    setPixelBlendGpu,
    gpuBlits: () => gpuStats.blits,
    /** Turns the GPU path of grain, wave, colour fringe, dark corners and motion blur on or off (JS is the fallback), and counts its runs. */
    setEffectsGpu,
    effectsGpuRuns: () => effectsGpuStats.runs,
    /** Milliseconds per frame rendering `doc` at `scale` `n` times (the last pixel is read so the GPU has finished). */
    renderMs(doc: Parameters<typeof renderFrameToCanvas>[0], frame: number, n: number, scale = 1, fresh = false) {
      // `fresh` renders a new copy of the document each time: finished effect pictures are cached by drawing, so reusing one would time the cache.
      const copies = fresh ? Array.from({ length: n + 1 }, () => JSON.parse(JSON.stringify(doc))) : [];
      let c = renderFrameToCanvas(fresh ? copies[n] : doc, frame, scale);
      c.getContext('2d')!.getImageData(0, 0, 1, 1);
      const t0 = performance.now();
      for (let i = 0; i < n; i++) {
        c = renderFrameToCanvas(fresh ? copies[i] : doc, frame, scale);
        c.getContext('2d')!.getImageData(0, 0, 1, 1);
      }
      return (performance.now() - t0) / n;
    },
    /** Forces the canvas filter path ('native'), the JS fallback ('fallback'), or detection (null); and what detection says. */
    setFilterOverride,
    nativeFilterWorks: () => nativeFilterWorks(document.createElement('canvas').getContext('2d')!),
    setAddStyle,
    toggleFolderCollapsed,
  };
}
