# Performance review, native round one

4 Dec 2026. Board task `perf-extreme-review`, first round on the Rust app. This round: the stress set built natively, every area
measured alone, the worst numbers profiled, the clearly safe wins done. Combinations and the GPU and multi-core work in depth are
the later rounds.

## The machine, and how far to trust a number

- AMD Ryzen 9 7900X (12 cores, 24 threads), 61 GB, NVIDIA GeForce RTX 4080 SUPER through Vulkan (wgpu). Xvfb 1600x1000, the window
  1400x900. Release build, mimalloc. "Software" runs are `FRAMELING_GPU=off`: llvmpipe (LLVM 20.1.2).
- **Not a quiet machine.** Other sessions were building and running harnesses all day, and a VM and a database run on it. Load
  average read 1.2 to 6.3 across the sweeps. So: the sweep tables below are one run each and are only good for the *size* of a
  cost; every before/after claim in "Quick wins" is an interleaved A/B (before, after, before, after...) on the same minute, 2 to 4
  pairs. The second full sweep ran at higher load than the first (first frame 182 ms against 222 ms for the same empty window), so
  the two sweeps are not compared with each other.
- `perf record` is not allowed here (`perf_event_paranoid` is 4, no sudo). Profiles come from a SIGPROF sampler instead: the
  `pprof` crate for the engine examples (a scratch crate outside the repo) and a small `LD_PRELOAD` sampler for the running app's
  main thread (`native/scripts/perf-sample/`). Both name functions; neither sees other threads. Percentages below are of the
  main thread's CPU time.
- `--stats` and `--perf` frame times are CPU time of the whole frame (`frame.info().cpu_usage`), not the time to the screen. A
  frame delta under Xvfb is not a frame rate (the swap chain is paced), so nothing here claims one.

## 1. The stress set

Built by `native/scripts/perf-corners.sh OUTDIR` (documents from `perf-docs.py`, histories from the `engine-perf` example). Keep
the folder out of git; I used `native/target/perf-r1/docs`.

| Corner | Document | What it is |
|---|---|---|
| small, shallow | `small` | 1 layer, 12 frames, 3 shapes a frame (8 KB) |
| small, huge history | `small-hist` | `small` with 4,000 edits put through the store; the file keeps the last 2,000 steps (the most the app holds) |
| large, shallow | `vec-stress` | 40 layers x 240 keys in folders, **9,600 drawings**, 6.4 MB |
| | `long-clip` | 480 frames, 8 layers |
| | `symbols-300` | 300 symbols (12 frames, 2 layers each), 600 instances over 120 frames |
| | `pix-stress` | 2,000 x 2,000 page, 100 frames of 800 x 800 pixels |
| | `pix-huge` | **4,096 x 4,096** page, 2 pixel layers x 4 full-page frames (about 0.5 GB open). Named on its own, not in the default set |
| | `vec-big` | one frame, one drawing of 20,000 brush lines |
| | `layers-300` | 300 layers, 30 frames |
| large, huge history | `vec-stress-hist` | `vec-stress` with 2,000 steps |

Two things about history that the corner work turned up:

- A file **opens with only its newest 300 steps** (`read_history(..., DEFAULT_HISTORY_STEPS)` in `fl-format/src/load.rs`) however
  many it holds and whatever the "undo steps" preference says (up to 2,000). So a history thousands deep exists only inside a
  session. `engine-perf engine DOC runs 2000` makes those 2,000 steps in the process before measuring; the `-hist` files measure
  opening a file that carries them. (Probably a bug of its own: someone who sets 2,000 steps, saves and reopens gets 300.)
- Saving a drawing that has steps in its file asks a remembered question the first time (`save.history`). Harnesses must answer it
  (`{"save.history":"keep"}` in the throwaway config's `choices.json`) or `--save-test` waits for ever.

New tools, all in `native/scripts` or as examples:

- `perf-docs.py`: new documents `small`, `long-clip`, `symbols-300`, `pix-huge`.
- `perf-corners.sh`, `perf-round.sh DOCDIR OUTDIR` (every area on every document, one text file each; `GPU=soft`, `AREAS=`).
- `fl-render/examples/engine-perf.rs`: no window. `make-history`, `engine` (open with history, a new stroke on the shown drawing and
  on one that is packed, one undo and redo, undo and redo of the whole history, the steps handed over for a save, saving with and
  without them) and `scrub` (a packed document played through frame by frame, scene built each time). The store carries the app's
  settlers and guard.
- `perf-sample/run.sh` + `resolve.py`: the app-level sampler.
- `--stats` now also says `opened FILE: read and unpacked in N ms, in the window M ms after launch` and `document's first picture N
  ms after launch`. And an ignored test `where_the_time_goes_in_a_file` in `timeline/perf_tests.rs`.

## 2. The matrix (before any change, real card, one run each, load 1.2 to 2.4)

"Open" is time from launch to the document's first picture (the start-up to a first empty window is 182 to 205 ms on the card in
every row, and 105 to 132 ms on llvmpipe). Scrub is the whole frame (`--perf`: two passes along the clip, one frame per screen
frame); onion skin on is within 1 to 4% of it in every row, so it has no column. Engine columns are `engine-perf`.

