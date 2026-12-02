/**
 * The canvas engine: owns the two canvases (stage content and tool overlay), turns pointer, wheel and key events
 * into tool gestures and view changes, and redraws only when something changed. React mounts it (CanvasView.tsx) but
 * stays out of the hot path: nothing here goes through React state while you draw.
 */
import { currentChoice, withChoice } from '../core/choices';
import { getCommand, getTool, type Tool, type ToolContext, type ToolPointer } from '../core/registry';
import { store, type State } from '../core/store';
import { activeLayer } from '../tools/edit';
import { beginStroke } from '../ui/drawAnywhere';
import { altPicks, eyedropperTool, tempEyedropperTool } from '../tools/eyedropper';
import { paintWellsOn, rightPaints } from '../tools/pixelWells';
import { swapPaintBack } from '../tools/wells';
import './choices';
import type { SpaceTapMode, WheelCtrl, WheelMode } from './choices';
import * as ctl from './controller';
import { subscribePictures } from '../reference/paint';
import { LIGHT_TABLE_OPACITY, lightTableItems, lightTableTint } from './lightTable';
import { heldByOverlay, pressesControl, SpaceTap, wheelIntent } from './input';
import { attachPinch } from './pinch';
import { perf } from './perf';
import { neighbourFrames, upcomingFrames } from '../timeline/playback';
import { setTl, tl } from '../timeline/state';
import { FramePainter } from './pipeline';
import { subscribeTileUi, tileModeOn } from '../tiles/state';
import { subscribePrefs } from '../ui/prefs';
import { anyOverlayOpen } from '../ui/overlays';
import { controlWantsKey } from '../ui/keyboard';
import { drawTileModeFrame, tileCopyAlpha } from '../tiles/look';
import { maskFocusChanged } from '../effects/stage';
import { cssVar, subscribeTheme } from './theme';
import { getViewSettings, subscribeViewSettings } from './viewSettings';
import { ghostItems } from './ghost';
import { drawDecorations } from './decorations';
import { canvasCamera, canvasLayerCamera, currentView, lookingThrough, overlayCamera, stageCamera } from '../camera/ops';
import { cameraFrameCorners, matrixScale } from '../core/camera';
import { invert, applyMat, type Mat } from '../core/symbols';
import { screenToDoc, stageDeviceRect, zoomAbout, type Pt } from './view';
import { sharedNotch } from './wheelNotch';
import { WheelStream, ZOOM_SPEED_SCALE, type ZoomSpeed } from './wheelStream';
import { overlayMatrix, STAGE_TOOLS, toLayerSpace } from '../rig/pose';
import { meaningOfPress } from '../tablet/buttons';
import { penFields } from '../tablet/input';
import { liftPointer, releaseWentMissing, settlingZero, zeroPressSince } from '../tablet/stream';
import { penTools } from '../tablet/tool';
import { getPen, markPenSeen, PEN_TOOLS, type PenTool } from '../tablet/settings';
import { PenFilter } from '../penmods/filter';
import { drawVectorMirrorLines, mirrorsOnVector } from '../tools/mirror';
import { PenTracker, pinchView, type PinchStart } from '../tablet/touch';
import { noticePen, setStrokeProbe } from '../tablet/check/state';
import { roughNow, setKeptProbe, subscribeScrubbing } from '../gpu/settings';
import { watchPixelRatio } from './pixelRatio';
import { boxOffset, dragAngle, getTurn, isTurned, resetTurn, setTurn, subscribeTurn, turnAngleFor, turnBox, turnCss, unturnVector, windowToBox, type Turn } from './turn';
import { altPressMoved, altPressReleased, altTurnPress } from './altPress';
import { setHandBusy } from '../core/handBusy';

export interface EngineElements {
  root: HTMLElement;
  /** The box the canvas layers sit in, which the view's turn and flip are applied to. */
  turn?: HTMLElement;
  stage: HTMLElement;
  main: HTMLCanvasElement;
  overlay: HTMLCanvasElement;
}

type Gesture =
  | { kind: 'pan'; pointerId: number; startX: number; startY: number; panX: number; panY: number }
  | { kind: 'turn'; pointerId: number; from: number; swung: number; start: Turn }
  /** Alt is down on a free tool: a click picks a colour, a drag turns the view. Waits to see which (see altPress.ts). */
  | { kind: 'altwait'; pointerId: number; down: PointerEvent; startX: number; startY: number }
  | { kind: 'tool'; pointerId: number; tool: Tool; restoreTool: string | null; swapped?: boolean }
  | { kind: 'grab'; pointerId: number; grab: ctl.CanvasGrab }
  | { kind: 'pinch'; pointerId: number; ids: [number, number]; start: PinchStart };

/** Spare time per tick that playback may spend rasterising upcoming frames, in ms. */
export const WARM_SLICE_MS = 5;
/** A tick whose own paint took longer than this does no look-ahead work. */
const WARM_SKIP_AFTER_MS = 8;

/** The pixel grid appears once an art pixel is at least this many screen pixels wide (600% on 1:1 pixel art). */
export const GRID_MIN_CELL = 6;

const TYPING = /^(INPUT|TEXTAREA|SELECT|OPTION|OPTGROUP)$/;

function isTyping(t: EventTarget | null): boolean {
  const el = t as HTMLElement | null;
  if (!el || !el.tagName) return false;
  if (TYPING.test(el.tagName)) {
    const type = (el as HTMLInputElement).type;
    // Sliders, colour inputs and checkboxes don't take typing.
    return !type || !['range', 'color', 'checkbox', 'radio', 'button'].includes(type);
  }
  return el.isContentEditable;
}

export class CanvasEngine {
  private mg: CanvasRenderingContext2D;
  private og: CanvasRenderingContext2D;
  private painter = new FramePainter();
  private raf = 0;
  private dirtyMain = true;
  private dirtyOverlay = true;
  // Every place a gesture starts or ends goes through this pair, so the rest of the app can ask whether a hand is on
  // the canvas (src/core/handBusy.ts). Autosave uses it to wait for the release instead of hitching a stroke.
  private gestureNow: Gesture | null = null;

  private get gesture(): Gesture | null {
    return this.gestureNow;
  }

