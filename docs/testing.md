# Testing and checks

Two kinds of check:

- **Vitest** (`npm test`): fast, headless, no Electron. Runs in CI on every pull request.
- **Electron harnesses** in `scripts/`: drive the real built app (real Chromium canvas, real input events, sometimes
  the real main process) for what jsdom can't do: pixels, video, iframes, workers, accessibility, timing. Run by hand.

## The display rule

Every screenshot, recording, Electron check and automated test runs inside xvfb (or a similar hidden session), never
on the desktop someone is working at, so neither gets in the other's way. Every Electron command below is written in
that form:

```bash
xvfb-run -a -s "-screen 0 1600x1000x24" <command>
```

`-a` picks a free display number; the screen is big enough for the 1400 x 900 and 1280 x 800 windows the scripts
open. Inside xvfb, `SHOT_SHOW=1` puts the shot window on the virtual screen rather than parked off it, which is what
we want there.

Most harnesses also keep their window off-screen or hidden on their own (see "The off-screen window" below), but that
is a fallback, not a reason to run them on a live display.

## Vitest

```bash
npm test                                   # vitest run: everything under test/
npx vitest run test/io/file.test.ts        # one file
npx vitest run test/timeline -t "retime"   # a folder, filtered by test name
npm run typecheck                          # tsc --noEmit (also part of npm run build)
```

`vitest.config.ts` picks up `test/**/*.test.ts` and `*.test.tsx`. Tests run in Node; UI tests opt into jsdom with
`// @vitest-environment jsdom` on their first line. There is no canvas in jsdom, so pixel checks live in the Electron
harnesses. Tests that need the whole app's registries import `src/renderer/features` (every feature registering its
commands, tools, panels and help).

What's in `test/`, by folder:

| Folder | Covers |
|---|---|
| `a11y/` | Contrast of theme tokens, the roving tab index helper, and the shortcut clash test (below). |
| `artboards/` | Artboard model (switching, content swap), per-artboard export, fitting shots of different sizes (`fit.test.ts`: the camera keys and bars of a joined film) and the press-to-open rule the timeline follows. |
| `audio/` | Sound clips, mixing, the audio engine. |
| `camera/` | Camera layer ops. |
| `canvas/` | View maths, input, grids, snapping, resize, pixel helpers, rulers, the lost-canvas hint, theme colours. |
| `core/` | Camera maths, ask-once choices, gradients, held frames, shape tweens (including text), symbols. |
| `effects/` | Effect model and how effects look inside symbols. |
| `clips/` | How a clip plays (`src/core/clipPlay.ts`): the order of one pass, stepping, repeat counts, baking for formats without direction, reading a clip from a file. Exporters are in `export/clip-play.test.ts`. |
| `export/` | Every writer (APNG, GIF, sheet, SVG and animated SVG, Lottie, PDF, PSD, ProRes, YUV, playable, Godot, Godot add-on, Godot bones), the plan, capabilities, engine presets and fidelity. `*-e2e.test.ts` load the output in a real Godot 4 and are skipped unless `GODOT_BIN` is set. |
| `geometry/` | Fill, flood, merge, morph, pen, raster, tracing; combining shapes (`boolean.test.ts`: join, cut out, overlap, punch, colours kept, curves refitted); dashes, arrow heads and width along a line (`line-style.test.ts`); and recognising a rough stroke as a line, circle, box or triangle (`quickshape.test.ts`, with rates over many wobbly strokes). |
| `integration/` | Whole-feature runs: the kitchen sink document, selecting mid-tween, nested editing, tiles inside symbols. |
| `interactives/` | The .flplay round trip. |
| `io/` | The .frameling file, PNG, sound in files, recovery, kept work, versions, save-as history, the user library (main side), cross-platform paths, reference layers, and that `brand/mascot/*.frameling` still load. |
| `lipsync/` | Audio analysis, mouth charts, applying to a symbol. |
| `particles/` | Emitter maths and determinism. |
| `perf/` | Work counting against a fake canvas (`fakeCanvas.ts`): cache hits, bitmap builds, look-ahead depth. Never asserts on time. |
| `pixel/` | Pixel tools, maths, paths, the pixel workspace. Picture import: `import-gif.test.ts` (the GIF reader against real GIFs in `test/fixtures/gif`, made by `scripts/fixtures/make-gif-fixtures.py` with Pillow, ImageMagick and ffmpeg, next to what Pillow says each frame is), `import-apng.test.ts` (the animated PNG reader against real files in `test/fixtures/apng`, made by `scripts/fixtures/make-apng-fixtures.py` with Pillow and ffmpeg, plus a hand-made file for blend-over and dispose-previous; interlaced (Adam7) APNG and still PNG files are in the same folder; animated WebP needs a real Chromium and is checked with and without ImageDecoder: `xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/webp-import.cjs`; `import-webp.test.ts` covers the pure-JS WebP demuxer and the frame compositing), `import-trim.test.ts` and `commit-rect.test.ts` (trimmed on build, dirty-rectangle commit; `test/perf/pixel-commit.test.ts` prints the 4000 x 4000 numbers), `session-tiles.test.ts` (the pixel session copies tiles on first touch and matches a whole-grid edit), `slice-keys.test.ts` (slices that change between frames), `slices-boards.test.tsx` (slices on every board and layer), `import-sheet.test.ts` (grid and gap slicing, sheet JSON, the four ways, adding to a drawing), `import-dialog.test.tsx`; slices: `slices.test.ts` (maths, file, Aseprite, the export text), `slices-ui.test.tsx` (tool and panel); `import-aseprite-bin.test.ts` needs `ASEPRITE_BIN`. `way.test.ts` (the four ways, conversions both directions, the file's `sprite.way`), `wells.test.ts` (Paint and Back, the Spray), `ways-flow.test.tsx` (Quill's chooser and starter cards, the Aseprite keys ask, the change dialog, the layout that follows the way, moments), `sheet-mode.test.ts`, `quests-ways.test.ts`. Under `?debug` the "ask once" pixel questions and Quill's moments are skipped so scripts are not blocked; `__framelingPixel.ask(true)` turns them back on for a picture of them (`src/pixel/harness.ts`). |
| `soft/` | Soft paint on pixel layers: the falloff, dithering and blend maths, strokes through a real pixel session, the settings and the tools' registration. |
| `dry/` | Chalk and charcoal on pixel layers: the papers (even spread, seamless tile), how much pigment a pixel takes from pressure and paper height, strokes through a real pixel session (light is a thinning of hard, second pass builds up, crisp grain, locked palette, streaks), the settings and the tool's registration. |
| `dab/` | The pixel brush: the dab maths (tip edge matching the soft falloff, spacing, scatter and jitter repeatable from a seed, turning with the line, snapping to the pixel grid), strokes on a plain buffer (sharp pixels only, anti-aliased edges, flow building to opacity, a locked palette, picture tips, mirror), the saved pixel brush (`spec.test.ts`), the brush in use as one thing (`live.test.tsx`), and the tool, its commands and the picker samples. The pixel side of the library is in `brushes/pixelLibrary.test.ts` and `brushes/pickerPixel.test.tsx`. |
| `retouch/` | The clone stamp, blur and sharpen brushes: the offset rules (aligned or not, where the ring shows), the clone reading the picture as it was before the stroke so it never smears, blur and sharpen on a plain buffer (a hard edge softens only where the brush went and the light overall stays put, a flat colour stays flat, see-through is blurred properly), and the tools on a real pixel layer (Alt-click, Ctrl-click and first-click choose the source, one undo per stroke, the question asked once after the first stroke). |
| `tone/` | Curves and Levels: the curve evaluation (through every point, never overshoots, only rises where the points rise, ends held, points kept apart), the levels table and the handle maths, the two together per colour (levels first), the histogram and the automatic points, and the dialog and commands on a real layer (one undo with the right name, a selection and a locked palette honoured, keyboard on the points). |
| `platform/` | The web bridge (IndexedDB through `fake-indexeddb`). |
| `plugins/` | Manifest checks, manager, ops, runtime and sandbox (with `harness.ts`). `app-power.test.ts` is the `app` permission (a plugin must ask, and a command that reaches outside the drawing is refused whatever it sends) and `console.log` through the host. |
| `scripts/` | The Scripts feature: the model (wrapping, pasted-code rules, becoming a plugin), what may be pressed, undo grouping in the store (`group.test.ts`), the runner against the real prelude and runtime (one Undo step, nothing half done, Stop, the watchdog), where scripts are kept and what happens to ones inside a drawing (`state.test.ts`), where the panel lives: the bottom drawer beside the timeline, closed until asked for, a window of its own one press away and back (`place.test.ts`; `test/animation/gate.test.ts` holds the rule that the drawer exists when either the timeline or Scripts wants it). |
| `quests/` | Quest engine, groups, hooks, predicates, the library and the runtime. |
| `golive/` | The Go live quest: the checks as pure functions (`logic.test.ts`), and the quest in the real app (`quest.test.tsx`): offered only while the streaming tools are on, asks audience features' two questions itself instead of deferring them, waits for a copy or a save to really happen, and agrees with the palette command, the Streaming menu, the Streaming tab button and the help route. |
| `rig/` | Bone maths, posing, caches, stretch, weights. |
| `select/` | Pixel selection, masks, vector lasso. |
| `clipboard/` | Copy and paste with other apps: which paste it is, where a picture lands and how big, shrinking, hard edges, the words said, the picture symbol (`plan.test.ts`, `picture-symbol.test.ts`), and pixels pasted on a vector layer through the real commands (`paste-across.test.ts`). Anything that needs a canvas or the real clipboard is in `scripts/e2e/clipboard.cjs`. |
| `symbols/` | Motions and symbol and shape ops. |
| `templates/` | Every starter template builds; community templates; setup. |
| `text/` | Text layout and animators. `pixel-text.test.ts`: the pixel font tables (every entry well formed, every ASCII character present), layout (whole cells, whole-number scale, bold, spacing, line up, caret and selection boxes), and typing on a pixel layer through the Text tool (floats until finished, one undo step, palette lock snap, edge cut-off, locked layer). Its help picture and the before/after look come from `scripts/docs/help/pixel-text.cjs` and `scripts/docs/ab-pixel-text/`. |
| `repeat/` | Repeat (`src/repeat/`, `src/core/repeats.ts`, `src/geometry/repeat.ts`). `maths.test.ts` is the placing maths as pure functions (grid steps and the 400 limit, a ring's spacing and fan, turned or upright copies, mirrors across any line or a point, the handles' drag, reading a repeat) and that the mirror is one mirror: the same matrices as Mirror drawing for an up-and-down or sideways line. `pose.test.ts`: the copies as drawn (order, ids, caching, the live drawing, a brush line, grouped shapes on an upright ring), where a repeat reaches, and the file (kept through save and open, an old file unchanged, a bad repeat dropped or put right). `ops.test.ts`: the commands and their reasons, the ring's ask-once answer, grouping, a typed number as one undo step, Take off and Turn into shapes, and the Repeat tool dragging a centre onto a guide, with Ctrl letting go. |
| `text/` | Text layout and animators. `pixel-text.test.ts`: the pixel font tables (every entry well formed, every ASCII character present), layout (whole cells, whole-number scale, bold, spacing, line up, caret and selection boxes), and typing on a pixel layer through the Text tool (floats until finished, one undo step, palette lock snap, edge cut-off, locked layer). Its help picture and the before/after look come from `scripts/docs/help/pixel-text.cjs` and `scripts/docs/ab-pixel-text/`. `on-path.test.ts` is text on a path: the letter-placing maths as pure functions (the curve as a polyline, walking a circle clockwise or anticlockwise whichever way it was drawn, outside and inside, open lines read left to right, start, line-up, offset, spacing, going on straight past an open end), the box, hit test, SVG and sprite matrices, reading and saving (old files, damaged curves), and the store: the command in one undo step, the words following their line when it moves, is reshaped or undone, a copied key's words following the copy of the line, and Take off the curve. Its help picture and the look come from `scripts/docs/help/text-on-path.cjs` and `scripts/docs/ab-text-on-path/` (both use `scripts/docs/help/_text-on-path.cjs`), and `scripts/e2e/export.cjs --only=svg,png,gif,sheet --templates=blank-vector --cases=text-on-path,text-on-path-godot` checks the exports of words round a ring, including a real Godot load (`GODOT_BIN`). |
| `trim/` | Lines that draw themselves (`src/trim`, `src/geometry/trim.ts`). `geometry.test.ts`: the window (start after end, slide and wrap on a loop, stop on an open line), exact curve cutting and lengths, several outlines together or in order, brush points with pressure. `draw-on.test.ts`: draw on and rub out (keys, glide, `origin` pairing, a hold cut at the playhead, a gap closed), setting a trim at a frame (cutting a key, holding a glide's progress, shared drawings), the timeline row and moving its keys, what shows (fill stays whole, arrow head rides the end, no dot at 0%, brush lines pick whole), blending for brush lines and morphs, and the file round trip with damaged values. `export.test.ts`: when a trim can stay native (`nativeTrim`), Lottie's `tm` and the moving SVG dash, the frame by frame fallbacks, and the carry table. `panel.test.tsx` (jsdom): the commands, the ask-once `trim.order` choice, and the Draw on panel. The help clip comes from `scripts/docs/help/draw-on.cjs`. |
| `import/` | Bringing work in from elsewhere (`src/import/`). `svg.test.ts`: the XML reader (entities, doctype bombs, depth, plain error messages with line numbers), colours, lengths, transforms, path data (every command, arcs, flags that run together, closing curves, errors keep what was read), style sheets, then whole SVGs in `test/fixtures/import/` (an Inkscape-style and an Illustrator-style file), the badge the help pictures use, a round trip through the app's own SVG export, every kind of thing it leaves out and says so, and hostile input. `psd.test.ts` + `psdBuilder.ts` (a small PSD writer that makes what the app's writer can't: raw, RLE, zip and zip-with-prediction channels at 8 and 16 bits, an `Lr16` block, masks in their own box, adjustment, text, smart object and style blocks, odd blend keys, CMYK and 32 bit headers): reading, the app's own PSD export read back, every refusal sentence, a cut-short file at every length and a flipped byte at every third position (must read or throw `LayeredProblem`, never anything else). `ora.test.ts`: OpenRaster zips built in the test. `sequence.test.ts`: natural sort, runs, gaps, junk, the PNG sequence zip round trip (export naming in, exact pixels out), timing, and damaged zips. `pieces.test.ts`: fitting and centring. `flow.test.tsx` (jsdom): each import end to end in the store (new drawing, add to the open one, undo, the toast and the "See what was left out" list, every broken file leaves the drawing as it was). The help pictures' scene is made by `scripts/fixtures/make-import-fixtures.ts` (run from the repo root; the command is at the top of the file) into `scripts/docs/help/assets/` (`import-scene.psd`, `import-scene.ora`; `import-logo.svg` is hand written). |
| `aseprite/` | The Aseprite reader and importer: `writer.ts` writes .aseprite files chunk by chunk (every colour depth, cel type, palette chunk, tags, slices, user data, tilesets) and `import.test.ts` checks every pixel of the imported frames. `aseprite-bin.test.ts` needs `ASEPRITE_BIN`. |
| `tiles/` | Tile model, copy with alpha, export and edit. `collision.test.ts` (shapes, custom values, copying, the file round trip and a hand-edited file), `terrain.test.ts` (edge tiles, wanted edges, picking and healing), `props-export.test.ts` (the Godot, Tiled and JSON text, editing with a tile open, a stroke with edges). `godot-tiles-e2e` needs `GODOT_BIN`: it loads the TileSet with its physics layer, custom data layers and terrain set, fires rays at the collision in a running scene, and checks the edge tiles against what Godot's own terrain brush picks. |
| `timeline/` | Timeline ops, geometry, playback, play range, hold until next, tween offer, the detailed timeline and both panels. Copying keys: `frame-clip.test.ts` (the pure copy and paste: holds, new drawings, making room or covering, several layers, vector and pixel across kinds) and `frame-clip-commands.test.ts` (on the store, as one undo step). |
| `tools/` | Brush, selection, shapes, merge mode, wells, hold drawing, drawing gaps, follow-ups. |
| `offset/` | Moving a key's drawing (`src/core/offset.ts`, `src/timeline/offset-core.ts`): `offset.test.ts` (cleaning, showing, the saved version, repair of odd files), `nudge.test.ts` (moving, cutting a hold, glides, folders, copies, undo), `exports.test.ts` (SVG, animated SVG and Lottie), `sheet.test.ts` (the mascot sheet builder with folders, blends and offsets, and `blendPure.ts`), `variation.test.ts`. |
| `nudge/` | The empty-page line and Quill's tip after the first drawing: when each shows, when it goes, when it stays quiet (Show Quill off, choice off, harness, playing, mid stroke), the three-times cap, Not now being remembered. Under `?debug` both stay quiet so existing pictures are unchanged; a capture turns them on with `window.__framelingAsk = true`. |
| `quillpet/` | Quill as a pet: the model and mood (nothing decays, no unhappy mood), his things, presents and quills, the panel. `potter.test.ts` is his pottering round his room: seeded ten-minute runs that must never repeat, never fall into a pattern of one to four moves three times over, and keep a spread of things, places, lengths and ways, plus a check the loop detector would catch a plain four-move loop. `potter-cost.test.tsx` is the cost budget: one timer ticking once a second while he is on show, and none when he isn't drawn, the panel is off screen, the window is unfocused, the page is hidden, the animation plays, or the panel is closed; reduced motion keeps him still. `made.test.ts`, `madeNow.test.ts` and `yours.test.tsx` are his room filling with what you made: only real work counts (drawn in and saved, not a template or an unedited file, not an empty drawing), an empty room when there is none, new work appearing by itself, nothing removed as time passes, and Stream-safe names and blank pictures. The cost of having the room open is measured by `scripts/perf/quillroom.cjs` (`xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/perf/quillroom.cjs`), and the A/B of an empty room against one with your work in it is `scripts/docs/ab-quill-your-work/` (`npm run help:media -- --entries scripts/docs/ab-quill-your-work --out <raw>`, then `sheet.py <raw> brand/ab/quill-house-your-work`). |
| `quillreacts/` | Quill reacting to the audience. `sign.test.ts` is the cleaning of chat's words for a sign (cut to 60, plain text only, no links, @names, emoji or odd characters, only `text` read). `app.test.ts` is the feature on the real gate: every action listed and view-and-words only, the cooldowns, a sign waiting for a yes (yes, no, no answer, Stop, never take signs), no trace of the words afterwards, nothing touching the document or the pet, and a source guard that the folder has no store, network or desktop import. Its debug hook is `__framelingQuillReacts` (`react`, `submit`). `welcome.test.ts` is Quill welcoming a follower, subscriber, cheer or raid: the display name cleaner (any language kept, tricks and emoji out), a crowd of three hundred held as a count and four names, a name said straight out by default, and under Ask me first covered and asked about before it reaches the screen or the stream overlay (no answer meaning a welcome without the name, the names-left-out list only kept under that answer), Never use names asking Twitch for nothing, and Stop dropping everyone waiting. |
| `promptjar/` | The prompt jar. `logic.test.ts` is the pure rules: the shared cleaner on prompts (and that signs use the same one), the cap, repeats, picking, pasted lists, and that only words go to storage and are cleaned again on the way back. `app.test.tsx` is the feature on the real gate: one view-only action, nothing arriving on screen unasked (no toast, card shut, the chip a number only, the queue a label only), Stream-safe hiding a pulled prompt until Show it, the cap, pull, pass and put back, emptying in one click (and the saved copy), and nothing that names anybody stored. Its debug hook is `__framelingJar` (`submit`, `add`, `pull`, `state`). |
| `flow/` | Clip flow inputs (`src/flow`, `src/core/flow.ts`). `inputs.test.ts`: how checks compare, which arrow is picked (Any clip first or last, gated triggers, "as soon as"), editing inputs and checks (renames follow, kind changes reset), the file (old flows unchanged, nonsense dropped, round trip), the manifest and what each export says it carries. `try-it.test.ts` (jsdom): Try it switching clips as an input changes. `godot-inputs.test.ts`: the Godot script in a real Godot 4 (`GODOT_BIN=/mnt/109313D2109313D2/godot-editors/editors/godot.linuxbsd.editor.x86_64`, under xvfb), including the cross fade. The help clip comes from `scripts/docs/help/animate.cjs` (`clip-flow-inputs`). |
| `ui/` | Quill is one place at a time (`quill-one-of-him.test.tsx`: the claims, the real panel and toasts, and a scan that every `<Quill>` names its surface), dock (model, live state and workspaces, stacked tab groups, floating windows and dragging, tool group names), Reset panels to defaults (`panelsBack.test.tsx`: what the panels go back to, what counts as a mess, windows docked or left, Undo in its own workspace only, the lock, the menus and the command), right dock, panelInfo, tab fitting, menus, keyboard and keys, palette, themes, sounds, onboarding, Quill (runtime, view, goodbye, lines), starters, example cards, and the help checks. `ui/css-vars.test.ts` fails when a `var(--x)` in the CSS or in an inline style is not defined anywhere (a theme token, a stylesheet or a style prop), because an undefined one just takes its fallback. |
| top level | `smoke.test.ts` (package targets), `core.test.ts` (store, undo, registries), `case-sensitive-imports.test.ts`. |

Godot checks inside vitest:

```bash
GODOT_BIN=/path/to/godot-4-editor npx vitest run test/export/godot-e2e
```

### Help audit

```bash
npm run help:audit
```

Runs `test/ui/help-audit.test.ts`, `help-media.test.ts` and `help-words.test.ts` (all three are part of `npm test`
too) and prints the full report. The topics' words load on demand, so these tests `await loadHelpBodies()` first (do the
same in any test or script that reads `helpBody()` or runs `searchHelp`). Fails when:

- a command has no help topic;
- a topic has no picture or clip, or names a file missing from `public/help/`: a topic names a base file (`select.png`)
  and both `select-dark.png` and `select-light.png` have to exist (a clip also needs `tour-dark-poster.png` and
  `tour-light-poster.png`);
