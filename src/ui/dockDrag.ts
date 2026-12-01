// Dragging in the dock, with the pointer (not the browser's drag and drop) so a tab can be carried out over the canvas
// to become a window, a window can be carried back, and the tool rail can be put on any edge. What is under the pointer
// tells what letting go would do; the views mark those places with data attributes:
//   data-dock-strip + data-dock-zone / data-dock-float   a tab bar (the rail too): drop between its tabs
//   data-dock-tab, data-dock-tabs, data-dock-axis        its tabs, their order, and which way they run
//   data-dock-area + data-dock-zone / data-dock-float    a whole zone or window: drop at the end of its tabs
//   data-dock-group, data-dock-groups, data-dock-stack    which stacked group of a zone it is, how many there are, and
//                                                         which way they stack: the edges of a group make a new one
//   data-dock-edge                                        the drop bands over the canvas edges while dragging
import { dock, flushDock, setLock, moveFloatTo, panelTitle, placePanel, placeTools, setFloatWindowBox } from './dock';
import { FLOAT_MIN, floatTitle, MAX_GROUPS, type DockZone, type DropTarget, type FloatWin, type ToolsPlace } from './dockModel';
import { dragging } from './dockShared';
import { createStore } from './mini';
import type { Doing } from './dockLock';
import { lastDrag, panelsLocked, railLocked, refuse, teachLock } from './lockState';
import { inRailEdge, railCorner, railDropAt, railDropNote, settleRail, type Box, type RailDrop, type RailGeometry } from './railDrop';

export interface DragState {
  kind: 'panel' | 'group' | 'tools';
  /** The panels being carried (the tool rail carries none). */
  panels: string[];
  label: string;
  x: number;
  y: number;
  /** What letting go would do. Null: nothing (a window being moved over open canvas, say). */
  target: DropTarget | null;
  /** For the tool rail: the edge it would dock on, or 'float'. */
  toolsAt?: ToolsPlace;
  /** For the tool rail: what letting go would do, and the side it was on when picked up (null: floating). */
  rail?: { drop: RailDrop; home: DockZone | null };
}

export const dragState = createStore<DragState | null>(null);

const THRESHOLD = 5;

export const ZONE_WORDS: Record<DockZone, string> = { left: 'on the left', right: 'on the right', bottom: 'at the bottom', top: 'at the top' };
export const ZONE_NAMES: Record<DockZone, string> = { left: 'Left side', right: 'Right side', bottom: 'Bottom', top: 'Top' };

type Hit = { edges?: boolean; strips?: boolean; areas?: boolean; exclude?: string };