  private set gesture(g: Gesture | null) {
    this.gestureNow = g;
    setHandBusy(g !== null);
  }
  private spaceDown = false;
  private spaceTap = new SpaceTap();
  private altDown = false;
  /** True while a waiting Alt press is being replayed as the plain press it turned out to be. */
  private altReplay = false;
  private inside = false;
  private cursorOverride: string | null = null;
  /** The cursor for a canvas handle under the pointer (a vanishing point), or null. */
  private grabHover: string | null = null;
  private lastPtr: ToolPointer | null = null;
  /** Fingers on the screen now (client positions), for two finger pan and zoom. */
  private touches = new Map<number, { x: number; y: number }>();
  /** Whether a pen is near the screen, so fingers and palms can be ignored. */
  private pen = new PenTracker();
  /** The time of the last pen event (the pen tracker's clock), for when a lost release has no event to take it from. */
  private penTime = 0;
  /** The open gesture's pen has reported real pressure: from then on a pressure of 0 means the tip has lifted. */
  private penPressed = false;
  /** When a pen press that said 0 went down, while its real pressure is awaited (`settlingZero`). */
  private zeroSince: number | null = null;
  /** Where a handle drag last was, for ending it when its release never came. */
  private grabPt: Pt | null = null;
  /** The pen's eraser end is the one hovering, so the eraser's ring shows. */
  private hoverEraser = false;
  /** Steadies the stroke in progress (the stabilizer: pull string or average) and, for a pen modifier, shakes it. Null when neither is on. */
  private penFilter: PenFilter | null = null;
  private selfSwitch = false;
  private zoomingUntil = 0;
  private idleHandle = 0;
  private settleTimer = 0;
  private prev: State;
  private docId: string;
  private loads: number;
  private bounds = { left: 0, top: 0 };
  /** Stands in for the turn box when a caller (a test) has none. */
  private spareTurn = document.createElement('div');
  /** The window's own size (the canvas layers' box is bigger while the view is turned). */
  private win = { w: 1, h: 1 };
  /** How far the turn box sticks out left and top of the window. */
  private boxOff = { x: 0, y: 0 };
  private cleanups: (() => void)[] = [];
  private lastDpr = 0;
  /** Called with a friendly message to show near the canvas. */
  onHint: ((msg: string) => void) | null = null;

  readonly ctx: ToolContext;

  constructor(private els: EngineElements) {
    this.mg = els.main.getContext('2d')!;
    this.og = els.overlay.getContext('2d', { desynchronized: true } as CanvasRenderingContext2DSettings)!;
    this.prev = store().get();
    if (perf) perf.painter = this.painter;
    setKeptProbe(() => this.painter.cache.size.pixels);
    this.docId = this.prev.doc.id;
    this.loads = store().loads;
    const self = this;
    this.ctx = {
      get zoom() {
        return store().get().ui.zoom;
      },
      requestOverlay: () => this.invalidate(false, true),
      hint: (m) => self.onHint?.(m),
    };
  }

  // ---------------------------------------------------------------- lifecycle

  mount(): () => void {
    const { root } = this.els;
    ctl.setSink({
      main: () => this.invalidate(true, false),
      overlay: () => this.invalidate(false, true),
      hint: (m) => this.onHint?.(m),
      cursor: (c) => {
        this.cursorOverride = c;
        this.updateCursor();
      },
    });
    this.listen(root, 'pointerdown', this.onPointerDown as EventListener);
    this.listen(root, 'pointermove', this.onPointerMove as EventListener);
    this.listen(root, 'pointerup', this.onPointerUp as EventListener);
    this.listen(root, 'pointercancel', this.onPointerCancel as EventListener);
    this.listen(root, 'lostpointercapture', this.onLostCapture as EventListener);
    this.listen(root, 'pointerenter', () => ((this.inside = true), this.updateCursor()));
    this.listen(root, 'pointerleave', ((e: PointerEvent) => {
      if (e.pointerType === 'pen') {
        this.pen.left(e.timeStamp);
        this.hoverEraser = false;
      }
      this.inside = false;
      if (!this.gesture) {
        ctl.setHover(null);
        this.invalidate(false, true);
      }
    }) as EventListener);
    this.listen(root, 'contextmenu', (e) => e.preventDefault());
    this.listen(root, 'wheel', this.onWheel as EventListener, { passive: false });
    // Safari reports a trackpad pinch as gesture events, not ctrl+wheel (and would zoom the page).
    const unpinch = attachPinch(root, this.onPinch);
    if (unpinch) this.cleanups.push(unpinch);
    this.listen(window, 'keydown', this.onKeyDown as EventListener, { capture: true });
    this.listen(window, 'keyup', this.onKeyUp as EventListener, { capture: true });
    this.listen(window, 'blur', () => {
      this.endLostPointers();
      this.spaceDown = false;
      this.spaceTap.reset();
      this.altDown = false;
      this.updateCursor();
    });
    this.listen(window, 'resize', () => this.resize());
    const ro = new ResizeObserver(() => this.resize());
    ro.observe(root);
    this.cleanups.push(() => ro.disconnect());
    // A window dragged to a screen at another scale keeps its size, so no resize comes: ask for the new pixel ratio directly.
    this.cleanups.push(watchPixelRatio(() => this.resize()));
    this.cleanups.push(store().subscribe(this.onStore));
    // Starting or ending a drag along the timeline: paint again, with the extras left out or put back.
    this.cleanups.push(subscribeScrubbing(() => this.invalidate(true, false)));
    this.cleanups.push(subscribeViewSettings(() => this.invalidate(true, true)));
    this.cleanups.push(subscribeTileUi(() => this.invalidate(true, true)));
    this.cleanups.push(subscribePrefs(() => this.invalidate(true, true)));
    // A reference picture that has just been read.
    this.cleanups.push(subscribePictures(() => this.invalidate(true, false)));
    this.cleanups.push(subscribeTurn(() => this.resize(true)));
    // Grid and handle colours come from theme tokens, so a theme or look change repaints both canvases.
    this.cleanups.push(subscribeTheme(() => this.invalidate(true, true)));
    this.resize();
    ctl.fit(true);
    setStrokeProbe(() => !!this.gesture);
    return () => this.destroy();
  }

  destroy(): void {
    this.cancelGesture();
    for (const c of this.cleanups.splice(0)) c();
    setStrokeProbe(null);
    ctl.setSink(null);
    ctl.setLive(null);
    cancelAnimationFrame(this.raf);
    clearTimeout(this.settleTimer);
    if (this.idleHandle) (window.cancelIdleCallback ? window.cancelIdleCallback(this.idleHandle) : clearTimeout(this.idleHandle));
    this.painter.clear();
  }

  private listen(t: EventTarget, type: string, fn: EventListener, opts?: AddEventListenerOptions): void {
    t.addEventListener(type, fn, opts);
    this.cleanups.push(() => t.removeEventListener(type, fn, opts));
  }

  // ---------------------------------------------------------------- sizing

  /** `turning`: the view's turn or flip changed, which keeps the zoom (as turning a sheet on a desk would) rather than refitting. */
  private resize = (turning = false): void => {
    const { root, main, overlay } = this.els;
    const turn = this.els.turn ?? this.spareTurn;
    const winW = Math.max(1, root.clientWidth);
    const winH = Math.max(1, root.clientHeight);
    this.win = { w: winW, h: winH };
    const t = getTurn();
    // The canvas layers live in the turn box: the window's own size when straight, a little bigger when turned.
    const box = turnBox(winW, winH, t);
    const w = box.w;
    const h = box.h;
    const dpr = window.devicePixelRatio || 1;
    const dw = Math.max(1, Math.round(w * dpr));
    const dh = Math.max(1, Math.round(h * dpr));
    const changed = main.width !== dw || main.height !== dh || dpr !== this.lastDpr;
    this.lastDpr = dpr;
    const off = boxOffset(winW, winH, t);
    const ts = turn.style;
    ts.left = -off.x + 'px';
    ts.top = -off.y + 'px';
    ts.width = w + 'px';
    ts.height = h + 'px';
    ts.transform = turnCss(t);
    // A turn or a flip keeps the picture where it is: the box grew or shrank about its centre, so the pan follows.
    const keep = { x: off.x - this.boxOff.x, y: off.y - this.boxOff.y };
    this.boxOff = off;
    if (changed) {
      main.width = overlay.width = dw;
      main.height = overlay.height = dh;
      this.painter.resized();
    }
    ctl.setViewport({ w, h, dpr, room: isTurned(t) ? { w: winW, h: winH, angle: t.angle } : undefined });
    if (keep.x || keep.y) {
      const ui = store().get().ui;
      store().setUi({ panX: ui.panX + keep.x, panY: ui.panY + keep.y });
    }
    if (ctl.isAutoFit() && !turning) ctl.fit(true);
    this.invalidate(true, true);
  };