- a file in `public/help/` isn't used by any topic (a video's poster counts as used);
- a `help:` link points at a topic or heading that doesn't exist;
- a topic names a shortcut no command has any more (keys from `KEYMAP_SETS` and a few browser keys are allowed);
- a **Menu > Item** path in a topic's words isn't in the menus (the bar's own titles, submenus and **Preferences > Page >
  Row** all count; `Window` and the panel row's `⋯` button are left alone). `test/ui/menu-paths.test.ts` runs the same check over
  every topic, including hidden Interactives ones, and over every other string in `src/` (tips, quests, hints), with
  Interactives on. Write a path in bold with ` > ` between the parts, spelled as the menu says it (a trailing `...` and a
  bracketed aside are optional). The failure says where the thing moved to. Logic: `src/ui/help/menuPaths.ts`;
- a topic is over 500 words (over 400 is listed in the report).

`help-words.test.ts` checks the plain words people type ("rubber", "lost my work") bring up the right topic in the
top three. Add a pair there when someone can't find something. The audit logic is `src/ui/help/audit.ts`.

### Shortcut clash test

`test/a11y/shortcuts.test.ts`: no two commands share a default shortcut where both can work (two tools may share a
letter when they belong to different layer kinds, like the Brush and the Tile brush on B), every command has a plain
name for the palette, and each shortcut set in `src/ui/keymapSets.ts` is clash-free, names only real commands, and
keeps the person's own changes on top. The clash logic is `allConflicts` and `sameContext` in `src/ui/keys.ts`.

### Findability audits: test/findability/

The help audit proves a thing exists. These prove somebody can get to it, which is a different question: the help
audit passed the whole time a panel could not be found.

- **A drawing with no animation** (`still.test.ts`): Frameling opens to a still picture, with no timeline, frame rate or
  animation tools in the way (`src/core/animation.ts`, `src/core/animationGate.ts`). The audit counts what a still has on
  offer beside the same drawing with animation on (`STILL_LOAD` in `known-gaps.ts`, exact, only meant to go down), checks that
  every animation command a still tucks out of the menus is still in the command search and says how to get it, and that
  "animate", "frames", "timeline" and "animation" put Add animation first. The other audits keep measuring the drawing with
  animation on (`SITUATIONS`), so their numbers still mean "most on offer"; the still one is `STILL_SITUATION` in `app.ts`.
- **The phrase table** (`phrases.test.ts`): plain sentences a person would type ("rub out", "turn it upside down",
  "save a gif"), each paired with what they meant. Every one must put the right command or topic in the top three of the
  command palette, as the palette shows them. **Add a row every time anybody can't find something.** When a row misses,
  fix it with a single-word keyword on the command, not a multi-word one. A sentence that misses and can't be fixed yet
  goes in `KNOWN_MISSES` in the same file, where the test checks it still misses, so a fix is noticed. The right answer
  must also be FIRST: a row with wrong answers above it goes in `RANKED_BEHIND` (`known-ranked-behind.ts`) with its
  exact rank, so the palette cannot get worse while the test stays green. A second check asks about thirty plain words
  ("settings", "test", "address") and fails when more than one of the top five is a stream command
  (`CROWDED_WORDS` holds today's, exact, and can only shrink).
- **Reachability** (`reachability.test.ts`): every way into every command (palette, menu, tool rail, key, something on
  screen). A command that only the palette reaches, or that only a key reaches, fails, unless it is in
  `known-unreachable.ts`, which can only shrink. "On screen" is read from the source (a component that names the
  command), so it cannot tell a button behind a closed panel from one in view.
- **State coverage** (`state-coverage.test.ts`): for a new drawing, a vector drawing with and without a selection, pixel
  art, a tilemap, a symbol open, playing, a drawing with clips, and every optional feature switched off, what is
  present, greyed or absent. It fails on absent and unexplained, and counts what still goes quiet (`known-gaps.ts`).
  A greyed command must also say what would turn it on (`reason` on the command, or `src/core/commandReasons.ts`),
  checked in every state it greys in; the ones that don't yet are on `known-no-reason.ts`, which can only shrink.
  The small-screen layout and a panel that is on screen but empty need the running app, so they are not in here.
- **Feature states** (`feature-states.test.ts`): state coverage only knows document situations. This sets up the states
  a FEATURE has (`FEATURE_STATES` in `app.ts`: no desktop, just installed, live, a vote going, a round going, a prompt
  in hand, a dare on, Quill hidden, a sound, a camera, text selected) and looks at every command of every optional
  feature in each one: each state must turn on and grey what it says it does, a greyed command must say a true,
  one-line sentence there, and every command must be on in at least one state (`NEVER_SEEN_WORKING`, only shrinks, and
  empty today). Being on is not the same as working, so `commands-run.test.ts` runs the tiles, rig, flow, particles and
  pixel text commands in their state and checks each one did what it says. Two traps: `inFeatureState` puts the world
  back the moment its body first awaits, so an async body must use its own set-up and tidy-up (see `inState` there); and
  a state that makes a command's job already done (a tile already solid) needs a first step in `FIRST`.
  Each feature is also switched off on its own: its commands, panels and help must go, no menu list may be left
  empty, "Turn on" must be offered, and switching it back on must restore the palette and menus exactly. **A new
  feature adds a state here** for whatever it has (something running, something picked).
- **Crowding and depth** (`crowding.test.ts`): how deep a menu entry is (cap 3 clicks, `DEEP_IN_MENUS`), how long any
  menu or submenu is (cap 30 entries, `LONG_LISTS`), how much a whole top-level menu holds (cap 150, `BIG_MENUS`), and
  how much of the palette, menus, feature switches and help belongs to the stream family (`STREAM_LOAD`, exact).
  Lists made of the person's own things (saved brushes) are named exceptions; everything else over a cap is on a list
  in `known-gaps.ts` that can only shrink.
- **The ledger ratchet** (`ledger.test.ts`, `ledger-logic.ts`, `ledger-history.ts`): every exact number in `known-gaps.ts`
  (menu sizes, list lengths, the still and stream loads, the tools that leave the rail) has a history in
  `ledger-history.ts`, one dated row each time it changed, with the reason in words. The last row has to equal the number,
  so a number cannot rise, fall or appear without a row, and a row needs a sentence (at least eight words; "needed" and
  "todo" do not count). When it fails it prints the row to add. The easy half is changing the number; the half that
  matters is the reason, and the better fix for a rise is usually to take something out of a menu instead.
  Taking something out of a menu is only allowed when a control on screen already does the job: list it in
  `src/ui/paletteFirst.ts` and give that control a `data-command`. `test/ui/leftOutOfMenus.test.ts` checks the command is
  real, named by a component, and in no menu; the reachability audit still counts the palette alone as no way in.
  A tool is only left out where the rail shows it on every kind of layer it works on, the Pixel workspace's narrower rail
  included (that test reads the rail itself); the five that rail leaves off stay in Tools > Tools off the Pixel rail.

- **Moved commands** (`places.test.ts`, `places-logic.test.ts`): every audit above asks "can it be reached?", which a
  command passes before and after being moved. This asks "is it where it was?". `places.json` records, for every
  command, its menu (and so its depth), name, shortcut, feature switch, whether it is in the palette, and the words
  that found it. Any difference fails in plain words ("Capture view moved. It used to be in X; it is now in Y. That is
  deeper: 3 clicks, it was 2.") with a paste-ready line, until the move is written in `known-moves.ts` with why. A
  chain of moves (A to B to C) takes a line per step. Commands the record does not know are not checked, up to 10 percent
  of them; `PLACES_WRITE=add npx vitest run test/findability/places.test.ts` records them (about a minute), and
  `PLACES_WRITE=rebase` re-records everything and empties `known-moves.ts` when a release is cut. **The half no test
  can do:** when a look moves something, say the old place and the new one in a sentence.

`FINDABILITY_REPORT=1 npx vitest run test/findability` prints the whole table, including every tool that leaves the
rail and how many greyed commands say why.

### Brush parity: test/brushes/parity.test.tsx and test/brushes/parityGaps.ts

The vector Brush and the pixel brush are meant to offer the same brushes and the same controls (see `brand/ab/brush-parity/table.md`
and `plan.md`). This test keeps count of what still isn't the same, so the gap can only close.

**Controls.** Every control in the brush options carries an optional `control` prop (`Slider`, `Toggle`, `Choice`, `ActionButton`,
`Field` in `src/canvas/controls.tsx`), which shows up as `data-control="size"` on the element and is read by nothing but this
test. Ids are plain kebab case, and the same id on two panels means the same control (`size`, `spacing`, `mirror`, `save-as`).
The test mounts the vector Brush (every tip, Catch on paper on and off, a saved brush that has been changed) and the pixel side
(the plain Brush on a pixel layer, the Pixel brush with a picture tip, paper, dynamics, taper, dual tip and a locked palette,
every Soft paint kind, Chalk and charcoal) with every fold open, plus the brush list's drop down, and collects the ids. An id on
one side only has to be in `parityGaps.ts`; an id in `parityGaps.ts` that is now on both sides has to come out.

**Brushes.** Every vector starter and every pixel starter is either in `BRUSH_PAIRS` (the same job on both sides), in
`ONE_SIDED_VECTOR_BRUSHES` / `ONE_SIDED_PIXEL_BRUSHES` (made on one side only; the other half is a translation), or in `TRANSLATES_FINE` (made on one
side, and the translation loses nothing). Since piece 6 the brush list is one list for both kinds of layer: the test checks it is the same list on both,
that each pair appears once, and that every brush has both halves, made or worked out, and reads as a valid brush.

**One brush that follows the layer** (piece 6). `test/brushes/translate.test.ts` holds `toPixel` and `toVector` (pure, best effort, round trip, never change what
they are given) and the lines for what a kind of layer cannot draw. `test/brushes/pair.test.ts` is the `pair` field: reading, writing, old files and the merged
starters. `test/brushes/follow.test.tsx` mounts nothing: it drives the store, picks a brush on one kind of layer, hops to the other and checks the half that goes
in, that a changed brush stays changed, the tool, the ask-once question and that every starter is exactly itself straight after it is picked, on both kinds of layer.
The parity test also mounts a vector panel with a pixel brush picked and a pixel panel with a vector brush picked, so the greyed controls (`src/brushes/Kept.tsx`)
count as being on both sides.

**Preset sheets and stroke times.** `scripts/brush-parity-presets.cjs` draws each new pixel brush beside the vector brush of the same name
(same path, same pen pressure, on white, both at 100%), and `scripts/docs/ab-brush-parity/sheets.py` makes one sheet a group in
`brand/ab/brush-parity/presets/`. `scripts/docs/ab-brush-parity/timing.cjs` times a 160 move stroke with each of them. Run them in xvfb,
after `npm run build`; the first lines of each file say how.

**The shared panel and own paper.** `test/brushes/panelSkeleton.test.tsx` holds the vector Brush and the Pixel brush, Soft paint and Chalk and
charcoal panels to one order (preview, Brush, parts, paper, Size, Save as), and checks the Tip and Stick pickers, the changed marks, the
resets and Reset to defaults on a pixel brush. `test/brushes/pixelParts.test.ts` is the same as pure functions, and
`test/brushes/ownPaper.test.ts` covers a vector brush that keeps its own paper (reading, saving, the line it draws, the part and its reset).
`scripts/docs/ab-brush-parity/panel-timing.cjs` times the panel and each list opening on two renderers (`--renderer <dir>` for a before), and
`panel-shots.cjs` with `sheets-panel.py` lay the panels side by side, before and after, in `brand/ab/brush-parity/panel/`.

**The plain Brush on a pixel layer.** B on a pixel layer shows the Pixel brush's panel and draws with the Pixel brush's brush (`getDab()`). A plain hard brush
(`isPencilDab`, `src/dab/pencil.ts`) is drawn by the pixel pencil's own code (`PixelStroke`), so its pixels are the ones it always made; any other brush goes through
`src/dab/painter.ts`, the same code as the Pixel brush tool. `test/tools/pencilSame.test.ts` holds hashes of strokes taken from the Brush before it changed (size 1, 3,
4 and 7, square and round, a picture in its own colours and as a shape, Pixel perfect on and off, a click, a Shift+click line, mirrored) and fails if one pixel moves.
`test/dab/pencil.test.ts` covers which brushes count as plain and the one time move of the old size, shape and picture (`movePencil`, run again it does nothing).
`test/brushes/brushOnPixels.test.tsx` mounts the panel. `scripts/docs/ab-brush-parity/b-pixels.cjs` shoots the panel and five strokes at 800% and times a stroke, on an old
and a new build (`bp-panel`, `bp-strokes`, `bp-time`; copy the file into the old checkout, run with `--only` and `--out`).

**Pictures and times for the brush that follows the layer.** `scripts/docs/ab-brush-parity/follows.cjs` shoots the brush list on a vector layer and on a pixel layer, a
clip of picking a paired brush and drawing on one kind of layer then the other, a brush showing what this layer cannot draw, the ask-once question and an imported
brush (`--only follows-list-vector,follows-list-pixel,follows-clip,follows-kept,follows-kept-pixel,follows-ask,follows-import`, both themes, into
`brand/ab/brush-parity/follows-layer/`). `follows-timing.cjs` times opening the list cold and warm on each kind of layer, hopping from one kind of layer to the other with
a brush picked, and a stroke on each (`--only ft1`, `--renderer <dir>` for a before; run before and after alternately, at least three each).

**Shrinking the list.** Each entry in `parityGaps.ts` has a line in plain words saying which piece of the plan clears it
(`piece 9`, or `by design` for what stays one sided because vectors have shapes and pixels have pixels). When you close a gap the
test fails until you take the entry out. For a control, give the other side's panel the same `control` id (a greyed row with its reason counts) and delete the entry. For
a brush, make its other half by hand, add a pair to `MERGED_PAIRS` (`src/brushes/pairs.ts`) and delete its entry. A new control with no `control` id isn't seen, so give every new control
one. To see what the test found, run `PARITY_PRINT=1 npx vitest run test/brushes/parity.test.tsx`: it prints the ids on each
side. The pen toggles (shown only once a pen has been used) and the name box for saving aren't covered yet.

### Case-sensitive imports

`test/case-sensitive-imports.test.ts` checks every relative import in `src/` and `test/` names the file with exactly
the letter case on disk. Windows and macOS don't care, Linux does, so this catches it before the Linux build breaks.

### Quill's lines

`test/ui/quill-lines.test.ts` checks every line in `src/ui/mascot/lines.json` is used, every id the code uses exists,
and placeholders match.

### The app's words

`test/words/words.test.ts` is the same check for everything that isn't Quill's (`src/words/*.json`): every word is
used, every id the code asks for exists, placeholders match, no em dashes, the files are in their tidy shape, and
`words:apply` merges an edit in and refuses a lost or gained placeholder, an unknown id, or an id in two files. It also
loads the real choices and quests and checks their name, question, answers and steps are what the file says, so a word
wired to the wrong place fails here. `STILL_IN_CODE` in that file lists the choices whose words are still built in code.

### Random operations (fuzz): test/artboards/fuzz.test.ts

Runs seeded random lists of 22 operations (variations made, opened, detached, resized and recoloured, artboards
duplicated and deleted, keys added, moved and painted, palette colours changed, timeline edits, undo and redo) and
checks three things after each list: undo and redo round-trip back to the start and the end, saving and reopening
gives the same pictures on every artboard, and editing a variation never changes its original (the variations are
also checked to be in step after every operation). The seeds are fixed, so a failure repeats; the message names the
seed and a shrunk list of operations. `npm test` runs 1000 lists (about 3 seconds). The big run:

```sh
FUZZ_RUNS=25000 npx vitest run test/artboards/fuzz.test.ts   # about a minute
FUZZ_SEED=2211 npx vitest run test/artboards/fuzz.test.ts    # repeat just one seed
```

The shrunk list reads `name(n,m)`, one step each: `apply` in the same file shows what each does.

## Lip sync accuracy: scripts/lipsync/

Measures the mouth guesser against speech with known phoneme timing, offline. Nothing here is part of `npm test` (the
tests use two small committed fixtures in `test/lipsync/fixtures/`).

```bash
python3 scripts/lipsync/make_refs.py /tmp/refs        # libespeak-ng + libflite via ctypes: wavs and phoneme timing
node scripts/lipsync/eval.mjs /tmp/refs [--fps 24] [--text] [--src old/analysis.ts] [--confusion] [--voices slt,kal]
node scripts/lipsync/train.mjs /tmp/refs --hidden 128 --epochs 25   # rewrites src/lipsync/model.ts
```

`eval.mjs` reports frame accuracy, shape accuracy on spoken frames, rest/speech agreement, how close each mouth change
is to the true one, flicker (changes per true change) and lip-closure recall and precision, on the training lines, the
held-out lines and a noisy copy of those. `--src` scores another copy of `analysis.ts` (for before and after).
The model is trained only on the `train` split, so the `held` split stays honest; `--exclude-voices` on train.mjs plus
`--voices` on eval.mjs measures voices it has never heard. `ab_data.mjs` and `ab_clip.py` make the before/after clip.
`eval.mjs --text` hands over the typed words too, read with the pronunciation list (`--no-dict` for the spelling guide alone;
`--tune textWeight=0.3` tries another blend weight). The synthetic references share their pronunciations with the list
(flite's are the same CMU entries), so read the espeak rows for the fairest typed-words numbers.

### Pronunciation list for typed words

`src/lipsync/dict-data.ts` is generated, never edited: `python3 scripts/lipsync/make_dict.py /usr/share/dict/american-english /tmp/full.json`
(CMU Pronouncing Dictionary as compiled into libflite, BSD-style licence, mapped to the ten mouths; lower-case words up to
11 letters and capitalised names up to 6), then `node scripts/lipsync/pack_dict.mjs /tmp/full.json`, which keeps only the words the
spelling guide plus the endings rules (`src/lipsync/words.ts`) get wrong (about 47%, 296 KB). Rerun both when the guide in
`text.ts` or the rules in `words.ts` change. It is loaded with `import()` only when words are typed (`dict.ts`), so it is its own chunk.
espeak-ng was not used for the list: its dictionary data is GPL-3 and whether generated tables are free of that is unclear.

`real_refs.py <out> <recording.wav> "words" ...` builds reference timing for a real recording by warping an espeak
reading of the transcript onto it (DTW on mel features; good to a few frames). Keep recordings out of the repository;
`eval.mjs <out> --text` scores them under "real speech".

### Real voices (the recording script clips)

The 30 clips of `pb doc lipsync-recording-script` are somebody's own voice. They stay out of the repository and are
never sent anywhere; everything below runs on this computer, with the folder somewhere outside the checkout.

```bash
python3 scripts/lipsync/real_voice.py <recordings_dir> /tmp/real          # flac/wav named by sentence ("... - whispered", "... - faster")
node scripts/lipsync/eval_real.mjs /tmp/real [--text] [--shapes] [--closures] [--unseen]   # per mouth shape, per kind, lip closures
node scripts/lipsync/cv_real.mjs /tmp/refs /tmp/real /tmp/cv --init src/lipsync/model.ts --hidden 128 --epochs 6 --lr 0.001 --real-weight 3 --synth-keep 0.3 --cache /tmp/synth --shapes
node scripts/lipsync/train.mjs /tmp/refs --init src/lipsync/model.ts --hidden 128 --epochs 6 --lr 0.001 --real /tmp/real --real-weight 3 --synth-keep 0.3
LIPSYNC_REAL_DIR=/tmp/real npx vitest run test/lipsync/real-voices.test.ts
```

`real_voice.py` times normal and faster clips by warping an espeak reading of the sentence onto them (the recording's
own noise floor is allowed for when finding where speech starts and ends), and times a whispered clip by warping the
same speaker's normal reading of that sentence onto it. The timing is good to a few frames, so `eval_real.mjs` also
gives the score within one frame. `cv_real.mjs` keeps each sentence's readings together in one fold and scores every
clip with a model that never heard it: that is the number to quote. A model trained on all the clips scores
higher on them and says nothing about other voices. `real-voices.test.ts` is skipped without `LIPSYNC_REAL_DIR`.

## Build first

Every Electron harness except `vector-check.cjs` loads `dist/`, so build first:

```bash
npm run build      # build:mascot, typecheck, vite build (dist/renderer), main and preload (dist/main, dist/preload)
```

## Artboard drags: scripts/e2e/artboard-drag.cjs

Real mouse events with the Artboard tool (move, resize from a corner, drag out a new artboard) on the demo documents,
checking mid-drag and after the drop that nothing but the artboards, their names and the tool's own ghost box is painted on
the pasteboard (no stale stage-coloured rectangle). Needs `npm run build` first.

```
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/artboard-drag.cjs
```

## Copy and paste with other apps: scripts/e2e/clipboard.cjs

Starts the real main process and uses the real system clipboard. A picture is put there the way another app would
(a screenshot-like PNG), Ctrl+V is pressed in the window and the drawing is read back: onto a vector layer (a picture
of pixels in the middle, at its own size), onto a pixel layer (lifted pixels), one bigger than the page (shrunk, then
Change to cut the edges), and onto a locked palette. The other way, Ctrl+C is pressed and the clipboard is read (twice
the page size, see-through corner, solid middle), then Copy as SVG, Paste after Copy (Frameling's own shapes, not the
picture), and shapes to pixels and pixels to a picture with the words each says. Needs `npm run build` first.
`--stills <dir>` also saves a cropped picture of each, in both themes.

```
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/clipboard.cjs [outDir] [--stills <dir>]
```

## Paper tooth on vector lines: three harnesses

Chalk and charcoal brush lines that catch on paper (`src/dry/tooth.ts`, `src/effects/toothShape.ts`).

- `scripts/docs/ab-vector-charcoal/` shoots every dry brush drawing the firm, light, pressure ramp and three passes marks, and a
  shaded ball, in both themes, on a 400 x 400 page. `scripts/ab/vector-charcoal-compare.py` lays them beside the pixel version and the
  public domain scans in `brand/ab/charcoal/ref/`. `ONLY=a,b` limits the brushes, `HOLES=1` draws the older tiny-shape grain, `SIZE=<px>` sets the size.

  ```
  SHOT_SHOW=1 xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/docs/help-media.cjs --entries scripts/docs/ab-vector-charcoal --out <dir>
  python3 scripts/ab/vector-charcoal-compare.py <dir> brand/ab/vector-charcoal
  ```
- `scripts/e2e/tooth-export.cjs` writes one toothed line through every export format and says what is inside each file (PNG grain, SVG tiny
  shapes, PDF, Illustrator and Lottie a picture, Photoshop pixels). `xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/tooth-export.cjs [outDir]`
  It also writes the SVG and the moving SVG both ways (`svgTooth: 'picture'`) and checks the picture is baked at 2 pixels per SVG pixel.
- `scripts/ab/svg-tooth.cjs` runs the real export flow for chalk and charcoal in an SVG: the question (first time, remembered, "Ask me every
  time", and not asked when the drawing has no such line), the two files, a side by side with the canvas's own PNG, the question in both
  themes and a NOTE.txt with the file sizes, into `brand/ab/svg-tooth/`. `xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/ab/svg-tooth.cjs [outDir]`
- `scripts/perf/tooth.cjs` times a busy page of lines drawn plain, with the older grain and with paper tooth, cold (every line worked out) and warm
  (a held drawing). Put the two graphics variables from the perf skill in front of `xvfb-run`; results go in `scripts/perf/results/tooth-*.json`.

## Export end to end: scripts/e2e/export.cjs

Starts the real main process (`dist/main/main.cjs`) with `FRAMELING_AUTOMATION_DIR` set, so save dialogs answer
themselves, loads the renderer with `?debug`, runs the same `exportDocument()` the Export dialog does, then checks every
output with real tools. Also saves, opens, autosaves and closes. Uses a throwaway user-data folder inside the output
folder, so it never touches real settings.

```bash
npm run build
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/export.cjs [outDir] [options]
```

| Option | |
|---|---|
| `outDir` | Where outputs and `report.json` go (default: a new folder in the system temp dir). |
| `--only=gif,mp4` | Only these formats: `png svg pngseq apng gif mp4 webm sheet interactives psd pdf ai prores godot-bones svganim`. |
| `--templates=a,b` | Only these templates: `bouncing-ball hero-sprites blank-vector blank-pixel bouncing-logo stress kitchen-sink pixel-symbol-walk` (the last is a four-drawing pixel walk made into one looping symbol, with a second turned copy: every format must show each drawing on its own frame). |
| `--skip=files` | Skip save/open/autosave/close. `--skip=godot` skips the Godot checks. |
| `--show` | Leave the window visible. |
| `GODOT_BIN=/path/to/godot-4-editor` | Also load the sprite sheet exports and the Godot bones export in Godot and compare frames. |
| `WEB_ENGINES=1` | Also load the Phaser, PixiJS and CSS sprite sheet exports in the real engines (see below). `--skip=web` skips it. |
| `--cases=phaser,css-grid` | Only cases with these labels (the word after the format in the report). |
| `UNITY_BIN=/path/to/Unity/Editor/Unity` | Also compile the Unity importer script and import the Unity sprite sheet in a throwaway project (see below). `--skip=unity` skips it. |

Each format runs with defaults, see-through, and (for animated ones) a clip range; PSD, PDF, `.ai` and ProRes also run
their layered cases. Needs `ffprobe`, `ffmpeg`, ImageMagick (`convert`, `compare`), `rsvg-convert`, `xmllint` and
`unzip` on PATH; a missing tool skips its checks and says so. Exits non-zero on any failure. Gives up after 55 minutes.

### Web engines check (Phaser, PixiJS, CSS)

```bash
WEB_ENGINES=1 xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/export.cjs --only=sheet --templates=hero-sprites,bouncing-ball --skip=files
# or just the web cases:
WEB_ENGINES=1 xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/export.cjs --only=sheet --templates=hero-sprites,bouncing-ball --skip=files \
  --cases=phaser,pixi,css,phaser-grid,pixi-grid,css-grid,phaser-clips,pixi-clips,css-clips,css-names,phaser-names,pixi-names,css-separate
```

Loads the exported sheets in the real thing, in a window on the virtual display (it has to be shown: a hidden window stops
WebGL animation frames). Phaser 3.90.0, Phaser 4.2.1 and PixiJS 8.23.0 are pinned in `scripts/e2e/web-engines/engines.cjs`. The first run
downloads each package from the npm registry, checks it against the pinned sha512, and unpacks its browser build into
`~/.cache/frameling-web-engines` (override with `WEB_ENGINES_DIR`), so nothing goes into `package.json`. The check
serves the export folder over http on 127.0.0.1 and loads it the way a web page would, with the code from the help topics.
Chromium needs `ignore-gpu-blocklist`, or WebGL is refused on a virtual display; `enable-unsafe-webgpu`
adds WebGPU, which Electron 45 (Chromium 156) then has on the software Vulkan driver. Both come from
`gpu.use('software', { webgpu: true })` (scripts/lib/gpu.cjs), which leaves out `use-angle swiftshader` and `use-gl angle`:
with them the GPU process drops the WebGPU device.

Cases that set `allRenderers` (`play-*`, `hero-sprites` `*-grid`, `scaled*`, the plain `phaser` and `pixi` cases) load the sheet in
every renderer: Phaser 3.90 and 4.2.1, each in WebGL and canvas, and PixiJS 8 in WebGL and WebGPU. WebGPU is probed in the
page first; with no adapter the run says "PixiJS WebGPU skipped: ..." and goes on. Phaser's canvas renderer is checked with a
looser limit (mean under 10 of 255) and the report says how many frames were not pixel-exact: a plain `drawImage` of the same
atlas is exact, so the difference is in the engine's canvas drawing (scaled and trimmed sprites). Looked into (`scaled2x-phaser`, Phaser 3.90 and 4.2.1): the canvas picture of a trimmed sprite shown at 2x is one pixel wider and taller
than Frameling's (about 260 of 4096 pixels per frame, 0.5x is within 25 levels). `roundPixels`, `pixelArt` off and `antialias` off change
nothing, so there is no game setting for it and the Phaser help recommends WebGL for pixel art. To try a setting on the harness:
`PHASER_RENDER='{"roundPixels":true}' PHASER_STRICT=1` (adds to the game's `render` config and holds the canvas renderer to the exact limit,
saving the failing pictures as `_web-fail-*.png`).

| Engine | What is checked |
|---|---|
| Phaser | `load.atlas` and `load.animation` finish with no missing file; the texture's frame names are the atlas's; every animation exists with the right frame count, `frameRate`, `repeat` (-1 or 0), and length; each frame's pixels (sprite at 0,0 in a canvas of the export size) equal Frameling's own PNG of that document frame; then each animation is really played: frames come in order, one pass takes frames / fps (within 60 ms or 8%), a loop repeats, a clip that does not loop completes and stays on its last frame. |
| PixiJS | `Assets.load` of the json gives the same frame names and animations; `meta.frameling.animations` has the fps, loop and `animationSpeed` (fps / 60); the AnimatedSprite frames equal Frameling's PNGs; played from PixiJS's shared ticker for order, one-pass time, loop, and stopping on the last frame when it does not loop. |
| CSS | The css loads, with the class and keyframes names the first line of the file promises; each animation is paused and set to the middle and the very start of every frame with the Web Animations API (`currentTime`), screenshotted and compared with the PNG; duration, iterations and `fill` are read back; past the end a loop starts again and a clip that does not loop holds its last frame; the exported html page runs the same animations. Separate sprites: each class is screenshotted. |

Pixel samples are compared over mid grey, and pass with a mean difference under 0.3 of 255 and (almost) no pixel off by
more than 8. All three engines are held to the same standard: a worst mean of 0.000 to 0.006 was measured. Every check reads
back what it loaded, so a problem in the export shows as a named failure (`idle[2]: drew 512x512 ...`). A page asking for a
file the export did not write is a failure too. On failure the picture the engine drew is saved next to the export as
`_web-fail-*.png`. The cases per template are the engine defaults (`phaser`, `pixi`, `css`: packed, trimmed), `-grid` (no trim, no dedupe, power of
two, see-through), `-clips` and `-names` (extra clips, one that does not loop, awkward names), and `css-separate`. Timing is
real time, so each animation gets three goes and passes if one is within the limits.

Two more groups of cases (hero and bouncing ball, in all three engines):

- `scaled2x-<engine>` (art-size sheet) and `scaled0.5x-<engine>` (full-size sheet): the sprite is drawn at 2x and 0.5x with
  nearest-neighbour filtering (Phaser `pixelArt`, PixiJS `scaleMode = 'nearest'`, CSS `image-rendering: pixelated` with
  `zoom`) and compared with the frame scaled by ImageMagick's point filter. Packed, trimmed, padding 2, extrude 1.
- `fps12.5-<engine>` and `fps23.976-<engine>` (with the play clips): the document's frame rate is not a whole number (the
  Settings box only takes whole ones; a file or a plugin can carry any). Phaser's `frameRate`, PixiJS's `animationSpeed` and
  the CSS durations must still give frames / fps. `gif`, `apng`, `mp4` and `webm` have `fps12.5` and `fps23.976` cases too
  (GIF keeps the total time with whole 1/100 s delays, APNG with whole milliseconds, video stores the rate).

### Clips that play another way (direction and repeat)

`export.cjs` adds these cases for `bouncing-ball` (its own clips are cleared first; the clips are `PLAY_CLIPS`: `swing`
back and forth and looping, `thrice` forward 3 times, `back` backward once, `plain` a loop):

- `sheet`: `play-godot` (real Godot with `GODOT_BIN`: every animation's frames and `loop`), `play-json`, `play-unity` (the
  json's picture order, loop and direction; with `UNITY_BIN` the clips are imported and played on a real Animator, and
  `FramelingSheetCheck.cs` also checks the wrap mode), and with `WEB_ENGINES=1` `play-phaser`, `play-pixi`, `play-css`.
  Phaser must read `repeat` 2 for `thrice` (one pass, N - 1), CSS `iteration-count` 3, and every frame of every
  animation is compared with the app's own PNG of the document frame the rules say it shows.
  `play-godot` also plays every animation on an AnimatedSprite2D in real Godot (`--fixed-fps`, one run per animation) and
  compares the picture at each tick with the order the clip should play.
- Back and forth counts each direction as one repeat, so `BOUNCE_CLIPS` (16 frames, one clip each, no overlap) has `swing`
  (loops), `swingback` (loops from the end), `bounce2` (there and back) and `bounce3` (there, back, there): cases
  `bounce-godot`, `bounce-unity`, `bounce-phaser`, `bounce-pixi`, `bounce-css`, and with the preference "Back-and-forth
  clips in game engines" set to the engine's own ping-pong (`setChoice('export.clipEngineBounce', 'engine')`)
  `bounce-godot-native` (SpriteFrames `"loop": 2`: one direction listed, and real Godot shows the end frames twice) and
  `bounce-phaser-native` (`yoyo`: one direction listed, `repeat` N - 1 round trips, and real Phaser 3.90 plays the same
  order as the baked list). `--only=godot-bones-bounce` loads the skeleton export in Godot and reads the
  AnimationPlayer: baked is a loop of 2n - 2 frames (mode 1), native is `loop_mode = 2` over n frames and the animation
  time goes up and back down; a clip with a set number of directions stays baked.
- `godot-bones`: loads each Godot bones case in real Godot and compares five frames with Frameling's PNG (rmse) plus single-pixel
  probes. `--section=bones-nested-fade,bones-blend-subtract` runs just those cases (`bones-blend-linear-dodge`, `-subtract` and
  `-divide` check the blend shader; `bones-nested-fade` the fade inside a tinted fade). Probes with `compatTol` run twice: on the
  Compatibility renderer (OpenGL) with that looser tolerance, because its CanvasGroup buffer keeps alpha in 4 steps (RGB10_A2) while
  the window is opaque, and on the Mobile renderer (Vulkan, skipped with a note when it cannot start) with `tol`.
- `gif`, `apng`, `mp4`, `webm`: `clip-pingpong`, `clip-pingpong-reverse`, `clip-bounce2`, `clip-bounce3`, `clip-repeat3`,
  `clip-backward` export one clip and check that picture k is the document frame the order rules give. `pngseq` runs the
  same cases and holds each frame once, in the order the clip starts (`stillOrder`), whatever the repeat. The loop flag of a
  GIF or APNG follows the clip unless the box was changed by hand.

- `svganim` (the Moving SVG): `clip-pingpong`, `clip-repeat3`, `clip-backward`, `defaults` for bouncing-ball, and `defaults`
  for the Explosion template, played for real. The SVG is put in a web page over white in a Chromium window, its CSS animations
  are paused and set to the middle of each moment with the Web Animations API, and the window is photographed. Each picture
  must match the app's PNG of the document frame that moment shows (so the clip is checked in play order, rmse under 0.02,
  and nearer its own frame than the ones next to it); after the end a loop starts over and anything else holds its last
  frame; durations and iteration counts are read back. Smoke puffs are radial gradients in SVG, matching the app's soft falloff,
  so the Explosion uses the same limit.

The expected order is written out again in `export.cjs` (`oracleOrder`, from `docs/format.md`), not taken from the
app's code, and the app's own export plan has to agree with it.

### Unity check

```bash
UNITY_BIN=/mnt/109313D2109313D2/unity-editors/6000.6.4f1/Editor/Unity \
  xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/export.cjs --only=sheet --templates=hero-sprites,bouncing-ball --skip=files
```

For the `unity` sheet case of `hero-sprites` and `bouncing-ball` (and a `unity-noclips` case, separate sprites with no
animations, on `bouncing-ball`), it makes two throwaway projects in the output folder: `_unity-project-older`, the default
3D template as Unity makes it (no 2D Sprite package), and `_unity-project`, a copy with the 2D Sprite package added.
In each it drops the exported picture and json in `Assets/Frameling`, and `FramelingSheetImporter.cs`, its `.asmdef` and the
test script `scripts/e2e/unity/FramelingSheetCheck.cs` in `Assets/Importer`, and runs Unity in batch mode. Unity
compiles the importer (which must work with and without the package, and the test checks which cutting path it took)
and imports the sheet, then the test script checks the texture settings (sprite mode, pixels per
unit, no resize), every sprite's rect and pivot, and every animation clip (key count, key times, frame rate, loop, length);
a sheet with no animations must leave no `.anim` files.
It also plays each clip on a real Animator and checks which sprite shows on every tick, then changes the json, imports the
picture again and checks the clips follow and the sprite ids stay the same. Logs and reports are in the case's folder
(`unity-*.log`, `unity-report-*.txt`). Takes several minutes, mostly Unity starting up. The Unity editor must be
installed and licensed for the user running the check.

## JPEG, WebP, icons, favicon, stickers and contact sheet: scripts/e2e/stills.cjs

The small last-mile exports in the real app. It drives `exportDocument()` for each format and checks the files with Pillow,
ImageMagick, `icotool` and `unzip`: the JPEG is a real JPEG at the right size and quality 40 is smaller than 90; a still
WebP is one frame; a moving WebP has the right frames, lasts as long as the animation, loops (or plays once) and its first
frame matches the PNG; a lossless WebP has exactly the PNG's pixels (and pixel art is lossless by default); the icon zip has
every PNG square at its size, an `.ico` icotool can read and an `.icns` Pillow reads, plus the iOS and Android folders; the
favicon zip has all its files and a valid manifest; the sticker zip has a folder per app at each app's size, WhatsApp under
100 KB, one picture per frame for a whole animation, and refuses a pack with no app ticked. It also leaves
`contact-sheet.png`, `icon-256.png` and `icon-16-zoom.png` in the output folder to look at.

```bash
npm run build
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/stills.cjs [outDir]
```

The pure parts (the WebP packer checked against the app's own WebP reader, the `.ico` and `.icns` writers, the size tables, the
fitting maths, the contact sheet layout, saved settings) are in `test/export/stills.test.ts`.

## Illustrator end to end: scripts/e2e/illustrator.cjs

Opens Frameling's `.ai` exports in a real Adobe Illustrator and compares what Illustrator finds with what Frameling
wrote and with Frameling's own PNG of the same frame. Opt in: it needs Illustrator installed under Wine, so it only runs
the Illustrator half when `ILLUSTRATOR_PREFIX` is set (without it, it writes the `.ai` files and PNGs and stops).

```bash
npm run build
ILLUSTRATOR_PREFIX=/path/to/wine/prefix xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/illustrator.cjs [outDir] [--only=a,b]
```

| | |
|---|---|
| `ILLUSTRATOR_PREFIX` | The Wine prefix Illustrator is installed in (the folder with `drive_c`). |
| `WINE_RUNNER` | The Wine build to run it with (a folder with `bin/wine`). Found from the Lutris game file for the prefix when not set. |
| `--only=a,b` | Cases: `layers-folders nested-folders hidden-layers hidden-in-effect-folder paths gradients gradients-pdf masks text text-live text-big symbols frames frames-files frames-artboards frames-one scale2-transparent artboards stress kitchen-sink bouncing-ball bouncing-logo`. |
| `--keep-going` | Run even if something already runs in the prefix (never when someone may be using Illustrator). |

**On Windows** with Illustrator installed, no Wine: leave `ILLUSTRATOR_PREFIX` unset and run `npx electron scripts/e2e/illustrator.cjs [outDir] [--only=a,b]`
(no xvfb; the Frameling window stays hidden, and Illustrator opens on the desktop and closes itself when done). It drives
Illustrator through COM from PowerShell with the same `illustrator-check.jsx`, refuses to start when Illustrator is
already open (pass `--keep-going` to use the open one, which it then leaves open), compares pictures in plain Node
(`scripts/lib/png-node.cjs`, the same RMSE on magenta as ImageMagick's), writes the side by sides without a caption,
skips the layer tree pictures, and skips the PDF reader check when `pdftoppm` is not on PATH. First run on 2026-11-17
with Illustrator 30.5.1 on Windows 11: every case passed (49 checks, and 5 for `frames-files`).

It refuses to start when any process has the prefix as its `WINEPREFIX`. Illustrator runs in a Wine virtual desktop
inside the xvfb screen, started the way Lutris starts it (DXVK in the prefix, `dxgi` native then builtin), with an
ExtendScript (`illustrator-check.jsx`) passed as the file to open. A screenshot loop presses the two boxes that would
block it (the "quit unexpectedly" box after an unclean exit, and "You are about to run the script": Continue). The
script opens each file (through Illustrator's PDF import settings for the page, which it puts back afterwards),
records artboards, layers (with sublayers and opacity), groups, item counts, fills and strokes, exports a PNG of the
artboard asked for and quits. Outputs in `outDir`: the `.ai` and PNG files per case, Illustrator's PNGs,
`side-by-side/*.png` (Frameling left, Illustrator right) and `report.json`. A case fails when the artboard count or size
is wrong, a layer name, a folder's layers or a layer opacity is not there, a hidden layer shows, too few paths arrive, or
the picture is further from Frameling's than the case allows (RMSE). It takes about 10 minutes for every case;
Illustrator takes about 20 seconds to start. Cases with `expect.pdfReader` also draw the file's PDF part with `pdftoppm` (poppler) and compare it with Frameling's picture, which shows that layers switched off in the PDF part stay off in a reader that is not Illustrator (`hidden-layers`: hidden layers and folders must be hidden in Illustrator with their art in them, and absent from both pictures).

The cases cover the four ways an animation goes into `.ai` (`aiFrames` in the export settings): `frames-one` (this frame),
`frames-files` (a zip of one file per frame, each opened), `frames-artboards` (one file with an artboard per frame, each
artboard exported and compared), and `frames` / `gradients-pdf` (pages: a plain PDF, which Illustrator imports as groups
without layer names, so only the pictures are compared). Text is live Illustrator text in the data: `text-live` (Arial, which the Wine prefix has) checks each text frame's words, font, size, colour, tracking, alignment and place, and `text` does the same for Nunito, which Illustrator does not have (it keeps the font name and shows another font, so its picture limit is looser). `text-big` draws text at 4 times the size as "Pages" (a plain PDF, no live text) to show the letter outlines of the PDF part. `gradients` checks that a line painted with a gradient is a real gradient stroke, and `hidden-in-effect-folder` that hidden layers inside a folder with an effect stay as hidden layers.

What Illustrator does with the file: it holds Illustrator's own data (the page's `/PieceInfo /Illustrator /Private`
streams, written by `src/export/ai-native.ts`), so Illustrator opens it as its own document, with layers, sublayers,
artboards, gradients and opacity as real ones. Without that data (the "Pages" way) Illustrator reads it as a PDF import:
layer names are dropped (one "Layer 1", with a group per Frameling layer or folder keeping opacity and blend) and a file
with several pages asks "PDF Import Options". Probing the format: save a small file from Illustrator itself with an
ExtendScript (`doc.saveAs` with `Compatibility.ILLUSTRATOR17` and `compressed = false`) and read its `AIPrivateData`
streams; the layer, path, gradient and raster operators in `ai-native.ts` were worked out that way.

Live text (`ai-text.ts`) is in the setup part of the data, as `%AI11_BeginTextDocument` with one `/AI11TextDocument : /ASCII85Decode` block: the text engine's document, nested dictionaries with numbers for keys. Facts found by saving texts from Illustrator and decoding that block: whole numbers and reals are different types (a size written `36` is read as 36/65536, write `36.0`); the fill is a `/SimplePaint` with `[alpha r g b]` (a `/CAITextPaint` without its id string is ignored); each story has a text ending in a return, a character run, an optional paragraph run (`/0` is 0 left, 1 right, 2 centre) and a layout cache that may be an empty list (Illustrator lays the text out itself, but a missing cache key hangs it); each frame has an origin and a matrix `[a b c d tx ty]` in a y down space whose (0, 0) is the file's (0, 0) moved by the ruler origin (8191 less half the artboard, plus a half point). The layer item only says which story it is (`/AI11Text` with `/StoryIndex`). Probe by decoding with a small script: ASCII85 the lines after `/AI11TextDocument`, each with its leading `%` taken off.

## Photoshop end to end: scripts/e2e/photoshop-psd.cjs (Windows)

Opens Frameling's PSD exports in a real Adobe Photoshop through COM and checks two things for each file: Photoshop's own
flatten of the layers against the finished picture Frameling stores in the file (laid on white, a pixel counts as off
when it is more than 8 of 255 away), and every layer and group as Photoshop reads it (name, visible, opacity, blend mode,
clipping, group or not, layer mask) against what Frameling wrote, read back with ag-psd.

```bash
npm run build
npx electron scripts/e2e/export.cjs <outDir> --only=psd --skip=files,godot,unity,web
node scripts/e2e/photoshop-psd.cjs <outDir> [--keep-going]
```

It refuses to start when Photoshop is already open unless `--keep-going` is given (then it uses that Photoshop, closes
only the files it opened, and leaves it open); otherwise it quits Photoshop at the end. The ExtendScript is
`photoshop-psd-check.jsx`. It flattens a copy before it looks at the layers, because selecting a hidden layer from a
script switches it on. First run on 2026-11-17 with Photoshop 2026 (27.7) on Windows 11: all 28 PSDs from export.cjs
(every template, with defaults, see-through, extras and a bigger size) passed, pictures within 2 of 255.

## Colour and the engine: scripts/lib/gpu.cjs and scripts/e2e/colour.cjs

Every Electron harness picks its engine through `scripts/lib/gpu.cjs` (`gpu.use('software')` or `gpu.use('card')` before
ready, `gpu.confirmOrExit()` after), pins the colour profile to sRGB, and prints which engine it really got; a run that
asked for the card and got software fails. Speed claims (`perf/`) use the card, pixel comparisons use software.
`GPU_MODE=card|software` overrides. The colour proof is `scripts/e2e/colour.cjs`. Everything, with the numbers, is in
[colour-and-gpu.md](colour-and-gpu.md).

```bash
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/colour.cjs
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/lib/gpu-check.cjs card
```

## The AppImage uses the card: scripts/e2e/appimage-gpu.cjs

Starts the packaged Linux app (the AppImage, or `release/linux-unpacked/frameling`, which is what the AppImage is made
from) four times, each with a config folder of its own so it never meets a Frameling you have open, and asks the engine
what it really did over the debugging port (`SystemInfo.getInfo`, plus a 2D canvas and a WebGL 2 pixel read back in the
page). Nothing in the app is probed for the test.

| Start | Passes when |
|---|---|
| as shipped | the engine's command line has `--ignore-gpu-blocklist`, compositing, 2D canvas, rasterization and WebGL are all `enabled`, both canvases draw, and the app does not say it fell back |
| `FRAMELING_GPU=off` | the flag is gone and every verdict is software (the control: it shows the check can tell the two apart) |
| a card that cannot be used (`--use-angle=no-such-driver`) | the app still opens and draws, the engine says software, and the app's log says so: `[gpu] hardware drawing was asked for but the engine is drawing in software` |
| `FRAMELING_GPU=full` | zero copy and out-of-process canvas are on the command line, no Vulkan, and it still draws |

This one sees the engine's verdicts, not the card: under xvfb OpenGL has no card, so every start here is on llvmpipe whatever it asks. Which card and whether the window shows the drawing are `gpu-canvas.cjs`, next.

```bash
npm run dist:linux
xvfb-run -a -s "-screen 0 1600x1000x24" node scripts/e2e/appimage-gpu.cjs                 # the AppImage in release/
xvfb-run -a -s "-screen 0 1600x1000x24" node scripts/e2e/appimage-gpu.cjs release/linux-unpacked/frameling
node scripts/e2e/appimage-gpu.cjs --require-card   # on a real display, for the real card (gpu-real-runs)
```

What it proves under xvfb, and what it cannot. Before the change the same AppImage, started the same way, reported
`gpu_compositing disabled_software, 2d_canvas disabled_software, rasterization disabled_software, webgl disabled_off`
and logged `WebGL2 blocklisted`; after it, all four are `enabled`. That is the switch getting to the engine through the
real launcher and the hardware path coming on. It cannot prove a real card is drawing: xvfb has no card to present on,
so its OpenGL is Mesa's llvmpipe, and the report names the adapter (`ANGLE (Mesa, llvmpipe ...)`) and says "software"
beside it. `--require-card` fails on a software adapter, for the run on the real card, which belongs to `gpu-real-runs`.
The flag is set in the app's main process (`src/main/gpuFlags.ts`), not the launcher; see
[colour-and-gpu.md](colour-and-gpu.md).

## The real card, and the window: scripts/e2e/gpu-canvas.cjs

Starts the real app (`dist/`) for each way of asking for the card, opens a vector and a pixel starter drawing, takes a
picture of the composited window through the debugging port, and fails on an empty canvas or one that does not match the
software drawing. Each run prints the adapter the page really got, and for a card run says which of the app's processes
was on the NVIDIA card in `nvidia-smi` while it ran. A control hides the canvas and must be caught.

```bash
npm run build && xvfb-run -a -s "-screen 0 1600x1000x24" node scripts/e2e/gpu-canvas.cjs            # what ships
npm run build && xvfb-run -a -s "-screen 0 1600x1000x24" node scripts/e2e/gpu-canvas.cjs --explore  # plus the Vulkan and Skia-on-Vulkan combinations (report only)
node scripts/e2e/gpu-canvas.cjs --shots /tmp/shots   # keeps each window picture
```

`--allow-software` for a computer with no card (the card runs then only have to draw). A virtual screen cannot show the
last step on a real one, the card's pixels reaching a real X server, so a pass here is the floor: see
[colour-and-gpu.md](colour-and-gpu.md). To get the real card for any other Electron harness in xvfb, start it with
`__NV_PRIME_RENDER_OFFLOAD=1 __GLX_VENDOR_LIBRARY_NAME=nvidia` in its environment (set later, in the main process, it is
too late). `scripts/ab/gpu-detect.cjs <appDir> <outPrefix> [KEY=VALUE ...]` shoots Preferences > Performance from the real
app in both themes.

## Finishing effects, GPU against JS: scripts/e2e/effects-gpu.cjs

Film grain, wave, colour fringe, dark corners and motion blur each run on the GPU (`src/effects/effectsGL.ts`) and in JS
(`src/effects/kernels.ts`). This renders documents with each effect (two or three settings, solid and see-through
shapes, at 1x and 2x) once with the GPU path off and once on, fails when any pixel differs by more than 3 levels
(colour premultiplied) or the GPU path was not used, and times a 1920x1080 frame both ways. Each render gets its own
copy of the document, because finished effect pictures are cached by drawing.

```bash
npm run build
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/effects-gpu.cjs
```

Software WebGL (SwiftShader) by default, so the answer is the same on any machine; `GPU_MODE=card` for a real card (under
xvfb on a machine with no card it falls back and the run says so). Before and after pictures of the five, made through
the same renderer: `scripts/ab/more-effects.cjs` into `brand/ab/more-effects/`.

## Effects pixels: scripts/e2e/effects.cjs

Renders tiny documents through the single renderer in a real Chromium canvas and compares pixels with values worked
out by hand: blend modes, clipping, masks, folders, effects. Cases flagged for the editor also read the editor canvas
(masks on, switched off, empty, and the faint ghost and purple wash while a mask is the layer being painted).

```bash
npm run build
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/effects.cjs
```

The last five cases are effects on one shape (a soft edge on one shape and not its neighbour, a shadow from one shape, the shape's
effects running before the layer's, colour adjust on one shape). `FILTER=fallback` runs them on the JS blur too.
`scripts/docs/ab-shape-fx` is the look for them: a soft shadow under a character and a glow round a title, the old way (the shape
alone on its own layer) against the new (`--entries scripts/docs/ab-shape-fx --out brand/ab/shape-fx`). `test/effects/shape-fx*.test.ts`
cover the format, the edits, merging, the exporters and the panel.

`scripts/docs/ab-colour/shots.cjs` is the look for the colour picker and the Properties order (`--entries scripts/docs/ab-colour --renderer <dist dir> --out <dir>`, once against an older build with `--only props-picked,props-drawing`, once against the new one): Properties with Colours on top, the picker with its Opacity bar, a palette colour being given opacity, a place where opacity is left out (the background), and the palette lock case. `test/canvas/colour-alpha.test.ts` is the colour reading and writing (six digit colours stay six digits), `test/pixel/palette-alpha.test.ts` what a see-through palette colour means for the lock, Reduce to palette and changing a colour, and `test/ui/colour-picker.test.tsx` the picker itself (the Opacity bar where it belongs, the reason where it does not, and the opacity box you can type in: typed numbers clamp to 0 to 100, the arrows nudge, a half typed box is left alone).

The Colours panel's top block has `test/ui/colours-panel.test.tsx` (jsdom: the boxes with the swap arrow and default pair in their corners and which one is live; the row of six named tiles, None first, in one radio group under the boxes and never a `Choice` so it can't stack to a list; None, Solid and the gradient kinds against the store; five tiles and no None for Paint in the Pixel workspace; the eyedropper beside Hex; the opacity box; the swatches heading) and `test/canvas/paint-kinds.test.ts` (the pure parts: the tiles, which one is lit, the pictures, three and three in a narrow panel, the opacity sums).

## Shadow and glow softness per format: scripts/e2e/shadow-sigma.cjs

Draws a box with a Shadow or a Glow of several softness values in the editor (native canvas filter and the JS fallback)
and in SVG, Moving SVG, Lottie (lottie-web's SVG player, and the dotLottie player when `DOTLOTTIE_DIR` is set, see
dotlottie-check.cjs), PDF, .ai and PSD, then fits the blur's gaussian sigma from the pixels and prints one table. Fails when a
format is more than 0.6 px (or 12 percent) of sigma away from the editor. Needs no build. The mapping it found, pinned in
`test/export/shadow-sigma.test.ts`: Chromium's canvas `drop-shadow(x y b)` blurs with a sigma of b (not the CSS spec's b / 2),
Shadow softness is that sigma in SVG, Lottie's Softness is four times it (lottie-web and ThorVG use Softness / 4), Glow uses
size / 2 everywhere. Formats that bake the layer (PDF, .ai, PSD, PNG, video, sheets, Godot, Unity, Interactives) use the editor's
own renderer.

```bash
DOTLOTTIE_DIR=$PWD/pkg/package AMOUNTS=4,8,12,16 xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/shadow-sigma.cjs [outDir]
```

## Shadow room in Lottie players: scripts/e2e/shadow-clip.cjs

lottie-web's SVG player cuts a Drop Shadow off at the layer's own box (its filter region is the bounding box of what the layer
draws), so a shadow thrown past a small drawing used to vanish; the dotLottie player (ThorVG) never had the problem. The writer
now gives a shadowed layer an invisible rectangle (`Shadow room`, fill opacity 0) the size of what the layer draws over the
frames plus the shadow's reach (`effectReach`, in `layersBox` and `shadowRoom` in `lottie.ts`); shape layers carry it inside,
pictures and symbol copies go in a precomp with a room layer (one per camera depth, so it moves with them). Pinned in
`test/export/lottie-shadow-room.test.ts`. The script plays small documents (a box, a dot, held drawings, a folder, a symbol copy, a pixel
layer, shadow with soften both ways round, a panning camera, zoomed and turning cameras) in the editor, lottie-web's SVG and canvas players and (with
`DOTLOTTIE_DIR`) the dotLottie player, saves a PNG of each, and prints the share of the editor's shadow ink each shows and the
RMSE against it. It fails when the SVG or dotLottie player shows under 85 percent or is more than 6 away. lottie-web's canvas
player ignores effects, so a shadow never shows there (reported only; "Draw Soften and Shadow as pictures" is the way).

Two more things it found. Behind a zooming or turning camera, both players scaled a shadow's distance and softness with the
layer's zoom (the editor's stay in stage pixels, since it applies the effect to what the camera sees) and the direction turned
with the camera: RMSE 12 to 18 against the editor. A layer hangs off the camera null, a precomp over the stage does not, so
`withLook` (`cameraBendsEffects` in `lottie.ts`) puts effects on such a precomp whenever the camera zooms, turns or fits a shot
(a pan alone keeps them on the layer); the numbers are the editor's own, nothing is divided by the zoom. RMSE after: 0.1 to 1.5 in
the SVG player, 2.5 to 3.2 in ThorVG (a plain shadow is 1.2 to 1.7 there; its shadow is about 5 percent lighter once scaled).
Checks `zoom`, `zoomMove`, `zoomStack`, `zoomFolder`, `pixelZoom`; `test/export/lottie-camera-effects.test.ts`.
And a pixel layer's shadow that "looked hard-edged and clipped to the picture" was not about pictures: ThorVG cuts a shadow's
source at the canvas edge before it shifts it, so a sprite (or a vector box, same RMSE) touching the top or left edge of the stage
throws a shadow with a cut line at the offset (RMSE 3.6 for a 24 px sprite at the corner, 5.8 for a box; the SVG player is exact).
A sprite inside the stage is 0.3 to 1.9 off. A transparent border round the picture and the room layers change nothing there.
It can't be fixed in the file; "Draw Soften and Shadow as pictures" is exact.

```bash
DOTLOTTIE_DIR=$PWD/pkg/package xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/shadow-clip.cjs [outDir]
```

## Vector exports against the renderer: scripts/e2e/vector-check.cjs

Renders test documents (Bouncing logo, a shape tween with hints, a camera move with parallax, the Bouncing ball, a pixel
layer) three ways: `renderFrame`, lottie-web from `docToLottie`, and Chromium's SVG from `animatedSvg`. Prints the mean
difference and the share of pixels off by more than 48, and fails when a frame is far off. Needs no build: the page
(`vector-check-page.ts`) is bundled with esbuild on the spot. `ONLY=a,b` limits the cases.

```bash
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/vector-check.cjs [outDir]
```

`masks-more` is the mask case for the layer-masks work: a mask added to a layer, one switched off, and masks over and
as pixel layers; it must match in lottie-web and in Chromium's SVG. For masks in the other exporters see
`test/export/masks-exporters.test.ts` (SVG, Lottie, PSD and PDF layout, what a format warns about) and
`scripts/ab/layer-masks.cjs` (the clip and the exported PNG beside the screen).

It also prints one summary line per document: RMSE (0 to 255, both over white) against `renderFrame` for lottie-web's canvas
and SVG players, the Lottie file size and where the bytes go (baked effect pictures, pixel-layer pictures, keyframes,
shapes, other; see `src/export/lottie-size.ts`). Every built-in template is included as `tpl:<id>` (reported, but a
mismatch there doesn't fail the run), plus `overlap` (faded layer, folder and symbol copy with overlapping shapes) and
`heavy-effects` (moving Glow and Outline over 36 frames). `QUIET=1` leaves out the per-frame lines. The size is taken before lottie-web plays the file (it adds fields to the data it is given). Small RMSE changes
between runs of a size or tolerance change (a few hundredths) are pixel rounding; the tolerances in `lottie.ts` (`FIT_TOLERANCE`, `*_TOL`) were chosen so
they stay at that level, so re-run this and compare the table before and after changing one.
The camera's anchor, zoom and turn are fitted with eased keys (`cameraNulls` in `lottie.ts`: one shared ease per segment, within 0.1 px on screen at the far corner; check `camera`, `tpl:camera-parallax` and `tpl:title-card`: a few hundredths of RMSE more than one key per frame, because lottie-web's own easing is only approximate, and the keyframes drop from 33 KB to 4 KB in the camera template). `symbol-gravity` (symbol sprites with drag and gravity: separated x/y position on layers) and `puppet-skin` (the puppet with a squashed chest, a stretched thigh and a skinned body: parts that bend, not only turn) are in the list for the motion code (`positionTrack`, the nested move groups and `rigidMoves` in `lottie.ts`). Group transforms can't use Lottie's separated position (lottie-web ignores it there), so particles use two nested groups instead. For a before and after run, add a worktree at the old commit, copy `vector-check-page.ts` into it and run the same command in both.

### dotLottie in the dotLottie player: scripts/e2e/dotlottie-check.cjs

Plays a document as plain JSON and as a `.lottie` (layout 2, then layout 1; `DOTLOTTIE_VERSION=2` or `1` picks one) in the dotLottie web player (ThorVG, run in Chromium) and prints the sizes, the RMSE of each
against Frameling's frames and how far the two players are from each other (0 means the zip carries everything, pictures included). The
player isn't a dependency: unpack a pinned copy (`npm pack @lottiefiles/dotlottie-web@0.83.1`) and point `DOTLOTTIE_DIR` at its `package` folder.

With layout 2 it also checks the loop setting: a half-second animation is written with loop on and off, started the way a site starts a file's state machine (`stateMachineLoad` and `stateMachineStart`, or the `stateMachineId` option), and must keep playing and wrap around (on) or end on its last frame (off). Layout 2's manifest has no loop field, so `dotlottie.ts` writes a one-state state machine (`s/loop.json` or `s/once.json`, a `PlaybackState` with `loop` and `autoplay`). The web player does not start a state machine by itself from the manifest's `initial`, and it ignores layout 1's manifest `loop` and `autoplay` (the page's own options decide), so the unit tests (`test/export/dotlottie.test.ts`) check what is written and this script checks that dotlottie-web plays it. Repeating a clip N times isn't carried: a Lottie file has no repeat count and the exporter doesn't bake the passes in.

```bash
DOTLOTTIE_DIR=$PWD/pkg/package ONLY=tpl:hero-sprites,heavy-effects xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/dotlottie-check.cjs
```

### Lottie picture looks: scripts/e2e/lottie-bake.cjs

Bakes a document with each "Pictures from effects" look and some single settings, and prints the file size, the part that is
pictures and the RMSE against Frameling's own frames (lottie-web canvas), so the size and quality trade-off can be read off. The last row bakes Soften and Shadow too ("Draw Soften and Shadow as pictures").
`AB=<dir>` also writes one frame per look at twice the stage size, to compare by eye (used for brand/ab/lottie-size/).

```bash
ONLY=heavy-effects,tpl:explosion-fx xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/lottie-bake.cjs [outDir]
```

## Artboards end to end: scripts/e2e/artboards.cjs

Builds a two-artboard document of different sizes (320 x 180 red and 200 x 200 green, with a shape hanging off the
stage) and runs every artboard export through the real app: this artboard, each into a folder, each into one zip, a
subset, the sprite sheet atlas, and all in order as one with Fit and with Fill (PNG sequence, GIF, MP4, WebM). Outputs
are read back with ImageMagick, ffprobe and unzip: sizes, zip contents, atlas JSON, and pixel colours (the bars, the
crop, what is hidden off the stage). Then it clicks with real mouse events (Select and Brush, and a name label) to
check the open artboard, the stage and the Timeline panel follow, and that Undo goes back. Last it exports four pixel boards as the
frames of one sprite, as a sprite sheet for every engine, and reads each engine's files back to one animation with the
frames in board order. `GODOT_BIN` also loads it in Godot and `WEB_ENGINES=1` in Phaser, PixiJS and CSS; `--only=frames-sheet`
runs just this part.

```bash
npm run build
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/artboards.cjs [outDir]
```

## See-through artboards end to end: scripts/e2e/see-through.cjs

Three artboards: Wide (no background colour, a blue box), Square (green, a yellow box) and Clear (no colour, a magenta box).
First the open board, Wide, goes out as PNG, PNG sequence, Animated PNG, GIF, sprite sheet, SVG, Moving SVG, Lottie, Photoshop
layers, PDF, WebM and MP4, with Transparent background ticked and unticked: every one except MP4 must come out see-through
(a corner pixel with no alpha, no page-sized rectangle in the vector files, an alpha_mode tag on the WebM), and the MP4 must be
white. Then each way of exporting several boards (each into a folder, the packed sheet, all in order as one) with Wide open and
with Square open, ticked and unticked as the window would offer: Square must keep its green, Wide and Clear must stay
see-through, and ticking the box on purpose must leave the green off. The offered tick must be off when any board has a colour.
ProRes, Illustrator and Interactives go through the same `backgroundFor` (`src/export/draw.ts`) and are covered by
`test/export/see-through.test.ts`.

```bash
npm run build
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/see-through.cjs [outDir]
```

## Variations end to end: scripts/e2e/variations.cjs

Loads the variations demo (a ball, a recoloured variation and a square cut framed by a camera) and exports the family
through the real app: each as its own file (sizes, and pixel colours: the recolour, the crop), the atlas (an animation per
artboard), all in order as one MP4 (frame count), then saves the document, opens it again and exports once more to check
the variations are still linked and still resolve. It also drives the real "Recolour the whole animation" dialog inside a variation (pink to blue) and checks that only the variation changes. Logic is covered by `test/artboards/variations.test.ts`.

```bash
npm run build
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/variations.cjs [outDir]
```

## Turn into pixels and shapes end to end: scripts/e2e/convert.cjs

Opens the real Turn into pixels and Turn into shapes dialogs from their commands and presses their buttons: a vector
character into pixels beside the original (the original hidden, the new layer at 8x) and in its place, each undone in one
step; pixel art (a mushroom) into five shapes that end up selected; and a made-up photo, which must get the plain
warning before any work and a button that says "anyway". The pictures it uses are `scripts/docs/help/_convert-art.cjs`,
shared with the help pictures (`scripts/docs/help/convert.cjs`) and the A/B entries (`scripts/docs/ab-convert`, built
into captioned pairs by `scripts/ab/convert-montage.sh`). The pure parts (size maths, colour separation, the trace to shapes,
what goes where) are `test/convert/`.

```bash
npm run build
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/convert.cjs [outDir]
```

## Selection end to end: scripts/e2e/selection.cjs

Picks shapes with real mouse clicks (Select, and Shift for several) and scrubs the playhead across keys made by the real
Duplicate key command: the selection must follow the same shapes by lineage, and come back on return. Then it opens an old
file (no `lineage` flag, no `origin`s) through the real open path and checks it is upgraded with no undo step and still
follows; checks Undo and Redo keep the selected shapes that still exist; opens and undoes an artboard switch and checks no
stale ids stay selected (the app clears the selection when the open artboard changes); and times a 2000-key timeline: every
frame in order, long jumps, and 600 painted steps (one animation frame each). Prints the timings; fails when a step is
slow (2000 frames in order over 2 s, or a painted step p95 over 100 ms) or a shape is lost.

```bash
npm run build
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/selection.cjs [outDir]
```

## Layers panel end to end: scripts/e2e/layers-panel.cjs

Opens a document of five layers and two folders (shown top first: e, folder Q holding d, c, folder P holding b, a) and
drives the nested Layers panel in the real window. Each move is checked in the panel (the row order and every row's
`aria-level`) and in the document (which folder each layer is in), then undone with a real Ctrl+Z (exactly one undo step,
back to the same layers and rows) and redone. Drags: a layer into a folder (the middle of the folder row), into a folder inside
a folder, above and below a layer (the edges of its row), onto a layer inside a folder (it joins that folder), a folder into a
folder, above a folder, below a layer, a folder dropped inside itself and a layer dropped on itself (both do nothing and make no undo
step). Keys: Alt+Up, Down, Left and Right on layers and on folders (the keyboard focus stays on the row; moves that cannot happen do
nothing). Fold and unfold with the twisty button and with Left and Right (the rows leave and return, `aria-expanded` follows, the
document and the undo history are untouched), Left on a layer goes to its folder, a drop on a folded folder's bottom edge goes below
it. Last, the three-level `aria-level` values and that levels never jump by more than one.

Keys, clicks and undo are real input events. A drag is not: Chromium starts a drag through the operating system, which does not
finish when the mouse is synthesised, so the script dispatches the same DragEvents (dragstart, dragover at a real point inside the
row, drop, dragend) on the real rows; the panel's own handlers and the Move command run as for a person's drag.

```bash
npm run build
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/layers-panel.cjs [outDir]
```

## Pixel drawing through a turned camera: scripts/e2e/pixel-camera.cjs

Looks through a zoomed and turned camera (30 degrees, 90 degrees, and a layer at another depth) and draws a rectangle,
ellipse, line, star and pencil stroke on a pixel layer with real mouse events, aimed at the middle of art pixels as the
picture shows them. The cells that land in the layer must be exactly the ones the same drag makes with no camera, and the
screen is read back at those cells to prove the picture and the pointer agree. Also shoots the pixel grid turned with the
picture.

```bash
npm run build
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/pixel-camera.cjs [outDir]
```

## Live pixel stroke preview: scripts/e2e/pixel-live.cjs

While a pixel stroke is held down the canvas shows the old drawing with only the touched 128 x 128 tiles drawn live
(`src/canvas/livePixels.ts`, `src/tools/pixelSession.ts`). The script draws strokes (pencil, eraser and the Gradient tool, which paints through the same preview) over a drawing that
fills the grid, at fifteen zoom levels (the drawing is put in the middle of the view below 100%, so the stroke lands on it),
takes the canvas while the stroke is held and again after it is let go, and the two must be pixel for pixel the same, with no
exceptions: the far-out zooms where art pixel edges land exactly on screen pixel middles (30%, 25%, 15%, 12.5%) are in the list
too (the preview fills there, see `edgeOnMiddle` in `livePixels.ts`; they used to differ by 1694 and 539 screen pixels at 30% and
15%). The Gradient tool's guide line and handles are drawn over the picture while it is held, so the screen pixels beside its
drag line are left out of that one comparison. `PIXEL_LIVE_ZOOMS=0.3,0.15` and `PIXEL_LIVE_TOOLS=pencil` narrow a run. Each stroke must also have changed the screen, or the run fails. The stabilizer is turned off for
the two tools, since its default (12%) keeps the brush a few screen pixels behind the pointer until pen-up, which the
held-versus-finished comparison would read as a difference. At pen-up the
finished drawing's cached picture is the old one with only the touched tiles put on it (`seedPicture` in
`pixelSession.ts`, so pen-up uploads nothing big); the script also checks it against a picture rebuilt from the pixels,
and that undo and redo give back the same screen, at every zoom. `scripts/ab/far-zoom-shimmer.sh` records the old shimmer at 30%
against the fixed build as clips and pixel-difference pictures (`brand/ab/far-zoom-shimmer/`).

```bash
npm run build
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/pixel-live.cjs [outDir]
```

## Snapping the pen, pencil and brush: test/tools/snap-draw.test.ts, scripts/perf/snapdraw.cjs, scripts/docs/ab-snap-draw/

`test/canvas/snap-points.test.ts` is the pure side (what a shape offers, the bucket index checked against a plain search on random points, the lines a start or end can be pulled onto, the options), and `test/tools/snap-draw.test.ts` drives the real brush, pencil, clean line and pen. `SNAPDRAW_PERF=1 npx vitest run test/perf/snap-draw-cost.test.ts` prints what an index build and one question cost on 300, 3,000 and 20,000 strokes (it never asserts on time). `scripts/perf/snapdraw.cjs` draws a long stroke with real mouse events on those drawings with snapping off, the tick off and on (`xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/perf/snapdraw.cjs --out file.json`, `PERF_RENDERER`/`PERF_DIST` for another build); event-to-paint latency is frame-quantised, so it shows "no change", and the unit numbers are the cost. `scripts/docs/ab-snap-draw/` is the before and after clip (`caption.sh` burns the captions in): run `help-media.cjs --entries scripts/docs/ab-snap-draw` once with `--renderer` pointing at an older build and once without.

## Big brushes: scripts/perf/brushsize.cjs and scripts/ab/brush-size.cjs

`scripts/perf/brushsize.cjs` times a stroke per tip at the old 120 px cap, the top of the size slider and past it, on a
vector canvas and on a big pixel layer (see `scripts/perf/README.md`). `scripts/ab/brush-size.cjs` takes the A/B pictures for
the brush-size card (a stroke at the old cap beside one at the top of the slider, the Size control at the top of its range, and a
bigger number typed into the box), both themes; `scripts/ab/brush-size-sheets.py` joins and captions them.

```bash
npm run build
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/ab/brush-size.cjs /tmp/bs
```

## How long the brush lists take to open: scripts/docs/ab-brush-parts/timing.cjs

Opens the Brush, Tip, Stick and Paper lists cold (the first time, pictures not drawn yet) and warm (the second, pictures kept)
and prints the milliseconds for each, in five fresh pages so a median can be read. The capture window is hidden, so animation
frames come about once a second and say nothing about the work: the entry turns the visibility watcher off so the rows draw at
once, and waits on message ports instead. What it times is the script work, building the rows and drawing the pictures.
`--renderer` takes a private `vite build --outDir`, so a before and an after can be measured without rebuilding between them.

```bash
SHOT_SHOW=1 xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/docs/help-media.cjs \
  --entries scripts/docs/ab-brush-parts --only t1,t2,t3,t4,t5 --theme dark --renderer /tmp/after-renderer --out /tmp/timing
```

## Same pixels after a speed-up: scripts/e2e/tip-same.cjs

Draws chalk and charcoal (everyday and huge sizes, short and long strokes), the other tips, and plain fills and outlined paths
through the single renderer in a real canvas, and compares every byte with what another build drew. Use it whenever a way of
drawing changes for speed: the drawing has to come out the same. A second page in one run fails to load, so it is two steps:

```bash
npx vite build --outDir /tmp/dev-renderer        # a build of the code to match, for example development
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron --no-sandbox scripts/e2e/tip-same.cjs --build /tmp/dev-renderer --save /tmp/tip-pictures
npm run build
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron --no-sandbox scripts/e2e/tip-same.cjs --build dist/renderer --against /tmp/tip-pictures
```

The first dab of a big pixel brush is pinned in vitest by `test/pixel/first-dab.test.ts` (whole rows against every pixel
through `paint`: the same pixels, changed rectangle and tiles, with a mirror, a selection, tile mode and other inks), and the
fill-only path by `test/canvas/fill-path.test.ts`.

## Zooming a heavy drawing: scripts/perf/zoomfile.cjs and test/canvas/zoom-proxy.test.ts

Zooming into a drawing whose lines carry paper tooth (chalk, charcoal) or other per-shape effects used to cost a fifth of a
second to most of a second a frame: once the stage is too big for a bitmap the page is drawn from its shapes, and each zoom
step needs a new tooth picture per line. Now, while the zoom moves, the page is drawn from a small overview stretched to size
(`overviewFor` in `src/canvas/pipeline.ts`). Once it stops, the sharp picture is drawn a few milliseconds a frame onto a canvas
that is kept between frames (`runProgressive` in `src/core/slice.ts`: `drawDrawing` counts each shape as a unit, a run skips the
units already on the canvas and stops after the first one that starts past its 8 ms), and when the last unit is on it the canvas
is copied over the overview. Because the work is kept on that canvas and not in the picture caches, it finishes however little the
caches hold (the first version leaned on the tooth cache, and with more lines than the cache holds it never finished and gave up
after 2.5 s with one long frame). A frame that is not plain (onion skin, layer opacity, blend, effects on a layer) still goes
through the caches and gives up after 1.5 s. The same slicing covers the stop at a depth where a whole-stage bitmap still fits
(`BitmapCache.buildSliced`): that used to be one frame of 0.2 to 0.7 s. The settled picture is the same as before (a hash of the
canvas at five views matches). Plain shapes and pixel art skip all this and draw straight, as they always did.

`scripts/perf/zoomfile.cjs` zooms a real file with a wheel (notches) and a pinch, in and out, then zooms to four depths and
stops, and reports frame times for each. `ZOOM_DOC=/path/to/file.frameling` measures that file where it is; without it a
stand-in with the same kinds of lines is used. `--check` is the check for the lag coming back. It judges main thread draw time
and long tasks, not the raw frame gap, because the frame gap also grows when other programs use the machine and the check must
not cry wolf then; and it scales those limits by how slow the page's JavaScript measures at the start (a fixed calculation,
against a quiet machine), so a busy machine or `ZOOM_THROTTLE=4` does not fail it. After each stop it requires the sharp
picture to land, nothing owed afterwards, and no drawing at all while idle. It runs with the tooth cache shrunk to 3,000,000
pixels (`ZOOM_TOOTH_BUDGET`) so a drawing with more lines than the cache holds is covered, and it fails on a build from before
the fix. `ZOOM_DPR=2` runs at that screen scaling (frames are slower there in xvfb whatever the page does; not part of the
check), `ZOOM_HASH=1` prints a hash of the settled picture at five views to compare two builds exactly, `ZOOM_CLIP=1` runs the
gesture to film (see `/shots`). The two graphics variables from the perf skill go in front of `xvfb-run`; `PERF_RENDERER` points
at another build. `test/canvas/zoom-proxy.test.ts` covers the sums (overview size, which part of it shows, when slicing gives
up, the time slice, the progressive run).

