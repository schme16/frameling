// A drop-down is as wide as its longest answer, so it doesn't change size when you pick another. The browser did this for
// itself until the lists became themed (renderer/theme.css, base-select), which sizes the box to the picked answer. This
// measures the longest answer and hands the width to the CSS as --fit-w. Chromium's own box was the words plus 20.7px for the
// arrow and its room, on top of the box's padding and border.
export const ARROW_ROOM = 20.7;

/** The box width for answers of these widths (in px): the longest, the arrow and its room, and the box's own padding and border. */
export function widthFor(answers: number[], boxExtras: number): number {
  const longest = answers.reduce((m, w) => (w > m ? w : m), 0);
  return Math.round((longest + boxExtras + ARROW_ROOM) * 10) / 10;
}

let ctx: CanvasRenderingContext2D | null = null;

/** The width a drop-down needs to show its longest answer: words, arrow, padding and border. */
export function fitWidth(select: HTMLSelectElement): number {
  return measure(select).width;
}

/** The width a drop-down needs, and the room its box leaves after the words (the arrow sits in that room). */
function measure(select: HTMLSelectElement): { width: number; padEnd: number } {
  const c = (ctx ??= document.createElement('canvas').getContext('2d'));
  if (!c) return { width: 0, padEnd: 8 };
  const cs = getComputedStyle(select);
  c.font = `${cs.fontStyle} ${cs.fontWeight} ${cs.fontSize} ${cs.fontFamily}`;
  const answers = Array.from(select.options, (o) => c.measureText(o.text).width);
  const box = parseFloat(cs.paddingLeft) + parseFloat(cs.paddingRight) + parseFloat(cs.borderLeftWidth) + parseFloat(cs.borderRightWidth);
  return { width: widthFor(answers, box), padEnd: parseFloat(cs.paddingRight) || 0 };
}

function fit(select: HTMLSelectElement): void {
  if (!select.isConnected || select.multiple || select.size > 1) return;
  const { width: w, padEnd } = measure(select);
  const now = select.style.getPropertyValue('--fit-w');
  if (w > 0 && now !== `${w}px`) select.style.setProperty('--fit-w', `${w}px`);
  if (w > 0 && select.style.getPropertyValue('--pad-end') !== `${padEnd}px`) select.style.setProperty('--pad-end', `${padEnd}px`);
}

const openLists = (): number => {
  try {
    return document.querySelectorAll('select:open').length;
  } catch {
    return 0;
  }
};

/** Escape while a drop-down's list is open belongs to the list: it closes it and nothing else. The native list took the key
 *  before the page saw it; the themed one is part of the page, so the key also reached the dialog or panel behind it and
 *  closed that too. */
export function escapeBelongsToList(key: string, openCount: number): boolean {
  return key === 'Escape' && openCount > 0;
}

/** Where an arrow key takes a closed drop-down: the next answer that is not greyed out, or -1 when there is none that way. */
export function steppedIndex(disabled: boolean[], from: number, dir: 1 | -1): number {
  for (let i = from + dir; i >= 0 && i < disabled.length; i += dir) if (!disabled[i]) return i;
  return -1;
}

/** The control after (or, going back, before) this one in a list, wrapping round at the ends; -1 when it is not in the list. */
export function nextIndex(count: number, from: number, backwards: boolean): number {
  if (count === 0 || from < 0) return -1;
  return backwards ? (from - 1 + count) % count : (from + 1) % count;
}

const FOCUSABLE = 'a[href], button:not(:disabled), input:not(:disabled):not([type=hidden]), select:not(:disabled), textarea:not(:disabled), summary, [tabindex]:not([tabindex="-1"])';

/** Tab with a list open takes the lit answer, closes the list and moves on to the next control in one go, as the old list did
 *  (the themed list closes and leaves the keyboard on the box, so a second Tab was needed, and the lit answer was dropped). */