  // ---------------------------------------------------------------- redraw scheduling

  invalidate(main: boolean, overlay: boolean): void {
    if (main) this.dirtyMain = true;
    if (overlay) this.dirtyOverlay = true;
    if (!this.raf) this.raf = requestAnimationFrame(this.frame);
  }

  private frame = (): void => {
    this.raf = 0;
    // The pixel ratio can change without a resize or a media query event reaching us (see pixelRatio.ts), so each frame
    // makes sure the canvas still holds the right number of pixels. Reading it is free.
    if ((window.devicePixelRatio || 1) !== this.lastDpr) this.resize();
    let mainMs = 0;
    if (this.dirtyMain) {
      const t0 = performance.now();
      this.drawMain();
      const t1 = performance.now();
      mainMs = t1 - t0;
      if (perf) {
        perf.mainMs.push(mainMs);
        perf.painted.push({ t: t1, frame: store().get().ui.frame });
      }
    }
    const ui = store().get().ui;
    if (ui.playing) this.warmAhead(mainMs);
    else if (this.dirtyMain === false && mainMs) this.scheduleIdleWarm();
    if (this.dirtyOverlay) {
      const t0 = perf ? performance.now() : 0;
      this.drawOverlay();
      if (perf) {
        const t1 = performance.now();
        perf.overlayMs.push(t1 - t0);
        for (const ts of perf.pending) perf.latency.push(t1 - ts);
        perf.pending.length = 0;
      }
    }
  };

  /**
   * While playing, rasterise the frames coming up in the spare time of each tick (a frame is on screen for several
   * ticks), so by the time the playhead gets there it's only a blit. Gives up the tick quickly when painting this
   * frame already used a lot of it.
   */
  private warmAhead(mainMs: number): void {
    if (mainMs > WARM_SKIP_AFTER_MS) return this.keepWarming();
    const start = performance.now();
    const { doc, ui } = store().get();
    const { dpr } = ctl.getViewport();
    const rect = stageDeviceRect({ zoom: ui.zoom, panX: ui.panX, panY: ui.panY }, doc.width, doc.height, dpr);
    const depth = this.painter.warmDepth(doc, rect);
    if (!depth) return;
    const frames = upcomingFrames(doc, ui.frame, depth, ui.loopPlayback, undefined, !!ui.pingPong);
    if (!frames.length) return;
    const done = this.painter.warm(doc, frames, rect, this.els.main.width, this.els.main.height, start + WARM_SLICE_MS);
    if (!done) this.keepWarming();
  }

  /**
   * After you land on a frame (stepping, scrubbing, a click on the timeline), rasterise the frames either side of it
   * while the machine is idle, so the next step is a blit. Never competes with drawing: it runs in idle callbacks.
   */
  private scheduleIdleWarm(): void {
    if (this.gesture || this.idleHandle || performance.now() < this.zoomingUntil) return;
    const ric = (window as unknown as { requestIdleCallback?: (cb: (d: { timeRemaining(): number }) => void, o?: { timeout: number }) => number }).requestIdleCallback;
    const run = (d?: { timeRemaining(): number }) => {
      this.idleHandle = 0;
      const { doc, ui } = store().get();
      if (ui.playing || this.gesture || performance.now() < this.zoomingUntil) return;
      // Zoomed in far enough that the page is drawn from its shapes: have the overview ready for the next zoom step.
      if (this.painter.wantsOverview()) {
        this.painter.warmOverview();
        return;
      }
      const { dpr } = ctl.getViewport();
      const rect = stageDeviceRect({ zoom: ui.zoom, panX: ui.panX, panY: ui.panY }, doc.width, doc.height, dpr);
      const frames = neighbourFrames(ui.frame, doc.length, Math.min(2, this.painter.warmDepth(doc, rect)));
      if (!frames.length) return;
      const budget = d ? Math.max(1, d.timeRemaining() - 2) : WARM_SLICE_MS;
      const done = this.painter.warm(doc, frames, rect, this.els.main.width, this.els.main.height, performance.now() + budget);
      if (!done) this.scheduleIdleWarm();
    };
    if (ric) this.idleHandle = ric.call(window, run, { timeout: 1000 });
    else this.idleHandle = window.setTimeout(run, 60);
  }

  private keepWarming(): void {
    if (!this.raf) this.raf = requestAnimationFrame(this.frame);
  }

  private onStore = (): void => {
    const s = store().get();
    const p = this.prev;
    this.prev = s;
    if (s === p) return;
    // A new or opened document gets its whole page in view, even when it is the same file as before.
    if (s.doc.id !== this.docId || store().loads !== this.loads) {
      this.docId = s.doc.id;
      this.loads = store().loads;
      // The view's turn is for the file you were checking, not the next one.
      resetTurn();
      this.painter.clear();
      ctl.setLive(null);
      ctl.fit(true);
    }
    const u = s.ui;
    const q = p.ui;
    if (s.doc !== p.doc || u.frame !== q.frame || u.zoom !== q.zoom || u.panX !== q.panX || u.panY !== q.panY || u.onion !== q.onion || u.lightTable !== q.lightTable || u.playing !== q.playing || maskFocusChanged(s, p)) {
      if (u.zoom !== q.zoom) this.zoomingUntil = performance.now() + 160;
      this.invalidate(true, true);
    } else {
      this.invalidate(false, true);
    }
    if (u.tool !== q.tool) {
      if (this.gesture?.kind === 'tool' && !this.selfSwitch) this.cancelGesture();
      if (!this.selfSwitch) getTool(q.tool)?.leave?.(this.ctx);
      this.updateCursor();
    }
  };