## The second window: scripts/e2e/popout.cjs, popout-media.cjs and scripts/perf/popout.cjs

The second window (the picture window, `src/popout/`, `src/main/popout.ts`) needs the real main process (two windows and the
message port between them), so these three run `dist/main/main.cjs` inside the harness (`scripts/e2e/popout-lib.cjs`) instead of
stubbing the desktop side. Always in xvfb, after `npm run build`:

```bash
npm run build
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/popout.cjs [--theme light]
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/popout-media.cjs --theme dark [--ab] [--help]
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/perf/popout.cjs [--rounds 7] [--seconds 6] [--out file.json]
```

- `popout.cjs` is the check, exit code 1 on any failure. It opens the window and compares the copy it holds with the drawing
  (JSON equal) after: a stroke drawn with real pointer events (the stroke shows live while the pen is down, and the live ink is
  gone once it lands), undo, redo, a new drawing, moving the playhead and playing. Then the awkward cases: moved and resized,
  closed and reopened (a fresh window, back where it was), the command closing it, asking again never making a second one,
  the drawing window reloading (the link is made again) and the drawing window closing (the second window goes with it and
  the app quits). The pure rules behind this are in `test/main/popout.test.ts` and `test/popout/`.
- `popout-media.cjs` records the whole virtual screen with ffmpeg (both windows at once): drawing three strokes, then playing.
  `--ab` writes `brand/ab/canvas-popout/canvas-popout-<theme>.mp4` and `rest-<theme>.png` (the window at rest, cropped, captioned);
  `--help` writes the help topic's `public/help/canvas-popout-<theme>.mp4` and poster. Run it once per theme. The help runner
  (`help-media.cjs`) skips the `canvas-popout` entry (`external:` in `scripts/docs/help/popout.cjs`) and says to use this script.
