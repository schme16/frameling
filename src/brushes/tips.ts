// Brush tips in use: picking one, changing it, and making a brush from a selection. The picture of the options is
// TipOptions.tsx; what a tip draws is in src/geometry. Everything here works on the brush in use (`ui.brush`), so a saved
// brush picks its tip up with the rest of its settings.
import { registerChoice, withChoice } from '../core/choices';
import type { BrushSettings, BrushTip, StampShape, TipKind } from '../core/format';
import { store } from '../core/store';
import { activeLayer, activeDrawing } from '../tools/edit';
import { pickTool } from '../tools/pick';
import { showPanel } from '../ui/dock';
import { toast } from '../ui/toast';
import { activePixelDrawing, activePixelGrid, pixelSelection, setPixelSelection } from '../select/pixel-state';
import { gridPixels } from '../core/pixelBounds';
import { defaultTip, STAMPS, TIPS } from '../geometry/tip';
import { MAX_STAMP, hasColours, pixelStampFrom, readPixelStamp, vectorStampFrom, type PixelStamp } from './stamps';
import { choiceWord } from '../words/choices';
import { parseTipId } from './tipList';
import { parseStickId } from './stickList';
import { recall, remember, stickNamedBy, tipFamily, withStick, type TipMemory } from './dryTip';
import { parsePixelStickId, parsePixelTipId } from './pixelTipList';
import { DEFAULT_DAB } from '../dab/maths';
import { dabFromPencil } from '../dab/pencil';
import { getDab, setDab, setWholeDab } from '../dab/settings';
import { setMedium } from '../dry/settings';
import type { DryId } from '../dry/maths';

export type PixelStampColours = 'own' | 'mine';

registerChoice<PixelStampColours>({
  id: 'brush.pixelStampColours',
  title: choiceWord('choice.brush.pixelStampColours.title'),
  question: choiceWord('choice.brush.pixelStampColours.question'),
  options: [
    { value: 'own', label: choiceWord('choice.brush.pixelStampColours.own.label'), detail: choiceWord('choice.brush.pixelStampColours.own.detail'), did: choiceWord('choice.brush.pixelStampColours.own.did') },
    { value: 'mine', label: choiceWord('choice.brush.pixelStampColours.mine.label'), detail: choiceWord('choice.brush.pixelStampColours.mine.detail'), did: choiceWord('choice.brush.pixelStampColours.mine.did') },
  ],
  default: 'own',
  category: 'Drawing',
  help: 'brush-tips',
});

function setBrush(f: (b: BrushSettings) => BrushSettings): void {
  store().setUi((u) => ({ brush: f(u.brush) }));
}

export const currentTip = (): BrushTip | undefined => store().get().ui.brush.tip;

/** The custom stamp last made, so picking Stamp again brings it back rather than losing it. */
let lastCustom: number[][] | null = null;

/** The tips left behind, so picking a kind again gives it back with its stick and tweaks (see dryTip.ts). */
let kept: TipMemory = {};

/**
 * Gives the brush a tip of this kind (null = a plain line). A kind you had before comes back as you had it, not as it first comes: go to
 * a plain line and back and the stick is still there. Chalk and charcoal are one family: switching between them keeps the stick, unless
 * `nameStick` is set (the commands that say "Chalk" or "Charcoal" give that stick).
 */
export function setTipKind(kind: TipKind | null, nameStick = false): void {
  setBrush((b) => {
    if (!kind) {
      kept = remember(kept, b.tip);
      const { tip: _t, ...rest } = b;
      return rest;
    }
    const named = nameStick ? stickNamedBy(kind) : undefined;
    if (b.tip?.kind === kind && (!named || b.tip.dry === named)) return b;
    // Chalk to charcoal or back: the same dry line, the stick stays.
    if (b.tip && !named && tipFamily(b.tip.kind) === tipFamily(kind)) return { ...b, tip: { ...b.tip, kind } };
    kept = remember(kept, b.tip);
    let tip = recall(kept, kind, defaultTip(kind));
    if (named) tip = withStick(tip, named);
    if (tip.dry && tip.grainAt === undefined) tip = { ...tip, grainAt: b.size };
    if (kind === 'stamp' && lastCustom) return { ...b, tip: { ...tip, shape: 'custom', custom: lastCustom, angle: 'upright' } };
    return { ...b, tip };
  });
}