  private drawMain(): void {
    this.dirtyMain = false;
    const { doc, ui } = store().get();
    const { dpr } = ctl.getViewport();
    const rect = stageDeviceRect({ zoom: ui.zoom, panX: ui.panX, panY: ui.panY }, doc.width, doc.height, dpr);

    const st = this.els.stage.style;
    st.left = rect.x / dpr + 'px';
    st.top = rect.y / dpr + 'px';
    st.width = rect.w / dpr + 'px';
    st.height = rect.h / dpr + 'px';
    st.background = doc.background ?? '';
    this.els.stage.classList.toggle('cv-checker', !doc.background);

    const zooming = performance.now() < this.zoomingUntil;
    // Playing, or dragging along the timeline with quick scrubbing on, leaves the onion skins, ghosts and light table out.
    const bare = ui.playing || roughNow();
    const lt = bare ? [] : lightTableItems(doc, ui.lightTable, ui.frame);
    const settled = this.painter.paint(this.mg, {
      doc,
      frame: ui.frame,
      rect,
      width: this.els.main.width,
      height: this.els.main.height,
      live: ctl.getLive(),
      onion: ui.onion,
      playing: bare,
      zooming,
      tileMode: tileModeOn(),
      tileCopyAlpha: tileCopyAlpha(),
      camera: canvasCamera()?.view,
      pasteboard: !ui.playing && !doc.editing?.length && !!stageCamera(doc) && !lookingThrough() ? { frame: cameraFrameNow() } : undefined,
      activeLayerId: ui.activeLayerId,
      ghost: getViewSettings().emptyGhost && !bare && !ui.onion.enabled ? ghostItems(doc, ui.frame).filter((g) => !lt.some((l) => l.drawing === g.drawing)) : undefined,
      lightTable: lt.length ? { items: lt, alpha: ui.lightTable?.opacity ?? LIGHT_TABLE_OPACITY, tint: lightTableTint() } : undefined,
    });
    if (this.painter.catchingUp) {
      // The sharp zoomed in picture is being worked out a slice at a time: the next slice comes with the next frame.
      clearTimeout(this.settleTimer);
      this.zoomingUntil = 0;
      this.invalidate(true, false);
    } else if (!settled) {
      clearTimeout(this.settleTimer);
      this.settleTimer = window.setTimeout(() => {
        this.zoomingUntil = 0;
        this.invalidate(true, false);
      }, 170);
    }
  }

  private drawOverlay(): void {
    this.dirtyOverlay = false;
    const g = this.og;
    const { doc, ui } = store().get();
    const { dpr } = ctl.getViewport();
    g.setTransform(1, 0, 0, 1, 0, 0);
    g.clearRect(0, 0, this.els.overlay.width, this.els.overlay.height);
    if (ui.playing) return;
    const rect = stageDeviceRect({ zoom: ui.zoom, panX: ui.panX, panY: ui.panY }, doc.width, doc.height, dpr);
    if (tileModeOn()) drawTileModeFrame(g, rect, dpr);
    this.drawPixelGrid(g, rect, ui.zoom, dpr);
    // Looking through the camera, everything drawn in stage space goes through it too.
    const cam = canvasCamera()?.matrix;
    const stageSpace = () => {
      g.setTransform(rect.w / doc.width, 0, 0, rect.h / doc.height, rect.x, rect.y);
      if (cam) g.transform(cam[0], cam[1], cam[2], cam[3], cam[4], cam[5]);
    };
    g.save();
    stageSpace();
    drawDecorations(g, this.ctx);
    g.restore();
    const tool = this.gesture?.kind === 'tool' ? this.gesture.tool : getTool(ui.tool);
    // What is aimed at, and drawn over, the picked layer goes through that layer's own camera speed (a layer at another
    // depth): the tool's marks, guides, grid, the selection edge and the handles. The page frame stays with the plain camera.
    const lc = cam ? overlayCamera(STAGE_TOOLS.has(tool?.id ?? ui.tool)) : null;
    const layerSpace = (m: Mat | null = lc) => {
      g.setTransform(rect.w / doc.width, 0, 0, rect.h / doc.height, rect.x, rect.y);
      if (m) g.transform(m[0], m[1], m[2], m[3], m[4], m[5]);
    };
    if (tool?.overlay && !(this.gesture?.kind === 'pan')) {
      g.save();
      layerSpace();
      const bm = overlayMatrix(doc, ui.activeLayerId, ui.frame, tool.id);
      if (bm) g.transform(bm[0], bm[1], bm[2], bm[3], bm[4], bm[5]);
      if (mirrorsOnVector(tool.id)) drawVectorMirrorLines(g, ui.zoom);
      tool.overlay(g, this.ctx);
      g.restore();
    }
    const extra = ctl.getStageOverlays();
    if (extra.length) {
      g.save();
      layerSpace(lc);
      const page = pageCorners(doc.width, doc.height, lc);
      for (const fn of extra) fn(g, ui.zoom, page);
      g.restore();
    }
  }

  private drawPixelGrid(g: CanvasRenderingContext2D, rect: { x: number; y: number; w: number; h: number }, zoom: number, dpr: number): void {
    if (!getViewSettings().pixelGrid) return;
    const { layer } = activeLayer();
    if (!layer || layer.kind !== 'pixel' || layer.pixelSize * zoom < GRID_MIN_CELL) return;
    const { doc } = store().get();
    const cols = Math.ceil(doc.width / layer.pixelSize);
    const rows = Math.ceil(doc.height / layer.pixelSize);
    const lc = canvasLayerCamera();
    if (lc) {
      this.drawPixelGridThroughCamera(g, rect, layer.pixelSize, cols, rows, lc, zoom);
      return;
    }
    const cell = layer.pixelSize * zoom * dpr;
    const W = this.els.overlay.width;
    const H = this.els.overlay.height;
    const i0 = Math.max(0, Math.floor(-rect.x / cell));
    const i1 = Math.min(cols, Math.ceil((W - rect.x) / cell));
    const j0 = Math.max(0, Math.floor(-rect.y / cell));
    const j1 = Math.min(rows, Math.ceil((H - rect.y) / cell));
    const y0 = rect.y + j0 * cell;
    const y1 = rect.y + j1 * cell;
    const x0 = rect.x + i0 * cell;
    const x1 = rect.x + i1 * cell;
    g.save();
    g.beginPath();
    for (let i = i0; i <= i1; i++) {
      const x = Math.round(rect.x + i * cell) + 0.5;
      g.moveTo(x, y0);
      g.lineTo(x, y1);
    }
    for (let j = j0; j <= j1; j++) {
      const y = Math.round(rect.y + j * cell) + 0.5;
      g.moveTo(x0, y);
      g.lineTo(x1, y);
    }
    g.globalAlpha = 0.4;
    g.strokeStyle = cssVar('--faint', '#7d7591');
    g.lineWidth = 1;
    g.stroke();
    g.restore();
  }

  /** The pixel grid when looking through the camera: its lines turn and scale with the picture, so they sit on the cells. */
  private drawPixelGridThroughCamera(g: CanvasRenderingContext2D, rect: { x: number; y: number; w: number; h: number }, ps: number, cols: number, rows: number, m: Mat, zoom: number): void {
    const scale = matrixScale(m);
    if (ps * zoom * scale < GRID_MIN_CELL) return;
    const { doc } = store().get();
    g.save();
    g.beginPath();
    g.rect(rect.x, rect.y, rect.w, rect.h);
    g.clip();
    g.setTransform(rect.w / doc.width, 0, 0, rect.h / doc.height, rect.x, rect.y);
    g.transform(m[0], m[1], m[2], m[3], m[4], m[5]);
    g.beginPath();
    for (let i = 0; i <= cols; i++) {
      g.moveTo(i * ps, 0);
      g.lineTo(i * ps, rows * ps);
    }
    for (let j = 0; j <= rows; j++) {
      g.moveTo(0, j * ps);
      g.lineTo(cols * ps, j * ps);
    }
    g.globalAlpha = 0.4;
    g.strokeStyle = cssVar('--faint', '#7d7591');
    // One device pixel wide whatever the zoom.
    g.lineWidth = 1 / ((rect.w / doc.width) * scale);
    g.stroke();
    g.restore();
  }