| Document | Open (read / on screen) | First-frame hitch | Save end to end | Scrub mean, frames over 20 ms | Stroke commit / undo (engine) | Save with / without steps (engine) | PNG sequence | MP4 |
|---|---|---|---|---|---|---|---|---|
| small | 2 / 245 ms | 17 ms | 113 ms | 1.5 ms, 0 of 121 | 0.01 / 0.02 ms | 8.6 / 0.6 ms | 0.13 s | 0.23 s |
| small-hist | 118 / 366 ms | 36 ms | n/a (see above) | 3.6 ms, 0 | 0.02 ms; **6.1 ms** on a drawing that is packed | 100 / 7.0 ms | 0.25 s | 0.40 s |
| vec-stress | 366 / 872 ms | **307 ms** | 531 ms | **20.1 ms, 236 of 481** | 0.04 / 0.03 ms | 97 / 63 ms | 3.6 s | 4.0 s |
| vec-stress-hist | **1,675 / 2,248 ms** | 368 ms | n/a | 20.9 ms, 284 of 481 | 0.03 / 0.01 ms | 219 / 71 ms | 3.8 s | 4.7 s |
| long-clip | 83 / 364 ms | 65 ms | 192 ms | 4.2 ms, 0 of 961 | 0.01 / 0.01 ms | 24 / 12.5 ms | 1.9 s | 2.5 s |
| symbols-300 | 53 / 263 ms | 18 ms | 148 ms | 4.7 ms, 0 of 241 | 0.01 / 0.00 ms | 22 / 10 ms | 0.5 s | 0.8 s |
| pix-stress | 83 / 317 ms | 18 ms | 144 ms | 6.3 ms, 0 of 201 | n/a (pixel) | n/a | 0.9 s | 2.7 s |
| **pix-huge** | 797 / 1,176 ms | 169 ms | 935 ms | **157 ms, 120 of 121** | n/a | n/a | 1.7 s | 2.8 s |
| vec-big | 283 / 688 ms | 206 ms | 737 ms | 31 ms (see 4.5) | **first stroke 575 to 614 ms**, later 0.4 ms | 241 / 86 ms | n/a | n/a |
| layers-300 | 52 / 326 ms | 69 ms | 208 ms | **20.8 ms, 61 of 121** | 0.07 / 0.05 ms | 21 / 8 ms | 0.8 s | 0.9 s |

Notes on the columns:

- PNG sequence times are from the second sweep (the first sweep's script wrote to a folder the exporter does not take; fixed in
  `perf-round.sh`), so they ran at load 2.3 to 2.7: take them as a size, not a figure. MP4 is ffmpeg through the app's own exporter.
- Save end to end is `--save-test`: "the copy took 2 slices on the window thread, the longest N ms" is the part the person feels.
  That was 7.5 ms for vec-stress, 8.4 ms in the soft sweep, and under 2 ms for everything else: autosave never holds the window up
  for a frame. The worker took 159 ms (vec-stress), 458 ms (vec-big), 496 ms (pix-huge). A tiny file's 113 ms is frame pacing of
  the save's steps, not work (the worker took 4 ms).
- Undo and redo of one step are 0.01 to 0.2 ms everywhere **except** on a step whose drawing is packed and not on show: 6 ms on
  `small-hist` (about 1 MB of JSON), 0.2 ms on `vec-stress`. Undoing all 2,000 steps one by one: 11 ms (`small`), 23 ms
  (`vec-stress`), 375 ms (`small-hist`, because of the packed-drawing cost).
