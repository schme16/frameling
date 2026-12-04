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

`fl-format/src/load/shapes.rs` (`read_effects`) reads all of it back checked: unknown blend modes, effect kinds and bad numbers are dropped, and
layers pointing at a missing folder leave it.

### Animated effect values

An effect with `keys` is animated. Each key is `{ frame, values }` holding numbers only; between two keys a number
changes evenly, before the first and after the last it holds. Colours stay in `values` and don't animate. Moving a
slider on an animated effect writes a key on the current frame (`edit.setEffectValue`). That was the simplest model
that fits: one list per effect, no curves. Easing can come later as an optional per-key `ease` field without breaking
anything.

## The rules

Within a level (the stage, or one folder), bottom to top (`build_plan` in `fl-render/src/composite.rs`):

- A layer or folder is drawn onto what's under it with its blend mode and opacity.
- Clipped layers sit on the nearest unclipped layer or folder under them and only show where it has drawing. Hiding
  the base hides them. With no base under them they draw as usual.
- A mask layer cuts out everything under it in the same level. At the stage level that's every layer under it, never
  the stage colour.
- Folders can hold folders, up to 8 levels deep (`fl-doc/src/folders.rs`). Each level is composed on its own: the inner
  folder is drawn into the outer one with its own opacity, blend and effects, then the outer folder's look applies to the
  lot. A folder with normal blend, full opacity, no effects and no masks inside is "pass
  through" (its layers draw straight onto the stage); otherwise it's drawn as one picture first.

Making a mask from Layers and artboards > Layer > Masks and folders or the Effects panel puts the mask and the layer under it (or every layer under it, asked the
first time and remembered: choice `effects.maskScope`) into a folder, so a new mask never reaches further than meant.

**Masks you paint** (`fl-app/src/app/timeline/layer_marks.rs`, no format change). **Add a mask to this layer** (`layers.addMask`, Ctrl+Alt+Shift+M,
the Mask button in the Layers panel) adds an empty mask layer above the layer, in a folder with it, and picks it. What it
starts as is the choice `effects.maskStart` (`show` hides the layer until painted, `hide` shows it until painted). A
pixel layer gets a pixel mask with the same squares. A mask is **on** while it is visible: switching it off is the eye
(a switch in its row, `layers.maskOnOff`), and an off mask is never drawn and cuts nothing, in the renderer and in
every exporter (and `docFeatures` no longer lists it, so a PDF does not warn about it). While a mask is the layer being
painted, the canvas shows what it hides at 28% (`ghostPlan`: the layers it cuts, cut the other way round) and what it
shows with a purple wash. `maskLinks` says which mask cuts which layers; the rows use it to colour the mask purple and
edge the cut layers, and `layers.maskSwitch` (Ctrl+Alt+J) jumps between the two. A mask dragged out of its folder asks
what to do once (`effects.maskLeavesFolder`: keep it, or make it a plain layer in a second undo step).

## How it renders

One compositor (`fl-render/src/composite.rs` for the plan, `passes.rs` for drawing it) used by both:

- the single renderer, `fl-render` (`build` makes a scene, `cpu` and `gpu` draw it), so thumbnails, the eyedropper
  and every export agree;
- the editor canvas, which draws the same scene on the card through Vello (`fl-render/src/gpu.rs`).

A document with none of this draws as it always did. Plain layers inside a composited frame are still painted straight
onto what is under them; only layers with a look are drawn to a picture of their own first (`Op::PushFx`, cut into
passes by `passes.rs`).

Effects (`fl-render/src/fx/`), all in view pixels with settings scaled from document pixels:

- Every effect runs on the CPU (`fx/cpu.rs`, for tests and exports) and on the card (`fx/gpu.rs`, with the compute
  shaders in `fx.wgsl`). Both work on premultiplied colour from the same numbers (`kernel_params` in `fx/mod.rs`), so
  they agree to a level or two.
- Soften is a blur; Colour adjust turns the hue and changes saturation, brightness and contrast; Shadow is a blurred,
  moved, tinted copy drawn under the layer.