/** Changes some settings of the tip in use. Nothing happens on a plain line. */
export function patchTip(patch: Partial<BrushTip>): void {
  // Setting the grain size sets it at the size the brush is now, so it keeps its proportion when the brush is made bigger or smaller.
  setBrush((b) => (b.tip ? { ...b, tip: { ...b.tip, ...patch, ...(patch.grain !== undefined && b.tip.dry && patch.grainAt === undefined ? { grainAt: b.size } : {}) } } : b));
}

/** The paper the brush keeps for itself, or none (undefined): then its line catches on the sheet's paper. Nothing happens on a tip with no stick. */
export function setOwnPaper(paper: BrushTip['paper']): void {
  setBrush((b) => {
    if (!b.tip || !b.tip.dry) return b;
    const { paper: _p, ...rest } = b.tip;
    return { ...b, tip: paper ? { ...rest, paper } : rest };
  });
}

/** How matte the tip's paint is, 0 to 1. Off takes the setting out of the tip, so a brush that never had it stays as it was. */
export function setMatte(amount: number): void {
  setBrush((b) => {
    if (!b.tip) return b;
    const { matte: _m, ...rest } = b.tip;
    const v = Math.min(1, Math.max(0, amount));
    return { ...b, tip: v > 0 ? { ...rest, matte: v } : rest };
  });
}

/** Picks the stamp shape, and turns the stamps the way that shape usually goes. */
export function setStampShape(shape: StampShape): void {
  const usual = STAMPS.find((s) => s.id === shape)?.angle ?? 'upright';
  patchTip(shape === 'custom' ? { shape } : { shape, angle: usual });
}

/** Picks a tip from the picker by its id (see tipList.ts): a kind, or a stamp with its shape. False for anything else. */
export function pickTip(id: string): boolean {
  const pixel = parsePixelTipId(id);
  if (pixel) {
    // A picture tip with no picture opens the editor first, as the Picture button always did.
    if (pixel === 'picture' && !getDab().picture) void import('../dab/pictureTip').then((m) => m.editPictureTip());
    else setDab({ tip: pixel });
    return true;
  }
  const p = parseTipId(id);
  if (!p) return false;
  setTipKind(p.kind);
  if (p.shape) setStampShape(p.shape);
  return true;
}

/** Picks a stick from the picker by its id (see stickList.ts). False for anything else. */
export function pickStick(id: string): boolean {
  const pixel = parsePixelStickId(id);
  if (pixel) {
    setMedium(pixel);
    return true;
  }
  const dry = parseStickId(id);
  if (!dry) return false;
  setStick(dry);
  return true;
}

/** Draws with this stick: on a chalk or charcoal tip it swaps the stick, on any other tip it becomes Chalk on paper first. */
export function setStick(dry: DryId): void {
  setBrush((b) => {
    const had = b.tip && (b.tip.kind === 'chalk' || b.tip.kind === 'charcoal');
    return { ...b, tip: { ...(had ? b.tip! : defaultTip('chalk')), dry, ...(had && b.tip!.grainAt ? {} : { grainAt: b.size }) } };
  });
}

/** The next (or previous) tip: Plain, then each kind. */
export function stepTip(by: 1 | -1): void {
  const order: (TipKind | null)[] = [null, ...TIPS.map((t) => t.id)];
  const now = currentTip()?.kind ?? null;
  const i = order.indexOf(now);
  const next = order[(i + by + order.length) % order.length];
  setTipKind(next);
  toast(next ? (TIPS.find((t) => t.id === next)?.label ?? 'Tip') : 'Plain tip', { duration: 1400 });
}

function showOptions(): void {
  pickTool('brush');
  showPanel('tool-options');
}

const warn = (message: string): false => {
  toast(message, { kind: 'warn' });
  return false;
};

/** Makes a brush from what is selected: a stamp on a drawing layer, a small picture on a pixel layer. Says what happened. */
export function makeBrushFromSelection(): boolean {
  const { layer } = activeLayer();
  if (!layer) return warn('Pick a layer with something selected on it first.');
  if (layer.kind === 'pixel') return makePixelBrush();
  if (layer.kind !== 'vector') return warn('Brushes can be made from a drawing layer or a pixel layer.');
  return makeVectorBrush();
}

