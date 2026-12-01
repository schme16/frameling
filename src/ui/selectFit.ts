// A drop-down is as wide as its longest answer, so it doesn't change size when you pick another. The browser did this for
// itself until the lists became themed (renderer/theme.css, base-select), which sizes the box to the picked answer. This
// measures the longest answer and hands the width to the CSS as --fit-w. Chromium's own box was the words plus 20.7px for the
// arrow and its room, on top of the box's padding and border.
const ARROW_ROOM = 20.7;

let ctx: CanvasRenderingContext2D | null = null;

/** The width a drop-down needs to show its longest answer: words, arrow, padding and border. */
export function fitWidth(select: HTMLSelectElement): number {
  ctx ??= document.createElement('canvas').getContext('2d');
  if (!ctx) return 0;
  const cs = getComputedStyle(select);
  ctx.font = `${cs.fontStyle} ${cs.fontWeight} ${cs.fontSize} ${cs.fontFamily}`;
  let words = 0;
  for (const o of Array.from(select.options)) words = Math.max(words, ctx.measureText(o.text).width);
  const box = parseFloat(cs.paddingLeft) + parseFloat(cs.paddingRight) + parseFloat(cs.borderLeftWidth) + parseFloat(cs.borderRightWidth);
  return Math.round((words + box + ARROW_ROOM) * 10) / 10;
}

function fit(select: HTMLSelectElement): void {
  if (!select.isConnected || select.multiple || select.size > 1) return;
  const w = fitWidth(select);
  const now = select.style.getPropertyValue('--fit-w');
  if (w > 0 && now !== `${w}px`) select.style.setProperty('--fit-w', `${w}px`);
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
  // The fonts arrive a moment after the first look: measure again once they are in.
  void document.fonts?.ready.then(() => document.querySelectorAll('select').forEach(queue));
}