export interface Rect {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

/** A zone's group or a window, as a drop sees it. */
export type PlaceAt = { zone: DockZone; group?: number } | { float: string };

/** A tab bar as a drop sees it: where it is, its tabs in order, which way they run, and where each drawn tab sits. */
export interface StripInfo {
  at: PlaceAt;
  tabs: string[];
  vertical: boolean;
  drawn: { id: string; rect: Rect }[];
}

/** A whole zone group or window as a drop sees it. `group` and `groups` are only given for a zone's groups. */
export interface AreaInfo {
  at: PlaceAt;
  group?: number;
  groups?: number;
  /** The groups of the zone stack side by side (the bottom and top). */
  across?: boolean;
  rect: Rect;
  /** The group's own tab bar when it runs along the top of the body (it sits outside the body: the band starts under it). */
  stripRect?: Rect;
}

/** One thing under the pointer, topmost first (what the page gives as the elements at a point, each with what it is part of). */
export interface HitEl {
  /** The window it is inside (a drop never lands on the window being carried). */
  inFloat?: string;
  edge?: DockZone;
  strip?: StripInfo;
  area?: AreaInfo;
}

/** What dropping at a point would do, from what is under it (topmost first): onto an edge band, between a bar's tabs, onto a zone or window, or a new window. */
export function targetAtEls(els: HitEl[], x: number, y: number, hit: Hit = { edges: true, strips: true, areas: true }): DropTarget {
  for (const h of els) {
    if (hit.exclude && h.inFloat === hit.exclude) continue;
    if (hit.edges && h.edge) return { zone: h.edge };
    if (hit.strips && h.strip) return { ...h.strip.at, index: indexInStrip(h.strip, x, y) };
    if (hit.areas && h.area) {
      const a = h.area;
      return 'zone' in a.at ? splitHit(a, a.at, x, y) : a.at;
    }
  }
  return { newFloat: { x: x - 60, y: y - 14 } };
}

/** What dropping at a screen point would do (the page's elements at that point, read into `targetAtEls`). */
export function targetAt(x: number, y: number, hit: Hit = { edges: true, strips: true, areas: true }): DropTarget {
  const els = typeof document.elementsFromPoint === 'function' ? document.elementsFromPoint(x, y) : [];
  const found: HitEl[] = [];
  for (const el of els) {
    const h = el as HTMLElement;
    const entry: HitEl = {};
    const fl = h.closest?.('[data-float-id]') as HTMLElement | null;
    if (fl?.dataset.floatId) entry.inFloat = fl.dataset.floatId;
    if (h.dataset?.dockEdge) entry.edge = h.dataset.dockEdge as DockZone;
    const strip = h.closest?.('[data-dock-strip]') as HTMLElement | null;
    const sat = strip ? placeOfEl(strip) : null;
    if (strip && sat) entry.strip = stripInfo(strip, sat);
    const area = h.closest?.('[data-dock-area]') as HTMLElement | null;
    const aat = area ? placeOfEl(area) : null;
    if (area && aat) entry.area = areaInfo(area, aat);
    found.push(entry);
  }
  return targetAtEls(found, x, y, hit);
}

const rectOf = (el: Element): Rect => {
  const r = el.getBoundingClientRect();
  return { left: r.left, top: r.top, right: r.right, bottom: r.bottom };
};

function stripInfo(strip: HTMLElement, at: PlaceAt): StripInfo {
  return { at, tabs: (strip.dataset.dockTabs ?? '').split(',').filter(Boolean), vertical: strip.dataset.dockAxis === 'y', drawn: [...strip.querySelectorAll<HTMLElement>('[data-dock-tab]')].map((t) => ({ id: t.dataset.dockTab!, rect: rectOf(t) })) };
}

function areaInfo(area: HTMLElement, at: PlaceAt): AreaInfo {
  const strip = area.querySelector<HTMLElement>('[data-dock-strip]');
  return {
    at,
    ...(area.dataset.dockGroup !== undefined ? { group: Number(area.dataset.dockGroup) } : {}),
    ...(area.dataset.dockGroups !== undefined ? { groups: Number(area.dataset.dockGroups) } : {}),
    across: area.dataset.dockStack === 'x',
    rect: rectOf(area),
    ...(strip && strip.dataset.dockAxis === 'x' ? { stripRect: rectOf(strip) } : {}),
  };
}

function placeOfEl(el: HTMLElement): PlaceAt | null {
  if (el.dataset.dockZone) return { zone: el.dataset.dockZone as DockZone, ...(Number(el.dataset.dockGroup) > 0 ? { group: Number(el.dataset.dockGroup) } : {}) };
  if (el.dataset.dockFloat && dock.get().layout.floats.some((f) => f.id === el.dataset.dockFloat)) return { float: el.dataset.dockFloat };
  return null;
}

/**
 * Over a group's body: the middle joins its tabs, and the edge toward the stack's ends (the top or bottom of a side
 * zone's group, the left or right of a top or bottom zone's) would make a new group there instead.
 */
export function splitHit(area: AreaInfo, t: { zone: DockZone; group?: number }, x: number, y: number): DropTarget {
  if (area.group === undefined || (area.groups ?? 1) >= MAX_GROUPS) return t;
  const r = area.rect;
  const across = !!area.across;
  // A tab bar along the top sits outside the body: the band starts under it.
  const sr = !across && area.stripRect ? area.stripRect : null;
  const from = across ? r.left : sr ? Math.max(r.top, sr.bottom) : r.top;
  const to = across ? r.right : r.bottom;
  const size = to - from;
  if (size < 90) return t;
  const band = Math.max(24, Math.min(56, size * 0.2));
  const at = across ? x : y;
  if (at < from + band) return { ...t, split: 'before' };
  if (at > to - band) return { ...t, split: 'after' };
  return t;
}

/** The place among a bar's tabs a drop at (x, y) would take, counting tabs that don't fit and so aren't drawn. */
export function indexInStrip(strip: StripInfo, x: number, y: number): number {
  const all = strip.tabs;
  for (const t of strip.drawn) {
    const r = t.rect;
    if (strip.vertical ? y < r.top + (r.bottom - r.top) / 2 : x < r.left + (r.right - r.left) / 2) {
      const i = all.indexOf(t.id);
      return i < 0 ? 0 : i;
    }
  }
  return all.length;
}

/**
 * Where in a tab bar the current drop would land: its tab position, or null when the drag isn't headed for this zone or
 * window. A drop on the area rather than the tab bar goes to the end.
 */
export function dropIndexFor(d: DragState | null, at: { zone: DockZone; group?: number } | { float: string }, len: number): number | null {
  const t = d?.target;
  if (!t || 'newFloat' in t) return null;
  if ('zone' in at ? !('zone' in t && t.zone === at.zone && (t.group ?? 0) === (at.group ?? 0) && !t.split) : !('float' in t && t.float === at.float)) return null;
  return t.index ?? len;
}

/** Which edge of a group the current drop would make a new group at, or null. */
export function splitFor(d: DragState | null, at: { zone: DockZone; group?: number }): 'before' | 'after' | null {
  const t = d?.target;
  return t && 'zone' in t && t.split && t.zone === at.zone && (t.group ?? 0) === (at.group ?? 0) ? t.split : null;
}

/** Words for where a split drop puts the new group. */
export const SPLIT_WORDS: Record<DockZone, { before: string; after: string }> = {
  left: { before: 'above', after: 'below' },
  right: { before: 'above', after: 'below' },
  top: { before: 'to the left', after: 'to the right' },
  bottom: { before: 'to the left', after: 'to the right' },
};

/** Stops the click that would follow a drag from also pressing the thing that was dragged. */
function swallowClick(): void {
  const stop = (e: Event) => {
    e.stopPropagation();
    e.preventDefault();
  };
  window.addEventListener('click', stop, { capture: true, once: true });
  setTimeout(() => window.removeEventListener('click', stop, true), 0);
}

/** Runs a pointer drag: `move` for each move once it has gone past a few pixels, `end` when it lets go (or Escape: ok false). */
export function run(e: React.PointerEvent, move: (ev: PointerEvent) => void, end: (ev: PointerEvent, ok: boolean) => void, start?: () => void): void {
  if (e.button !== 0) return;
  const x0 = e.clientX;
  const y0 = e.clientY;
  const t0 = Date.now();
  let moving = false;
  let px = 0;
  const onMove = (ev: PointerEvent) => {
    px = Math.max(px, Math.hypot(ev.clientX - x0, ev.clientY - y0));
    if (!moving) {
      if (px < THRESHOLD) return;
      moving = true;
      document.body.classList.add('dock-dragging');
      start?.();
    }
    move(ev);
  };
  const finish = (ev: PointerEvent, ok: boolean) => {
    window.removeEventListener('pointermove', onMove);
    window.removeEventListener('pointerup', onUp);
    window.removeEventListener('pointercancel', onCancel);
    window.removeEventListener('keydown', onKey, true);
    document.body.classList.remove('dock-dragging');
    if (!moving) return;
    swallowClick();
    lastDrag.ms = Date.now() - t0;
    lastDrag.px = px;
    end(ev, ok);
  };
  const onUp = (ev: PointerEvent) => finish(ev, true);
  const onCancel = (ev: PointerEvent) => finish(ev, false);
  const onKey = (ev: KeyboardEvent) => {
    if (ev.key !== 'Escape') return;
    ev.stopPropagation();
    ev.preventDefault();
    finish(new PointerEvent('pointercancel'), false);
  };
  window.addEventListener('pointermove', onMove);
  window.addEventListener('pointerup', onUp);
  window.addEventListener('pointercancel', onCancel);
  window.addEventListener('keydown', onKey, true);
}

/** Pointer down on a panel's tab, rail item or section name: dragging it moves the panel; a plain click still presses it. */
export function startPanelDrag(e: React.PointerEvent, id: string): void {
  if (panelsLocked()) return refuseDrag(e, 'panels');
  const label = panelTitle(id);
  run(
    e,
    (ev) => dragState.set({ kind: 'panel', panels: [id], label, x: ev.clientX, y: ev.clientY, target: targetAt(ev.clientX, ev.clientY) }),
    (_ev, ok) => {
      const d = dragState.get();
      dragState.set(null);
      dragging.set(null);
      if (ok && d?.target) {
        placePanel(id, d.target);
        teachLock('panels', () => setLock('panels', true));
      }
    },
    () => dragging.set(id),
  );
}

/**
 * Pointer down on a window's title bar: dragging moves the window. Over an edge band or a tab bar, letting go docks the
 * whole window's panels there; anywhere else it stays where it was put.
 */
export function startFloatDrag(e: React.PointerEvent, f: FloatWin): void {
  if (panelsLocked()) return refuseDrag(e, 'panels');
  const ox = e.clientX - f.x;
  const oy = e.clientY - f.y;
  const from = { x: f.x, y: f.y };
  run(
    e,
    (ev) => {
      setFloatWindowBox(f.id, clampPos(ev.clientX - ox, ev.clientY - oy, f.w));
      const t = targetAt(ev.clientX, ev.clientY, { edges: true, strips: true, areas: true, exclude: f.id });
      const l = dock.get().layout;
      dragState.set({ kind: 'group', panels: f.tabs, label: floatTitle(l, f, panelTitle), x: ev.clientX, y: ev.clientY, target: 'newFloat' in t ? null : t });
    },
    (_ev, ok) => {
      const d = dragState.get();
      dragState.set(null);
      if (!ok) {
        setFloatWindowBox(f.id, from);
        return;
      }
      if (d?.target) moveFloatTo(f.id, d.target);
      else flushDock();
    },
  );
}

/** Where a window dragged by its title bar goes: kept on the screen, with a strip of the bar still in reach. */
export const clampPosIn = (x: number, y: number, w: number, win: { w: number; h: number }) => ({ x: Math.max(0, Math.min(Math.round(x), win.w - Math.min(w, 120))), y: Math.max(0, Math.min(Math.round(y), win.h - 36)) });
const clampPos = (x: number, y: number, w: number) => clampPosIn(x, y, w, { w: window.innerWidth, h: window.innerHeight });

// Nothing in the dock moves while these say so (the lock, see lockState.ts); every drag and nudge here asks first.
export { panelsLocked, railLocked };

/** A press on something that is locked: carrying it past a few pixels says why it won't go. A plain click goes on as it was. */
export function refuseDrag(e: React.PointerEvent, kind: 'tools' | 'panels', doing: Doing = 'move'): void {
  if (e.button !== 0) return;
  const x0 = e.clientX;
  const y0 = e.clientY;
  const off = () => {
    window.removeEventListener('pointermove', move);
    window.removeEventListener('pointerup', off);
    window.removeEventListener('pointercancel', off);
  };
  const move = (ev: PointerEvent) => {
    if (Math.hypot(ev.clientX - x0, ev.clientY - y0) < THRESHOLD) return;
    off();
    refuse(kind, doing);
  };
  window.addEventListener('pointermove', move);
  window.addEventListener('pointerup', off);
  window.addEventListener('pointercancel', off);
}

/** The three boxes the rail's drop rules read, from the page (the work area, the middle column, the canvas). */
export function railGeometry(): RailGeometry | null {
  const rect = (sel: string): Box | null => {
    const r = document.querySelector(sel)?.getBoundingClientRect();
    return r ? { left: r.left, top: r.top, right: r.right, bottom: r.bottom } : null;
  };
  const body = rect('.ui-body');
  const center = rect('.ui-center');
  const canvas = rect('.ui-canvas');
  return body && center && canvas ? { body, center, canvas } : null;
}

/**
 * Pointer down on the tool rail's grip. The rail leaves its place as soon as it's carried and follows the pointer as a
 * small window. The four edges of the work area are bands to dock on (the side it came from says "as it was"), the
 * canvas floats it where it is let go, and anywhere else, or Escape, puts it back exactly where it was picked up.
 * The width edge of a docked rail belongs to the width: a press there never starts this.
 */
export function startToolsDrag(e: React.PointerEvent, grab: { x: number; y: number }): void {
  const was = dock.get().layout.tools;
  const nav = (e.currentTarget as HTMLElement).closest('nav')?.getBoundingClientRect();
  if (nav && inRailEdge(e.clientX, nav, was.place)) return;
  if (railLocked()) return refuseDrag(e, 'tools');
  if (document.body.classList.contains('ui-resizing')) return;
  const home: DockZone | null = was.place === 'float' ? (was.home ?? null) : was.place;
  let drop: RailDrop = null;
  let at = { x: was.x, y: was.y };
  run(
    e,
    (ev) => {
      at = railCorner(ev.clientX, ev.clientY, grab, { w: window.innerWidth, h: window.innerHeight });
      placeTools('float', at, false);
      const g = railGeometry();
      drop = g ? railDropAt(ev.clientX, ev.clientY, g) : null;
      dragState.set({ kind: 'tools', panels: [], label: 'Tools', x: ev.clientX, y: ev.clientY, target: null, toolsAt: drop && 'dock' in drop ? drop.dock : 'float', rail: { drop, home } });
    },
    (_ev, ok) => {
      dragState.set(null);
      const end = settleRail(ok, drop, was, at);
      if (end.place === 'float') placeTools('float', end.at ?? at);
      else placeTools(end.place);
      if (end.place !== was.place || (end.place === 'float' && ok && drop)) teachLock('tools', () => setLock('tools', true));
    },
  );
}

/** Moves the floating tool rail with the arrow keys (the grip is a button). */
export function nudgeTools(dx: number, dy: number): void {
  if (railLocked()) return refuse('tools', 'move');
  const t = dock.get().layout.tools;
  placeTools('float', { x: Math.max(0, t.x + dx), y: Math.max(0, t.y + dy) });
}

/** A window's box after an edge or corner was pulled by (dx, dy). `edge` says which sides move ('n', 'e', 's', 'w' and pairs). */
export function resizedBox(f: { x: number; y: number; w: number; h: number }, edge: string, dx: number, dy: number, win: { w: number; h: number }): { x: number; y: number; w: number; h: number } {
  const MIN = FLOAT_MIN;
  let { x, y, w, h } = f;
  if (edge.includes('e')) w = Math.max(MIN.w, f.w + dx);
  if (edge.includes('s')) h = Math.max(MIN.h, f.h + dy);
  if (edge.includes('w')) {
    w = Math.max(MIN.w, f.w - dx);
    x = f.x + f.w - w;
  }
  if (edge.includes('n')) {
    h = Math.max(MIN.h, f.h - dy);
    y = f.y + f.h - h;
  }
  return { x: Math.round(x), y: Math.round(Math.max(0, y)), w: Math.round(Math.min(w, win.w)), h: Math.round(Math.min(h, win.h)) };
}

/** Resizes a window from one of its edges or corners. `edge` says which sides move ('n', 'e', 's', 'w' and pairs). */
export function startFloatResize(e: React.PointerEvent, f: FloatWin, edge: string): void {
  if (e.button !== 0) return;
  if (panelsLocked()) return refuseDrag(e, 'panels', 'size');
  e.preventDefault();
  e.stopPropagation();
  const x0 = e.clientX;
  const y0 = e.clientY;
  document.body.classList.add('dock-dragging');
  const move = (ev: PointerEvent) => {
    setFloatWindowBox(f.id, resizedBox(f, edge, ev.clientX - x0, ev.clientY - y0, { w: window.innerWidth, h: window.innerHeight }));
  };
  const up = () => {
    window.removeEventListener('pointermove', move);
    window.removeEventListener('pointerup', up);
    document.body.classList.remove('dock-dragging');
    flushDock();
  };
  window.addEventListener('pointermove', move);
  window.addEventListener('pointerup', up);
}

/** Words for the chip that follows the pointer. */
export function dropNote(d: DragState): string {
  if (d.kind === 'tools') return d.rail ? railDropNote(d.rail.drop, d.rail.home) : 'floating';
  const t = d.target;
  if (!t) return d.kind === 'group' ? 'drop on an edge or a tab bar to dock it' : '';
  if ('newFloat' in t) return 'new window';
  if ('zone' in t) return t.split ? `new group ${SPLIT_WORDS[t.zone][t.split]}` : `dock ${ZONE_WORDS[t.zone]}`;
  const f = dock.get().layout.floats.find((x) => x.id === t.float);
  return f ? `into ${floatTitle(dock.get().layout, f, panelTitle)}` : 'into that window';
}