- Engine only, per area: open (unzip, parse, repair, no packing) 0.3 / 80 / 522 / 1,185 / 73 / 49 / 75 / 738 / 198 / 45 ms for
  small, small-hist, vec-stress, vec-stress-hist, long-clip, symbols-300, pix-stress, pix-huge, vec-big, layers-300. One scene
  of a held frame: 0.1 to 2.2 ms (vec-big, 20,000 lines: 35 ms). Export one frame (scene plus 8-thread CPU render): 2 to 20 ms,
  pix-huge 66 ms, vec-big 162 ms (540 ms of CPU).
- Soft (llvmpipe), `small` / `vec-stress` / `layers-300` / `pix-stress`: window up in 130 / 109 / 109 / 108 ms (faster than the card:
  the NVIDIA driver start costs about 80 ms), whole-frame scrub 7.6 / 17.6 / 23.2 / 12.1 ms against 1.5 / 20 / 20.8 / 6.3 on the
  card. A small drawing is five times slower on llvmpipe; the heavy vector scrubs are the same because they are CPU-bound scene
  building either way. Open, save and the first-frame hitch are the same on both.
- Select and move (`move-measure.sh`, 4,000 strokes, 4 drags): median 1.8 ms, 95th percentile 4.9, longest 36 ms, one frame over 20
  ms. Fine; nothing to do.
- Drawing a vector stroke (`draw-measure.sh`): small 5 to 6 ms pen to card, 1.9 to 3.2 ms median frame; vec-stress the same
  (5.6 ms, median 1.7 ms). Fine. On `vec-big` see 4.5; on a pixel layer see win 2.

## 3. Hot spots, in plain words

1. **A pixel layer made every frame slow (fixed).** On `pix-huge` 83% of the main thread's time was one function counting how
   many pixels use each palette colour (`fl_pixel::palette::colour_use`), run **every frame** by the Palette panel: it first
   copied the whole picture (64 MB) and then looked up every pixel in a map with a slow keyed hash. A 2,000 x 2,000 page spent
   half its frame there too. See win 2.
2. **Opening a file that carries undo steps (fixed).** The file reader opened every drawing in the document to put the steps back,
   then packed them all again: 1.0 to 1.3 s and 1.4 GB for a 9,600-drawing file instead of 0.4 s and 0.2 GB. A copy of the
   whole document (25% of the open) was part of it. See win 1.
3. **The first picture of a big drawing document hitches for 300 ms.** The timeline works out its rows for all 40 layers at once,
   and three of the row builders (`instance_lists`, `trim_lists`, `pose_holders` in `timeline/tracks.rs`) read every cel's drawing
   to find instances, trims and poses, which opens each squeezed drawing (37.8% of the open's CPU; 308 ms on `vec-stress`, 65 ms on
   `long-clip`). One frame takes 307 ms and the window does not answer meanwhile. A proposal, not a quick win (P1).
4. **Scrubbing a big clip is limited by opening drawings and by building outlines.** `vec-stress` scrubs at 20 ms a frame. Of the
   main thread's time (leaving out the wait for the screen, 38%), the scene builder is 40%: brush outlines (kurbo's stroke offset,
   13.8%), opening squeezed drawings (11%, `packed::resolve`; 40 misses a frame: the cache holds 48 MB, about 1,500 of 9,600
   drawings, so a pass along the clip never hits), and pose maths (10%). In the engine the same walk is 7 ms a frame, so the app
   spends roughly 2.4 times what the engine alone does; I did not find where the other 9 ms go.
5. **A document of many small fills (`layers-300`) rebuilds its scene at 10 ms a frame even with every drawing cached.** 44% of that
   is cutting each filled shape into straight pieces for the current view (`kurbo::flatten` inside `to_view`), 36% is the seam
   pass (`seams::fix`: finding fills that share an edge, which sorts all their edges). Both are redone each frame for shapes that
   did not change.
6. **The first stroke on a big drawing waits for it to be opened.** `vec-big`: 575 to 614 ms in the app (406 ms of it in the edit),
   136 ms of it in the engine, because a drawing the canvas shows lives only in the cache and the first edit read it again from
   its squeezed text. Win 3 takes about a third off. Later strokes cost 0.4 ms, 0.39 of it the settlers walking the drawing's
   20,000 shapes (a stroke costs 0.006 ms without them): it grows with the shapes in the drawing.
7. **Save with the steps costs 1.5 to 2.8 times the save without** (vec-big 241 against 86 ms; `small-hist` 100 against 7 ms).
   The step encoder copies the whole document and replays every step against the copy. On the worker, not the window; but each
   autosave pays it.