function tabOut(e: KeyboardEvent): void {
  if (e.key !== 'Tab' || e.altKey || e.ctrlKey || e.metaKey) return;
  let open: HTMLSelectElement | null = null;
  try {
    open = document.querySelector<HTMLSelectElement>('select:open');
  } catch {
    return;
  }
  if (!open) return;
  const box = open;
  const backwards = e.shiftKey;
  const lit = document.activeElement instanceof HTMLOptionElement && box.contains(document.activeElement) ? document.activeElement : null;
  if (lit && !lit.disabled && lit.index !== box.selectedIndex) {
    box.selectedIndex = lit.index;
    box.dispatchEvent(new Event('input', { bubbles: true }));
    box.dispatchEvent(new Event('change', { bubbles: true }));
  }
  // The browser closes the list with this key and puts the keyboard back on the box; then go on from the box.
  setTimeout(() => {
    const here = document.activeElement;
    if (here && here !== box && here !== document.body) return;
    // Within the dialog when there is one, so the Tab stays inside it.
    const scope = box.closest('[role=dialog]') ?? document.body;
    const items = Array.from(scope.querySelectorAll<HTMLElement>(FOCUSABLE)).filter((el) => el.offsetParent !== null && !el.closest('[inert]'));
    const to = nextIndex(items.length, items.indexOf(box), backwards);
    if (to >= 0) items[to].focus();
  }, 40);
}

const isOpen = (s: HTMLSelectElement): boolean => {
  try {
    return s.matches(':open');
  } catch {
    return false;
  }
};

/** A closed drop-down with the keyboard on it steps through its answers with the arrows, as it always did (Chromium's themed
 *  one opens its list on an arrow instead, which turns a quick up-and-down through the answers into a click and a pick). */
function stepClosed(e: KeyboardEvent): void {
  const s = e.target;
  if (!(s instanceof HTMLSelectElement) || e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
  const dir = e.key === 'ArrowDown' || e.key === 'ArrowRight' ? 1 : e.key === 'ArrowUp' || e.key === 'ArrowLeft' ? -1 : 0;
  if (!dir || s.disabled || s.multiple || s.size > 1 || isOpen(s)) return;
  e.preventDefault();
  const to = steppedIndex(Array.from(s.options, (o) => o.disabled), s.selectedIndex, dir);
  if (to < 0) return;
  s.selectedIndex = to;
  s.dispatchEvent(new Event('input', { bubbles: true }));
  s.dispatchEvent(new Event('change', { bubbles: true }));
}

/** Keeps every drop-down in the page fitted, including ones added later and ones whose answers change. */
export function installSelectFit(): void {
  if (typeof document === 'undefined' || typeof MutationObserver === 'undefined') return;
  const queued = new Set<HTMLSelectElement>();
  let scheduled = false;
  const flush = () => {
    scheduled = false;
    for (const s of queued) fit(s);
    queued.clear();
  };
  const queue = (s: HTMLSelectElement) => {
    queued.add(s);
    if (!scheduled) {
      scheduled = true;
      requestAnimationFrame(flush);
    }
  };
  const near = (n: Node): HTMLSelectElement | null => (n instanceof Element ? n.closest('select') : n.parentElement?.closest('select') ?? null);
  const all = (n: Node) => {
    if (!(n instanceof Element)) return;
    if (n instanceof HTMLSelectElement) queue(n);
    n.querySelectorAll('select').forEach(queue);
  };
  new MutationObserver((records) => {
    for (const r of records) {
      if (r.type === 'childList') {
        const inside = near(r.target);
        if (inside) queue(inside);
        r.addedNodes.forEach(all);
      } else if (r.type === 'characterData') {
        const inside = near(r.target);
        if (inside) queue(inside);
      }
    }
  }).observe(document.documentElement, { childList: true, subtree: true, characterData: true });
  all(document.documentElement);
  // Seen first, before any dialog or panel's own Escape handling; the list still closes (its closing is the browser's, after the key has gone round).
  window.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && escapeBelongsToList(e.key, openLists())) e.stopImmediatePropagation();
  }, true);
  window.addEventListener('keydown', stepClosed, true);
  window.addEventListener('keydown', tabOut, true);
  // The fonts arrive a moment after the first look: measure again once they are in.
  void document.fonts?.ready.then(() => document.querySelectorAll('select').forEach(queue));
}