- Glow is a blurred copy tinted with the glow colour, drawn under the layer, stacked when strength is over 1.
- Outline stamps the layer at rings of offsets out to the width, tints the result and puts the layer on top.
- Pixelate shrinks with smoothing and grows back without, with squares lined up on the stage corner.
- Film grain, wave, colour fringe, dark corners and motion blur change pixels one by one from a handful of numbers
  (`fx/cpu.rs` and `fx.wgsl`).
  - Grain: one random value per square cell (`size`) lined up on the stage corner, from an integer hash of the cell and
    the pattern (`grain_pattern(seed, change, frame)` in `fl-doc/src/effects.rs`, put in the resolved values as `pattern` by
    `active_effects`, so a new frame gives a new picture). Added to the colour, only where there is drawing.
  - Wave: each pixel looks sideways by `amount x sin(2 pi u / spacing + phase)`, with `u` measured across the push
    direction from the stage corner; `ripple` adds a second push along `u` a quarter wave behind.
  - Colour fringe: red from one side, blue from the other, green in place; the result is there where any of the three is.
  - Dark corners: a colour laid over the picture by `strength x smoothstep` of the distance from the stage's middle
    (corner = 1). It also fills see-through parts, so an empty top layer with just this effect frames the whole picture.
    It is measured from the stage (`stage` in `fl-render/src/fx/mod.rs`), so the editor's pan and zoom don't move it.
  - Motion blur: the average of up to 64 evenly spaced samples along a line (`trail` slides the line behind the layer).
    It doesn't read the move; the length and angle animate like any setting. Time-sampling the real move is not done.
  - Wave, fringe and motion blur read past the picture's edge as its edge pixel, so full-stage drawings stay filled.

The old cache of finished effect pictures (per layer content, settings and transform) has no native equivalent yet.
What the scene builder does keep by content is a stroke's outline, a gradient's dithered picture and a tilemap's bitmap
(`fl-render/src/cache.rs`).

The background is drawn first, in the same scene, so blend modes mix with it the same way in the editor and in exports.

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

- `fl-doc/src/effects.rs` (its tests): catalogue and keys. `fl-render/tests/composite.rs` and `fx.rs`: the compositor and
  each effect's pixels, held to the goldens in `native/goldens/render`. `fl-format/tests/goldens.rs`: the file round trip.
- Frame times of drawings with effects: `native/scripts/effects-measure.sh` (run it under xvfb).

## Effects on one shape

`effects?` on a shape (`StrokeShape`, `FillShape`, `PathShape`, `InstanceShape`, `TextShape`, `ParticlesShape`) is the same list a layer
has. The edits are in `fl-doc/src/tl/effects_edit.rs` (through `edit_active_drawing` in `fl-app/src/app/draw/edit.rs`, so held frames and
shared drawings ask what drawing always asks).

- **Order.** A shape's effects run first to last on that shape alone, then the layer's, then its folder's. Not a choice: the
  layer's effects work on the finished layer, so they cannot go under a shape's.
- **Drawing.** A shape with effects is drawn to a picture of its own the size of the
  view (`Op::PushFx`, `fl-render/src/passes.rs`), put through its effects (`fl-render/src/fx/`), and laid on 1:1.
  The old per-shape picture cache (a held drawing was blurred once) has no native equivalent yet.
  Shapes are never animated: the values ignore `keys`. To change one
  over time, give the shape a new key.
- **Room.** A drawing's box grows by the effect's reach (`reach` in `fl-render/src/fx/mod.rs`; `effect_reach` in
  `fl-export/src/lottie_build.rs` for Lottie); a layer bitmap with such a shape keeps the whole stage.
- **Merging.** `mergeable` (`fl-geom/src/merge.rs`) is false for a shape with effects, so merge drawing, its eraser and moving shapes on a merge layer
  leave it alone, like a grouped shape. The object eraser's pieces and "Turn into an editable line" keep the effects. Join,
  Keep the overlap and Punch a hole wear the effects of the shape whose look they take (`wear_look`, `fl-geom/src/boolean.rs`); effects count in
  `looks_differ`, so the existing "colours when shapes are combined" question covers them. Break apart on a shape with
  effects asks `effects.breakApart`: keep the effect on the pieces (they stay separate shapes) or make plain paint.
- **Commands.** The effect commands go on the picked shapes when there are some, asked once (`effects.addTarget`: just the
  picked shapes, or the whole layer). The Effects panel has a "Change" switch for the same thing and shows the first picked
  shape's stack (the same effect goes on every picked shape with the same id, so they edit together).
- **Exports.** Pictures of frames (PNG, GIF, video, sheets, Godot sheets, Interactives) and PSD draw through the renderer, so
  they are exact. SVG and moving SVG wrap the shape in `<g filter>` with the same filters a layer's effects use
  (`shape_to_svg`, `fl-export/src/svg.rs`), and leave out the kinds SVG has nothing like, with a note. Lottie, PDF and Illustrator turn the layer
  holding the shape into a picture (`layer_has_shape_fx` and `node_picture` in `fl-export/src/lottie_build.rs`, `needs_picture` in `fl-export/src/pdf.rs`), since
  Lottie's effects belong to a whole layer and the other two have none. Godot bones scenes bake it into the part's picture
  and say so. `carry_warnings` (`fl-export/src/carries.rs`) tells the person in the Export window first.