function makeVectorBrush(): boolean {
  const { ui } = store().get();
  const d = activeDrawing();
  const ids = new Set(ui.selection);
  const picked = d && d.kind === 'vector' ? d.shapes.filter((s) => ids.has(s.id)) : [];
  if (!picked.length) return warn('Select the shapes you want to stamp first (the Select tool, V), then make the brush.');
  const r = vectorStampFrom(picked);
  if (!r) return warn('There is nothing in that selection to make a brush from. Text and symbols can\'t be stamps.');
  lastCustom = r.rings;
  const before = ui.brush;
  const size = Math.min(120, Math.max(4, Math.round(r.side)));
  store().setUi((u) => ({ brush: { ...u.brush, size, thinning: 0, tip: { ...defaultTip('stamp'), shape: 'custom', custom: r.rings, angle: 'upright', spacing: 1.25, jitter: 0.15, scatter: 0.1 } } }));
  showOptions();
  const left = r.skipped ? ` ${r.skipped} could not be used.` : '';
  toast(`Made a brush from your selection. Draw to stamp it along a line.${left}`, {
    kind: 'success',
    action: { label: 'Undo', run: () => store().setUi({ brush: before }) },
  });
  return true;
}

/**
 * Makes a picture from the selected pixels. By default it becomes the picture of the Brush tool's pixel brush; with `into`
 * it goes to whoever asked instead (the Pixel brush's picture tip), and the Brush tool is left alone.
 */
export function makePixelBrush(into?: (stamp: PixelStamp) => void): boolean {
  const a = activePixelGrid();
  const m = pixelSelection();
  if (!a || !m) return warn('Select some pixels first (the Select tool), then make the brush.');
  const dr = activePixelDrawing();
  const pixels = dr ? gridPixels(dr, a.width, a.height) : new Uint8ClampedArray(a.width * a.height * 4);
  const first = pixelStampFrom(pixels, a.width, m, false);
  if (!first.ok) return warn(first.why === 'big' ? `That selection is too big for a brush. Brushes can be up to ${MAX_STAMP} by ${MAX_STAMP} pixels.` : 'Nothing is drawn in that selection, so there is no brush to make. Select some pixels with colour in them.');
  const before = getDab();
  const finish = (keep: boolean) => {
    const r = pixelStampFrom(pixels, a.width, m, keep);
    if (!r.ok) return;
    if (into) {
      into(r.stamp);
      toast(r.stamp.keep ? 'Made a picture tip from your selection, in its own colours.' : 'Made a picture tip from your selection, painting in your colour.', { kind: 'success' });
      return;
    }
    setWholeDab(dabFromPencil({ size: 1, shape: 'square', stamp: r.stamp }));
    // Ready to stamp: the Brush is picked, and the selection (only where the brush came from) is let go, since it would hold every stamp inside it.
    pickTool('brush');
    setPixelSelection(null);
    showOptions();
    toast(r.stamp.keep ? 'Made a brush from your selection. Click to stamp it; drag to lay copies side by side.' : 'Made a brush from your selection, painting in your colour.', {
      kind: 'success',
      action: { label: 'Undo', run: () => setWholeDab(before) },
    });
  };
  // More than one colour in it: ask once whether it keeps them, then remember.
  withChoice<PixelStampColours>('brush.pixelStampColours', (v) => finish(v === 'own'), { matters: hasColours(first.stamp) });
  return true;
}

/** The picture the pixel brush paints with (a brush made from a selection, or a picture tip), if it has one. */
export const pixelBrushStamp = (): PixelStamp | null => {
  const b = getDab();
  return b.tip === 'picture' ? readPixelStamp(b.picture) : null;
};

/** Back to the usual pixel brush: a one pixel square, with the rest of what the brush had left as it was. */
export function clearPixelStamp(): void {
  setDab({ tip: 'square', picture: null, size: 1, spacing: DEFAULT_DAB.spacing });
}

/** Switches a picture brush between its own colours and the colour you picked. */
export function setPixelStampKeep(keep: boolean): void {
  const st = pixelBrushStamp();
  if (st) setDab({ picture: { ...st, keep: keep && hasColours(st) } });
}
