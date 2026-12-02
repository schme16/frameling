# Effects and compositing (phase 5, first part)

Kept light on purpose: it isn't After Effects. The first part covers blend modes, the per-layer effects stack,
clipping, masks and layer folders. The second part adds particles, text with text animators, and PSD / PDF / `.ai` /
ProRes export (sections near the end). Expressions and shader effects come later; how they fit is at the bottom.

## What's in the document

All optional, so older files open unchanged and files without any of it save exactly as before.

| Where | Field | Meaning |
|---|---|---|
| layer | `blend` | Blend mode (missing = normal). Canvas `globalCompositeOperation` names, plus `add` for `lighter`. |
| layer | `effects` | Effect stack, applied first to last. Each `{ id, kind, on?, values, keys? }`. |
| layer | `clipToBelow` | Clip to the layer below (clipping mask). |
| layer | `mask` | `'show'` or `'hide'`: a mask layer, never drawn itself. |
| layer | `folder` | The id of the folder it sits in. |
| doc | `folders` | `{ id: { id, name, visible, opacity, blend?, effects? } }`. |

`src/effects/io.ts` reads all of it back checked: unknown blend modes, effect kinds and bad numbers are dropped, and
layers pointing at a missing folder leave it.

### Animated effect values

An effect with `keys` is animated. Each key is `{ frame, values }` holding numbers only; between two keys a number
changes evenly, before the first and after the last it holds. Colours stay in `values` and don't animate. Moving a
slider on an animated effect writes a key on the current frame (`edit.setEffectValue`). That was the simplest model
that fits: one list per effect, no curves. Easing can come later as an optional per-key `ease` field without breaking
anything.

## The rules

Within a level (the stage, or one folder), bottom to top (`src/effects/plan.ts`):

- A layer or folder is drawn onto what's under it with its blend mode and opacity.
- Clipped layers sit on the nearest unclipped layer or folder under them and only show where it has drawing. Hiding
  the base hides them. With no base under them they draw as usual.
- A mask layer cuts out everything under it in the same level. At the stage level that's every layer under it, never
  the stage colour.
- Folders can hold folders, up to 8 levels deep (`src/core/folders.ts`). Each level is composed on its own: the inner
  folder is drawn into the outer one with its own opacity, blend and effects, then the outer folder's look applies to the
  lot. A folder with normal blend, full opacity, no effects and no masks inside is "pass
  through" (its layers draw straight onto the stage); otherwise it's drawn as one picture first.

Making a mask from Layers and artboards > Layer > Masks and folders or the Effects panel puts the mask and the layer under it (or every layer under it, asked the
first time and remembered: choice `effects.maskScope`) into a folder, so a new mask never reaches further than meant.

**Masks you paint** (`src/effects/masks.ts`, no format change). **Add a mask to this layer** (`layers.addMask`, Ctrl+Alt+Shift+M,
the Mask button in the Layers panel) adds an empty mask layer above the layer, in a folder with it, and picks it. What it
starts as is the choice `effects.maskStart` (`show` hides the layer until painted, `hide` shows it until painted). A
pixel layer gets a pixel mask with the same squares. A mask is **on** while it is visible: switching it off is the eye
(a `MaskSwitch` in its row, `layers.maskOnOff`), and an off mask is never drawn and cuts nothing, in the renderer and in
every exporter (and `docFeatures` no longer lists it, so a PDF does not warn about it). While a mask is the layer being
painted, the canvas shows what it hides at 28% (`ghostPlan`: the layers it cuts, cut the other way round) and what it
shows with a purple wash. `maskLinks` says which mask cuts which layers; the rows use it to colour the mask purple and
edge the cut layers, and `layers.maskSwitch` (Ctrl+Alt+J) jumps between the two. A mask dragged out of its folder asks
what to do once (`effects.maskLeavesFolder`: keep it, or make it a plain layer in a second undo step).

## How it renders

One compositor (`src/effects/composite.ts`) used by both:

- the single renderer, `renderFrame` in `src/core/render.ts`, so thumbnails, the eyedropper and every export agree;
- the editor canvas, `FramePainter` in `src/canvas/pipeline.ts`, through `src/effects/stage.ts`, which feeds it the
  painter's cached layer bitmaps.

A document with none of this takes the old code path unchanged (`needsCompositor`). Plain layers inside a composited
frame are still painted straight onto the target; only layers with a look get a buffer. Buffers are the size of the
target canvas and come from a pool, so a frame allocates nothing new once warm.

Effects (`src/effects/apply.ts`), all in canvas pixels with settings scaled from document pixels:

- Soften, Colour adjust and Shadow use the canvas `filter` (`blur()`, `hue-rotate() saturate() brightness() contrast()`,
  `drop-shadow()`), which Chromium does on the GPU.
- Glow is a blurred copy tinted with `source-in`, drawn under the layer, stacked when strength is over 1.
- Outline stamps the layer at rings of offsets out to the width, tints the result and puts the layer on top.
- Pixelate shrinks with smoothing and grows back without, with squares lined up on the stage corner.
- Film grain, wave, colour fringe, dark corners and motion blur change pixels one by one, so they are not canvas
  filters. `src/effects/kernels.ts` is the software path (plain maths on premultiplied floats, no DOM, unit tested) and
  `src/effects/effectsGL.ts` repeats it in a WebGL2 shader (one shared context, nothing read back). `kernelParams` turns
  an effect's settings into canvas-pixel numbers once and both paths read those, so they agree: within 1 level on
  nearly every pixel, 2 at worst (`scripts/e2e/effects-gpu.cjs`). No WebGL2 means the JS path; no pixel access at all
  (a test stand-in canvas) leaves the effect undone.
  - Grain: one random value per square cell (`size`) lined up on the stage corner, from an integer hash of the cell and
    the pattern (`grainPattern(seed, change, frame)` in `model.ts`, put in the resolved values as `pattern` by
    `activeEffects`, so the effect cache sees a new picture on a new frame). Added to the colour, only where there is drawing.
  - Wave: each pixel looks sideways by `amount x sin(2 pi u / spacing + phase)`, with `u` measured across the push
    direction from the stage corner; `ripple` adds a second push along `u` a quarter wave behind.
  - Colour fringe: red from one side, blue from the other, green in place; the result is there where any of the three is.
  - Dark corners: a colour laid over the picture by `strength x smoothstep` of the distance from the stage's middle
    (corner = 1). It also fills see-through parts, so an empty top layer with just this effect frames the whole picture.
    It is measured from the stage (`Run.stage`), so the editor's pan and zoom don't move it, and the effect cache key
    includes the document size.
  - Motion blur: the average of up to 64 evenly spaced samples along a line (`trail` slides the line behind the layer).
    It doesn't read the move; the length and angle animate like any setting. Time-sampling the real move is not done.
  - Wave, fringe and motion blur read past the picture's edge as its edge pixel, so full-stage drawings stay filled.

Finished effect pictures are cached per layer content (the drawing object), settings and transform
(`EffectCache`, LRU inside a pixel budget). Holding a drawing with a glow over many frames blurs it once; constant
effects cost a blit while playing. The editor drops to uncached while zooming; when the page is zoomed in too far for a bitmap, a
stretched overview stands in while the zoom moves and the sharp picture is built in short slices after (docs/testing.md, "Zooming a heavy drawing").