- **Known gaps.** The morph (shape tween) between two shapes drops the effects; the onion skin draws a shape's effects but not
  a layer's.
- Pixel checks: the shape cases in `fl-render/tests/fx.rs`. The old way (a shape alone on its own layer) against the
  new was laid side by side in `brand/ab/` while the TypeScript app ran (no native script for it).

## Known gaps

- SVG has no Pixelate, Film grain, Wave, Colour fringe, Dark corners or Motion blur, so the still and moving SVG leave them out (the Export window says so first).
- Folders don't nest. Move up / Move down step a layer into a folder at its edge and out of it again; any plain
  reorder keeps folders in one piece (`tidy_folders`, `fl-doc/src/tl/effects_edit.rs`), so there are never ghost copies of a folder.
- The onion skin shows drawings plain, without effects.
- In the editor, effect pictures are view-sized and keyed by the stage's position, so panning recomputes them (on
  the card, quick for blur and colour adjust, slower for a wide outline). Stage-sized effect buffers would fix it.
- Pre-rasterising before playback (`warm()`) had only warmed layer bitmaps, not effect pictures (no native equivalent yet).

## Particles (second part)

An emitter is a shape in a vector drawing (`type: 'particles'`, `fl-particles`), not a layer kind: it moves, scales
and turns with the Select tool, sits on any vector layer, and gets the layer's blend modes, effects, masks and folders
for free. "Add particles" asks once (choice `particles.where`) whether it goes on a layer of its own (the default).

- **No simulation.** Particle n is born at `n / rate` (burst ones at 0) and its traits come from a hash of
  (seed, n, trait). Where it is at age `a` is a closed formula: constant pull (gravity, wind) with linear drag,
  `x = v0 (1 - e^-ka) / k + g / k (a - (1 - e^-ka) / k)`, plus a sine wander. So frame 500 costs the same as frame 1,
  scrubbing backwards needs no cache to be exact, and every export matches the canvas. The alive set at time T is the
  range of n born in `[T - maxLife, T]`, capped (`max`, hard cap 20000).
- **Posing.** `pose_at` (`fl-doc/src/pose.rs`) poses moving shapes per frame (`pose_moving_shape`): an emitter becomes a
  `PosedParticles` with its time, and the particle list is worked out once per posed object. Posed drawings are cached
  per cel and frame like instances, so the canvas's bitmap cache and the effect cache work unchanged.