8. **Start-up** is the graphics stack: of 190 ms to the first frame, the Vulkan instance, the adapter and device, and the first
   swap chain are nearly all of the main thread's samples; the app's own set-up (registry, themes, fonts) is a few per cent. Backends
   are not narrowed: the GL instance is started too (about 5% of the samples).
9. At rest the app redraws about twice a second and a frame costs 1 ms: fine. While the save-steps question is up it redraws
   every frame (about 40 a second under Xvfb): `files.frame` asks for a repaint whenever its state is not idle, including while it
   only waits for the person to answer.

## 4. Quick wins done

Each measured on the same machine in interleaved pairs, release build, the card. Tests: `cargo test --workspace` passes (2,421
tests plus the new ones, 0 failed; the help audit and the shortcut-clash test are in it). No golden moved.

### Win 1. Opening a file with undo steps no longer opens every drawing first

`fl-format/src/load.rs`: the reader called `expand_drawings` before `read_history`, because putting steps back "looks into the
drawings". It does not need to: a step reaching inside a packed drawing opens it in the copy it is replaying against (`patch::
apply_one`), and the pixel drawings the steps compare are never packed. Removing the call keeps the drawings packed through the
read.

| | before | after |
|---|---|---|
| `vec-stress-hist` open, engine, 5-run median | 1,148 / 1,288 / 1,318 ms (quiet: 1,042 / 1,034) | 521 / 482 / 503 ms (quiet: 475 / 445) |
| same, resident memory | 1.41 GB | 0.27 GB |
| `vec-stress-hist` in the app, "read and unpacked" | 2,711 / 2,616 / 2,581 / 2,593 ms | 433 / 529 / 500 / 556 ms |
| `small-hist` in the app | 141 / 122 / 127 / 118 ms | 101 / 98 / 100 / 95 ms |

Test: `fl-doc/tests/history_open_packed.rs` saves a document with 36 steps, opens it whole and packed, and checks the same document,
the same steps, and the same document after every undo.

### Win 2. The palette's "in use" dots are counted once, not every frame

`fl-app/src/app/palette/mod.rs`, `fl-pixel/src/palette.rs`, `draw/pixel/mod.rs`. The counts are kept until the document, the
picture or the palette changes (key: document version, load count, the picture's bytes key, the palette's colours). The picture's
bytes are shared, not copied. `colour_use` itself keeps the last colour it looked up (pixel art comes in runs) and uses a plain
hash instead of the standard keyed one.

| | before | after |
|---|---|---|
| `pix-huge`, scrub, whole-frame mean | 156.8 / 165.3 / 157.2 ms | 33.1 / 33.1 / 33.3 ms |
| `pix-stress`, scrub, whole-frame mean | 8.2 / 8.4 / 8.7 ms | 4.4 / 4.4 / 4.8 ms |
| `pix-stress`, frame median while painting a stroke | 7.6 / 6.1 / 5.7 ms | 1.1 / 1.2 ms |
| `pix-huge`, frame median while painting a stroke | 147 / 150 / 146 ms | 1.9 / 1.6 ms |
| `pix-stress`, llvmpipe, scrub mean | 12.1 ms | 8.4 ms |

The palette is on screen in the default dock of every workspace, so this is what painting on a big pixel layer felt like. The 33 ms
that is left on `pix-huge` is putting 2 x 64 MB of new picture on the card for each new frame (`queue.write_texture`, 5.8% of the
samples) and presenting it.

Test: `fl-pixel/tests/palette_use.rs` holds the new count to the old code on runs, noise, near misses and clear pixels.

### Win 3. The first change to a big drawing copies the open drawing instead of reading it again

`fl-format/src/packed.rs`: `unpack_in_place` first takes a copy of the open drawing the packed cache already holds for that stub
(the canvas put it there when it drew it), and only reads the squeezed text when it is not there. The copy is made outside the
cache's lock. Engine, first stroke on the shown 20,000-shape drawing of `vec-big`: 136 / 139 / 137 ms before, 47 / 47 / 47 ms
after. In the app, "to put it in the document": 394 / 410 / 373 ms before, 279 / 196 / 317 ms after (noisy; the rest is the
settlers and the app's own edit). Test: `fl-format/tests/packed_open.rs` (the same drawing from the cache and from the text).

### Not wins, and left alone

- `Store::set_ui` bumps the store's `version` even when nothing changed, and the picture's key includes `version`, so a
  no-change `set_ui` rebuilds the picture (this is why `--perf` on a one-frame document costs 31 ms a frame on `vec-big`). I
  counted calls during a stroke and at rest: none are no-ops, so a person never meets it; only the harness does. Cheap to make
  safe if it ever shows up.
- The multi-core ideas below are not built, as asked.

## 5. Bigger proposals (nothing built)

| # | What | Why (evidence) | Gain | Cost | Risk |
|---|---|---|---|---|---|
| P1 | Stop the timeline reading every drawing to build its rows. Either keep three flags per packed drawing (has instances, has trims, has a pose) beside `$n` in the stub, or work the property rows out only for layers that are open | 308 ms (37.8% of open CPU) on `vec-stress`; a 300 ms frozen frame on opening any 9,600-drawing file; again for every changed layer | open hitch 300 ms to about 5 ms; also less memory churn | the stub gains fields (`is_stub` checks 3 keys) or the layer cache goes lazy | low to medium: rows must come out identical, so held to the timeline goldens |
| P2 | Open a document's drawings side by side where it is already independent: the timeline's `layer_tracks` per layer, and a frame's drawings before its scene is built | 40 misses at 0.17 ms each is 7 ms a frame in the engine and the three row builders are the 308 ms; unpack takes no lock while it works | scrub 7 to about 1.5 ms a frame in the engine; open hitch 308 to about 40 ms on 12 cores | `rayon` in `fl-app`'s manifest (already in the build) and a small prefetch call before `build_scene_blobs` | low: only warms the cache and orders nothing. On 4 cores the gain is smaller |
| P3 | A packed cache that survives a pass along the clip: size it from free memory (not a fixed 48 MB) and read ahead of the playhead when playing or scrubbing | 0 hits in 9,600 lookups per pass; second passes cost the same as the first | scrub and playback of big clips lose the 11% unpack share, more with P2 | a memory policy; the budget is a visible memory trade | medium: memory use of big documents goes up |
| P4 | Keep what a scene build worked out between frames: the flattened view path of a shape that has not changed (keyed by its content and the view), brush outlines across passes | `layers-300`: 44% flatten plus 36% seams per frame with every drawing cached; `vec-stress` 13.8% in brush outlines | `layers-300` 10 ms to perhaps 5 ms a frame; big scrubs about 15% | a content-hashed cache in `fl-render`, bounded; seams cannot be cached shape by shape and would need a per-layer key | medium: stale pictures if a key misses an input; every golden must stay byte for byte |
| P5 | Put a new frame's pixels on the card without re-sending the whole layer, and downscale for the picture when zoomed out | `pix-huge`: 33 ms a frame after win 2, mostly 128 MB of `write_texture` per frame step | 33 ms to under 10 ms | tiles already exist in the pixel path (`LayerTextures`); this needs dirty-tile tracking across frames, not only across strokes | medium |
| P6 | History in a file: read as many steps as the preference says (the reader caps at 300), and encode without copying the document (replay only the steps' pixel drawings) | cap: a saved 2,000-step history comes back as 300. Encode: 1.5 to 2.8 times a plain save on the worker | save with steps from 241 to about 100 ms on `vec-big`; a smaller file | the reader's cap follows the setting; the encoder walks patches against only the drawings they name | the cap is a behaviour change (what comes back from a file), so wants a yes. The encoder is low risk if the file bytes stay the same |
| P7 | Settle a stroke without walking the whole drawing | the settlers cost 0.39 ms per stroke at 20,000 shapes, 0.006 ms without them, linear in the drawing | 0.4 ms to near 0 on the biggest pages; matters beyond 100,000 shapes | the settlers (`pairs`, `animation`, `path_text`) taught to look only at the shapes a change touched | medium: they are held to today's behaviour by goldens |
| P8 | A first stroke on a big page: add to a packed drawing without opening it (keep new shapes beside the stub until the drawing is next opened) | 47 ms in the engine (136 before win 3) and 200 to 300 ms in the app for 20,000 shapes | first stroke to a few ms | a second kind of stub with an "added" list; save, export and render must see it | medium to high: every reader of a stub |
| P9 | Not repainting every frame while a question sheet waits (the save-steps question): ask again after 100 ms, not every frame | 40 redraws a second while it sits there (about 6 a second at rest, 2 in a quiet window) | idle CPU and card use while any file-side question is up | one line, but it relies on the answer waking the window | low. If an answer arrives in the frame after `files.frame` it must still be picked up |

### GPU offload candidates (evidence only, nothing built)

- **Export frames.** `frame-times` on this card (1280 x 768, kitchen sink): CPU one thread 13 to 16 ms (u8 pipeline), CPU eight
  threads 3 to 6 ms, card 0.7 to 5 ms with read-back (1.0 to 4.2 ms). A 4,096 x 4,096 export frame is 66 ms of CPU render in the
  engine and a 20,000-line page is 162 ms (540 ms of CPU). Exporting a PNG sequence or video is 3.5 to 4.7 s for `vec-stress`.
  The canvas already draws on the card with the same scene, so export through it is the nearest next step. Correctness trap:
  `bug-pixelblend-transparent-card`; the export must keep to the CPU golden tolerance.
- **Pixel layer upload** (P5): 5.8% of `pix-huge`'s main thread is the texture write; moving the convert-and-diff to the card
  would help only when layers are huge.
- **The palette's colour count** was a good GPU-shaped job (a histogram), but with the cache it is a once-per-edit CPU pass of
  a few milliseconds even at 4,096 squared; not worth it.
- **Onion skin and thumbnails.** The Drawings panel makes its small pictures on the CPU (`render_thumb`, three a frame); on
  `pix-huge` these would be the next cost once the palette cost is gone. I did not see them in the profile, so they are a guess.

### Multi-core candidates (evidence only, nothing built)

- The timeline's layers are independent (P2): 40 layers on 12 cores.
- A frame's drawings can be opened ahead of the scene build (P2) and ahead of the playhead (P3).
- Scene-build pieces that already run in parallel: seams per fill group and brush strokes above 64 shapes (`PARALLEL_FROM`),
  packing at open (6 threads). `vello_cpu` renders with 8 threads. So what remains single-threaded is the layer walk itself
  (`layer_content`, 97% of a scrub frame in the engine) and pose maths.
- Save's encode of history (P6) and the per-step replay can go to the worker's threads: it already runs off the window thread.
- Not worth moving: the 2 to 8 ms copy slices at save (already cut into pieces so no frame waits), undo and redo (0.01 to 0.2 ms).

## 6. What turned out to be fine

- Drawing a stroke: 5 to 6 ms pen to card, median frame 1.7 to 3 ms, on every vector document including the 9,600-drawing one.
- Select and move 4,000 strokes: median 1.8 ms.
- A stroke commit, undo and redo on every document the stress set has: 0.01 to 0.2 ms, history 2,000 deep or not (steps are cheap;
  the only cost is the heap they hold, 1 MB for 2,000).
- Autosave on the window thread: copy slices of 0.01 to 8.4 ms; the worker does the rest.
- Onion skin: within 1 to 4% of a plain scrub on every document.
- Timeline's own work after a change: "timeline alone worst" 0.1 to 0.6 ms in every run; the incremental cache works.
- The window at rest: about 2 redraws a second, about 1 ms each.
- 300 symbols and 600 instances over 120 frames: 4.7 ms a frame; 480 frames in one clip: 4.2 ms.
- The whole document open on any machine: llvmpipe starts the window faster than the card (108 to 132 ms against 182 to 205), so
  start-up is the driver, not Frameling.

## 7. Not measured, and why

- Combinations (drawing during playback, autosave mid-stroke, export while playing, the second window): next round.
- The four times slower CPU, the small-screen rail, a cold profile against a warm one (every run here used a fresh, empty
  settings folder, which is cold for settings and warm for the file cache).
- Real display pacing (Xvfb paces the swap chain; a frame delta here is not a frame rate), pen on a real tablet.
- Quests, the mascot, the Library with thumbnails, workspace switching, the command palette: no harness in this round.
- Other threads' time: both samplers see one thread. The worker's save and the pack threads are known only from wall times.

## 8. Repeat it

```bash
cd native && cargo build --release -p fl-app && cargo build --release -p fl-render --features mimalloc --example engine-perf --example native-perf
EX=target/release/examples native/scripts/perf-corners.sh target/perf-r1/docs pix-huge     # make the stress set
__NV_PRIME_RENDER_OFFLOAD=1 __GLX_VENDOR_LIBRARY_NAME=nvidia BIN=target/release/frameling EX=target/release/examples \
    native/scripts/perf-round.sh target/perf-r1/docs target/perf-r1/out                      # every area, every document
GPU=soft native/scripts/perf-round.sh target/perf-r1/docs target/perf-r1/soft small vec-stress   # llvmpipe
engine-perf engine DOC 5 2000        # the history in a session
engine-perf scrub DOC 3              # a packed document played through, no window
```

Run a before and an after next to each other, twice, and say what the load was.