  // ---------------------------------------------------------------- cursor

  private currentTool(): Tool | undefined {
    return getTool(this.hoverEraser ? 'eraser' : store().get().ui.tool);
  }

  private updateCursor(): void {
    let c: string;
    if (this.gesture?.kind === 'pan' || this.gesture?.kind === 'turn') c = 'grabbing';
    else if (this.gesture?.kind === 'grab') c = 'grabbing';
    else if (this.grabHover && !this.spaceDown) c = this.grabHover;
    else if (this.spaceDown && this.inside) c = 'grab';
    else if (this.cursorOverride) c = this.cursorOverride;
    else {
      const t = this.currentTool();
      if (t?.id === 'hand') c = 'grab';
      else if (t?.id === 'zoom') c = this.altDown ? 'zoom-out' : 'zoom-in';
      else c = t?.cursor ?? 'crosshair';
    }
    if (this.els.root.style.cursor !== c) this.els.root.style.cursor = c;
  }

  // ---------------------------------------------------------------- pointer input

  private refreshBounds(): void {
    const r = this.els.root.getBoundingClientRect();
    this.bounds.left = r.left;
    this.bounds.top = r.top;
  }

  /** A pointer position on the screen to a position in the canvas layers' own frame (undoes the view's turn and flip). */
  private rel(clientX: number, clientY: number): Pt {
    return windowToBox(getTurn(), this.win.w, this.win.h, clientX - this.bounds.left, clientY - this.bounds.top);
  }

  /** The direction of the pointer from the middle of the window, in degrees (for the Turn drag). */
  private pointerAngle(e: { clientX: number; clientY: number }): number {
    const dx = e.clientX - (this.bounds.left + this.win.w / 2);
    const dy = e.clientY - (this.bounds.top + this.win.h / 2);
    return (Math.atan2(dy, dx) * 180) / Math.PI;
  }

  /** The screen point in stage space. `forTool`: through the picked layer's own camera speed (a layer at another depth). */
  private toDocPoint(e: { clientX: number; clientY: number }, forTool = false): Pt {
    const { zoom, panX, panY } = store().get().ui;
    const q = this.rel(e.clientX, e.clientY);
    const p = screenToDoc({ zoom, panX, panY }, q.x, q.y);
    // Through the camera, the screen shows camera space: tools still work in stage space.
    const cam = forTool ? overlayCamera(this.stageToolNow()) : canvasCamera()?.matrix;
    return cam ? applyMat(invert(cam), p.x, p.y) : p;
  }

  /** Bone, pose, hand and the like work on the stage as a whole, not on the picked layer's art. */
  private stageToolNow(): boolean {
    return STAGE_TOOLS.has(this.gesture?.kind === 'tool' ? this.gesture.tool.id : store().get().ui.tool);
  }

  /** On a layer attached to a bone, tools work on the part's own art where it is at rest. */
  private toLayerPoint(p: Pt): Pt {
    const { doc, ui } = store().get();
    return toLayerSpace(doc, ui.activeLayerId, ui.frame, this.gesture?.kind === 'tool' ? this.gesture.tool.id : ui.tool, p);
  }

  private toPointer(e: PointerEvent, asPress = false): ToolPointer {
    const p = this.toLayerPoint(this.toDocPoint(e, true));
    return {
      x: p.x,
      y: p.y,
      ...penFields(asPress ? { type: 'pointerdown', pointerType: e.pointerType, pressure: e.pressure, buttons: e.buttons, tiltX: e.tiltX, tiltY: e.tiltY, twist: e.twist } : e, getPen().pen),
      shift: e.shiftKey,
      alt: e.altKey,
      mod: e.ctrlKey || e.metaKey,
      button: e.button,
      pointerType: e.pointerType,
      time: e.timeStamp,
    };
  }

  /** Holds on to a pointer so its moves and its release come here. A pointer that is already gone just isn't held. */
  private capture(id: number): void {
    try {
      this.els.root.setPointerCapture(id);
    } catch {
      // not an active pointer any more
    }
  }

  /** A finger went down. True when the canvas has dealt with it (ignored, panning, or part of a pinch). */
  private touchDown(e: PointerEvent): boolean {
    if (this.pen.rejectsTouch(e.timeStamp)) return true;
    const t = getPen().touch;
    this.touches.set(e.pointerId, { x: e.clientX, y: e.clientY });
    const g = this.gesture;
    const touchGesture = !!g && this.touches.has(g.pointerId);
    if (t.twoFingers && this.touches.size === 2 && (!g || touchGesture)) {
      // The first finger may have started a stroke: a second one means this is a pan or zoom, so take it back.
      if (g) this.cancelGesture();
      this.refreshBounds();
      const [i, j] = [...this.touches.keys()];
      const rel = (k: number) => this.rel(this.touches.get(k)!.x, this.touches.get(k)!.y);
      const ui = store().get().ui;
      this.capture(i);
      this.capture(j);
      e.preventDefault();
      this.gesture = { kind: 'pinch', pointerId: i, ids: [i, j], start: { a: rel(i), b: rel(j), view: { zoom: ui.zoom, panX: ui.panX, panY: ui.panY } } };
      this.updateCursor();
      return true;
    }
    if (g || this.touches.size > 1) return true;
    if (t.oneFinger === 'off') return true;
    if (t.oneFinger === 'pan') {
      const ui = store().get().ui;
      e.preventDefault();
      this.capture(e.pointerId);
      this.gesture = { kind: 'pan', pointerId: e.pointerId, startX: e.clientX, startY: e.clientY, panX: ui.panX, panY: ui.panY };
      this.updateCursor();
      return true;
    }
    return false;
  }

  /** The two fingers of a pinch have moved. */
  private pinchMove(g: Extract<Gesture, { kind: 'pinch' }>): void {
    const a = this.touches.get(g.ids[0]);
    const b = this.touches.get(g.ids[1]);
    if (!a || !b) return;
    this.refreshBounds();
    const rel = (p: { x: number; y: number }) => this.rel(p.x, p.y);
    ctl.setView(pinchView(g.start, rel(a), rel(b)), true);
  }