- **Sprites:** dot, soft puff (a cached radial sprite per colour), square, star, twinkle, streak (along the velocity),
  paper bit (flips), snowflake, or any symbol (its own animation plays from each particle's birth).
- **Presets** (`PARTICLE_PRESETS`): Sparkle burst, Smoke, Rain, Snow, Confetti, Dust. Particles panel: preset cards,
  then plain-words settings in folding sections. A/B of sliders against number boxes: `brand/ab/particles/`.

## Text (second part)

Text is a shape too (`type: 'text'`, `fl-text`): words, font, size, weight, colour, alignment, spacing, a transform,
and optional `animators`. Nunito and Inter ship with the app; the desktop app also lists common fonts found on the
computer (probed by measuring). Layout measures prefix widths with the canvas, so kerning is kept (`layoutText`).

- **Typing on the canvas:** the Text tool (T) puts a see-through textarea over the text with the same font, size and
  transform; it holds the caret and selection while the canvas draws the real text. Nothing is added until the first
  letter. Double-click text with Select or Text to type into it.
- **Text animators** (Fade, Slide, Grow, Spin, Typewriter, Wave): per letter, word or line, with order (forward,
  backward, middle, shuffled by seed), start, frames each, stagger and easing. The ordering, seeded shuffle and window
  maths are ported from Interactives' `textmod.ts`, cut down to frame-based presets. Animated text is posed per frame
  like particles; still text is never re-posed.
- **Convert to shapes** (Ctrl+Shift+O) draws the text large, traces it (`trace_mask` in `fl-geom/src/trace.rs` + `fit_closed_loop` in `fl-geom/src/bezier.rs`) and makes one
  even-odd fill. It works with any font, including ones only on this computer. PDF and `.ai` use the same outlines.
- **SVG** keeps text as `<text>` (per glyph when animated); particles become circles, rects and polygons, and symbol
  particles draw the symbol (written once as a `<g id="spriteN">`, placed per particle with `<use>`).

## PSD, PDF, Illustrator and ProRes export (second part)

- **PSD** (`fl-export/src/psd.rs`, own writer, RLE): one PSD layer per Frameling layer (effects baked into its pixels via
  the compositor, blend and opacity kept as PSD settings), names (plus Unicode `luni`), visibility, clipping, folders as
  groups (pass-through when plain), mask layers in a folder as the group's layer mask, and the merged picture.
  Structure: `layered_plan` in `fl-export/src/psd.rs`. Checked with the PSD reader in `fl-import/src/layered/psd.rs`
  (`fl-export/tests/psd.rs`) and ImageMagick.
  - A folder with effects becomes a group (its own opacity and blend kept as group settings) holding one baked layer,
    `<Folder> (with effects)`, drawn by the compositor with the folder's masks and effects but not its own opacity or
    blend, plus the original layers hidden underneath for editing.
  - A visible mask layer on the stage wraps everything under it in an isolated (normal) group, `Masked by <mask>`, with
    the mask as the group's layer mask (hide inverted); the mask layer stays inside, hidden. Later masks wrap earlier
    groups. A layer straight after a mask isn't clipped.
  - Single-layer pictures (PSD layers, PDF layers with effects) keep the bones layer (`soloDoc`), so layers bent on
    bones come out bent. Checked by compositing the read-back PSD against the merged picture (worst channel difference
    1.1/255).
- **PDF** (`fl-export/src/pdf.rs`, own writer): one page per frame, shapes as vector paths (brush strokes as their outline,
  text as traced outlines, particles as primitives), each layer a PDF optional content group, layer and folder opacity
  and blend modes as transparency groups (add maps to Screen). Pixel and tile layers, layers with effects, clipped
  sets and masked sets become pictures with an SMask at twice the page size (`flat_plan` in `fl-export/src/pdf.rs`). Checked with Poppler and
  Ghostscript. Vector layers bent on a mesh (and layers or symbol copies holding a bent layer) become pictures through
  the renderer (`needs_picture`/`drawing_has_mesh` in `fl-export/src/pdf.rs`), so they come out bent; layers that only follow a bone
  stay vector.
- **`.ai`**: the same PDF with the `.ai` extension. Illustrator opens PDF-compatible files as plain artwork (every
  path editable, PDF layers as layers). There is no `AIPrivateData`, so Illustrator asks to save as a full .ai the first
  time. Checked with Poppler (pdfinfo, pdftoppm) and Ghostscript; not yet opened in a real Illustrator, Inkscape or
  Affinity, which all import PDF.
- **ProRes** (`fl-export/src/video.rs`, `fl-export/tests/prores.rs`): desktop only. Frameling draws each frame and streams raw RGBA
  to FFmpeg (`prores_ks`, profile 4444, `yuva444p10le` when see-through), which writes the picked file. FFmpeg is
  found on PATH, the usual install places, or `FRAMELING_FFMPEG`; without it the card says why in plain words.

Known gaps in this part: a mask layer inside a folder becomes a group mask over the whole folder in PSD (the canvas
masks only the layers under it); baked PSD folder pictures don't follow later edits to the hidden originals.

## Vector exports: what carries over

`fl-export/src/carries.rs` is the one table of what each format keeps, and `carry_warnings` lists what in
this document will become pictures or be left out. The Export window shows both under "What carries over"
(`fl-app/src/app/export/`). Keep the table in step with the writers.

- **Lottie** (`fl-export/src/lottie.rs`, `lottie_build.rs`) follows the compositing plan (`build_plan`): blend modes as `bm` (add becomes screen),
  opacity, masks and clipping as alpha track mattes (the matte a precomp right above a precomp of what it cuts), folders
  that isolate as precomps. Every precomp over the stage carries its own camera nulls under an offset null. Soften and
  Shadow are Lottie's Gaussian Blur (blurriness = radius / 0.3) and Drop Shadow (softness x2, direction from x/y), which
  lottie-web's SVG renderer, the mobile players and Skottie play; lottie-web's canvas renderer ignores effects. With a camera that zooms or turns, effects go on a precomp over the stage rather than on the layer hung off the camera, so a shadow's distance and softness stay in stage pixels (`camera_bends_effects`). Other
  effects bake the layer or folder (drawn by `renderFrame` without its own blend and opacity) into a picture per
  different frame, cropped to alpha above 2, at 2x. Frames that come out the same, or within 3 of 255 in every channel,
  share one image (`PictureBank`), wherever it sits, and a picture held over frames is one layer. `PictureLook` in `fl-export/src/lottie_build.rs`
  (export option "Pictures from effects"): balanced (default) WebP q0.9 at 2x, sharp PNG at 2x, small WebP q0.8 at 1x;
  WebP falls back to PNG when it isn't smaller. lottie-web
  registers only Tint, Fill, Stroke, Tritone, Levels, Drop Shadow, Matte3, Gaussian Blur and Transform effects, so
  Glow, Adjust, Outline, Pixelate, Film grain, Wave, Colour fringe, Dark corners and Motion blur have no native Lottie form and stay pictures. A layer, folder or symbol copy that
  fades and paints two or more things goes in at full opacity under an alpha matte (a see-through stage-sized rectangle
  carrying the fade, `fadeAsWhole`), because lottie-web's canvas player multiplies opacity into every shape it draws but
  draws a matted layer into its own buffer first; the SVG renderer and the native players fade the group either way.
  Skipped when the layer has a blend mode (a matte drops it in the canvas player), a matte, an effect, or when a list has
  more than 16 candidates (a particle burst). A size report that split a file into pictures, keyframes,
  shapes and the rest has no native equivalent yet. Symbol tint recolours the precomp (a precomp per symbol and tint; the sum is linear, so
  recolouring each shape equals washing the group). Text is traced once per letter, font and size (`fl-export/src/lottie_build/text.rs`, the Convert to shapes tracer) and each letter is a group with its own transform, so text animators
  are transform keys. Picked over Lottie text layers because those need the font in every player and players differ a
  lot in text support; traced letters look the same everywhere. Particles are a group per particle (static sprite path
  at 10 units, transform keyed per frame, faded to 0 outside its life), symbol particles a precomp layer per particle.
  Sprite keys that a straight line already hits within a small tolerance are dropped.
- **SVG and moving SVG** (`fl-export/src/svg.rs`, `svg/fx.rs`, `svg_anim.rs`): the same plan, with `mix-blend-mode`, group opacity, effects as
  SVG filters (blur, shadow, colour matrices, glow, outline from the same ring of offsets the canvas uses), masks as
  `<mask>` (luminance, with the content forced white or black by a filter), clipping as a mask from `<use>` of the base,
  and tint as an `atop` flood filter. Effect settings that change are SMIL `<animate>` switching per frame.
- **Looks inside symbols.** A symbol whose own layers use blend modes, effects, clipping, masks or folders poses with a
  `posed.look` (`fl-doc/src/pose.rs`: every shown layer by id, masks included, plus the symbol frame and folders). The
  renderer (`fl-render/src/symbol_space.rs`) composites those layers in symbol space with the same compositor, into a
  picture cached per symbol, symbol frame, scale (snapped to quarter octaves) and the drawings shown, then draws it under
  the copy's matrix, so effects grow and turn with each copy and a copy gliding along a tween reuses one picture per
  symbol frame. The compositor keeps a scratch pool per nesting depth for this. SVG composites the same plan inside the
  copy's group (`composeSymbol`, isolated), Lottie builds the symbol's precomp with `levelContent` (no camera; bakes
  cropped to the symbol's own box), PSD draws through the renderer, and PDF keeps blend modes in an isolated group and
  makes the layer a picture for effects, clipping and masks (`drawingHasLook`). PDF recolours shapes and pixels for a
  copy's tint, innermost wash first.
- The old `scripts/e2e/vector-check.cjs` (in git history at `36ea6fc3`; no native equivalent yet) checked all of it against the renderer in Chromium, also through lottie-web's SVG
  renderer (effects only play there; a Lottie frame passes when either renderer matches). It prints RMSE per document
  for both lottie-web players and the size split; every built-in template runs as `tpl:<id>` (reported, not gated).
  `scripts/e2e/lottie-bake.cjs` compared the picture looks (size and RMSE; same, no native equivalent yet).

## Later, and how it fits

- **Expressions**: an optional `expr` next to an effect key's number (and later any animatable number), evaluated per
  frame by a small sandboxed evaluator like Interactives' `expr.ts`. The keys model above stays the source of truth.
- **Shader effects**: Interactives' shader layer (`shader.ts`, shared WebGL context, presets) could become a seventh
  effect kind, run on the layer buffer. Needs a fallback for exports without WebGL.
