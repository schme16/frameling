# Frameling, native

Frameling rebuilt as a native app on the same engine as Umber and Barro: Rust, eframe and egui for the window and the
panels, wgpu for the canvas. When it's done it looks, feels and acts the same as the Electron Frameling, opens every
file any Frameling saved, and saves files the Electron one opens. Until then the Electron app in `src/` is the product,
and the reference this one is checked against.

The plan and the order of work: board doc `native-plan`, task `native-rewrite`.

## Crates

- `fl-format`: the document types (`src/core/format.ts`) and the `.frameling` reader and writer (`src/io/file.ts`).
- `fl-doc`: the document while it's edited: the store with Undo and Redo (`src/core/store.ts`), the recipe draft that
  records what a change did (immer's job), and the selection following shapes across keys, and the artboard variations settler and guard (`variations.rs`; `variations::install(&mut store)`).
  Also here, the three registries every feature plugs into: `owners.rs` (who registered what, `src/core/owners.ts`), `registry.rs`
  (commands, help topics, panels and tools as data plus their registries, `src/core/registry.ts`; the screen's parts, a panel's
  component and a tool's options and overlay, are left out) and `choices.rs` (ask once then remember, `src/core/choices.ts`; promises
  become continuations, answers load from and save to the same JSON localStorage holds).
  Also the shortcut code: combos, labels, overrides and conflicts (`keys.rs`, from `src/ui/keys.ts`) and the shortcut sets (`keymap_sets.rs`). The keys code takes the picked set, the command list and the person's changes (`Overrides`, the prefs `keymap` field) as arguments; a command only has to give an id, keys and layers (`KeyedCommand`).
  Also the pure logic the renderer leans on, so `fl-render` only has to draw. It works on the plain document (`serde_json::Value`, as the store and the settlers do) and gives back plain values, with pixel bytes left as they are:
  `symbols.rs` (`src/core/symbols.ts`: matrices, finding what a symbol holds, editing in place, pairing and tweening instances, `symbol_frame` for the play modes), `pose.rs` (`poseAt`, `poseAtPlain`, `poseInstance`, `poseLive`, `instanceAt`, `shownDrawing`, `celOffsetAt`, the key offset wrapper and `sceneOf`; a posed instance is the instance plus a `posed` field, plain drawings come back as a borrow),
  `camera.rs` (`cameraViewAt`, `layerCameraMatrix`, `setCameraKey`, the parallax and fit maths), `tween_cut.rs` (cutting a tween at a frame), `ease.rs`, `motion_path.rs`, `folders.rs` (chains, levels, the layer tree), `shared_layers.rs`,
  `shape_tween.rs` (`morphShapes` with hints, strokes, text and emitters) with `gradient.rs` and `trim_tween.rs`, `repeats.rs` (`withRepeats`, with `repeatMove.ts`) on `shape_geom.rs` (bounds and `transformShape` from `src/canvas/geometry.ts`), and `slice.rs` (`unitBegin`/`unitEnd` and the time slicer, given a clock).
  What text, particles and the rig register (a kind's box, move, pose, and the layer binder) is a hook here: `shape_kinds.rs` and `layer_kinds.rs` hold the registries, and `pose::Kinds` is what the pose functions take. The renderer's own kinds (drawing, hit tests, reading) are left to the renderer. Nothing is cached: the TypeScript's pose cache gives the same object for the same frame, which a Rust value has no use for.
- `fl-geom`: beziers, booleans, offsets, fills, hit tests (`src/geometry`).
- `fl-render`: the single renderer (`src/core/render.ts`), on Vello. `build` turns a posed document, a frame and a view into draw ops with every matrix composed in f64 (`scene`); `cpu` (vello_cpu: tests, exports) and `gpu` (Vello on wgpu) draw the same ops. The vector picture is in (fills, brush strokes, line styles, trims, tips, gradients, symbols, tweens, repeats, camera, folders, layer opacity, pixel layers and tilemaps as nearest-neighbour `Op::Image`s from `pixels.rs`, cut to the part in view; pixel bytes live outside the document, so `build_scene_blobs` takes `Loaded::blobs`); `Scene::unsupported` names what a frame has that is not drawn yet (blend modes, masks, effects, text, particles). `tolerance` holds the per-case limits against `goldens/render`; `golden` the comparison. `cargo run --release -p fl-render --example render-goldens` writes golden | vello_cpu | Vello | difference sheets to `target/render-sheets`; `--example frame-times` times a frame; `--example curve-cut` times and checks the builder's curve cutting (5,000 strokes at 4K, 8x supersampled truth, every golden at each cut).
- `fl-app`: the eframe app, built as the `frameling` binary, one folder per feature under `src/app/`. `app/shell/` is the shell: the themes and looks (`theme.rs`: today's 24 themes as a token table, laid onto egui's style; cosy and crisp), the fonts (`fonts.rs`: Nunito and Inter, the Electron app's own files cut to one file per weight by `assets/make-fonts.sh`), the icons (`icons.rs`: the same 163 drawings as SVG, rasterised to the pixel size asked for, so they stay sharp and keep their faint parts), the fuzzy matcher and the palette's ranking (`matcher.rs` from `match.ts`, `palette.rs` from `palette.ts`, `localecmp.rs` for `localeCompare`), the menu bar (`menus.rs` resolves `MENUS` and `SUBMENUS` as data), the widgets that draw them (`palette_ui.rs`, `menu_ui.rs`, `widgets.rs`), the keys (`keyboard.rs`: egui key events into `fl_doc::keys`, today's dispatch rules) and the command handler table (`commands.rs`). The registry says what commands exist (all of today's, from the catalogue golden); the table says which the native app does yet, and a command with no handler shows greyed with a note. A feature registers its handlers with `shell.commands.register(id, Handler::new(..).enabled(..).checked(..))`. Settings are one JSON file with the same field names as the Electron prefs (`prefs.rs`). `main.rs` only wires the shell in: `shell.begin(ctx)`, `shell.top_bar(ui)`, `shell.overlays(ctx)`. The host (`canvas/host.rs`) puts the shell around the canvas and hands the canvas's commands to the shell's table, so keys, palette and menus all run them one way. `app/canvas/` is the canvas (phase 4): `load.rs` opens a file on a worker thread (the command line, the Open dialog, a file dropped on the window), `compose.rs` makes one frame of it into ops (`backdrop.rs`: the canvas colour, the page's shadow and the checkerboard; the ghosts under the picture; the picture, cut to the page), `surface.rs` draws those on the card with Vello into a texture on egui's own device and gives egui the texture (no readback; drawn again only when something changed), and `mod.rs` (`CanvasView`) is the part that sits in a window: the wheel, the pointer, Space, Alt and the keys, the view kept in the store (`ui.zoom`, `panX`, `panY`), playing, and the turn chip. The pure parts are ported from `src/canvas` and held to goldens: `view.rs` (`view.ts`: zoom about a point, steps, fit, clamp), `turn.rs` (`turn.ts`), `ctl.rs` (`controller.ts`: set, pan, zoom, fit, centre, 100%), `wheel.rs` (`input.ts`, `wheelStream.ts`, `wheelNotch.ts`, `altPress.ts`), `onion.rs` (`onion.ts`, `ghost.ts`, `lightTable.ts`, `clipScope.ts`) and `playback.rs` (`clipPlay.ts`, `playback.ts`, `inout.ts`). `commands.rs` has the canvas's commands as data (ids, labels, keys and words as the catalogue has them) and `keys.rs` turns an egui key press into the event the shortcut code reads; `host.rs` is a window with only the canvas in it (and the timeline strip under it), which the dock and the rest replace as they arrive. `app/timeline/` is the timeline panel (phase 4b, reading only): `TimelinePanel::ui(ui, store, env)` is a plain widget the dock will hold, drawn from the theme tokens and icons with only the rows and frames in view and what it works out of the document kept until `Store::doc_version` moves (scrubbing never works it out again). It picks a frame (click or drag along the ruler) and a layer, scrolls and zooms the grid (wheel, Ctrl and wheel, the slider, Fit), folds the header into its "more" menu as the width needs, opens a layer's property rows, and shows keys, holds, tweens, shared drawings, the play range, clips, markers and the onion shading; frames and playing go through the store, so it and the canvas always agree. The pure parts are ported from `src/timeline` and held to goldens: `geometry.rs`, `layout.rs` and `rows.rs` (with `effects/rows.ts`), `tracks.rs`, `state.rs`, `header_fold.rs`, `fit_height.rs`, `range.rs`, `slots.rs`, `matters.rs`, `clip_layout.rs`, `layer_extras.rs` and `shared.rs`; the drawing is in `header.rs`, `layers.rs`, `piece_row.rs`, `grid.rs` and `style.rs` (`timeline.css` as helpers). Editing (moving keys, stretching holds, layer changes) is phase 5. `app/prefs/` is the Preferences window (`PrefsModal.tsx`), a modal the shell opens (the Preferences command, `Mod+,`, or a setting found in the palette, which lets a few "Preferences, ..." rows in after the best matches). The preferences themselves are `shell/prefs.rs`: every field of `src/ui/prefs.ts` with its default, and `Prefs::from_json` is `migratePrefs`, so a damaged or old file is repaired the same way (custom themes keep their colours as saved; working out the ones they leave out waits for the theme editor). `fields.rs` has the small kinds and the JavaScript habits (rounding, trimming, UTF-16 lengths), `index.rs` the rows of every page for the search (the fixed rows and the other names come from `goldens/prefs/tables.json`, the rest is built from the registry), `search.rs` scores them (`prefsSearch.ts`, exact scores), `light.rs` finds the words on a page to light a row (`prefsLight.ts`), `palette_link.rs` is `withSettings`, `choices.rs` keeps the remembered answers in `choices.json` beside the settings, and `canvas_link.rs` hands the canvas its wheel mode, Ctrl steps, zoom speed, Space tap and the person's own shortcuts. The window draws by hand to match today's CSS (`widgets.rs`: rows, switches, segmented buttons, sliders, buttons; `page.rs`; `window.rs`; `search_box.rs`), one file a page (`general.rs`, `themes.rs`, `behaviour.rs`, `keyboard.rs`; `later.rs` lists everything a page will hold greyed, with what it waits for). Held to `goldens/prefs`: 879 saved preferences (defaults, damaged values, seeded mutations), the rows, 586 searches, the palette's settings and `findOnPage`.

## Commands

```bash
cd native
cargo test                      # everything, including the goldens
cargo run -p fl-app             # the app (the shell for now: menus, palette, keys, themes)
scripts/capture.sh steps.sh     # screenshots of the app on a hidden X display (see the script's header); FRAMELING_SHELL_DEMO=all makes every command run, for pictures
cargo run -p fl-app -- drawing.frameling   # the app: the canvas, with a drawing open (Ctrl+O opens one)
# for a picture of the window, inside xvfb and never on the desktop:
xvfb-run -a -s "-screen 0 1600x1000x24" target/debug/frameling drawing.frameling --shot out.png --size 1400x900 [--frame 7] [--onion] [--turn 30] [--flip] [--zoom 2] [--play 1000] [--stats] [--prefs keyboard|general:search words]
python3 ../scripts/native/canvas-compare.py   # the canvas next to the Electron app's, same file, same size: target/canvas-compare/
python3 ../scripts/native/timeline-compare.py   # the timeline next to the Electron app's, both themes and looks: target/timeline-compare/
../scripts/native/timeline-clip.sh dark out/    # a clip of scrubbing the playhead out and back, in both apps (H.264)
target/debug/frameling --perf [--open-all] [--timeline-fit] [--clean]   # scrub a made-up 600 frame, 40 layer drawing and print the frame times
```

## Goldens

`goldens/` holds what today's TypeScript produces for a set of inputs, so every ported piece is proven against the
original rather than by eye. Regenerate after changing the TypeScript side:

```bash
NATIVE_GOLDENS=1 npx vitest run test/native/goldens.gen.test.ts
NATIVE_GOLDENS=1 npx vitest run test/native/settle.gen.test.ts   # the store's settlers (pairs, animation, text on a path)
NATIVE_GOLDENS=1 npx vitest run test/native/settle-variations.gen.test.ts   # the variations settler, gzipped
NATIVE_GOLDENS=1 npx vitest run test/native/registry.gen.test.ts   # registry, owners and choices: the whole app's catalogue and scripted runs, gzipped
NATIVE_GOLDENS=1 npx vitest run test/native/shell.gen.test.ts   # the shell: themes, the matcher, the palette's ranking, the menus and the icons, for an animated and a still drawing (palette and match gzipped)
NATIVE_GOLDENS=1 npx vitest run test/native/canvas.gen.test.ts   # the canvas: view, turn and wheel maths, the controller replayed through the real store, onion skin, ghosts and the light table, playback ticks against a manual clock (gzipped, in goldens/canvas; sin, cos and exp are held to 1e-9 and 1e-12 because V8's last digit differs, everything else exactly)
NATIVE_GOLDENS=1 npx vitest run test/native/timeline.gen.test.ts   # the timeline: rows, layout, property tracks, zoom, header folding, play range ends, shared drawings, over the kitchen sink, the test documents and the templates (gzipped, in goldens/timeline; the zoom slider's log and power to 1e-12, everything else exactly)
NATIVE_GOLDENS=1 npx vitest run test/native/prefs.gen.test.ts   # preferences: defaults, repairs of damaged saved values, the search index and its scores, settings in the palette, finding a row on a page (gzipped where large)
NATIVE_GOLDENS=1 npx vitest run test/native/keys.gen.test.ts   # shortcuts: combos, labels, text, the real commands per set, binding changes (gzipped)
npm run build && NATIVE_GOLDENS=1 npx vitest run test/native/render.gen.test.ts   # pictures from today's renderer: needs the build, draws in Electron under xvfb
NATIVE_GOLDENS=1 npx vitest run test/native/pose.gen.test.ts   # posing, symbols, camera, folders, shape tweens, repeats, slicer: 33 documents at every layer and frame, and 8,429 calls to 95 functions (gzipped, in goldens/pose; sin, cos and pow are held to 1e-12 because V8's last digit differs from fdlibm's, everything else exactly)
```

### Render goldens (`goldens/render`)

The reference pictures for the renderer (phase 3). Cases are in `test/native/renderCases.ts`: about 120 small, focused documents
(one thing each: fills, holes, brush lines, line styles, trims, tips, gradients, layer opacity, every blend mode, folders, pixel
layers, tilemaps, symbols and tweens, camera, repeats, background, scale, kitchen sink frames). The generator saves each document
with today's `saveFile` (`docs/<name>.frameling`, which fl-format's reader opens), then `scripts/native/render-goldens.cjs` draws it
through the built app's real Canvas2D with software drawing (no GPU), and writes `<case>.png` and fills in `cases.json`.

- `cases.json` per case: document, frame, scale, render options (`background`, `includeHidden`, `camera`), a starting tolerance
  (`maxChannel`, `maxShare`), `phase` (3, or 8 for what needs effects) and the picture's size and an FNV-1a of its bytes. It also
  lists what was skipped and why (onion skins are not drawn by the renderer, for one).
- Pictures are **straight (not premultiplied) 8-bit RGBA**, sRGB, as getImageData gives them.
- They are a reference to match or beat, not to copy pixel for pixel. `fl_render::golden` loads them and compares any engine's
  straight-alpha RGBA8 buffer with them: `compare` returns the mean and largest difference and the share of pixels that differ or
  are beyond the tolerance; `check` also writes golden | picture | difference to `native/target/render-diffs/<case>.png` on a miss.
- Two runs are byte-identical (documents, pictures and cases.json). The harness uses software drawing with the colour pinned to
  sRGB (`scripts/lib/gpu.cjs`), so a GPU does not change them.

## House rules

Barro's: long hand-formatted lines, so no `cargo fmt`; British spelling; no em dashes. Before anything that runs every
frame, uses the GPU or holds memory, read `/mnt/109313D2109313D2/projects/barro/docs/LESSONS.md`.