  private onPointerDown = (e: PointerEvent): void => {
    if (e.pointerType === 'pen') {
      markPenSeen();
      penTools.observe(e);
      this.penTime = e.timeStamp;
      this.pen.down(e.timeStamp);
    }
    // Buttons floating over the canvas (the tile banner's Done, the edit bar) get their own click: capturing the
    // pointer here would send the release to the canvas and the click would never happen.
    if (pressesControl(e.target) || heldByOverlay(e)) return;
    if (e.pointerType === 'touch' && this.touchDown(e)) return;
    if (this.gesture) return;
    // Pressing on the canvas is the latest thing you picked, so Properties stops leading with the Clip settings.
    if (tl().clipLead !== null) setTl({ clipLead: null });
    this.penPressed = e.pointerType === 'pen' && e.pressure > 0;
    this.zeroSince = zeroPressSince({ pointerType: e.pointerType, pressure: e.pressure, buttons: e.buttons, time: e.timeStamp });
    this.spaceTap.spoil();
    this.refreshBounds();
    const active = document.activeElement as HTMLElement | null;
    if (active && isTyping(active)) active.blur();
    const ui = store().get().ui;

    // A pen's presses are read through its settings: the eraser end, and what each barrel button does.
    // (Under X11 the eraser end can arrive as a plain pen touch from a second device: see tablet/tool.ts.)
    const meaning = e.pointerType === 'pen' ? meaningOfPress(e, getPen().pen, { eraser: penTools.isEraser(e) }) : null;
    const button = meaning ? meaning.button : e.button;
    const penEraser = !!meaning?.eraser;
    const pick = !!meaning?.pick;
    // Shift and Space together, then drag: turn the view about the middle of the window, in 15 degree steps.
    if (button === 0 && this.spaceDown && e.shiftKey && !penEraser && !pick) {
      e.preventDefault();
      this.capture(e.pointerId);
      this.gesture = { kind: 'turn', pointerId: e.pointerId, from: this.pointerAngle(e), swung: 0, start: getTurn() };
      this.updateCursor();
      return;
    }
    // Alt on a free tool: wait to see whether this is a click (picks a colour, or the tool's own click) or a drag (turns).
    if (!this.altReplay && !penEraser && !pick && altTurnPress({ alt: e.altKey, shift: e.shiftKey, mod: e.ctrlKey || e.metaKey, button, tool: ui.tool, pointerType: e.pointerType })) {
      e.preventDefault();
      this.capture(e.pointerId);
      this.gesture = { kind: 'altwait', pointerId: e.pointerId, down: e, startX: e.clientX, startY: e.clientY };
      return;
    }
    const wantPan = button === 1 || (button === 0 && (this.spaceDown || ui.tool === 'hand') && !penEraser && !pick);
    if (wantPan) {
      e.preventDefault();
      this.capture(e.pointerId);
      this.gesture = { kind: 'pan', pointerId: e.pointerId, startX: e.clientX, startY: e.clientY, panX: ui.panX, panY: ui.panY };
      this.updateCursor();
      return;
    }
    // A right-click paints with Back in the Pixel workspace (the press below checks the tool and the layer).
    const rightClick = button === 2 && !penEraser && paintWellsOn();
    if (button !== 0 && !penEraser && !rightClick) return;
    // A press on another artboard opens it first, so the tool works there.
    ctl.runPointerDownHooks(this.toDocPoint(e), penEraser ? 'eraser' : ui.tool);

    // Handles that work with any tool (vanishing points) come before the tool.
    const grab = !penEraser && !pick && !ui.playing ? ctl.grabAt(this.toDocPoint(e, true), ui.zoom) : null;
    if (grab) {
      e.preventDefault();
      this.capture(e.pointerId);
      this.gesture = { kind: 'grab', pointerId: e.pointerId, grab };
      this.grabPt = this.toDocPoint(e, true);
      grab.down(this.grabPt);
      this.updateCursor();
      this.invalidate(false, true);
      return;
    }

    // A barrel button set to "Pick a colour" picks for as long as it is held, like holding the eyedropper's key.
    let tool = penEraser ? getTool('eraser') : pick ? eyedropperTool : getTool(ui.tool);
    if (!tool) return;
    let layer = activeLayer().layer;
    // Alt held over a painting tool on a pixel layer: this press picks a colour (the tool comes back by itself).
    if (!penEraser && !pick && altPicks(tool.id, layer?.kind, e.altKey)) tool = tempEyedropperTool;
    if (rightClick && (tool === tempEyedropperTool || !rightPaints(tool.id, layer?.kind, 2))) return;
    // Draw anywhere: a stroke of the other kind goes to the other half of this layer's pair, made if it is missing.
    const began = beginStroke(tool);
    if (began.refused) {
      this.ctx.hint(began.refused);
      return;
    }
    layer = activeLayer().layer;
    if (layer && !tool.layers.includes(layer.kind)) {
      const kinds = tool.layers.join(' or ');
      this.ctx.hint(`${tool.label} works on ${kinds} layers. Pick one in the timeline first.`);
      return;
    }
    if (rightClick && !store().get().ui.fillColor) {
      this.ctx.hint('Back is set to none, so there is nothing to right-click paint with. Pick a Back colour first.');
      return;
    }
    e.preventDefault();
    this.capture(e.pointerId);
    let restoreTool: string | null = null;
    if (penEraser && ui.tool !== 'eraser') {
      restoreTool = ui.tool;
      this.selfSwitch = true;
      store().setUi({ tool: 'eraser' });
      this.selfSwitch = false;
    }
    // Back stands in for Paint for this one stroke, and goes back when it ends.
    const swapped = rightClick ? swapPaintBack() : false;
    this.gesture = { kind: 'tool', pointerId: e.pointerId, tool, restoreTool, swapped };
    const ptr = this.toPointer(e);
    this.lastPtr = ptr;
    this.penFilter = null;
    const tp = PEN_TOOLS.includes(tool.id as PenTool) && !pick && !rightClick ? getPen().tools[tool.id as PenTool] : null;
    // A pen modifier (src/penmods) lies over the person's own settings for this stroke; their settings are never changed.
    const filter = tp ? new PenFilter(tp, ui.zoom, { x: ptr.x, y: ptr.y, pressure: ptr.pressure }) : null;
    if (filter?.active) this.penFilter = filter;
    ctl.setHover(null);
    tool.down?.(ptr, this.ctx);
    this.invalidate(false, true);
  };