- `scripts/e2e/capture-view.cjs` checks the capture view in the real app (frameless, named `Frameling capture`, flat colour, hidden pointer, fixed sizes exact and locked, swapping with the second window); exit code 1 on any failure.
- `scripts/e2e/capture-view-media.cjs` is the capture view (the same window, frameless, on a flat colour, named `Frameling capture`) in
  the real app: it opens the second window, swaps to the capture view, checks the window title shows nothing of the drawing and
  makes the pictures. `--ab` writes `brand/ab/stream-capture-view/` (`a-second-window`, `b-capture-view` and `a-vs-b`, per theme,
  cropped and captioned); `--help` writes `public/help/stream-capture-<theme>.png`. Run it once per theme. The help runner skips the
  `stream-capture` entry (`scripts/docs/help/capture-view.cjs`). There is no window manager on the virtual screen, so no title bar is
  drawn in either picture. The pure rules are in `test/main/capture.test.ts`.
- `scripts/e2e/streamboard.cjs` is Stream control (the window of buttons for a second screen) in the real app: both windows and the
  message port. It checks the default buttons, a greyed button saying why, audience participation from the board, that a covered
  prompt is nowhere in the board's page until Read it, moving a button by tapping (and putting away, adding back, putting them
  back), the layout surviving a close and open, the window's size and place being remembered, a vote started from the board (the
  setup dialog opens in the drawing window), Stop everything, and the board and its command going with the streaming tools.
  Exit code 1 when a check fails. `--ab` writes `brand/ab/stream-control/` (`board-` and `arranging-<theme>.png`), `--clip` the
  `stream-control-<theme>.mp4` clip (a button moved, a vote started). Run it once per theme. Its `--help` picture was replaced by the
  one below. The pure rules (the
  buttons, the layout, what the board is told, what a press does) are in `test/streamboard/`. Not testable on the virtual screen:
  there is no window manager, so "a press lands while another window has the focus" (`acceptFirstMouse`) and "stays on top" are not seen.
- `scripts/e2e/streamboard-private.cjs` is the private side of Stream control in the real app (the vote written and counted on
  the board, the secret word, the guesses, the whole waiting list of the prompt jar). It checks that an answer of "capture" gives a
  private board with everything in full, that "screen" leaves no secret word, guess or waiting prompt anywhere in the board's page
  until Read it, that "one screen" is private only after the board is told it moved to another screen (it sends the `streamboard:apart`
  message by hand, as the virtual screen has one display), the **This board is on my stream** switch, that the word is never in the
  drawing window, and that Stop everything still ends the round. Exit code 1 when a check fails. `--ab` writes
  `brand/ab/stream-private/` (`board-private-` and `board-covered-<theme>.png`, and the `stream-private-<theme>.mp4` clip), `--help`
  writes `public/help/stream-control-<theme>.png`. Run it once per theme. The help runner skips the `stream-control` entry
  (`scripts/docs/help/stream-control.cjs`). The pure rules are in `test/streamboard/` (`privacy`, `side`, and `link` with the real stores).
- `scripts/docs/ab-golive-quest/run.sh` walks the Go live quest as a person would, in both themes, in the harness (a pretend OBS and
  Twitch from the `?debug` hooks, the door and overlay from `scripts/ipc-stubs.cjs`, with `SHOT_STREAM_OK=1` so a copy and the Save
  dialog work). It writes `brand/ab/golive-quest/golive-quest-<theme>.mp4` (H.264) and a picture per step, the two questions and
  the badge. `npm run build` first. It cannot show a real OBS taking the overlay, or Twitch's approval page.
- `scripts/perf/capture-live.cjs` is what the capture view costs the drawing window while you draw, and how live it is, per tool
  (brush, pencil, eraser, rectangle, line, ellipse, star, transform move) on a vector and a pixel document: real mouse events,
  the window closed and open alternately, the drawing window's main-thread time over the stroke (DevTools `TaskDuration`) and
  frame gaps, plus a separate pass that screenshots the capture view a quarter, half and three quarters of the way through the
  stroke and says how much of the finished picture it already shows. `POPOUT_ROOT=<other checkout>` measures that checkout's `dist/`
  (the before). `--reps`, `--only brush,pixel:move`, `--out`. Results in `scripts/perf/results/capture-live-*.json`.