The editor paints the stage colour into the canvas for composited frames (normally it's the element behind), so blend
modes mix with it the same way exports do.

## Where it shows

- **Effects panel** (dockable, right side by default): opacity, blend picker with plain words and the industry term,
  clip and mask, the stack with on/off, animate, reorder, reset and remove, and Reset to defaults. A/B of how effects are
  added: `brand/ab/effects-panel/`.
- **Effects** and **Masks and folders**, and the command palette: add each effect, clip (Ctrl+Alt+G), use as mask, put in a folder, take
  out of a folder, reset. Every blend mode is a palette command too (`effects.blend.*`).
- **Timeline**: folder header rows with fold, eye and menu; layers in a folder indented with a purple rule; one small
  mark per layer (mask, clipped, or blend/effects) with the details in its tooltip. Dragging a layer next to a layer
  in a folder joins it, next to one outside leaves it.
- **Help**: topics `effects`, `blend-modes`, `masks`, `layer-folders` (section Effects).

## Checks

- `test/effects/model.test.ts`: catalogue, keys, plan, edits, rows, file round trip.
- `scripts/e2e/effects.cjs`: real Chromium canvas pixel checks for every blend family, clip, masks (show, hide, kept
  in their folder), folder opacity, hidden folders, each effect and an animated blur.
  `npm run build && xvfb-run -a npx electron scripts/e2e/effects.cjs`.

## Effects on one shape

`effects?` on a shape (`StrokeShape`, `FillShape`, `PathShape`, `InstanceShape`, `TextShape`, `ParticlesShape`) is the same list a layer
has. The pure parts are in `src/effects/shapeFx.ts`, the edits in `shapeOps.ts` (through `editActiveDrawing`, so held frames and
shared drawings ask what drawing always asks) and `edit.ts` (`addEffectTo` and friends work on any holder of a list).

- **Order.** A shape's effects run first to last on that shape alone, then the layer's, then its folder's. Not a choice: the
  layer's effects work on the finished layer, so they cannot go under a shape's.
- **Drawing.** `drawDrawing` goes through `drawShapeFx`: a shape with effects is painted on a scratch canvas the size of the
  target (the pool in `composite.ts`, one per nesting depth), put through `applyEffect`, and drawn on 1:1
  (`paintThroughEffects`). The picture is cached per shape object and settings (`shapeFxStats`), so a held drawing is blurred
  once. Shapes are never animated: the values ignore `keys`, so the editor's cached layer bitmaps stay right. To change one
  over time, give the shape a new key.
- **Room.** `drawingBox` grows by the effect's reach (`effectReach`); a layer bitmap with such a shape keeps the whole stage
  (`shapesInk` answers "unknown").
- **Merging.** `mergeable` is false for a shape with effects, so merge drawing, its eraser and moving shapes on a merge layer
  leave it alone, like a grouped shape. The object eraser's pieces and "Turn into an editable line" keep the effects. Join,
  Keep the overlap and Punch a hole wear the effects of the shape whose look they take (`wearLook`); effects count in
  `looksDiffer`, so the existing "colours when shapes are combined" question covers them. Break apart on a shape with
  effects asks `effects.breakApart`: keep the effect on the pieces (they stay separate shapes) or make plain paint.
- **Commands.** The effect commands go on the picked shapes when there are some, asked once (`effects.addTarget`: just the
  picked shapes, or the whole layer). The Effects panel has a "Change" switch for the same thing and shows the first picked
  shape's stack (the same effect goes on every picked shape with the same id, so they edit together).
- **Exports.** Pictures of frames (PNG, GIF, video, sheets, Godot sheets, Interactives) and PSD draw through the renderer, so
  they are exact. SVG and moving SVG wrap the shape in `<g filter>` with the same filters a layer's effects use
  (`shapeToSvg`), and leave out the kinds SVG has nothing like, with a note. Lottie, PDF and Illustrator turn the layer
  holding the shape into a picture (`layerHasShapeFx` in `lottie.ts` `nodePicture`, `needsPicture` in `layered.ts`), since
  Lottie's effects belong to a whole layer and the other two have none. Godot bones scenes bake it into the part's picture
  and say so. `carryWarnings` tells the person in the Export window first (`shapeEffectKinds` in `DocFeatures`).
- **Known gaps.** The morph (shape tween) between two shapes drops the effects; the onion skin draws a shape's effects but not
  a layer's.
- Pixel checks: the last five cases in `scripts/e2e/effects.cjs`. The old way (a shape alone on its own layer) against the
  new is `scripts/docs/ab-shape-fx`.

## Known gaps

- SVG has no Pixelate, Film grain, Wave, Colour fringe, Dark corners or Motion blur, so the still and moving SVG leave them out (the Export window says so first).
- Folders don't nest. Move up / Move down step a layer into a folder at its edge and out of it again; any plain
  reorder keeps folders in one piece (`tidyFolders`), so there are never ghost copies of a folder.
- The onion skin shows drawings plain, without effects.
- In the editor, effect pictures are canvas-sized and keyed by the stage's position, so panning recomputes them (on
  the GPU, quick for blur and colour adjust, slower for a wide outline). Stage-sized effect buffers would fix it.