  private onPointerMove = (e: PointerEvent): void => {
    if (e.pointerType === 'touch' && this.touches.has(e.pointerId)) this.touches.set(e.pointerId, { x: e.clientX, y: e.clientY });
    if (e.pointerType === 'pen') {
      penTools.observe(e);
      this.penTime = e.timeStamp;
      this.pen.seen(e.timeStamp);
      // A pen that is only hovering is not touching, whatever happened to its last release.
      if (e.buttons === 0) this.pen.up(e.timeStamp);
    }
    const g = this.gesture;
    if (g?.kind === 'pinch') {
      this.pinchMove(g);
      return;
    }
    if (g && e.pointerId === g.pointerId && this.releaseWentMissing(g, e)) {
      // The release never came (a button let go outside the window, a tip lifted with a barrel button held): end the
      // stroke where it last was, as a normal release would, then take this move as a hover.
      // A waiting Alt press that never got its release is still a click, so it is carried out rather than lost.
      this.finishGesture(g, g.kind === 'altwait' ? e : null);
      this.onPointerMove(e);
      return;
    }
    if (!g) {
      if (e.buttons !== 0 && e.pointerType !== 'pen') return;
      if (e.pointerType === 'touch') return;
      this.inside = true;
      this.hoverEraser = e.pointerType === 'pen' && getPen().pen.eraserEnd && ((e.buttons & 32) !== 0 || penTools.isEraser(e));
      if (e.pointerType === 'pen') noticePen();
      this.refreshBounds();
      this.altDown = e.altKey;
      const ui = store().get().ui;
      if (ui.playing) return;
      const ptr = this.toPointer(e);
      ctl.setHover({ x: ptr.x, y: ptr.y }, e.pointerType === 'pen' ? { tiltX: ptr.tiltX, tiltY: ptr.tiltY, eraser: this.hoverEraser } : null);
      const hg = ctl.grabAt(this.toDocPoint(e, true), ui.zoom);
      this.grabHover = hg ? (hg.cursor ?? 'move') : null;
      const tool = this.currentTool();
      tool?.hover?.(ptr, this.ctx);
      this.updateCursor();
      if (tool?.overlay) this.invalidate(false, true);
      return;
    }
    if (e.pointerId !== g.pointerId) return;
    if (g.kind === 'grab') {
      this.grabPt = this.toDocPoint(e, true);
      g.grab.move(this.grabPt, e.shiftKey);
      this.invalidate(false, true);
      return;
    }
    if (g.kind === 'altwait') {
      // Not yet a drag: the first move past the small distance makes it one, turning from where the pointer is now.
      if (altPressMoved('waiting', e.clientX - g.startX, e.clientY - g.startY, e.pointerType) === 'turning') {
        this.gesture = { kind: 'turn', pointerId: g.pointerId, from: this.pointerAngle(e), swung: 0, start: getTurn() };
        this.updateCursor();
      }
      return;
    }
    if (g.kind === 'turn') {
      // A mirrored view turns the other way on screen, so the drag reverses to keep the page following the pointer.
      // Any angle, settling straight near a quarter turn; Shift while dragging gives 15 degree steps instead.
      const now = this.pointerAngle(e);
      g.swung += turnAngleFor(g.from, now);
      g.from = now;
      setTurn({ angle: dragAngle(g.start.angle, g.swung, g.start.flip, e.shiftKey), flip: g.start.flip });
      return;
    }
    if (g.kind === 'pan') {
      const d = unturnVector(getTurn(), e.clientX - g.startX, e.clientY - g.startY);
      ctl.setView({ zoom: store().get().ui.zoom, panX: g.panX + d.x, panY: g.panY + d.y }, true);
      return;
    }
    if (perf) perf.pending.push(e.timeStamp);
    const list = typeof e.getCoalescedEvents === 'function' ? e.getCoalescedEvents() : [];
    const events = list.length ? list : [e];
    let ptr = this.lastPtr!;
    for (const ce of events) {
      const z = settlingZero({ pointerType: ce.pointerType, pressure: ce.pressure, buttons: ce.buttons, time: ce.timeStamp }, this.zeroSince);
      this.zeroSince = z.zeroSince;
      ptr = this.steady(this.toPointer(ce, z.settling));
      g.tool.move?.(ptr, this.ctx);
    }
    this.lastPtr = ptr;
    // The pen's predicted path draws ahead of the line for less lag, but not when the stabilizer holds the brush back.
    const pred = !this.penFilter && typeof e.getPredictedEvents === 'function' ? e.getPredictedEvents() : [];
    ctl.setPredicted(pred.map((pe) => this.toLayerPoint(this.toDocPoint(pe, true))));
    this.invalidate(false, true);
  };

  /** The pointer sample as the stabilizer's brush sees it (unchanged when the stabilizer is off). */
  private steady(p: ToolPointer): ToolPointer {
    if (!this.penFilter) return p;
    const s = this.penFilter.push({ x: p.x, y: p.y, pressure: p.pressure });
    return { ...p, x: s.x, y: s.y, pressure: s.pressure };
  }

  private onPointerUp = (e: PointerEvent): void => {
    if (e.pointerType === 'pen') {
      this.penTime = e.timeStamp;
      this.pen.up(e.timeStamp);
      noticePen();
    }
    if (e.pointerType === 'touch') this.touches.delete(e.pointerId);
    const g = this.gesture;
    if (g?.kind === 'pinch' && g.ids.includes(e.pointerId)) {
      this.endPinch(g);
      return;
    }
    if (!g || g.kind === 'pinch' || e.pointerId !== g.pointerId) return;
    this.finishGesture(g, e);
  };

  /**
   * Ends the open gesture the way a release does, so what was drawn is kept. `e` is the release; without one (the
   * release never came) the stroke ends where the last sample was.
   */
  private finishGesture(g: Exclude<Gesture, { kind: 'pinch' }>, e: PointerEvent | null): void {
    if (this.els.root.hasPointerCapture?.(g.pointerId)) this.els.root.releasePointerCapture(g.pointerId);
    this.gesture = null;
    if (g.kind === 'tool') {
      ctl.setPredicted([]);
      // A lifted pen reports no pressure, so the last real sample's pen fields stand for it.
      const last = this.lastPtr;
      const raw = e ? this.toPointer(e) : last;
      const up = raw && last ? liftPointer(raw, last, !e || e.pointerType === 'pen') : raw;
      if (up) {
        let lift = up;
        if (this.penFilter) {
          // The brush walks the rest of the way to where the pen lifted.
          const end = this.penFilter.finish({ x: up.x, y: up.y, pressure: up.pressure });
          for (const s of end.before) g.tool.move?.({ ...up, x: s.x, y: s.y, pressure: s.pressure }, this.ctx);
          lift = { ...up, x: end.last.x, y: end.last.y };
        }
        g.tool.up?.(lift, this.ctx);
      } else g.tool.cancel?.(this.ctx);
      this.penFilter = null;
      this.restoreTool(g);
    } else if (g.kind === 'altwait') {
      // Let go without moving far: not a turn after all, so the press is made as the tool would have taken it (a pick
      // on a pixel layer). A press that is cancelled or loses the pointer (no release) does nothing.
      if (e && altPressReleased('waiting') === 'pick') this.replayAltPress(g, e);
    } else if (g.kind === 'grab') {
      const at = e ? this.toDocPoint(e, true) : this.grabPt;
      if (at) g.grab.up(at);
      else g.grab.cancel?.();
    }
    this.lastPtr = null;
    this.grabPt = null;
    this.updateCursor();
    this.invalidate(false, true);
  }

  /** Makes a waiting Alt press as the plain press it was: down at the first point, up at the release. */
  private replayAltPress(g: Extract<Gesture, { kind: 'altwait' }>, up: PointerEvent): void {
    this.altReplay = true;
    try {
      this.onPointerDown(g.down);
      const made = this.gesture as Gesture | null;
      if (made && made.kind !== 'pinch') this.finishGesture(made, up);
    } finally {
      this.altReplay = false;
    }
  }

  /** A move with no release before it: the button is no longer down, or a pen's tip has lifted but a barrel button is held. */
  private releaseWentMissing(g: Exclude<Gesture, { kind: 'pinch' }>, e: PointerEvent): boolean {
    const r = releaseWentMissing(e, this.penPressed, g.kind === 'tool' && !!g.tool.hoverDrag);
    this.penPressed = r.penPressed;
    return r.missing;
  }

  /** The pointer's capture went away with no release (the page lost it): the gesture it held is over. */
  private onLostCapture = (e: PointerEvent): void => {
    const g = this.gesture;
    if (!g) return;
    if (g.kind === 'pinch') {
      if (g.ids.includes(e.pointerId)) this.endPinch(g);
      return;
    }
    if (e.pointerId !== g.pointerId) return;
    if (e.pointerType === 'pen') this.pen.up(this.penTime);
    this.finishGesture(g, null);
  };