- `scripts/e2e/capture-live-media.cjs` records both windows side by side while a tool draws (the clips for the capture-live look).
- `scripts/perf/popout.cjs` is the frame rate with and without the window, in one run: playback of a heavy drawing (240 frames,
  5 layers, 50 strokes each) at a 24 and a 60 frames-per-second drawing rate, alternating closed, an animated control window, the
  real window not painting (messages only) and the real window, and printing the median of each. See `scripts/perf/README.md`.

## Live review: scripts/e2e/review.cjs and review-media.cjs

Live review (`src/review` the rules, `src/livereview` the sharer's side, `src/popout/ReviewLayer.tsx` the reviewer's window,
`src/main/review*.ts` the link, `src/share/live.ts` the transport) is checked at four levels. The unit tests are in `test/review/`
(codec, lanes, wire readers, inbox, pointers, the transport over the in-memory network, a whole review through both bridges in
one process, and an import-graph audit that the reviewer's window cannot reach the store, a file writer or the desktop calls).
The two harnesses run the real built app with `FRAMELING_REVIEW_LOOPBACK=1`, which swaps Hyperswarm for an in-process peer
network (`src/share/loopback.ts`), so a sharer's window and a reviewer's window really join, with the real handshake and no sockets:

```bash
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/review.cjs [--theme light]
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/review-media.cjs --theme dark [--help] [--ab]
```

- `review.cjs` is the check (exit code 1 on any failure): off by default, the code, a knock and Let in, strokes following, pointers
  both ways, a note and a mark going straight into the drawing with the sharer's Undo and Redo untouched (`store().updateQuiet`,
  `src/core/quiet.ts`), names and words covered while Stream-safe is on with the comment waiting and then going in when the cover
  lifts, Show me first with Keep as one undo step, Stop, the reviewer's window saying the review has ended (strip, title, greyed
  picture, tools off) and Save this picture writing a real PNG without the layers the sharer hid (the save dialog is stubbed).
- `review-media.cjs` records both windows with ffmpeg: `--ab` writes `brand/ab/live-review/live-review-<theme>.mp4`, `--help` writes
  `public/help/live-review-<theme>.mp4` and its poster. Run it once per theme. The help runner skips the `live-review` entry
  (`scripts/docs/help/live-review.cjs`). Both are always H.264.
- `review-ended-media.cjs` shoots a reviewer's window live and after Stop: `--help` writes `public/help/review-ended-<theme>.png`,
  `--ab DIR` writes `live-<theme>.png` and `ended-<theme>.png` there. It reads only what both builds have, so copy it into a worktree
  of an older commit to shoot a "before".

### Review links: scripts/e2e/review-link-media.cjs

`xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/review-link-media.cjs --theme dark [--help] [--ab]` runs the real
app and records a `frameling://review?code=...` link: Copy the link on the card, the link arriving the way a second launch hands it
over (`app.emit('second-instance', ...)`, the same path Linux and Windows use, and the one `open-url` ends in on macOS), the question
"Join a live review?" with nothing connected, Join, the window opening, Let in. After the recording it checks (exit code 1 on a
failure): a link for something else or a broken one asks nothing; your own link says so; a second link does not swap the code of a
question already up; Not now connects nothing; and while Stream-safe is on the code in the question is covered until Show.
It does not start a real second computer: one window is both sharer and friend (`window.__frameling.reviewLink.elsewhere`), and the
peer network is the in-process loopback. `--ab` writes `brand/ab/review-link/review-link-<theme>.mp4`, `--help` writes
`public/help/review-link-<theme>.mp4` and its poster (the help runner skips the entry in `scripts/docs/help/review-link.cjs`).

Unit tests: `test/share/link.test.ts` (what a link may carry), `test/livereview/link-logic.test.ts` (what is copied, when Join may be
pressed, the cover), `test/main/review-link.test.ts` (the main process keeps the code until the window asks, only the window can ask),
`test/main/link-handler.test.ts` (the Linux launcher plan, and the real `xdg-mime` against a throwaway home where it is installed;
the installer and app settings that Windows and macOS rely on are checked as files only, never on a real Windows or Mac).

## What is remembered between launches: scripts/e2e/remember.cjs

The brush, the stroke and fill colours, loop playback and the onion skin are kept between launches (src/core/uiMemory.ts
and src/tools/rememberUi.ts, saved inside the tool settings). This runs the real app twice on one profile on disk: the
`set` launch changes each setting (the options through the real panels, by clicking a value and typing a number), and the
`check` launch reads each one back and prints `kept` or `forgotten`, plus the things that should not stick (playhead, zoom,
tool).

```bash
npm run build
REMEMBER_PHASE=set   REMEMBER_DIR=/tmp/profile xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/remember.cjs
REMEMBER_PHASE=check REMEMBER_DIR=/tmp/profile xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/remember.cjs
```

`REMEMBER_ROOT=<another checkout>` runs the same check against that checkout's `dist/` (for a before and after).
`scripts/shoot.cjs` now starts from a throwaway profile, so what one run set does not show up in the next.

## The actions door, end to end: scripts/e2e/stream-door.cjs

Starts the real built app on a throwaway data folder, switches audience features on, and calls the door over HTTP with
its real key: the list, a run, a cooldown, an unknown action, a bad body, no key, a wrong key and a request with an
Origin header. Then switches off and checks the door is closed and its address file is gone. It stops only the Electron
it started. The request handling itself is tested without a window in `test/streamdoor/`.

```bash
npm run build
xvfb-run -a -s "-screen 0 1600x1000x24" node scripts/e2e/stream-door.cjs
```


## The chat commands guide, end to end: scripts/e2e/chat-commands.cjs

The real built app, a started vote and round, and the exact requests the chat commands guide gives for `!vote`,
`!guess` and `!prompt`, with every answer its failure table promises (400 invalid, 400 bad-request, 401, 403 with an
Origin, 429 with `retryInMs`, and the door closed with audience features off). `test/streamdoor/chat-commands.test.ts`
holds the guide's Firebot bodies against the real parsers and checks a viewer's quote mark can't break or add to them.
It also checks the test command (a GET of the list, with each action's `ready`), the `detail` and `say` on each refusal, and the
prompt jar's channel pause. It asks for its own port, so it runs while a Frameling you are really using holds the usual one.

```bash
npm run build
xvfb-run -a -s "-screen 0 1600x1000x24" node scripts/e2e/chat-commands.cjs
```

## The stream overlay, end to end: scripts/e2e/overlay-clip.cjs

The overlay is a page on the actions door's server, with its own path, token and rules (`src/main/overlayHandler.ts`, the
reasons are at the top of that file). `test/streamoverlay/` covers it without a window: `shared.test.ts` (what may be on
it, and that nothing private can be), `handler.test.ts` (the token, who may ask, the headers, and that the door's own
rules still refuse an Origin), `server.test.ts` (a real local port, the overlay and the door side by side), `page.test.ts`
(the real page in jsdom: each piece appears and goes, an idle page is empty, words go in as text), `app.test.ts`, `link.test.ts`,
`prefs.test.tsx` and `jar.test.tsx` (the app's side).

`overlay-clip.cjs` is the real thing: the real app and door, with the overlay page loaded the way OBS loads a browser
source (a transparent offscreen window, so a request with no Origin and no cross-site mark), its see-through frames laid
over a still of a drawing by ffmpeg. The audience does things through the real gate. It writes a captioned H.264 clip and a
still, once per drawing (`--drawing light` or `dark`). It stops only the Electron it started.

```bash
npm run build
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/overlay-clip.cjs --drawing light --out brand/ab/stream-overlay
```

## Scripts: scripts/e2e/scripts.cjs

```bash
npm run build
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/scripts.cjs
```

The real app, the real sandbox: a script runs and its three edits are one Undo step; a mistake reports its line (a syntax error
too, found with a throwaway worker); a script that fails halfway leaves the drawing as it was; Save, the internet and plugin
commands are refused; `while (true) {}` is stopped by the watchdog (shortened to 1.5 s here with `__framelingScripts.watchdog`)
and by Stop, and the app and the next script carry on; a saved script is a command, takes a key from the panel's **Set a key**
and runs from it; a script pasted in (real clipboard, real paste) is marked, and running it shows the look-first sheet, where
Cancel runs nothing and trusting it clears the mark. `?debug` exposes `__framelingScripts` (src/scripts/debug.ts) for this.

The help clip for Scripts is `scripts/docs/help/scripts.cjs` (`npm run help:media -- --only scripts`); the look for the board is
`brand/ab/scripting/`.

## The remote door: scripts/e2e/remote-door.cjs, scripts-door.cjs, remote-door-media.cjs

```bash
npm run build
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/remote-door.cjs
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/scripts-door.cjs
```

All three run the real built app in-process (`scripts/e2e/popout-lib.cjs`, via `remote-door-lib.cjs`) and talk to the door over real
HTTP with the real key. `remote-door.cjs`: nothing listening and no files before the switch; the key file private; no key, a wrong
key, an Origin and a bad body refused; the commands it may not press (Stream-safe, audience, remote, file, Undo) refused and
absent from the list; a run of three steps is one Undo step and one Undo takes it back; a request with a dialog open or a button
held down is `409 busy`; **Stop everything** and a page reload close it. `scripts-door.cjs` is the run checks of `scripts.cjs`
(one Undo step, the line of an error, a failed script leaves nothing, no Save, no internet, an endless loop stopped) driven through
the door: what it could not convert, and why, is written at the bottom of the file. The page is reached for two things only: the
person's switch (`remote.toggle`, the command the Preferences switch runs) and opening the document.

`remote-door-media.cjs --theme dark|light` makes the help clip (`public/help/remote-door-*.mp4`, entry `scripts/docs/help/remote-door.cjs`)
and the board look in `brand/ab/remote-door/`: the app on the left, and on the right a window showing what a real `curl` and the
real `docs/examples/remote-door.py` printed. See [remote-door.md](remote-door.md).

## Plugin sandbox: scripts/e2e/plugins.cjs

Checks the sandbox page blocks network and storage, the frame can't reach the app, and both example plugins in
`plugins/examples/` install, run, edit with undo, and export.

```bash
npm run build
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/plugins.cjs
```

## Accessibility: scripts/a11y.cjs

Opens every panel, every tool's options and every dialog, runs axe-core on each, and checks the keyboard (Tab reaches
things with a visible focus ring, Escape closes dialogs and focus goes back). Fresh profile per run. Exits 1 on any
axe "serious" or "critical" result or a keyboard failure.

```bash
A11Y_SHOW=1 xvfb-run -a -s "-screen 0 1600x1000x24" npm run a11y          # builds, then runs
npm run build
A11Y_SHOW=1 xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/a11y.cjs [--json out.json] [--themes] [--only name,name] [--theme dark|light] [--shots dir]
```

**It fails when it looked at nothing.** The run sets the right side to tabs, so every panel really is on the page (in the
default layout most are folded into one Properties pane, and for a while the panel check was passing on two of 25). A
scenario whose target is missing or not showing is a failure, a panel with almost nothing in it for axe to judge is a
failure, and a full run must have checked every panel the app lists (`scripts/lib/a11y-coverage.cjs`, tested in
`test/a11y/coverage.test.ts`). Each line says how many elements axe judged, and the run ends with
`panels: N of N really checked`. Panels are shown in the same document as the panel contact sheet. Set `A11Y_SHOW=1`
under xvfb: an off-screen window gets no keyboard focus, which fails every key check (and the Tab walk now says so).

A full run is about 120 views and takes 4 to 6 minutes (more when the machine is busy), and prints nothing new when piped
into `tail` until it ends, so give it time before calling it stuck. It always exits: 0 clean, 1 problems found, 2 when the
run itself failed (an error, or no end after `A11Y_TIMEOUT` minutes, 30 by default). Without `--theme` it follows the
system, which is light under xvfb, so run it once with `--theme dark` too: colour contrast problems differ by theme.
`--shots <dir>` saves a picture of each dialog as it is checked (it puts the window on the virtual screen).

Popups (`popup ...`) also check that Tab and Shift+Tab out of one close it and land on another control, and so does
focus moving elsewhere. Every scenario sets up its own state, so any `--only` subset works on its own;
`npm run a11y:selftest` (under xvfb, after a build) runs two scenarios alone to prove it.

`--themes` also runs axe's colour contrast rule in every built-in theme. `A11Y_SHOW=1` puts the window on screen
(the virtual one, under xvfb). `AXE_CORE=<folder>` points at an axe-core install elsewhere.

## The ring round a dialog: scripts/e2e/dialog-ring.cjs

Presses just outside every modal with a real mouse, with "Pressing beside a dialog" set to Close. A press within 24 pixels of a
dialog's edge (`NEAR_MISS` in `src/ui/backdropClick.ts`) must do nothing; one well clear must close it. The save question
ignores the dim area, so a far press must leave it open, and the quest cards are not modals at all. It also reports any part of a
dialog that sticks out past the box the ring is measured from. Walks Preferences, Help, the palette, the welcome and new
sheets, New pixel art, About, Quill's hello, Export, the settings dialogs, Versions, Recover, the pen check, a choice question,
the crash offer and the save question.

```bash
npm run build && xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/dialog-ring.cjs
```

`DIALOGRING_ONLY=<text>` runs only dialogs whose name starts with it. Exits 1 on any wrong press. The same rule is held in
vitest by `test/ui/dialog-ring-everywhere.test.tsx`, which also fails if a file other than the two dialog shells builds a dim
area of its own (it would skip the ring).

## Hidden layers in a PDF: scripts/e2e/pdf-readers.cjs

Frameling writes layers as optional content (OCG), hidden ones in `/OFF`. A reader that ignores optional content
would draw art that is meant to be off. This writes the PDFs and Frameling's own picture of the same frame, draws
each PDF with every reader on this computer, and fails when one of them shows art Frameling's picture does not.

```bash
npm run build
SHOT_SHOW=1 xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/pdf-readers.cjs [outDir] [--only=a,b]
```

Cases come from `illustrator-fixtures.cjs`: `hidden-layers`, `hidden-in-effect-folder`, `layers-folders`,
`nested-folders`. Readers: poppler (`pdftoppm`), Ghostscript (`gs`) and MuPDF (`mutool`), each used if it is on the
computer, with the rest named in the report. Outputs: `<case>.pdf`, `<case>-frameling.png`, `<case>-<reader>.png`,
`report.json`, and `browser/index.html`.

**The browsers have to be opened by hand**, because Chrome uses PDFium and Firefox uses pdf.js and neither can be
driven from here. Open `browser/index.html`, or the `.pdf` files themselves, in the browser you want to check. The
results so far are in `brand/ab/pdf-readers/note.md`.

## Words on one line: scripts/e2e/no-wrap.cjs

The rule: a control's words stay on one line. Every `button`, `summary` and `role=tab|radio|switch|checkbox|menuitem|option`
gets `white-space: nowrap` from `src/renderer/theme.css`. Where there is not room, the row answers in one of these ways, and
never by breaking a label in two:

- **stack one per line** on purpose: `useStackWhenTight` (`src/ui/fitRow.ts`) sets `data-stacked` on a pick-one row that does
  not fit side by side (the tool options' `Choice`), measured before paint so nothing flickers; Preferences' pick-one rows keep their size (`flex: none`) and the description beside them wraps instead;
- **flow onto the next line**: a `flex-wrap` row or grid of whole buttons (effects tiles, tile sizes, layer kind buttons);
- **shorter words**: a container query swaps a name for a shorter one (`cv-words-long` and `cv-words-short`), the full
  name stays in the tooltip and the accessible name;
- **scroll sideways** on purpose: mark the row `data-scrolls` (tab strips, the timeline);
- **cut with an ellipsis** for a name that comes from the person (the Preview panel's frame line, the pixel bar's chip).

Words that are a sentence (a card's blurb, a row in a list of help topics) say so with `data-wraps`, which turns the rule
off for that control and what is inside it. A switch or tick box keeps its knob in place and its words may wrap beside it.

The harness opens the built app at the narrow sizes people use, in five passes: a 1280 laptop with the right side at its smallest
(200 px) and at its usual width, the interface size slider at 150% and at 200% (1280 pixels becomes 640 and 853 of the app's
own pixels), and a wide 1920 screen. In each it walks the main window (vector and pixel drawing), every panel, every tool's
options (on a vector and a pixel drawing), every dialog and every Preferences page, and reports any control that:

- has a short piece of text on two or more lines (a wrap), or
- keeps its words on one line but sticks out of the box that holds it, or makes a panel scroll sideways when it should not, or
- **sits on top of another control** (an overlap is not a wrap, and it is what a missing `data-wraps` looks like: a card's
  sentence that will not wrap runs under the column beside it). Every pair of visible controls that do not contain each other is
  compared, using the box their words fill, cut to any scrolling or clipping box round them (so a control scrolled out of sight
  is not "under" anything). Mark a stack that is meant (the fill and stroke wells, a badge on a thumbnail) with `data-overlaps`
  on it or a box round it. A sticky or fixed heading is left to lie over what scrolls under it. The finding reads `[overlaps] a <> b`.

It also drags the right side from 200 to 480 px in steps of 10 on a few busy panels, and fails when a wrap shows up on the way
or the content grows taller as the panel gets wider (the layout jumping about). On the Preview panel it steps the frame
through 1, 9, 10, 99, 100 and 150 at every width and fails if the panel's height changes with the digits.

```bash
npm run build
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/no-wrap.cjs
```

The Export window is walked once for each format card (with More formats open), and once with artboards, since each format
brings its own options and changes the column's height (`NOWRAP_ONLY="dialog export"` runs just those).

`NOWRAP_ROOM_ONLY=1` runs only the **room** check, in about a minute: in each pass and in each of the Draw, Animate and Pixel
workspaces the canvas must keep at least 280 x 190 of the app's pixels, nothing in the top bar or the status bar may sit past the
window's edge, and the page must not scroll sideways (the rule is in `src/ui/dockFit.ts`; the menu bar folds into **More**, see
`src/ui/menuFold.ts`). It prints the smallest canvas each pass saw. Before the layout answered to the room, the 200% pass left the
canvas 2 x 2 in a 640 x 400 window; now it is 392 x 262.

About 4 minutes a pass, 15 for all five. `NOWRAP_PASSES=a,b` runs only the passes whose name contains a or b (`smallest`,
`usual`, `150`, `200`, `wide`), `NOWRAP_ONLY="tool select"` only the views whose name starts with that, `NOWRAP_JSON=<file>`
saves every finding, `NOWRAP_SHOTS=<dir>` a picture of each view with a wrap, `NOWRAP_DIST=<dir>` checks another copy of `dist/`
(copy it before a change to get the before numbers). It exits 1 when anything wraps or jumps. The edge of the window itself
is left to the dock's layout, not judged here: at 200% on a 1280 screen the app has only 640 pixels to share.

## Real presses on menus: scripts/e2e/real-menus.cjs

Every unit test opens a menu with `element.click()` and looks for it in the page. That passed while the menu a Themes card opens
in Preferences sat **behind the dialog's dimmed backdrop**: it was in the page, so every test was happy, and nobody could reach it.
This harness presses with a real mouse (`sendInputEvent`) and counts a menu as open only when the element under the middle of
**every entry** is that entry, so a covered menu fails. It covers the Themes cards (the art and the name, in dark and light, then a
real press on "Use it at night" and on "Make a copy"), the tool rail's layer line, the rail's right press menu and a tool's menu while
the tools are being changed. Add a case here for any new button that opens a dock menu, and above all for one that opens from a dialog.
Exits 1 on any failure. `test/ui/dock-menu-layer.test.ts` holds the stacking order that broke (menu above a dialog backdrop).

```bash
npm run build && xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/real-menus.cjs
```

`REALMENUS_DIST=<dir>` checks another copy of `dist/` (a copy made before a change, for the before numbers), `REALMENUS_SHOTS=<dir>`
saves a picture of each open menu.

## The tool rail's width and names: scripts/e2e/rail-width.cjs

Checks the rail the way a new person meets it, in the real app. It also reads the Pixels | Vectors switch at the top of the rail (each word's room against how wide it is drawn) and counts a word cut short as a failure. For both looks, the three tool sizes, the draw, animate and
pixel workspaces and the interface sizes 100, 125, 150 and 200 per cent, in a 1280 x 720 window, it reads the rail's width,
how many group names sit on two lines, which are cut short, and the room the canvas keeps (at least 280 x 190). Then it gives
three groups names of your own and checks they drop to two lines before anything is cut, and that only a third line or one
very long word ends in dots. Exits 1 when a built-in name is cut at the starting width, a name of your own is cut too soon, or the
canvas is too small.

```bash
npm run build && SHOT_SHOW=1 xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/rail-width.cjs
```

`RAILW_MODE=names|slim|stacked` picks the rail style (group names showing, the names off, or one button per group; run all three), `RAILW_DIST=<dir>` checks another copy of `dist/` (a copy made before a change, for the before numbers), `RAILW_SIZE=<w>x<h>`
sets the window, `RAILW_QUICK=1` runs one look and one workspace, `RAILW_JSON=<file>` saves every row. The starting width
itself is worked out in `src/ui/toolRailWidth.ts` from the built-in group names (`test/ui/railStart.test.ts` holds it to the
widths the real rail measured), so add a longer built-in group name and the rail starts wider by itself. The switch is worked
out the same way (`switchRoom`, per look, since the crisp look's font is wider), and the natural width is the largest of the buttons,
the switch and, with names showing, the longest name. The one-per-group rail is one button wide and shows the switch as two icons;
so does a rail pulled too narrow for the words (class `is-switch-short`), instead of a word cut to "Vect...".

## Quill's hello, page by page: scripts/e2e/hello-fit.cjs

Walks every page of the first-run hello (hello, what to make with and without picks, colours with Auto, settings, the last page) at
the sizes and interface scales you give it, in dark and light, and saves a picture of each so every one can be opened and looked at.
It reports an element that **scrolls** (a welcome sheet with a scrollbar looks broken), is **clipped** by a box that hides overflow
(a bubble cut off at an edge), **spills** (words crossing the edge of the card, button or bubble they sit in) or sticks **outside**
the sheet. The checks do not replace looking at the pictures. Exits 1 on any finding.

```bash
npm run build
HELLOFIT_OUT=/tmp/hello HELLOFIT_SIZES=1280x720,1600x900 HELLOFIT_SCALES=1,1.5 xvfb-run -a -s "-screen 0 1700x1000x24" npx electron scripts/e2e/hello-fit.cjs
```

`HELLOFIT_DIST=<dir>` checks another copy of `dist/`, `HELLOFIT_THEMES=dark` one theme. `scripts/e2e/no-wrap.cjs` also has the hello's
pages as dialogs (`NOWRAP_ONLY="dialog onboarding"`), and `NOWRAP_SIZE=1280x720` runs its passes at that window size.

## Performance: scripts/perf/

Full details, options and how to read the numbers are in `scripts/perf/README.md`. Results go in
`scripts/perf/results/`.

`run.cjs`: real input events, real GPU canvas, numbers as JSON. Tests: `draw`, `playback`, `rigfx`, `pixellive` (the first
dab of a stroke on a 2048 and a 4096 pixel drawing that fills the grid: pointer to picture, and what is uploaded), `templates`,
`zoompan`, `memory`, and `soak` (only when named in `--only`; about four minutes, `PERF_SOAK_ROUNDS` sets the rounds).

```bash
npm run build
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/perf/run.cjs --label after --out scripts/perf/results/after.json [--only draw,playback]
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/perf/run.cjs --only soak --out scripts/perf/results/soak.json
node scripts/perf/compare.cjs scripts/perf/results/before.json scripts/perf/results/after.json
```

Environment: `PERF_RENDERER=<dir>` (measure a renderer built elsewhere with `npx vite build --outDir <dir>`),
`PERF_CPU_SLOWDOWN=4`, `PERF_SHOW=1`, `PERF_HIDDEN=1`.

`gradients.cjs` (with `gradients-summary.cjs`): what many angular or diamond shapes cost on a big canvas, next to the same
scene in radial gradients, drawn one frame at a time and played with a new drawing on every frame. Angular is the browser's own
gradient and costs the same as radial; a diamond is painted from pieces and costs about 8 times radial (fine up to a few hundred
shapes). Method, command and the 2026-11-16 numbers are in `scripts/perf/README.md`; results in
`scripts/perf/results/gradients-*.json`.

`startup.cjs`: launches the built app as a fresh process again and again and times launch to the
`frameling:interactive` mark (set in `src/renderer/App.tsx`), plus the JS needed before start. It starts Electron
through `launch.cjs`, which keeps every window unfocusable. Under xvfb (the way to run it) the window stays on-screen in
the virtual display, because an off-screen window is never drawn there and the launch never gets interactive; on a real
desktop it is parked off-screen so nothing shows. `scripts/perf/display.cjs` decides; `PERF_ONSCREEN=1` or `0` forces it.

```bash
npm run build
xvfb-run -a -s "-screen 0 1600x1000x24" node scripts/perf/startup.cjs --out scripts/perf/results/startup-desktop.json
```

Options: `--runs N` (default 7), `--cpu N` (default 4).

`sweep.cjs`: everyday actions (brush and pixel strokes, scrubbing, playing, selecting and moving, adding and deleting
layers and keys, undo and redo, switching artboards, the Export dialog, saving, opening, autosave, switching workspaces)
on built-in templates and on big stress documents (40 layers x 240 keys in folders, a 2000 x 2000 pixel sprite with 100
frames, four variations, 60 symbols), with a CPU profile around each. Prints a table and the hottest functions;
`compare-sweep.cjs` lines two result files up. Details and options in `scripts/perf/README.md`.

```bash
npm run build
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/perf/sweep.cjs --reps 3 --top 6 --out scripts/perf/results/sweep.json
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/perf/sweep.cjs --docs stress-vector --actions undo-redo,add-key --trace
```

## Screenshots: scripts/shoot.cjs

Screenshots of the built app for A/Bs, docs and checks. It answers the main process's file, autosave, recent and
library calls itself, so no real main process runs and nothing on disk changes.

```bash
npm run build
SHOT_SHOW=1 xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/shoot.cjs <outDir> [variant ...]
```

A variant is `name:look:theme[:steps.json]`, for example `cosy-dark:cosy:dark`. With none, one `default` shot. The steps
file is a JSON array run in order with real input events:

| Step | |
|---|---|
| `{"eval": "js"}` | Run JavaScript in the page. |
| `{"click": [x, y]}` | Left click at window coordinates. |
| `{"dblclick": [x, y]}` | Double-click at window coordinates (`record.cjs` and the help clips only). |
| `{"drag": [[x, y], ...], "steps": 6}` | Press, move through the points, release. Options: `"hold": ms` keeps the pen still at the end before it lifts (Hold to tidy), `"pull": [x, y]` then drags there still pressed, `"pause": [[pointIndex, ms]]` keeps it still part way along. |
| `{"down": [x, y]}`, `{"move": [x, y]}`, `{"up": [x, y]}` | For shots mid-drag. |
| `{"key": "g", "mods": ["control"]}` | A key press (Electron keyCode names). |
| `{"wait": 300}` | Milliseconds. |
| `{"shot": "name"}` | An extra screenshot part way. |
| `{"dump": "name", "expr": "js"}` | Run JavaScript and write what it returns to `<outDir>/name.json` (exact pixels or state, for a check that is not by eye). |
| `{"dragAt": "js", "steps": 6}` | Like `drag`, with the points as a JavaScript expression that gives `[[x, y], ...]`, for spots that depend on the layout. |

`scripts/native/stamp-deselect-ab.py` uses both to put today's app and the native one through the same pixel stamp (a brush made
from a selection, Escape, a click and a drag) and print the two 16 x 16 grids side by side.

`scripts/native/look-fixes-2-ab.py <outDir> --before <native binary>` shoots a handful of screens three across (today's app, the native app before, the native app after): the change-the-way window, Check my pen with Quill, Export, Quill's room, the Mirror control and the Streaming page's OBS rows, in the dark and light themes.

Environment: `SHOT_SHOW=1` puts the window on the screen (use it under xvfb); `SHOT_SCALE=2` shoots at twice the
pixel density; `SHOT_LOG=1` prints console errors as they happen; `SHOT_W`, `SHOT_H` set the window size (default 1400
x 900), `SHOT_DISPLAY` a JSON screen (what the desktop side reports) so the app knows which screen it is on, as `screen-shoot.cjs` below sets it. Console errors are printed after each shot anyway. A step can open a real file with
`{"eval": "__framelingIo.openPath('/abs/path.frameling')"}`.

## Every drop-down, closed and open: scripts/e2e/select-audit.cjs

Every `<select>` in the app is a themed one (`appearance: base-select`, `src/renderer/theme.css`), whose open list is part of the
page, so a rule or a key handler can reach it in ways the browser's own list never allowed. This walks each place that has
one (`scripts/e2e/select-audit-places.cjs`: Preferences pages, dialogs, panels, a plugin's panel and export), in the real app, and
measures and shoots it. The pictures are taken of the X screen, not the page, because the old list was a window of its own.

```bash
npm run build
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/select-audit.cjs <outDir> [--theme dark|light] [--only a,b] [--renderer <dist/renderer>]
```

| Mode | |
|---|---|
| (none) | A closed and an open picture of each drop-down, and `<theme>/places.json`: its box, whether its row cuts it off or scrolls sideways, whether its words sit on one line, and where the open list landed. |
| `--keys` | The keyboard and pointer: Space, Enter and Alt+Down open it; Down, Home, End and a letter move; Enter picks; Escape leaves the dialog behind alone; Tab; a click on an answer. One line each, with how many `change` events fired and the value. |
| `--each` | Two checks on every place: pick an answer with the mouse, and with the keys. Each must fire exactly one `change` with that answer's value. |
| `--seq "Space,Down,Enter" --only place` | Presses those keys on that place's first drop-down and prints its state after each. |

`--renderer` points at another build's `dist/renderer` (a `vite build` of an older commit), so the same run shoots a "before". `python3
scripts/e2e/select-audit-sheet.py <beforeDir> <afterDir> <theme> <out.png>` lays the two side by side, closed and open, one row per
drop-down. A drop-down with no place in the list is not covered: add one when a new `<select>` goes in. The maths (`widthFor`, the Escape
rule and the arrow-key steps) is tested in `test/ui/selectFit.test.ts`; the run also lists any file in `src` with a `<select>` that no place covers.

## Every panel on one sheet: scripts/panels-sheet.cjs

A contact sheet of every panel, with its name under it, in dark and in light. It is the browsable gallery a component
library would give, built on the help-picture harness (`scripts/docs/steps.cjs`), so there is nothing new to install.
Look at it after a change to a panel, a theme or the dock, to see everything at once.

```bash
npm run build
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/panels-sheet.cjs <outDir> [options]
```

It writes `panels-dark.png`, `panels-light.png`, `panels-both.png` (each panel with its dark and light crops side by
side) and `panels.json` (one line per panel per theme: size, document, and its problem or null). About 45 seconds.

| Option | |
|---|---|
| `--themes dark,light` | Which themes (both by default). |
| `--doc <template id>` | Show every panel in this template. By default it is Bouncing ball, and the template a panel needs when that would leave it empty (Lip sync for Lip sync, Hero sprites for Slices, a title card for Text; the table is in `scripts/lib/sheet-layout.cjs`). |
| `--only a,b`, `--skip a,b` | Just these panels, or all but these. A name that is not a panel is reported. |
| `--no-select` | Nothing selected. By default everything on the layer is, since most panels show their controls only then. |
| `--right tabs` | The right side's layout (`tabs`, `rail` or `inspector`). Tabs is the default because the usual Properties pane folds many panels into one, leaving no panel of their own to crop. |
| `--full` | Keep each panel as tall as its dock zone. By default the empty space under a short panel is cut. |
| `--width 1800` | Sheet width in pixels. |
| `--renderer <dir>` | A private `vite build --outDir`, as for `record.cjs`. |

The list comes from the app's own registry (`__frameling.panelList()`), so a new panel appears on the sheet without
anyone adding it, and a panel a plugin or feature registers shows up too. Panels with a state that is hard to reach get
it from the `?debug` hooks in `__frameling.seed` (`text`, `notes`, `slices`, `history`, in `src/renderer/debug.ts`); give
a new panel one by adding it there and in `SEEDS` in `scripts/lib/sheet-layout.cjs` (a test checks the two agree).

A panel that cannot be shown is never left out quietly. It gets a red box on the sheet that says why, `panels.json`
carries the reason, the run lists them at the end and exits 1. The reasons: no panel on screen (the dock did not show
it), its own "tripped over something" screen, every pixel one colour, a call that threw, or an error the page logged
while it was up (a missing hook or Electron call). The console errors are the page's own, so a panel that needs a real
file or the main process will say so here (the harness answers those calls with the stand-ins in `scripts/ipc-stubs.cjs`).

The pure parts (panel list, documents, packing, trimming, blank detection) are tested in `test/ui/panels-sheet.test.ts`.
Sheets from a run live in `brand/ab/panel-sheet/`.

## A pretend screen of any size: scripts/screen-shoot.cjs

Shoots the interface as it looks on a particular screen, such as a 16 inch 4K laptop, without that screen. It wraps
`scripts/shoot.cjs` (same variants, same steps files), so it starts its own xvfb at the screen's pixel size, sizes the
window to fill it like a maximised one, sets the device pixel ratio, and tells the app which screen it is on (so the
small-screen fit in `src/ui/screenFit.ts` sees what it would on the real thing). No `xvfb-run` needed from you.

```bash
npm run build
node scripts/screen-shoot.cjs <outDir> --screen 4k16 name:cosy:dark:scripts/steps/draw-workspace.json
node scripts/screen-shoot.cjs <outDir> --size 1366x768 --dpr 1 name:cosy:light
node scripts/screen-shoot.cjs --list          # the presets
```

`--screen` picks a preset and puts its name in front of each shot's name. `4k16` is 3840 x 2160 at a device pixel ratio of
2.5 (what Windows recommends for a 16 inch 4K panel, about 275 pixels an inch), so the interface sees 1536 x 864 units and
the picture is 3840 pixels wide. `4k16-200` and `4k16-300` are the same panel at 200% and 300%. `--size` (real pixels) and
`--dpr` set any other screen, and `--window WxH` uses a window smaller than the screen (in the screen's own units). Without
a `--screen` or `--size` it is 1280 x 720 at 1x. `scripts/steps/draw-workspace.json` opens the Bouncing ball in the Draw
workspace, in whichever theme the variant names (a step can read it from `window.__shotTheme`, which shoot.cjs sets: the page's own theme pref wins over the variant's `data-theme` as soon as the app redraws).

## The Draw workspace on small screens: scripts/e2e/screen-fit.cjs

Opens the app at each screen size from 1024 x 640 to 2560 x 1440 (as if the window were the whole screen), loads the
Bouncing ball in a workspace, and prints the room the canvas keeps, the panel sizes, whether the left tool rail or the right
panel rail scrolls, whether anything runs off the window or the page scrolls sideways, and the timeline's own scroll. It
exits 1 for a screen of 1280 x 720 or more where the canvas gets under 30% of the window, the page scrolls sideways,
something runs off the window, a rail scrolls or the timeline's three rows are cut off. The thresholds in `src/ui/screenFit.ts` (`SMALL_BELOW`, the tool rail's 902 px
need) come from its numbers.

```bash
npm run build && SHOT_SHOW=1 xvfb-run -a -s "-screen 0 2600x1500x24" npx electron scripts/e2e/screen-fit.cjs
```

`FIT_FIT=off` tells the app the screen is a roomy one, which is the layout from before the fit (the "before" numbers and
pictures). `FIT_SIZES=1280x720,1366x768` picks the screens, `FIT_WS=animate` another workspace, `FIT_PREFS='{"toolSize":"large"}'`
sets preferences first, `FIT_EVAL=<js>` runs a line in the page to try a change before building it, `FIT_SHOTS=<dir>` saves each
size in dark and light, `FIT_DIST=<dir>` checks another copy of `dist/`, `FIT_JSON=<file>` saves every row. The timeline's
own sideways scroll is not counted: it is there for animations longer than it shows, and it keeps some room after the last frame.

## Help pictures and clips: scripts/docs/record.cjs and encode.sh

`record.cjs` captures the pictures and short clips for the in-app help, from the built renderer, with the same steps
as `shoot.cjs` plus cropping and frame recording.

```bash
npm run build
SHOT_SHOW=1 xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/docs/record.cjs <outDir> <steps.json> \
  --prefs '{"showWelcome":false,"reduceMotion":true}' [--renderer <dir>] [--look cosy] [--theme dark]
scripts/docs/encode.sh <outDir>/<clip> <name> [posterFrame] [width]
```

Extra steps: `{"log": "js"}` prints a result; `{"drag": ..., "delay": 8, "mods": ["shift"]}` draws slowly with keys held;
`{"wheel": [x, y], "dy": -100, "count": 4, "mods": ["shift"]}` turns the mouse wheel (page deltas, negative = up = zoom in) and
`{"pinch": [x, y], "dy": -6, "count": 12}` does a trackpad pinch (Ctrl + small wheel steps, as Chromium delivers it);
`{"rdrag": [[x, y], ...]}` and `{"rclick": [x, y]}` are the same with the right mouse button (a right-click paints with Back in the Pixel workspace);
`{"shot": "name", "crop": [x, y, w, h]}` or `"el": "css selector", "pad": 12`; `{"type": "text"}` sets the focused
input; `"crop": {"stageCrop": {}}` is the stage's own box measured when the step runs (add `"rightGap": 80` to run it on to 80 px
short of the window's right edge), so a crop never carries a rail width that has since changed (`STAGE` and `PANEL` in
`scripts/docs/help/_shapes.cjs`; `stageBox(wc)` and `capture(wc, crop)` in `steps.cjs` do the same for a script that takes its
own pictures, `capture` taking the throwaway frame first). `stageCrop` also takes `top`, `down`, `height`, `around: [w, h]` and
`of: ".ui-canvas"` (the stage with its tool bar, for the Pixel workspace), and `FROM_STAGE({...})` writes one. Aim with `at(x, y)`
(a stage point), `edge(x, y)` (screen pixels from the stage's top left, for the rulers) or `pixelGrid(w, h, cell).at(x, y)` (the middle of
an art pixel), never a window number; the sums are tested in `test/ui/harness-crops.test.ts`. The harness turns `firstDrawn` on for every
entry, and turns `showExplanations` on (they start tucked away for a person, but the help pictures were made with them on show); an entry that wants them tucked away says so in its `prefs`. `{"rec": "name", "crop": [...], "every": 60}` starts recording frames and `{"rec": "stop"}` writes them with a
timing list into `<outDir>/<name>/`. `--renderer` points at a private `vite build --outDir` so a capture never races
someone else's build. Preferences go into `localStorage` (`frameling.prefs.v1`) and the page reloads. `SHOT_W`,
`SHOT_H` (default 1280 x 800) and `SHOT_WAIT` (ms before the steps, default 3000) apply. Its window is hidden
(`show: false`, painting anyway), so it doesn't read `SHOT_SHOW` today; the variable is in the command for consistency.

`encode.sh` turns a recorded folder into `public/help/<name>.mp4` (H.264, yuv420p, 30 fps, at most 800 px wide by
default, at the real pace from the timing list) and `public/help/<name>-poster.png` (the last frame unless one is
given). Always H.264: the people this is for can't play AV1. Needs `ffmpeg` and ImageMagick.

Then register the file on the topic (`media:` in its `registerHelp`) and run `npm run help:audit`. (For help media use
`help-media.cjs` below instead of running these two by hand: it makes both the dark and the light files.)

### Help media in dark and light: scripts/docs/help-media.cjs

Every help picture and clip exists twice, `<name>-dark.<ext>` and `<name>-light.<ext>` (a clip's poster is
`<name>-dark-poster.png` and `<name>-light-poster.png`). A topic's `media` names the base file (`select.png`,
`tour.mp4`); there are no base files in `public/help/`. The help browser (`src/ui/help/media.tsx`) adds the suffix for the
mode the app is in (`effectiveTheme()`), and switches live: when the Dark / Light / Auto setting changes, and when Auto
follows the computer going dark or light.

One command regenerates all of them, both themes:

```bash
npm run help:media                        # npm run build, then every entry in dark and light, inside xvfb
npm run help:media -- --only select,tour  # just those names (base names, no extension)
npm run help:media -- --theme light       # one theme only
npm run help:media -- --list              # every entry and whether it is a picture or a clip
npm run help:media -- --entries scripts/docs/ab --out brand/ab/<topic>   # the entries of another folder, for a before/after look (not a help topic)
```

After a change that moves the rail, the panels or the menu bar, shoot everything into a scratch folder and let the comparison pick what really changed, rather than overwriting `public/help`: `npx electron scripts/docs/help-media.cjs --renderer <private build> --out <scratch>` (inside xvfb), then `python3 scripts/docs/replace-help-changed.py <scratch> public/help [--dry] [--decisions file.json] [--report file.json]`. It blurs both pictures before comparing, so scrollbar edges, stamp jitter and a one pixel shift don't count, looks at the rail, the right hand panels, the menu bar and the middle separately for a whole window picture, and judges a clip by its poster and three frames sampled from the video. Look at the ones it calls borderline (the report marks them) before keeping them. `HELP_DEBUG_DIR=<dir>` keeps a picture of the window where an entry stopped, and an error names the step that failed. An entry with `needs: 'interactives'` is skipped while that feature is off in `src/features/flags.json` (build with the flag on and run with `HELP_INTERACTIVES=1` to shoot it). The entries made by their own scripts (`external:`, in `scripts/e2e/`) are run one theme at a time, since two at once fight over the remote door's port.

`scripts/docs/ab-brush-tips/tips.cjs` draws the same three strokes with each brush tip (plain for reference, chalk, charcoal, watercolour, a leaf stamp, a star stamp and a paw stamp made from a selection with the real command), once per theme, into brand/ab/brush-tips (`--entries scripts/docs/ab-brush-tips --out <dir>`). In the dark theme the page is slate and the lines are cream; in the light theme it is ink on white. Brush texture is judged by eye, so rerun it after changing `src/geometry/tipShapes.ts`.

`scripts/docs/ab-pen-mods/pen-mods.cjs` draws the same wave, line and ring with each pen modifier on (plain for reference, steady hand, shaky hand, thin brush, fat brush, long rope), once per theme, with the chip counting down (`--entries scripts/docs/ab-pen-mods --out <raw dir>`); `scripts/docs/ab-pen-mods/caption.sh <raw dir> brand/ab/stream-pen-mods` burns a caption into each clip and makes one six-up clip per theme. Rerun both after changing a modifier's strength in `src/penmods/catalogue.ts`.

`scripts/docs/ab-selection-edge/edge.cjs` makes the before and after of the selection edge: the same sun and round selection copied on to a dark field with a hard edge and with a feathered one, and the selection as it was and grown (`--entries scripts/docs/ab-selection-edge --out <dir>`, then copy into brand/ab/selection-gradients/selection-edge). It drives the real commands through the `__framelingSelect` hook in `src/select/debug.ts` (`scene`, `disc`, `edge`, `paste`, `move`, `drop`). The maths is `test/select/soften.test.ts` (grow, shrink, feather and what a soft edge does to delete, copy and fill) and `test/select/soft-paint.test.ts` (the brush through a feathered selection).

`scripts/docs/ab-angular-gradient/angular.cjs` makes the before and after of angular gradients: the same metal coin and pie with the radial and linear gradients Frameling had, and with angular ones (`--entries scripts/docs/ab-angular-gradient --out <dir>`, then copy into brand/ab/selection-gradients/angular-gradient). `test/export/angular.test.ts` is the maths (where a point falls round the sweep, the wedges, the pixel gradient) and what every writer does with one: SVG a pattern of 90 wedges, PDF 90 wedges cut to the shape as plain filled shapes (so Illustrator reads them), Lottie the shape's plain colour, and what the Export window says for each.

`scripts/docs/ab-diamond-gradient/diamond.cjs` makes the A/B for diamond gradients: the same square panel with linear, radial, angular and diamond side by side, then a real use (a sheen on a flat panel) with a linear sheen against a diamond one (`--entries scripts/docs/ab-diamond-gradient --out <dir>`, then copy into brand/ab/diamond-gradient). `test/export/diamond.test.ts` is the maths (where a point falls, the four quarters agreeing with it everywhere, the canvas painting four clipped quarters and a line through a spare canvas) and what every writer does with one: SVG a pattern of four gradient pieces, PDF four clipped shadings (so Illustrator reads four gradient fills), Lottie the shape's plain colour, and what the Export window says for each.

`scripts/docs/ab-pixel-gradient/pixel-gradient.cjs` makes the single looks for the pixel gradient (each dither style, two colours against palette steps against a smooth mix, linear against radial); `scripts/ab/pixel-gradient-montage.sh <dir of looks>` puts them side by side with labels in brand/ab/pixel-gradient/.

`scripts/docs/ab-psd-text/psd-text.cjs` is another: the same Photoshop file (`scripts/docs/help/assets/import-text.psd`, made by `scripts/fixtures/make-text-fixture.ts` with ImageMagick) brought in, with the title selected and the left-out list open. Run it once with `--renderer` pointing at a build of the base commit and once without, for the before and after.

`scripts/docs/ab-brush-picker-built/built.cjs` shoots the finished brush picker against a made-up pack of 148 brushes (`scripts/docs/help/_library.cjs`, added through `__brushes.addFromText`, which only exists with `?debug`) in each state: at rest, one group open, Recent, Favourites, every group folded, searching, two columns resized. The brush-picker help clip uses the same pack.

`scripts/ab/canvas-marks-exports.cjs` is the look for marks drawn over a picture: the canvas with the marks showing beside the PNG the real exporter writes and the SVG (drawn by rsvg-convert), in both themes, into brand/ab/canvas-notes (`SHOT_SHOW=1 xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/ab/canvas-marks-exports.cjs <outDir>`). It fails if the document stops holding the marks or if one reaches the SVG. The code-side proof is `test/notes/marks-never-exported.test.ts`, which runs every registered format's plan and checks the renderer is never handed a mark.

`scripts/docs/ab-paw-brush/paw.cjs` shoots the Paw prints brush: its row in the picker (scrolled into view in the Stamps and texture group) and strokes drawn with it picked from the picker, in both themes (`brand/ab/paw-brush`). `scripts/steps/rail-vector.json`, `rail-pixel.json` and `rail-pixel-workspace.json` open a vector layer, a pixel layer and the Pixel workspace for shooting the tool rail with `screen-shoot.cjs` (`brand/ab/select-first`).

`scripts/docs/ab-brush-tips-list/shots.cjs` shoots the brush picker and the brush preview for the real-tip thumbnails, the built-in list (67 brushes in 14 groups, `src/brushes/starters.ts`) and the preview ink. Every entry runs in both modes, and the `-odd` twins use Puppy Socks and Ice Camo so the ink is seen to follow the panel's colour, not the mode. To get a before, build a detached worktree of the base commit, copy the folder in and shoot it with `--only` for the entries the base has (`preview-8,preview-3,open-default` and their `-odd` twins).

`scripts/docs/ab-tip-picker/shots.cjs` shoots the Tip picker in the brush options: the options panel with a stamp, a plain and a chalk tip (`stamp`, `plain`, `chalk`, run on the chips build and the picker build at the same crop, with a `log` step printing the Tip block's height in px), the picker open in both row styles (`open`, `open-dense`) and a stamp chosen from it (`chosen`). Build each side with `npx vite build --outDir <dir>` (the before from a detached worktree of the base commit) and run `SHOT_SHOW=1 xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/docs/help-media.cjs --entries scripts/docs/ab-tip-picker --renderer <dir> --out <raw>`. `test/brushes/tipList.test.ts` and `pickerTips.test.tsx` cover the list and the picker.

`scripts/docs/ab-soft-paint/soft-paint.cjs` shoots the soft paint tools (Soft brush, Airbrush, Highlighter, Soft eraser, Smudge) on a 400 x 400 pixel sprite: a firm stroke, a light stroke, a pen pressure ramp and two crossing strokes, in both themes, with a smooth edge and with the dithered one (`-smooth`, `-crisp`) and a clip of each being drawn (`-clip`). Strokes are real pointer events dispatched on the canvas (`_draw.cjs`; the ramp is a pen with pressure), and the Pixel perfect answer is set through `__framelingSoft.edge`. `--entries scripts/docs/ab-soft-paint --out brand/ab/soft-paint`; the help picture is `scripts/docs/help/soft-paint.cjs`. Unit tests: `test/soft/maths.test.ts` (falloff, dithering, blends, the edge rule), `test/soft/stroke.test.ts` (strokes through a real pixel session: soft, crisp, locked palette, mirror, highlighter, smudge) and `test/soft/settings.test.tsx`.

`scripts/docs/ab-charcoal/` shoots chalk and charcoal on a 400 x 400 pixel sprite on paper: `marks.cjs` draws every medium's firm stroke, light stroke, pen pressure ramp and three passes over each other (`<medium>-<paper>-dark|light`), `ball.cjs` shades a ball with hatching the way you would with a stick of charcoal. Strokes are real pointer events with a pretend pen (`_draw.cjs`, which borrows the helper from the soft paint entry), the ink and the paper colour follow the theme, and the medium and paper are set through `__framelingDry` (`medium`, `paper`, `set`, `reset`). `PAPER=<kind>`, `ONLY=<media>` and `SIZE=<px>` narrow it. `--entries scripts/docs/ab-charcoal --out brand/ab/charcoal`; the help picture is `scripts/docs/help/chalk-charcoal.cjs`. Unit tests are in `test/dry/`. `scripts/ab/charcoal-compare.py` lays the Frameling marks beside scans of real charcoal, chalk, pastel, crayon and pencil.

`scripts/docs/ab-pixel-brush/` shoots the pixel brush on a small pixel sprite on paper (`_draw.cjs` holds the scene): `spacing.cjs` (the same brush at 10, 25, 50, 100 and 200 percent), `scatter.cjs`, `picture.cjs` (stars, hearts and a chain that turns with the line), `antialias.cjs` (sharp pixels above, smooth below, on a 48 pixel sprite) and `library.cjs` (the pixel side of the brush picker open). `SHOT_SHOW=1 xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/docs/help-media.cjs --entries scripts/docs/ab-pixel-brush --out brand/ab/pixel-brush`. The help picture is `scripts/docs/help/pixel-brush.cjs`. Speed: `DAB_BENCH=1 DAB_BENCH_OUT=<file> npx vitest run test/perf/dabBench.test.ts` times one long stroke through a real pixel session with the soft paint engine and the dab engine side by side (it never asserts on time); results are in `scripts/perf/results/dab-*.json`. The second slice adds rows for each new piece (`dyn-pressure`, `dyn-colour`, `grain`, `grain-moving`, `dual`, `wet`, at 8, 40 and 120 px) and two switches for a busy machine: `DAB_BENCH_REPS=9` and `DAB_BENCH_STAT=min` (the fastest run, steadier than the median when other work is running); `pbe-*.json` are that round's numbers. `scripts/docs/ab-pixel-brush/_rows.cjs` holds the second slice's rows (pressure pencil, tapered ink, fast is thin, chalk, pencil on paper, sponge, spatter, bristles, rainbow, wet smear) shared by `kinds.cjs`, `dynamics.cjs`, `texture.cjs`, `colour.cjs`, `feel.cjs` (the clip) and the two help pictures `scripts/docs/help/pixel-brush-dynamics.cjs` and `pixel-brush-texture.cjs`. Unit tests: `test/dab/dynamics.test.ts`, `texture.test.ts`, `colour.test.ts` and `texture-stroke.test.ts` (strokes with the new pieces, including the locked palette with everything on).

`scripts/docs/ab-pixel-picture/` is the third slice's look: `tip.cjs` (strokes stamped with a flower seeded into the editor, a smiley from a PNG file and a red heart from a PNG with a see-through background, each through the editor's "Use this tip" button; plus `editor` and `editor-file`, the editor itself), `grain.cjs` (rough paper, a woven cloth picture, the same cloth turned round, and at twice the size), `dual.cjs` (round dots, then dots from a picture of leaves, turned round, as holes, and bigger) and `options.cjs` (the new buttons where they sit). The pictures are drawn in the page as real PNG files and go in through the same reader a file does (`_pics.cjs`; the debug hooks `__framelingDab.editor`, `editorFromBytes`, `grainFromBytes` and `dualFromBytes` take their bytes, since a harness cannot drive the file picker). `SHOT_SHOW=1 xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/docs/help-media.cjs --entries scripts/docs/ab-pixel-picture --out brand/ab/pixel-picture`. The help picture is `scripts/docs/help/pixel-brush-picture.cjs`. Unit tests: `test/brushes/tipGrid.test.ts` (the grid, the tip it makes, a picture shrunk into a grid), `test/brushes/imageIn.test.ts` (the header size reading and the refusals, a bomb header never reaching the decoder) and `test/dab/texturePicture.test.ts` (the tiles, saving and reading back, strokes).

`scripts/docs/ab-own-brushes/own.cjs` draws the same four strokes (a wave, a zigzag, a loop and a dab; a box with corners for the edged brushes) with each brush you build yourself, once per theme, into brand/ab/own-brushes (`--entries scripts/docs/ab-own-brushes --out <dir>`). The `-yours` entries draw shapes, select them and make the brush with the real commands (`brush.makeAlong`, `brush.edged.*`), so what is shot is what a person gets. The help clip is `scripts/docs/help/brush-own.cjs`. Rerun both after changing `src/geometry/tipRibbon.ts`. Unit tests: `test/geometry/tipRibbon.test.ts` (nib, along, edged, corners, bristles, reading and comparing), `test/brushes/own.test.ts` (making from a selection, the five edged parts, flatten, plain vector export), and the new kinds in `test/export/brush-tips.test.ts`.

`scripts/docs/ab/shape-tools.cjs` is such a folder for combining shapes (before and after, all four operations) and Hold to
tidy (snapping, slow drawing that is left alone, undo giving the line back). `scripts/ab/shape-tools-files.cjs` is its
own Electron script: the dashes, arrow heads and tapered lines on screen beside what the PNG, SVG, PDF and Lottie exports
make of them, drawn by rsvg-convert, pdftoppm and lottie-web (`SHOT_SHOW=1 xvfb-run -a -s "-screen 0 1600x1000x24" npx
electron scripts/ab/shape-tools-files.cjs <outDir>`; the exports come from `__framelingExport.fileBase64`).

It runs the steps in `scripts/docs/help/*.cjs` (one file per area; files starting with `_` aren't entries). Each entry is
`{ name, steps, prefs?, size?, width?, poster?, wait? }`: `name` is the topic's media base name, `steps` are the
`record.cjs` steps (`{"shot": "@"}` saves the picture, `{"rec": "@", "crop": [...], "every": 60}` ... `{"rec": "stop"}`
records the clip; `@` means the entry's name). The same steps run once per theme in a fresh page, with that mode's default
theme (Midnight sketchbook for dark, Paper and honey for light), the welcome sheet off, and everything else as a new
person has it, so the pair differs only in colour. Pictures and posters are scaled to 800 px wide at most (`width` changes it) and saved as 256 colour PNGs (a third the size, no visible loss on UI),
clips go through `encode.sh` (H.264, yuv420p, under 1 MB each). Run the script under xvfb like everything else: the npm
script already does. `--renderer <dir>` uses a private `vite build --outDir`; `--out <dir>` writes elsewhere.
Every entry starts with the first-time question "Workspace follows the drawing" answered Never (so it never covers pixel art);
an entry can give other answers, or change that one, with `choices: { 'workspace.follow': 'always' }`. Steps can click by selector
instead of by position with `{"clickOn": ".ui-menubar [role=menuitem]", "text": "Animation", "after": 900}` (`"hover": true` only moves
there, `"dx"`, `"dy"` shift the point), which keeps a clip working when a menu or button moves. The same goes for a panel's
own buttons: play is `[data-testid="timeline.play"]`, a Choice button is `button.cv-choice-btn` with its text, and a slider is
`{"dragOn": "input.cv-slider", "text": "<its label>", "at": 0.4, "to": "input.cv-slider", "toText": "<its label>", "toAt": 0.1}`
(`at` and `toAt`, 0 to 1, are how far along the slider the drag starts and ends). Points on the stage are `at(x, y)` after a `view(zoom, cx, cy)`
(help/_shapes.cjs), never window numbers; `view()` keeps the page on that point for a few seconds while the timeline grows into place. Each capture looks for a question
left open or a loading state in the frame and prints `[LOOK: ...]` after the entry's `ok` line: look at those files.

`test/ui/help-media.test.ts` fails when a topic's media has no entry (so it can't be shot again), when an entry is for no
topic, or when a file is missing, unused or too big. To add help media for a new topic: write the entry, run
`npm run help:media -- --only <name>`, look at both files, then set `media: '<name>.png'` on the topic.

## Picture import and slices against the real tools

All opt-in; run what you touch, under xvfb.

```bash
ASEPRITE_BIN=/path/to/aseprite npx vitest run test/pixel/import-aseprite-bin
GODOT_BIN=/path/to/godot xvfb-run -a -s "-screen 0 1600x1000x24" npx vitest run test/export/slices-godot-e2e
UNITY_BIN=/path/to/Unity/Editor/Unity xvfb-run -a -s "-screen 0 1600x1000x24" npx vitest run test/export/slices-unity-e2e   # about 90 seconds
WEB_ENGINES=1 xvfb-run -a -s "-screen 0 1600x1000x24" npx vitest run test/export/slices-web-e2e
```

- `import-aseprite-bin`: Aseprite (batch mode) makes a sprite with delays, tags and slices (`test/pixel/lua/sheet.lua`),
  exports a trimmed sheet with JSON and every frame as a picture. Frameling's sheet import must give the same frames,
  delays and tags, and its slices must equal both Aseprite's JSON and the slices read from the .aseprite file.
- `slices-godot-e2e`: the `-slices.tscn` loads in Godot 4: a NinePatchRect with its margins and region, a Sprite2D on an
  AtlasTexture with the pivot as its origin, and the pixels of each region.
  A second test plays a slice that moves: the AnimationPlayer (one animation per document clip, named after it) is sought to
  several times, also in a clip that plays backward, and the region, offset, borders and the colour in each region are read
  back. A slice whose first key has no 9-patch middle and a later one does must be a NinePatchRect with borders of 0 until
  that key.
- `slices-unity-e2e`: a throwaway Unity project, with and without the 2D Sprite package, imports the sheet through the
  importer script; each sprite's rect, pivot and border are read back (`scripts/e2e/unity/FramelingSliceCheck.cs`).
  A moving slice is checked too: a sprite per key with its own pivot and the colour in its middle, and a clip per document
  clip (`slice_<slice>_<clip>`, in that clip's order, backward included) that the importer makes for it.
- `slices-web-e2e`: Phaser 3 and 4, PixiJS 8 load the atlas (frame regions, pivot, anchor) and Chromium draws the CSS
  9-patch stretched (`scripts/e2e/web-slices.cjs`).
  The moving slice is loaded there as well: a frame with its own pivot or anchor per key, and an animation per document clip
  that plays them in that clip's order.
- `test/export/slices-moving.test.ts` (no engine needed) checks the same exports as text and reads the sheet picture to
  prove each key's region holds the colour that frame drew there.

## Aseprite import against the real Aseprite

```bash
ASEPRITE_BIN=/path/to/aseprite npx vitest run test/aseprite/aseprite-bin
```

Opt-in, like `GODOT_BIN`. `test/aseprite/lua/gen.lua` runs in `aseprite -b` (batch mode, no window; settings go to a
throwaway folder through `XDG_CONFIG_HOME`, so your own Aseprite settings are never touched) and makes real files:
RGBA, grayscale and indexed colour, groups, every blend mode, linked cels, tags in every direction, a tilemap with
flips, slices, user data and a reference layer. For every layer of every frame it also saves Aseprite's own picture
of that layer alone. The test opens each file with the importer and compares pixel by pixel, plus the settings,
timing, tags and notes. Reference layers are checked by value, since Aseprite leaves them out of its own render.
`test/aseprite/import.test.ts` runs without Aseprite, on files made by the test writer. The help picture sample
`scripts/docs/help/assets/slime-bounce.aseprite` is made by `make-slime.lua` next to it.

`xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/aseprite.cjs [file.aseprite ...]` opens real files in the real app through
`openPath` (the double-click and recent-files path), adds one to the open drawing, undoes it, and fails on any page error. With no
files it uses the sample. It only reads the files you give it.

Blend modes: `ASEPRITE_BIN=... xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/blend-aseprite.cjs [outDir]` (after
`npm run build`) has Aseprite composite every blend mode at four opacities over solid and see-through backdrops
(`blend-aseprite.lua`), opens the same files in the real app, renders them with the real renderer and compares per pixel,
against Aseprite and against the W3C maths in floats (`blend-reference.cjs`). It writes `blend-report.md` and `.json`.
Result: Frameling matches the W3C maths within rounding in every mode; Aseprite matches it over solid backdrops but mixes
see-through backdrops its own way (up to 64 of 255 off). `test/aseprite/blend-bin.test.ts` checks the pixel modes against it.

## The app's words

```bash
npm run words:list                          # every word in src/words, with its id and where it shows
npm run words:list -- choice.               # only the ids that start with this
npm run words:list -- --json > words.json   # the { "word id": "words" } file, to edit and send back
npm run words:apply <changes.json> [--check]   # merge edits into whichever file holds each id, write nothing with --check
```

`words:apply` takes the same `{ "id": "new words" }` file as Quill's `dialogue:apply` and refuses the whole file, writing
nothing, if a `{placeholder}` was lost or gained, an id doesn't exist, or a word is empty. It uses Quill's checks
(`scripts/dialogue/lines-tools.mjs`), because the entries have the same shape.

## Quill's dialogue

```bash
xdg-open /mnt/109313D2109313D2/projects/frameling/brand/dialogue/index.html   # open the review page itself
npm run dialogue:page                                   # rebuild brand/dialogue/index.html from lines.json
xvfb-run -a -s "-screen 0 1600x1000x24" npm run dialogue:shots    # build, retake every shot, rebuild the page (~2 min)
npm run build
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/dialogue/shots.cjs [group ...]   # some groups, current build
npm run dialogue:apply <changes.json> [--check]         # merge edits from the review page into lines.json
npm run dialogue:apply -- --board [--check]             # the same, from the edits saved on the board (pb must be signed in)
npm run dialogue:publish                                # build the page with its pictures inside, put it on the board as quill-dialogue
```

The page (`page.mjs` + `page-client.js`, with `lines-tools.mjs` copied in whole) reads the live list from GitHub, saves
edits to the `quill-lines-draft` board doc and raises the merge task through the board's own API as whoever has the page
open. `test/ui/quill-dialogue-live.test.ts` runs it in jsdom against a pretend board and a pretend GitHub.

`shots.cjs` saves one cropped shot per line id into `brand/dialogue/shots/` and notes into `manifest.json` there.
It honours `SHOT_SHOW=1`. `apply.mjs` refuses the whole file if a line lost or gained a `{placeholder}` or names a line
that doesn't exist. The workflow is in the README.

## The mascot build

```bash
npm run build:mascot
```

Reads each mascot's source (Quill's is `brand/mascot/mascot.frameling`) and `mascot-icon.frameling` with the app's own reader and writes
`public/mascot/mascot.png` + `mascot.json`, `build/icon.png`, `build/icon.svg`, `build/icons/` and
`public/mascot/logo.png`, touching only files whose bytes changed. `npm run build` runs it first.
`test/io/mascot-source.test.ts` checks the source files still load (an artboard per animation, one clip each, the committed sheet up to date with them), the split into artboards, `copyAnimation`, `compareSheets` and the build over artboards. `test/ui/mascots.test.ts` checks every mascot in `src/ui/mascot/mascots.json` keeps the clip contract in `docs/mascots.md` (and that the code only asks for clips on the list), and `test/ui/mascots-switch.test.tsx` the picker (hidden while there is one) and switching the sheet while running.

## Quill's file in the real app: scripts/e2e/quill-artboards.cjs

An artist's journey through `brand/mascot/mascot.frameling`, which has an artboard per animation. Works on a scratch copy in the
output folder, so the repo's file is never touched. It opens the file and checks it opens on 13 artboards with only the first
animation's timeline, saves through the app and rebuilds the sheet (`node brand/mascot/mascot.mjs check <file>`, which compares frame
by frame with `public/mascot/`), picks another animation's artboard by clicking its row and checks the timeline is that animation's
alone, picks the Eyes layer, draws a pixel with the pencil, saves and checks the sheet changed only in the animations that show
that drawing, undoes and saves and checks the sheet is the one that ships again. It also draws on Body in idle, a part shown by
several animations, and reports how many animations that changed (a known gap, told and not failed).

```bash
npm run build
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/quill-artboards.cjs <outDir> [--theme dark|light]
```

`--before --file <old one-timeline file>` and `--after` (with `--clip oops`) shoot the A/B pictures of the timeline instead: the
Animate workspace, the timeline dragged tall, one animation on a long timeline against its own artboard.

## Shared drawings, artboard names and fitting a long clip on Quill's file: scripts/e2e/shared-drawings.cjs

Three timeline changes on `brand/mascot/mascot.frameling` in the real app, on a scratch copy. Idle is 419 frames: it checks Fit the
whole animation gives frames narrower than the old 5 px floor and all 419 fit the window; that idle's Body block is marked as shown in
several places and says where; that Make this drawing its own gives the block a new drawing, the other animations keep the old one, and
no frame's pixels or hold change (the sheet's tiles can move, because it packs frames that share a drawing onto one tile); that undo
shares it again; that renaming an artboard renames its whole-board clip, and a duplicate's clip takes the copy's name. It writes the A/B
pictures (`marker-*`, `names-*`, `fit-*`, `-before` and `-after`) into the output folder. The pictures in `brand/ab/shared-drawings/` are
these, cropped and captioned with ImageMagick.

```bash
npm run build
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/shared-drawings.cjs <outDir> [--theme dark|light]
```

`__frameling.timelineZoom(px)` sets the timeline's frame width, for a zoom the slider is too coarse to land on.

## The off-screen window and ?debug hooks

A truly hidden Electron window only gets about one animation frame a second, so the canvas and React lag and shots
go stale. `shoot.cjs`, `dialogue/shots.cjs` and `perf/launch.cjs` open a real, unfocusable window parked at x = -4000
instead (`SHOT_SHOW=1` or `PERF_SHOW=1` puts it on screen), with `backgroundThrottling: false`. `record.cjs` uses a
hidden window with `paintWhenInitiallyHidden`. Under xvfb none of this matters to anyone's desktop, which is the point
of the display rule.

Harnesses load the renderer with `?debug`. `src/renderer/main.tsx` then loads `src/renderer/debug.ts` and each area's
own `debug.ts`, which put test hooks on `window`. None of it is in the normal start-up download.

| Global | From | What |
|---|---|---|
| `__frameling` | `src/renderer/debug.ts` | `store`, `run(commandId)`, `template(id)`, `prefs`, `commands()`, `panels()`, `tools()`, `showPanel`, `quests`, `quill`, `toast`, `recovery`, `overlays`, `rightStyle`, `themes()`, `anim` (grids, light table, tween offer), `tiles`, and more. |
| `__framelingExport` | `src/export/debug.ts` | Drives exports for `e2e/export.cjs` and `e2e/artboards.cjs`. |
| `__framelingIo` | `src/io/debug.ts` | Open a path, file helpers. |
| `__framelingReference`, `__framelingEffects`, `__framelingTemplates`, `__framelingPlugins`, `__framelingArtboards`, `__framelingAudio` | each area's `debug.ts` or `index.ts` | Area hooks for its harness and help shots. |
| `__framelingCameraLook`, `__framelingRulerLook`, `__framelingGradientLook`, `__framelingHandleLook` | `src/camera/canvas.ts`, `src/canvas/Rulers.tsx`, `src/canvas/panels/GradientEditor.tsx`, `src/tools/point-handles.ts` | Swap a look for A/B shots. |
| `__framelingPerf` | `src/canvas/perf.ts` | Timings, only with `?perf`. |

`?debug` also keeps onboarding from opening on its own (`src/ui/onboarding/index.ts`).

## Installing on this Linux machine

```bash
npm run install-local                 # npm run dist:linux, then copy the AppImage (and the beta one, see below)
npm run install-local -- --no-build   # copy the last builds
```

Copies the newest `release/*.AppImage` to `/mnt/109313D2109313D2/applications/frameling/frameling.AppImage`
(`FRAMELING_INSTALL_DIR` overrides), closing a running copy first if the file is busy. Linux only. The ordinary build
runs with `FRAMELING_INGEST_KEY`, `FRAMELING_INGEST_URL`, `FRAMELING_BETA` and `FRAMELING_PROFILE` removed from its
environment, and `beta-check --expect-no-key` looks inside its packed `app.asar` before it is copied.

With `FRAMELING_INGEST_KEY` in the environment it also builds the beta copy first, into `release-beta/` (with
`FRAMELING_BETA=1`, so a build with no key stops, and `FRAMELING_PROFILE=beta`), runs
`node scripts/beta-check.mjs --expect-key release-beta/linux-unpacked/resources/app.asar`, and only then installs it as
`frameling.beta.AppImage` with its own launcher (`frameling-beta.desktop`) and icon. Without the key it prints one line
and installs just the ordinary copy; a beta already in the folder is left as it was. The profile makes the beta copy
keep its data in a `Frameling Beta` folder next to `Frameling` (`src/main/profile.ts`), so its settings, recent files and
single-instance lock are its own, and it does not register `frameling://`. The two can run at once.
`test/beta/install-plan.test.ts` covers the choices; to try the whole thing without touching the real folder, use a
placeholder key and a throwaway place:

```bash
FRAMELING_INGEST_KEY=pbk_TEST_ONLY_NOT_A_KEY FRAMELING_INSTALL_DIR=/tmp/fl XDG_DATA_HOME=/tmp/fl/data npm run install-local
```

## The Linux launcher and a stock Ubuntu 24.04

The AppImage starts through `build/linux/launcher.sh` (put in front of the program by `build/after-pack.cjs`; the program
is `frameling.bin`). It keeps the browser sandbox on, asks before dropping it, and has `FRAMELING_OZONE` for forcing
Wayland or X11. `test/platform/linux-launcher.test.ts` runs it against a stand-in program.

The sandbox behaviour only shows on a kernel with `kernel.apparmor_restrict_unprivileged_userns = 1` (stock Ubuntu 24.04;
Zorin OS turns it off). A container shares the host's kernel, so it cannot show it. A throwaway virtual machine can:
`qemu-system-x86_64 -enable-kvm` with the Ubuntu 24.04 cloud image and a cloud-init seed, `xvfb` and Electron's libraries
installed, the AppImage copied in. Things worth running there: the AppImage with no `libfuse2`; the same with an AppArmor
profile loaded (`sudo apparmor_parser -r`, see `--show-linux-fix`); with the sysctl at 0; under `weston --backend=headless`
for Wayland. `window.frameling.session` (also in the pen report) says which window system Chromium used.
`brand/pen-check-demo/LINUX-BETA.md` lists what was found. A pretend tablet sends real pen events to Chromium on X11 and
on Wayland: see the next section.

## A pretend tablet: scripts/linux-pen/

A `uinput` pen tablet (`tablet.py`: a tip, an eraser tool, two barrel buttons, pressure and tilt, and the steady stream of
reports a real one sends) read by libinput, in an Ubuntu 24.04 VM: Xorg with the dummy video driver and the libinput driver
for X11, weston (drm backend, kiosk shell) for Wayland. Chromium sees real pen events from the system, not DevTools ones.
It has to be a VM: on the host the new device's event node is `root:input` and the desktop user cannot open it (writing to
`/dev/uinput` is allowed, reading the node is not), and the desktop's own X server would pick the pen up and move the cursor.
`scripts/linux-pen/vm-up.sh <folder>` makes the VM (cloud image, KVM, ssh on port 2231, the folder shared into the VM as
`/mnt/share`) and its header lists what to run in it:

- `vmrun.sh` and `vmwl.sh` load a bare page that logs every pointer event, with a scenario file of tablet commands
  (`scen1.txt` is a tip stroke, both barrel buttons and an eraser stroke); `show.py` prints the log.
- `vmapp.sh x11|wayland` runs Quill's whole pen check in the built app (`dist/`) through `appcheck.cjs`, and
  `report-summary.py` prints the saved report's steps.

What it showed is in `brand/pen-check-demo/LINUX-BETA.md`, "The pen on X11 and Wayland". `scripts/e2e/pen.cjs` pins the
same behaviour with synthetic events on every run (the Linux-only checks at the end); `ONLY=eraserByDevice,penCheckOnLinux`
runs just those.

## The pen check on video: scripts/docs/pen-check-demo.cjs

Records a dummy run of Quill's whole pen check with a pen made up from DevTools protocol events and a drawn pen cursor, into
`brand/pen-check-demo/` (see its `NOTE.md`):

```bash
npm run build
SHOT_SHOW=1 xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/docs/pen-check-demo.cjs <outDir> --theme dark
```

## CI

`.github/workflows/build.yml`, on every pull request into `main` and on demand:

- `build` (Linux, Windows, macOS): `npm ci`, `npm test`, `npm run build`, then `electron-builder` (AppImage; NSIS and
  portable; dmg for arm64 and x64), with Windows signed when `WIN_CSC_LINK` and `WIN_CSC_KEY_PASSWORD` are set.
  Uploads `frameling-<OS>` artifacts, kept 14 days.

CI runs vitest only. The Electron harnesses are run by hand, under xvfb, before merging work they cover.

## Variations edit cost (opt-in)

`VARIATIONS_PERF=1 npx vitest run test/artboards/variationsPerf.test.ts` prints how long an edit takes on a 9,600-key document with one and four variations. It asserts nothing about time, so it's off in `npm test`.

## Export formats and shape kinds in tests

`vitest.config.ts` runs `test/setup-kinds.ts` before every test file: it registers the text and particles shape kinds, loads their export code
(`loadShapeExports`) and registers the Godot engine, as the app has them at start. A test of the Interactives export card imports
`test/export/withInteractives.ts`. `test/export/registry.test.ts` covers the export registry (order, plan rules, feature-owned formats, sound with Audio off),
`test/core/shape-kinds.test.ts` the shape kinds, `test/features/stage3-features.test.ts` Camera, Particles, Text and Godot exports being switched off and on.

## Beta reports: the network, told apart

`scripts/e2e/beta-net.cjs` runs the desktop side of beta reports (`src/main/beta.ts`) against real failures of Electron's own
network stack, using throwaway local servers (it sends no report anywhere), and checks each one is named for what it is:
a good key, a refused key, a wi-fi sign-in page, a filter's HTML, a 502, a proxy asking for sign-in, too many reports, a
certificate nobody trusts, a connection nothing accepts, a server that never answers, an address that isn't the build's board,
an ordinary build with no board, a name that doesn't exist, a request cancelled by a policy, and a proxy that is down. It also
asks the real board's health address when the computer is online (`BETA_NET_OFFLINE=1` skips that).

    xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/e2e/beta-net.cjs

`npm run beta:check` (after `npm run build`, or pointed at an unpacked `app.asar`) says whether a build carries an ingest key
and which board it sends to, without printing the key; `--expect-key` makes it exit 1 when there is none, so run it before
handing a build to a tester. `FRAMELING_BETA=1` on the build itself stops with an error if `FRAMELING_INGEST_KEY` is missing.

`scripts/docs/ab-offset-width/shots.cjs` is the board look for Offset path and the Width tool: a ghost as drawn, offset out and offset in through the real card, and a line even then made fat with three Width tool drags, once per theme (`SHOT_SHOW=1 xvfb-run -a -s "-screen 0 1600x1000x24" node_modules/.bin/electron scripts/docs/help-media.cjs --entries scripts/docs/ab-offset-width --out <dir>`). The builders it shares with the two help entries (`offset-path`, `tool-width`) are in `scripts/docs/help/_offsetwidth.cjs`. `test/geometry/offset.test.ts` and `width-edit.test.ts` are the pure maths, `test/tools/offset-width.test.ts` the commands and the tool.

`scripts/docs/ab-repeat-objects/shots.cjs` is the board look for Repeat: a ring of petals with its centre dragged onto a guide crossing, a grid of tiles, a wing mirrored across a guide, and a clip of changing the ring's count through the real Repeat section and then dragging its centre, once per theme (`SHOT_SHOW=1 xvfb-run -a -s "-screen 0 1600x1000x24" node_modules/.bin/electron scripts/docs/help-media.cjs --entries scripts/docs/ab-repeat-objects --out brand/ab/repeat-objects`). The help picture is `scripts/docs/help/repeat.cjs`; the shapes both use are in `scripts/docs/help/_repeat.cjs`. The window is 1600 x 1000, where the page sits at 0.7484 zoom with its corner at (191, 99.56), which the drags use.
`test/geometry/regions.test.ts` is the Shape builder's maths as pure functions: the regions a set of shapes makes (two squares give three, three circles seven, a bar across a rectangle splits it), the point test with holes, the shapes to work on round a point, and building from a drag (join, take away, whose colours, stacking, ids, groups). It also times 30 overlapping circles (about 80 ms to work out, well under a millisecond per pointer lookup). `test/tools/shape-builder.test.ts` drives the tool itself: a drag is one undo step, Alt and Shift take away, the options flip the plain drag, Escape builds nothing. `scripts/docs/help/shape-builder.cjs` is the help clip (`npm run help:media -- --only tool-shape-builder`); `scripts/docs/ab-shape-builder/shots.cjs` is the board look (before, part way, after, and the Alt half, plus a clip, once per theme), and both use `scripts/docs/help/_shapebuilder.cjs`, which works out where the stage is itself because `view()` in `_shapes.cjs` assumes a rail 30 px narrower than the app has now.

### Quill's save question: scripts/ab/quill-save-dialog.cjs

Real built app, real window close and real Quit. `dialog` mode checks the close is held, the dialog's focus, name and role, Escape
as Cancel, Quit held and cancelled, then Quit with Don't save carrying on (`CLIP=1` also records an H.264 clip). `fallback` mode freezes
the page, so after the 2.5 s wait the system box asks, and crops it. Used for brand/ab/quill-save-dialog/.

```bash
npm run build
xvfb-run -a -s "-screen 0 1280x800x24" npx electron scripts/ab/quill-save-dialog.cjs dialog dark brand/ab/quill-save-dialog
xvfb-run -a -s "-screen 0 1280x800x24" npx electron scripts/ab/quill-save-dialog.cjs fallback dark brand/ab/quill-save-dialog
```

### Clips with a native question: scripts/ab/close-drawing.cjs

For anything whose point includes a native dialog (the "Save changes?" question), which a page capture can't see. It runs the
real built app (`npm run build` first), draws, picks **File > Close drawing**, and records the whole virtual screen with ffmpeg
(x11grab, H.264) while xdotool presses the dialog's button. Used for brand/ab/close-drawing/.

```bash
xvfb-run -a -s "-screen 0 1280x800x24" npx electron scripts/ab/close-drawing.cjs dark out.mp4
```

## Import looks: scripts/docs/ab-import and ab-import-before

Before and after stills for the three importers (brand/ab/import-batch/). `ab-import/after.cjs` runs on this branch; `ab-import-before/before.cjs` runs
on a build of the commit this branch started from (a throwaway `git worktree add --detach` and `npm run build`), handing each file to the nearest thing the old app
had, the picture reader. Both go through help-media.cjs, in xvfb:

```bash
SHOT_SHOW=1 xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/docs/help-media.cjs --entries scripts/docs/ab-import/ --out <dir>
# in the throwaway worktree of the base commit:
SHOT_SHOW=1 xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/docs/help-media.cjs --entries <abs path>/scripts/docs/ab-import-before/ --out <dir>
```

The page hooks they use are `__framelingImport.sequence / zip / svg / layered` (under `?debug`, src/import/index.ts).


## Reference and video looks: scripts/docs/ab-reference

A photo placed behind a drawing and traced, a clip of moving, sizing, turning and fading it with real mouse drags (they go through the
overlay's handles, so the clip also proves a drag on them doesn't draw underneath), the video window, and a clip of a video's frames landing on a
reference layer and playing (brand/ab/reference/). The photo is drawn in the page and `scripts/docs/help/assets/reference-walk.mp4` (a ball
bouncing, made with ffmpeg) is the video; it is decoded by WebCodecs inside Electron, so the clip also proves the decoder path. Through help-media.cjs, in xvfb:

```bash
SHOT_SHOW=1 xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/docs/help-media.cjs --entries scripts/docs/ab-reference --out brand/ab/reference
```

The page hooks are `__framelingReference.add / place` (under `?debug`, src/reference/index.ts) and `__framelingImport.video` (src/import/index.ts).

## Restart and Open recent pictures: scripts/ab/restart-recent.cjs

Runs the REAL main process with a real profile and real `.frameling` files (not the stand-ins), because both features are
about what the main process does. `RR_ROOT=<another checkout>` runs the same against that checkout's `dist/`, for the before.

```bash
npm run build
RR_MODE=recent RR_OUT=brand/ab/recent-pictures xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/ab/restart-recent.cjs
THEME=dark xvfb-run -a -s "-screen 0 1600x1000x24" scripts/ab/restart-recent-record.sh /tmp/restart-dark
python3 scripts/ab/restart-recent-cut.py dark
```

- `recent` saves six starter drawings (each file gets its `preview.png`), strips the picture from one (an older file) and
  deletes another (a file that has gone), then shoots Open recent in both themes, and again in a 800 x 560 window at the
  interface size 200%.
- `carry` (the default restart): the first half saves a drawing, draws a real unsaved brush stroke with mouse events, runs the
  Restart command, answers the once-only Undo question, and checks no save question shows. The relaunched copy writes
  `result.json`: the file, frame and window position as before, `dirty` still true, the same drawing size, and `questionShown`
  false. `MODE=carry THEME=dark scripts/ab/restart-recent-record.sh /tmp/restart-dark`, then `restart-recent-cut.py dark`.
- `restart` is two halves of one run: the relaunched copy runs the same script again and tells itself apart by a marker
  file. The first half saves a drawing, moves the window, goes to frame 6, makes an unsaved change and runs the Restart
  command; it presses Save on Quill's question. The second half (after the app really came back) writes `result.json`
  with the file, frame and window position before and after, and `same`. `restart-recent-record.sh` records the virtual
  screen with ffmpeg around it, and `restart-recent-cut.py` cuts, crops and captions the clip.
- The unit side: `test/main/restart.test.ts` (the order, Cancel, a failed save, where relaunching is not possible, what to
  open, the window and view that come back), `test/io/restart-page.test.tsx`, `test/io/preview.test.ts` (the picture in the
  file, read from the end of the zip, kept for older files) and `test/io/recent-dialog.test.tsx`.
- `scripts/ipc-stubs.cjs` keeps a pretend recent list and kept pictures, and `__framelingIo.demoRecent([...])` fills it for
  pictures of Open recent (`scripts/docs/help/restart-recent.cjs`).

## A big picture's palette never freezes the page: scripts/perf/palettepic.cjs

Makes a 4000 x 3000 photo-like picture in the page (JPEG or PNG), opens **Take colours from a picture**, presses the button
and reports the longest single block of the page's main thread (a 4 ms heartbeat plus the long task observer), when the
dialog showed, when the colours were ready and the total. It is the proof that the quantiser (`src/pixel/quantise*.ts`)
stays off the page's thread.

```bash
npm run build
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/perf/palettepic.cjs --kind jpeg --max 32 --out /tmp/after-jpeg.json
xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/perf/palettepic.cjs --kind png --max 32
```

`PERF_RENDERER=dir` measures another renderer build (a private `vite build --outDir`), which is how a before and after are
compared. Before the worker: 1028 ms (JPEG) and 5678 ms (PNG, plus 842 ms decoding it). After: 43 ms and 14 ms.

## Connect Twitch: test/twitch and the pictures

Everything is tested against a pretend Twitch (`test/twitch/fake.ts`: the sign-in and Helix calls, an EventSub socket you drive by hand, a clock you move by hand, and a key store that "encrypts" so a test can see plain text is not on disk). Nothing talks to real Twitch, and nothing in this repo has been run against it.

```bash
npx vitest run test/twitch
```

- `auth.test.ts` the device code flow: pending, slow down, denied, expired, cancelled, refresh, revoke.
- `tokens.test.ts` the token store: encrypted, memory only without a key store, forgotten for real.
- `eventsub.test.ts` the socket: welcome, subscribing, repeats, a dropped line, a quiet line, Twitch moving us, being signed out.
- `session.test.ts` the desktop side as a whole, including the permissions asked for and that no token or code goes up to the page.
- `rules.test.ts`, `link.test.ts`, `app.test.ts` the links, and each event reaching its action through the real gate (switch, cooldown, queue, interrupt switch, Stop).
- `prefs.test.tsx` the settings block, and that stream-safe mode never draws or fetches the code.

The pictures (`twitch`, `twitch-links`) come from `npm run help:media -- --only twitch,twitch-links`. The harness stubs the desktop side (`scripts/ipc-stubs.cjs`) with a made-up code and two made-up rewards, and `__framelingTwitch` (only with `?debug`) sets what the screen shows. A build signs in with `FRAMELING_TWITCH_CLIENT_ID` from the environment (a Public app at dev.twitch.tv); without it the screen says so and takes a pasted Client ID.

## Tooltip placement looks: scripts/docs/ab-tooltips/tips.cjs

The same tip over a toolbar button, a layers-list icon, a menu row and near the left, right, top and bottom edges, plus a clip of a
button gliding to the right edge with its tip up (the arrow sliding as the tip is held on screen). Run it against two builds into two
folders and compare; the `--renderer` path must be absolute:

```bash
SHOT_SHOW=1 xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/docs/help-media.cjs \
  --entries scripts/docs/ab-tooltips --renderer <abs dist/renderer> --out <dir>
```

Each picture takes a throwaway shot and a pause first: without it a fresh tip can come out with no words in it (the old build does too, it
is the software-drawn capture). The placement and arrow maths is `src/ui/tipPlace.ts`, tested in `test/ui/tipPlace.test.ts`; the tip in
the page (above, arrow, following its thing, no arrow when it can't be near) in `test/ui/tip-arrow.test.tsx`.

## Theme editor chrome and sticky page headers: scripts/ab/theme-chrome.cjs, scripts/ab/page-top.cjs

`theme-chrome.cjs <outDir> <label> [distDir]` copies a built-in theme (`THEMES="Ice Camo,Midnight Sketchbook"`), opens the editor on the copy in a 1200 x 640 window and shoots the button row at rest and hovered (Delete, Duplicate, Undo), the editor at the top and scrolled down. `SET="text:#9fb4ba"` types colours into the hex boxes first, to make a theme that fights its own buttons. `page-top.cjs` shoots the Keyboard and Menus pages at the top and scrolled in both themes (`PAGES=` to narrow). Both take a dist folder, so a before is a build of the base commit. `test/ui/theme-readable.test.ts` proves every `--on-*` colour reads (4.5:1) on its fill across the built-ins and thousands of made-up themes; `test/ui/sticky-page-top.test.tsx` covers the header.

## Brush import: test/brushes/importGimp.test.ts, importAbr.test.ts, importLibrary.test.ts, scripts/docs/ab-brush-import/

`importGimp.test.ts` reads the real brushes that ship with GIMP (`test/fixtures/brushes/gimp`, CC0): a grey mask, a bigger one, a
pipe, generated round, square and star brushes, plus `.gbr` files built to the published layout (version 1, colour, very
colourful, empty margin) and damaged ones (cut short, a size with no pixels behind it, no marker, a header that runs off the end,
odd pixel sizes, 16-bit float, random bytes). `importAbr.test.ts` reads real Photoshop files (`fixtures/brushes/abr`, with a
`NOTICE.txt` for where each came from), and files built by a small descriptor writer in the test: every dynamics mapping, a
switched-off group, bristle tips, raw and packed sampled tips, a set with one unreadable brush, version 1 and 2 records, and hostile
ones (nested 200 deep, a list longer than the file, a tip that says it is 60000 pixels across, a packed row that overruns,
nonsense numbers, every truncation of a real file). `importLibrary.test.ts` checks the brushes land in a group with their names,
can be picked, and come back whole after a save and a read (a brushes file and the browser's storage).

`sh scripts/docs/ab-brush-import/make.sh` (needs `npm run build` first) draws one stroke for each real file with the real importer,
on a sprite of its own, and lays them out beside their names and settings in `brand/ab/brush-import/`, both themes (set
`BRUSH_AB_EXTRA` to a folder holding a `special.abr` to add real Photoshop presets). The help picture is `scripts/docs/help/brush-import.cjs`
(`npm run help:media -- --only brush-import`), from a made-up set built in `_brushset.cjs`; `?debug` pages expose `__brushImport.show`
and `__brushImport.read` for them.
`scripts/docs/ab-clone-curves/` makes the before and after of the clone stamp, Curves and the blur brush on one painted hillside (`_scene.cjs` writes the pictures straight into the pixels, so every look starts from the same one, and holds the helpers that drive the Curves dialog with real pointer events), plus a clip of each: `help-media.cjs --entries scripts/docs/ab-clone-curves --out <raw>`, then `crop.py <raw> <raw> brand/ab/clone-curves` crops them tight and puts each before beside its after with a caption. The help pictures are `scripts/docs/help/clone-stamp.cjs`, `curves-levels.cjs` and `blur-sharpen-brush.cjs`.

## Paint brush looks: test/brushes/paintLooks.test.ts, paintPreviews.test.ts, scripts/docs/ab-brush-looks/, scripts/docs/ab-brush-survey/

Oil paint, Bristle brush and Dry brush once drew as one speckled worm (grain holes cut out of one fill). The Library's pictures were
honest; the brushes were wrong. `paintLooks.test.ts` holds each to what it is on numbers a person sees (a coverage measure on the
shapes: oil closes into solid paint in three shades, the bristle brush is many separate hairs with gaps, the dry brush carries a paper
tooth with big grain and full streak, the rake is six clear tines) and holds the bristle tip's `body`, `tone` and a dry tip's `streak`
to their ranges and to old brushes drawing as before. `paintPreviews.test.ts` is the chalk lesson again for these three: the picture
is drawn through the same tip and effects as the real line. `scripts/docs/ab-brush-looks/` is the before and after look (run
`help-media.cjs --entries scripts/docs/ab-brush-looks --out <dir>` once with `--renderer` on an older build, once on this one, then
`scripts/ab/brush-looks-compose.py <before> <after> brand/ab/brush-looks` and `ab-brush-looks/caption.sh` for the clips).
`ab-brush-survey/` draws every vector starter as a real stroke, eight to a page, and `scripts/ab/brush-survey-compose.py` names them on
one contact sheet: use it to ask of any new brush whether its picture reads as its name.
`scripts/docs/ab-brush-engine2/` makes the before and after of the second pixel brush round: pen curves (`curves-before`/`curves-after`), paint modes (`blend-*`) and wet paint crossing its own line (`wet-loop`, shot once on an older build with `--renderer <dir>` from `vite build --outDir`, once on this one), `help-media.cjs --entries scripts/docs/ab-brush-engine2 --out <raw>`, then `crop.py <raw> <raw of the older build> brand/ab/brush-engine2`. The help clip for the curve graph is `scripts/docs/help/pixel-brush-curves.cjs` (`_curves.cjs` drives the graph with real pointer events) and the paint mode picture is `pixel-brush-blend.cjs`. `test/perf/dabEngine2Bench.test.ts` (`DAB_BENCH2=1`, with `DAB_SRC=<an older src>` for the before side) prints the cost of a curve, a mode and wet paint as ratios of the plain stroke, interleaved and fastest-of, so a loaded machine shows; results in `scripts/perf/results/dab-engine2-*.json`.

**Gouache A/B (`scripts/docs/ab-gouache`).** Real canvas strokes of Marker, Block marker and Gouache, and a cover shot (Marker, then Gouache, over fine lines). Run it on the old build and the new one, then `python3 scripts/ab/gouache-compose.py <before> <after> brand/ab/gouache`. Same harness line as the other `ab-*` folders: `SHOT_SHOW=1 xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/docs/help-media.cjs --entries scripts/docs/ab-gouache --out <dir>`.

## The stick picker: test/brushes/sticks.test.ts, pickerSticks.test.tsx, scripts/docs/ab-stick-picker/

The nine sticks of a chalk or charcoal tip are a third picker under Brush and Tip (`src/brushes/stickList.ts`, the same `BrushPicker` and `Panel` with `side="stick"`). `sticks.test.ts` holds every picture in it to the real line: each row's dab and stroke go through `thumbFor` and must carry the Paper tooth values the tool builds for that stick (`toothEffects`), and all nine must differ, so no stick is another standing in. `pickerSticks.test.tsx` covers the button, the list, picking, search, the greyed state while Catch on paper is off, and that folding the tip groups never closes the stick groups. `optionsOrder.test.tsx` holds the order: preview, Brush, Tip, Stick, the paper controls, Size, then Save as. The look is `scripts/docs/ab-stick-picker/shots.cjs` (before and after builds, same steps as `ab-brush-opts`) laid out by `scripts/ab/stick-picker-compose.py` into `brand/ab/stick-picker/`.

## Native keys: native/scripts/keys-test.sh

Types keys at the native app with xdotool on a hidden display, the way a person's keys reach the window, and checks the commands that ran
(the app prints a `COMMAND <id>` line for each one when `FRAMELING_LOG_COMMANDS` is set). Ctrl+Z and Ctrl+Shift+Z are also checked against the
picture of the page, Delete, Backspace, copy, cut, paste, duplicate, select all and the nudges against their commands, and Edit > Undo and the
palette's Redo are clicked and typed. It needs `cargo build -p fl-app` first.

```bash
native/scripts/keys-test.sh        # re-runs itself inside xvfb; KEEP=<dir> keeps its pictures
```

A bare Xvfb has no window manager, so the window is never given the X input focus and drops every key it is sent: Ctrl+Z, Delete and the rest
arrive as nothing at all. A window manager does this for a person; the script does it with `xdotool windowfocus --sync` (and checks first that
Ctrl+K does nothing without it). Any harness that sends keys to the native app has to do the same. `FRAMELING_AUDIT_EDIT=1` prints which Edit menu
and global commands have a handler yet (`app/edit/audit.rs`).

## Native Quill's own mind: native/scripts/quill-ai-1-shots.sh

Records Quill's house in the native app on a hidden display, the same timeline for any build, so before and after can sit side by side.
`own` leaves him alone for a couple of minutes (he picks a look out of the window, his desk, a snack, a nap, a go with the sprite on his floor);
`draw` is a quiet stretch, then strokes without a break, then a long pause. `FRAMELING_PET_SEED=<n>` fixes his dice so the same day can be taken
again, and `FRAMELING_PET_TRACE=1` prints what he sets off to do, and when, so a clip can be cut to the stretch that shows it. The first-mark hint
is switched off (it calls him out of the house while it is up). His brain itself (drives, offers, plans, the ten-thousand-tick run) is in
`native/crates/fl-app/src/app/more6/pet/brain.rs` and needs no window.

```bash
BIN=<built frameling> native/scripts/quill-ai-1-shots.sh <dark|light> <outDir> <own|draw> [seed]   # NAME=<file name> CUT=<seconds> SECS=<seconds>
```

## Native Quill at play: native/scripts/quill-ai-2-shots.sh

Records playing with Quill in the native app on a hidden display, with a real pointer (`xdotool`) driven by `native/scripts/quill-ai-2-drive.py`.
The driver finds him, his ball and the colour button from the app's own trace, so it keeps working while he hops about: `FRAMELING_PET_TRACE=2`
prints a `pos` line about eight times a second (the room's place in the window, where he is and which way he faces, where the ball is, the
rally count, whether a treat is flying, and where the colour button is), on top of what `=1` prints. Scenes: `rub` (head and belly, then the
pencils on his back), `fetch` (pick the ball up, fling it, he bats it back, the count builds), `treat` (click the colour button, then drag it in
and let go), `hops` (a minute of his own day, cut to the stretch with the most hopping, close up) and `still` (fetch with Reduce motion on, a
check and not a clip).

```bash
BIN=<built frameling> native/scripts/quill-ai-2-shots.sh <dark|light> <outDir> <rub|fetch|treat|hops|still> [seed]   # NAME=<file name> CUT=<seconds> SECS=<seconds>
```
The physics (`physics.rs`), the games (`play.rs`) and the particles (`particles.rs`) need no window: their tests throw toys at every wall, play a whole
game of fetch, and check that every toy is at rest inside twelve seconds.

## Native Quill's window, weather, visitors and sounds: native/scripts/quill-ai-3-shots.sh

Pictures and clips of his window in the native app on a hidden display. The sky is held with `FRAMELING_PET_HOUR` (a number, 6.8 is dawn) and
`FRAMELING_PET_WEATHER` (clear, cloudy, breezy, rain, snow); `FRAMELING_PET_VISITOR` (bird, butterfly or leaf) and `FRAMELING_PET_VISITOR_S`
bring a visitor on cue every that many seconds of his room being watched. His sounds never come out of the speakers on these runs:
`FRAMELING_CUE_DIR` writes each one to a folder as `<ms since 1970>-<cue>.wav`, and the sounds scene mixes them back in at the moment each
played, as AAC in the mp4 (the app's own sounds are quiet on purpose, so the clip's track is brought up to a peak of 0.7, and the script says
by how much). The trace (`FRAMELING_PET_TRACE=2`) also says when a visitor arrives, is startled or leaves, and when a sound plays. Scenes:
`pic` (a picture of his room at an hour and in a weather, `HOUR=6.6 WEATHER=clear NAME=dawn`), `visitor` (a clip cut round a visit),
`sounds` (stroke him, toss a colour, fetch, then wait for a visitor) and `still` (a picture with Reduce motion on: nothing falls, nobody comes).

```bash
BIN=<built frameling> native/scripts/quill-ai-3-shots.sh <dark|light> <outDir> <pic|visitor|sounds|still> [seed]   # HOUR= WEATHER= NAME= KIND= EVERY= SECS=
```
The sky (`sky.rs`), the visitors (`visitor.rs`), the painting (`window.rs`) and the sounds (`edit/cue.rs`, `sounds.rs`) need no window: their tests
run every hour of the day in every weather in both themes, a year of weather, an hour of visits, and every sample of every sound for range.

## Native Quill's personality and what he says: native/scripts/quill-ai-4-shots.sh

Two Quills side by side, pictures of the lines he says because of where he is, and his window with the few words about who he is. It is built
on `quill-ai-3-shots.sh` (one app on one hidden display), which now also takes `PET_FILE=<json>` (start him as that Quill: his personality,
memories and colours), `COLOUR=` (the colour you are drawing with), `EXTRA=` (pixels of his words to keep under the room), `DRIVE=` (play with
him with the pointer first: `treat`, `rub`, `fetch`, or `undo`, which draws five strokes and presses Undo five times) and a `panel` scene (the
whole window). The trace (`FRAMELING_PET_TRACE`) now also says what he says (`say ...`), so a script can wait for a line and a caption can quote
it. Scenes: `pair` (two displays, the same dice and the same hour, one H.264 clip with their tags written over them), `lines` (one picture per
situation, each with a caption saying what caused it) and `panel`.

```bash
BIN=<built frameling> native/scripts/quill-ai-4-shots.sh <dark|light> <outDir> <pair|lines|panel>   # SEED= LEN=
```
His personality, favourite colour, memories and voice need no window: `personality.rs`, `memory.rs`, `voice.rs`, `model.rs` and `away.rs` have tests
for the file reading back (an old file without any of it, and a damaged one), five hundred of any habit staying inside -1 to 1, a day's cap, the
tags, a favourite needing a clear winner, nothing from today being brought up, never one of his last five lines again, and every new line existing,
filling its gaps cleanly and having no em dash.

## Native Quill's room items, presents, doodles and focus sprints: native/scripts/quill-ai-5-shots.sh

The things he can have in his room, the new kinds of present, Doodle Together, the paper plane and the focus sprint, in the native app on a hidden display.
It is built on `quill-ai-3-shots.sh`, which now also takes `RUN=<command id>` (what the app runs at the start), `CLIPCROP=` (film some other part of the
screen, such as the canvas beside his house) and `DRIVE=` for clips and for the `panel` scene. `quill-ai-2-drive.py` has new scenes: `doodle` (Ctrl+K,
"doodle together", then sketches on the canvas), `doodlefull` (the same, then asks to hang both on his wall `HANG_AT` seconds in), `plane` and `focus`
(each asked for through the palette, the way a person would). `FRAMELING_PET_BARE=1` draws his room without him, his toys and your drawings, so a
picture can show just the props. `FRAMELING_PET_DOODLE_S` and `FRAMELING_PET_FOCUS_S` make a doodle or a sprint that many seconds, for clips.
Scenes: `room` (the room with everything earned, and a close picture of each prop), `items` (his window with the room items list open), `presents`
(a picture of each kind made from one drawing by the app's own code, a sheet of all five, and his Presents tab), `doodle`, `plane` and `focus`.

```bash
BIN=<built frameling> native/scripts/quill-ai-5-shots.sh <dark|light> <outDir> <room|items|presents|doodle|plane|focus>
FRAMELING_PRESENT_PICS=<folder> cargo test -p fl-app pictures_of_each_kind -- --ignored   # the five kinds as pictures; FRAMELING_PRESENT_SRC=<json> is the drawing
```
None of the rules need a window: `props.rs` has tests for each prop's unlock, nothing ever being taken back, what is put out once and what stays put
away, and the five things the props give him to do; `presents.rs` for all five kinds (a document that opens and draws, the same seed the same
present, text and other shapes left alone, a kind he doesn't know opening as crayon, the stamp's tilt never past three degrees, the sticker's edge
ten pixels out, the postcard's stamp the colour of the sky); `doodle_recipes.rs` for all thirty recipes (in the card at any seed, the same seed the
same doodle, drawn a line at a time); `doodle_together.rs` and `focus.rs` for the clocks and what goes on the wall; `play.rs` for the plane, and
`brain.rs` for the props each getting a turn and a focus sprint holding him at his desk.

## Native Quill's polish: where his commands and choices live, and what he costs a frame

`native/scripts/quill-ai-6-shots.sh <dark|light> <outDir> <menu|prefs>` takes a picture of View > Quill's house (the submenu opened, cropped) and of
Preferences > Behaviour at the Quill group, in the native app on a hidden display, with a throwaway `FRAMELING_CONFIG_DIR`. The submenu is the
Electron app's entries plus `QUILL_NATIVE` in `shell/menus.rs`, grouped under headings; `every_quill_command_is_in_quills_house_menu_and_none_has_a_key`
(`extras.rs`) fails if a `quillPet.*` command is left out or is given a key, `every_quill_topic_is_under_four_hundred_words_plain_and_has_both_pictures`
holds every Quill help topic (today's and the native ones, with `QUILL_MORE` in `shell/data.rs` added to today's) to under 400 words, no dashes, working
links and both pictures, and `every_quill_remembered_answer_is_listed_on_the_behaviour_page_with_plain_words` (`shell/tests.rs`) checks the seven Quill
choices are on the Behaviour page (and so in the search) with a plain sentence for each answer. The picture in `quill-doodle-<theme>.png` is made by hand
from the doodle shot and the five-presents strip (stacked, doodle shot at 75%), so `/help-media` will not regenerate it.

`native/crates/fl-app/src/app/more6/pet/perf_gate.rs` is the frame-time gate. Real egui frames with no window (the shell, his house, tessellation),
timed with a frame's gap between them, for four states: an empty frame, his house hidden, a drawing playing with his house open, and his house open. It
prints `GATE` lines with the mean and slowest 0.1% in microseconds and how many frames asked for another one. The tests are ignored (they write his
file): run them in release with a throwaway folder.

```bash
FRAMELING_CONFIG_DIR=$(mktemp -d) cargo test --release -p fl-app pet_gate -- --ignored --nocapture --test-threads=1
```
Targets: hidden 0.00 ms and no frames asked for, playing 0.00 ms of his own work and no frames asked for, open under 0.4 ms. The test asserts the two
"no frames asked for" ones.