- `warm()` (pre-rasterising before playback) warms layer bitmaps, not effect pictures; the first pass over an
  animated effect computes it live.

## Particles (second part)

An emitter is a shape in a vector drawing (`type: 'particles'`, `src/particles`), not a layer kind: it moves, scales
and turns with the Select tool, sits on any vector layer, and gets the layer's blend modes, effects, masks and folders
for free. "Add particles" asks once (choice `particles.where`) whether it goes on a layer of its own (the default).

- **No simulation.** Particle n is born at `n / rate` (burst ones at 0) and its traits come from a hash of
  (seed, n, trait). Where it is at age `a` is a closed formula: constant pull (gravity, wind) with linear drag,
  `x = v0 (1 - e^-ka) / k + g / k (a - (1 - e^-ka) / k)`, plus a sine wander. So frame 500 costs the same as frame 1,
  scrubbing backwards needs no cache to be exact, and every export matches the canvas. The alive set at time T is the
  range of n born in `[T - maxLife, T]`, capped (`max`, hard cap 20000).
- **Posing.** `poseAt` (core/symbols.ts) poses moving shapes per frame (`poseMovingShape`): an emitter becomes a
  `PosedParticles` with its time, and the particle list is worked out once per posed object. Posed drawings are cached
  per cel and frame like instances, so the canvas's bitmap cache and the effect cache work unchanged.