  /** The window lost focus mid-gesture: a release may never be seen, so end whatever is held and forget fingers and the pen. */
  private endLostPointers(): void {
    const g = this.gesture;
    this.touches.clear();
    this.pen.up(this.penTime);
    if (!g) return;
    if (g.kind === 'pinch') this.endPinch(g);
    else this.finishGesture(g, null);
  }

  private endPinch(g: Extract<Gesture, { kind: 'pinch' }>): void {
    for (const id of g.ids) if (this.els.root.hasPointerCapture?.(id)) this.els.root.releasePointerCapture(id);
    this.gesture = null;
    this.updateCursor();
  }

  private onPointerCancel = (e: PointerEvent): void => {
    if (e.pointerType === 'touch') this.touches.delete(e.pointerId);
    if (e.pointerType === 'pen') {
      this.penTime = e.timeStamp;
      this.pen.up(e.timeStamp);
    }
    const g = this.gesture;
    if (g?.kind === 'pinch' && g.ids.includes(e.pointerId)) this.endPinch(g);
    else if (g && e.pointerId === g.pointerId) this.cancelGesture();
  };

  private restoreTool(g: Gesture): void {
    if (g.kind === 'tool' && g.swapped) swapPaintBack();
    if (g.kind === 'tool' && g.restoreTool) {
      this.selfSwitch = true;
      store().setUi({ tool: g.restoreTool });
      this.selfSwitch = false;
    }
  }

  cancelGesture(): void {
    const g = this.gesture;
    if (!g) return;
    this.gesture = null;
    this.penFilter = null;
    if (this.els.root.hasPointerCapture?.(g.pointerId)) this.els.root.releasePointerCapture(g.pointerId);
    if (g.kind === 'grab') g.grab.cancel?.();
    if (g.kind === 'tool') {
      g.tool.cancel?.(this.ctx);
      ctl.setPredicted([]);
      ctl.setLive(null);
      this.restoreTool(g);
      // A layer made for a stroke that was called off goes too, as if it never happened.
      store().endJoin();
    }
    this.lastPtr = null;
    this.updateCursor();
    this.invalidate(true, true);
  }

  // ---------------------------------------------------------------- wheel and keys

  /** Watches the run of wheel events, to tell a mouse wheel from a pinch. */
  private wheelStream = new WheelStream(sharedNotch());

  private onWheel = (e: WheelEvent): void => {
    e.preventDefault();
    this.refreshBounds();
    const { x: sx, y: sy } = this.rel(e.clientX, e.clientY);
    const v = { zoom: store().get().ui.zoom, panX: store().get().ui.panX, panY: store().get().ui.panY };
    const intent = wheelIntent(e, currentChoice<WheelMode>('canvas.wheel'), currentChoice<WheelCtrl>('canvas.wheelCtrl'));
    if (intent.kind === 'zoom') {
      const speed = ZOOM_SPEED_SCALE[currentChoice<ZoomSpeed>('canvas.zoomSpeed')];
      const read = this.wheelStream.read(e, e.timeStamp, { step: intent.step, dpr: window.devicePixelRatio, speed });
      ctl.setView(zoomAbout(v, v.zoom * read.factor, sx, sy));
    } else {
      const d = unturnVector(getTurn(), intent.dx, intent.dy);
      ctl.setView({ zoom: v.zoom, panX: v.panX - d.x, panY: v.panY - d.y });
    }
  };

  private onPinch = (factor: number, clientX: number, clientY: number): void => {
    this.refreshBounds();
    const v = { zoom: store().get().ui.zoom, panX: store().get().ui.panX, panY: store().get().ui.panY };
    const q = this.rel(clientX, clientY);
    ctl.setView(zoomAbout(v, v.zoom * factor, q.x, q.y));
  };

  private onKeyDown = (e: KeyboardEvent): void => {
    if (e.key === 'Alt') this.altDown = true;
    if (e.key === 'Escape' && this.gesture) {
      e.preventDefault();
      e.stopPropagation();
      this.cancelGesture();
      return;
    }
    if (isTyping(e.target)) return;
    if (e.code === 'Space' && !e.ctrlKey && !e.metaKey && !e.altKey && (this.inside || this.gesture)) {
      // Holding Space turns any drag into a pan, so it must not also reach the shortcuts (or scroll something).
      e.preventDefault();
      e.stopPropagation();
      if (!this.spaceDown) {
        this.spaceDown = true;
        this.spaceTap.press(performance.now());
        this.updateCursor();
      }
      return;
    }
    if (this.spaceDown && !['Shift', 'Alt', 'Control', 'Meta'].includes(e.key)) this.spaceTap.spoil();
    // The chosen tool gets first go at a key between gestures (Enter finishes a pen path), unless a focused control
    // wants it.
    if (!this.gesture && !this.spaceDown && !controlWantsKey(e.target, e) && !anyOverlayOpen()) {
      const tool = this.currentTool();
      if (tool?.onKey?.(e, this.ctx)) {
        e.preventDefault();
        e.stopPropagation();
        this.invalidate(false, true);
        return;
      }
    }
    this.modifiersChanged(e);
  };

  private onKeyUp = (e: KeyboardEvent): void => {
    if (e.key === 'Alt') this.altDown = false;
    if (e.code === 'Space' && this.spaceDown) {
      this.spaceDown = false;
      e.preventDefault();
      e.stopPropagation();
      this.updateCursor();
      if (this.spaceTap.release(performance.now()) && !this.gesture) this.onSpaceTap();
      return;
    }
    this.modifiersChanged(e);
  };

  /** A quick tap of Space: plays or pauses, if that's what the person wants (asked the first time). */
  private onSpaceTap(): void {
    withChoice<SpaceTapMode>('canvas.spaceTap', (v) => {
      if (v === 'play') void getCommand('timeline.play')?.run();
    });
  }

  /** Pressing Shift or Alt mid-drag changes the result (constrain, from centre) without the pointer moving. */
  private modifiersChanged(e: KeyboardEvent): void {
    const g = this.gesture;
    if (g?.kind !== 'tool' || !this.lastPtr || !['Shift', 'Alt', 'Control', 'Meta'].includes(e.key)) {
      this.updateCursor();
      return;
    }
    const ptr = { ...this.lastPtr, shift: e.shiftKey, alt: e.altKey, mod: e.ctrlKey || e.metaKey };
    this.lastPtr = ptr;
    g.tool.move?.(ptr, this.ctx);
    this.invalidate(false, true);
    this.updateCursor();
  }
}

/** The page's four corners in the space a camera matrix leads to (the page's own corners with no matrix). */
function pageCorners(w: number, h: number, m: Mat | null): Pt[] {
  const inv = m ? invert(m) : null;
  return [
    { x: 0, y: 0 },
    { x: w, y: 0 },
    { x: w, y: h },
    { x: 0, y: h },
  ].map((p) => (inv ? applyMat(inv, p.x, p.y) : p));
}

/** The camera's view on the playhead's frame, as stage-space corners (for the pasteboard), when it's on. */
function cameraFrameNow(): { x: number; y: number }[] | undefined {
  const s = store().get();
  const cam = stageCamera(s.doc);
  const v = cam?.visible ? currentView(s) : undefined;
  return v ? cameraFrameCorners(s.doc, v) : undefined;
}