- **Sprites:** dot, soft puff (a cached radial sprite per colour), square, star, twinkle, streak (along the velocity),
  paper bit (flips), snowflake, or any symbol (its own animation plays from each particle's birth).
- **Presets** (`PARTICLE_PRESETS`): Sparkle burst, Smoke, Rain, Snow, Confetti, Dust. Particles panel: preset cards,
  then plain-words settings in folding sections. A/B of sliders against number boxes: `brand/ab/particles/`.

## Text (second part)

Text is a shape too (`type: 'text'`, `src/text`): words, font, size, weight, colour, alignment, spacing, a transform,
and optional `animators`. Nunito and Inter ship with the app; the desktop app also lists common fonts found on the
computer (probed by measuring). Layout measures prefix widths with the canvas, so kerning is kept (`layoutText`).

- **Typing on the canvas:** the Text tool (T) puts a see-through textarea over the text with the same font, size and
  transform; it holds the caret and selection while the canvas draws the real text. Nothing is added until the first
  letter. Double-click text with Select or Text to type into it.
- **Text animators** (Fade, Slide, Grow, Spin, Typewriter, Wave): per letter, word or line, with order (forward,
  backward, middle, shuffled by seed), start, frames each, stagger and easing. The ordering, seeded shuffle and window
  maths are ported from Interactives' `textmod.ts`, cut down to frame-based presets. Animated text is posed per frame
  like particles; still text is never re-posed.
- **Convert to shapes** (Ctrl+Shift+O) draws the text large, traces it (`traceMask` + `fitClosedLoop`) and makes one
  even-odd fill. It works with any font, including ones only on this computer. PDF and `.ai` use the same outlines.
- **SVG** keeps text as `<text>` (per glyph when animated); particles become circles, rects and polygons, and symbol
  particles draw the symbol (written once as a `<g id="spriteN">`, placed per particle with `<use>`).

## PSD, PDF, Illustrator and ProRes export (second part)

- **PSD** (`export/psd.ts`, own writer, RLE): one PSD layer per Frameling layer (effects baked into its pixels via
  the compositor, blend and opacity kept as PSD settings), names (plus Unicode `luni`), visibility, clipping, folders as
  groups (pass-through when plain), mask layers in a folder as the group's layer mask, and the merged picture.
  Structure: `export/layered.ts` `layeredPlan`, records in `export/psd-layers.ts`. Checked with ag-psd (dev dependency,
  tests only) and ImageMagick.
  - A folder with effects becomes a group (its own opacity and blend kept as group settings) holding one baked layer,
    `<Folder> (with effects)`, drawn by the compositor with the folder's masks and effects but not its own opacity or
    blend, plus the original layers hidden underneath for editing.
  - A visible mask layer on the stage wraps everything under it in an isolated (normal) group, `Masked by <mask>`, with
    the mask as the group's layer mask (hide inverted); the mask layer stays inside, hidden. Later masks wrap earlier
    groups. A layer straight after a mask isn't clipped.
  - Single-layer pictures (PSD layers, PDF layers with effects) keep the bones layer (`soloDoc`), so layers bent on
    bones come out bent. Checked by compositing the read-back PSD against the merged picture (worst channel difference
    1.1/255).
- **PDF** (`export/pdf.ts`, own writer): one page per frame, shapes as vector paths (brush strokes as their outline,
  text as traced outlines, particles as primitives), each layer a PDF optional content group, layer and folder opacity
  and blend modes as transparency groups (add maps to Screen). Pixel and tile layers, layers with effects, clipped
  sets and masked sets become pictures with an SMask at twice the page size (`flatPlan`). Checked with Poppler and
  Ghostscript. Vector layers bent on a mesh (and layers or symbol copies holding a bent layer) become pictures through
  the renderer (`needsPicture`/`drawingHasMesh` in `layered.ts`), so they come out bent; layers that only follow a bone
  stay vector.
- **`.ai`**: the same PDF with the `.ai` extension. Illustrator opens PDF-compatible files as plain artwork (every
  path editable, PDF layers as layers). There is no `AIPrivateData`, so Illustrator asks to save as a full .ai the first
  time. Checked with Poppler (pdfinfo, pdftoppm) and Ghostscript; not yet opened in a real Illustrator, Inkscape or
  Affinity, which all import PDF.
- **ProRes** (`export/prores.ts`, `main/video.ts`): desktop only. The page draws each frame and streams raw RGBA over
  IPC to FFmpeg (`prores_ks`, profile 4444, `yuva444p10le` when see-through), which writes the picked file. FFmpeg is
  found on PATH, the usual install places, or `FRAMELING_FFMPEG`; without it the card says why in plain words.

Known gaps in this part: a mask layer inside a folder becomes a group mask over the whole folder in PSD (the canvas
masks only the layers under it); baked PSD folder pictures don't follow later edits to the hidden originals.

## Vector exports: what carries over

`export/carries.ts` is the one table of what each format keeps (`CARRY`), and `carryWarnings(doc, format)` lists what in
this document will become pictures or be left out. The Export window shows both under "What carries over"
(`CarryNotes.tsx`). Keep the table in step with the writers.

- **Lottie** (`export/lottie.ts`) follows the compositing plan (`buildPlan`): blend modes as `bm` (add becomes screen),
  opacity, masks and clipping as alpha track mattes (the matte a precomp right above a precomp of what it cuts), folders
  that isolate as precomps. Every precomp over the stage carries its own camera nulls under an offset null. Soften and
  Shadow are Lottie's Gaussian Blur (blurriness = radius / 0.3) and Drop Shadow (softness x2, direction from x/y), which
  lottie-web's SVG renderer, the mobile players and Skottie play; lottie-web's canvas renderer ignores effects. With a camera that zooms or turns, effects go on a precomp over the stage rather than on the layer hung off the camera, so a shadow's distance and softness stay in stage pixels (`cameraBendsEffects`). Other
  effects bake the layer or folder (drawn by `renderFrame` without its own blend and opacity) into a picture per
  different frame, cropped to alpha above 2, at 2x. Frames that come out the same, or within 3 of 255 in every channel,
  share one image (`PictureBank`), wherever it sits, and a picture held over frames is one layer. `PICTURE_LOOKS`
  (export option "Pictures from effects"): balanced (default) WebP q0.9 at 2x, sharp PNG at 2x, small WebP q0.8 at 1x;
  WebP comes from `canvas.toDataURL` and falls back to PNG when the page can't make it or it isn't smaller. lottie-web
  registers only Tint, Fill, Stroke, Tritone, Levels, Drop Shadow, Matte3, Gaussian Blur and Transform effects, so
  Glow, Adjust, Outline, Pixelate, Film grain, Wave, Colour fringe, Dark corners and Motion blur have no native Lottie form and stay pictures. A layer, folder or symbol copy that
  fades and paints two or more things goes in at full opacity under an alpha matte (a see-through stage-sized rectangle
  carrying the fade, `fadeAsWhole`), because lottie-web's canvas player multiplies opacity into every shape it draws but
  draws a matted layer into its own buffer first; the SVG renderer and the native players fade the group either way.
  Skipped when the layer has a blend mode (a matte drops it in the canvas player), a matte, an effect, or when a list has
  more than 16 candidates (a particle burst). `lottieSizes` (`lottie-size.ts`) splits a file into pictures, keyframes,
  shapes and the rest. Symbol tint recolours the precomp (a precomp per symbol and tint; the sum is linear, so
  recolouring each shape equals washing the group). Text is traced once per letter, font and size (`sprites.ts`
  `glyphOutline`, the Convert to shapes tracer) and each letter is a group with its own transform, so text animators
  are transform keys. Picked over Lottie text layers because those need the font in every player and players differ a
  lot in text support; traced letters look the same everywhere. Particles are a group per particle (static sprite path
  at 10 units, transform keyed per frame, faded to 0 outside its life), symbol particles a precomp layer per particle.
  Sprite keys that a straight line already hits within a small tolerance are dropped (`smoothTrack`).
- **SVG and moving SVG** (`export/svg-look.ts`, shared): the same plan, with `mix-blend-mode`, group opacity, effects as
  SVG filters (blur, shadow, colour matrices, glow, outline from the same ring of offsets the canvas uses), masks as
  `<mask>` (luminance, with the content forced white or black by a filter), clipping as a mask from `<use>` of the base,
  and tint as an `atop` flood filter. Effect settings that change are SMIL `<animate>` switching per frame.
- **Looks inside symbols.** A symbol whose own layers use blend modes, effects, clipping, masks or folders poses with a
  `posed.look` (core/symbols.ts: every shown layer by id, masks included, plus the symbol frame and folders). The
  renderer (`lookPicture` in core/render.ts) composites those layers in symbol space with the same compositor, into a
  picture cached per symbol, symbol frame, scale (snapped to quarter octaves) and the drawings shown, then draws it under
  the copy's matrix, so effects grow and turn with each copy and a copy gliding along a tween reuses one picture per
  symbol frame. The compositor keeps a scratch pool per nesting depth for this. SVG composites the same plan inside the
  copy's group (`composeSymbol`, isolated), Lottie builds the symbol's precomp with `levelContent` (no camera; bakes
  cropped to the symbol's own box), PSD draws through the renderer, and PDF keeps blend modes in an isolated group and
  makes the layer a picture for effects, clipping and masks (`drawingHasLook`). PDF recolours shapes and pixels for a
  copy's tint, innermost wash first.
- `scripts/e2e/vector-check.cjs` checks all of it against `renderFrame` in Chromium, now also through lottie-web's SVG
  renderer (effects only play there; a Lottie frame passes when either renderer matches). It prints RMSE per document
  for both lottie-web players and the size split; every built-in template runs as `tpl:<id>` (reported, not gated).
  `scripts/e2e/lottie-bake.cjs` compares the picture looks (size and RMSE).

## Later, and how it fits

- **Expressions**: an optional `expr` next to an effect key's number (and later any animatable number), evaluated per
  frame by a small sandboxed evaluator like Interactives' `expr.ts`. The keys model above stays the source of truth.
- **Shader effects**: Interactives' shader layer (`shader.ts`, shared WebGL context, presets) could become a seventh
  effect kind, run on the layer buffer. Needs a fallback for exports without WebGL.
