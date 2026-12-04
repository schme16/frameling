_Names of files, scripts and commands below are as of the date of each batch, before the Electron app was retired on 4 Dec 2026 (git history at `36ea6fc3`)._

## 2026-12-02 (the native app: the first extreme review, release build)

The first sweep of the native app (Rust, eframe, wgpu, Vello) over everything a person does with a big drawing, with the
Electron app measured on the same documents where it can be. Three fixes came out of it, each measured before and after,
with every picture byte for byte what it was and every saved file identical.

**Read the load first.** The machine was shared with a dozen other agents the whole time (load average 20 to 290 over the
session). Every number below carries the load it was taken at. Where wall clock was too noisy the entries count work
instead (allocations, bytes allocated, redraws), because those do not move with the load. Medians of 3 to 5 runs.

### How it was measured (so another app can copy it)

- **`native/crates/fl-render/examples/native-perf.rs`**: opens a `.frameling`, then times open, save, a scrub (a scene
  built for 60 frames), one held frame, 20 pan and zoom views and an export frame. Each row says median wall ms, CPU ms,
  allocations, MB allocated, resident MB and the load average. A global allocator counts allocations. `sites <open|save|scene|zoom|cpu> <every>`
  samples every Nth allocation with its stack and prints the top allocation sites, which is how all three fixes were found
  (no `perf` here: the kernel's `perf_event_paranoid` is 4).
- **`native/scripts/perf-docs.py`** makes the heavy documents both apps open: `vec-stress` (40 layers x 240 keys), `pix-stress`
  (2000 x 2000, 100 frames), `vec-big` (20,000 lines on one page), `layers-300`, `tiles-big` and `tiles-mid`, `fx-heavy`
  (12 layers with four effects each), `tips-mixed` (300 lines a frame with stamp, watercolour, bristle, nib and chalk tips).
- **In the app**, under xvfb: `--perf` scrubs the drawing and prints the frame times; `--save-test out.frameling` saves as
  Save does and prints the freeze; `--export out.png|gif|svg|pdf|json` runs any export with no window. New with `--stats`: the
  first frame and first picture as milliseconds after launch, how many times the window was redrawn every 5 seconds (an app
  at rest should say almost none), and the named stretches of a frame (`pre`, `dock.show`, `windows`, `files.frame`).
- **Electron**, same machine: `scripts/perf/startup.cjs` and `sweep.cjs --docs stress-vector,stress-pixel`.

### Save: no copy of the document, then of every drawing, then of every shape

- **The symptom:** saving the 40 layer, 240 key drawing (6.5 MB file) took 2.6 s of worker time, 27 million allocations and
  2.9 GB allocated for a 6 MB result; peak memory went from 941 MB to 1.5 GB for the length of the save. The 20,000 line page took 1.8 s.
- **The cause:** the packer worked on whole copies. `root_doc` copied the document, `closed_for_save` copied it again (even when
  no artboard variation is open), every vector drawing was copied and then had its shapes replaced, the shape list was copied,
  `pack_shape` copied each shape before overwriting its points, `pack_stroke` and `pack_path` copied every single point object
  just to read two numbers, and the output document was one more copy of everything (drawings included) before the new
  drawings replaced the old.
- **The fix:** borrow where nothing changes (`Cow` for the root document, the closed document and the shape list), copy a
  drawing's other fields in order and put the packed shapes where the old ones were, read points by reference, and build the
  output by copying every field but the drawings. Field order is kept, so `doc.json` is the same bytes.
- **Measured** (release build, `native-perf <doc> save`, load 20 to 50): 40 layer x 240 key drawing **2,664 ms to 1,030 ms**,
  allocations **27.0 M to 0.97 M**, MB allocated 2,898 to 384, peak memory during the save 1,534 MB to 942 MB (no extra copy). The 20,000 line page: 1,811 to 532 ms,
  15.3 M to 0.48 M allocations. 300 layers: 273 to 87 ms, 3.5 M to 0.13 M. In the real app (`--save-test`, the worker only,
  load 120 before, 180 to 200 after): the worker went 3,176 and 2,849 ms to 924, 885 and 903 ms; end to end 6.6 and 5.4 s to 3.3 s
  (the rest is the sliced copy for the worker, longest slice 5 ms, longest frame while saving still 45 to 55 ms, unchanged). The saved file is 6,225,097 bytes before and after, every entry but `manifest.json`
  (it carries the time) identical, for the vector drawing and the 100 frame sprite.
- **Look here if:** a save builds a "saved form" of the document by cloning it and patching the clone. Work out the
  difference (the part that changes) and share the rest by reference. In TypeScript the same trap is `structuredClone(doc)`
  or `{ ...doc, drawings: newDrawings }` over a huge `drawings` map that is replaced a line later.

### Lines drawn with a stamp, chalk, bristle, watercolour or nib tip were re-made on every frame

- **The symptom:** a drawing of 300 tipped lines took 270 to 520 ms a frame to scrub (120 of 142 frames over 20 ms) and 250 to 300 ms a view to pan
  or zoom, and a still frame of it cost 3.1 million allocations. A plain line costs a lookup.
- **The cause:** a tipped line is swapped for the many small shapes it is made of (`expand_tips`, run by every pose of a drawing
  that has one). The swap is a pure function of the line, but it worked out the outline, cut the grain, clipped and turned every
  piece into JSON on every frame, because "a value has no identity" and the renderer's own caches only see strokes.
- **The fix:** keep the shapes of each tipped line by the line's content (128 bits of it, two salted hashes, so a stale hit cannot
  happen), first in first out, capped at about 64 MB (the JSON values weighed, not counted). An edited or moved line has other
  content, so it is made again. Plain lines never come near it.
- **Measured:** `native-perf` on 300 tipped lines (pictures of frames 1 and 5 byte identical before and after).
  One still frame: **3.14 M to 0.70 M allocations, 685 to 297 MB allocated.** Twenty pan and zoom views of one frame (the tips do not
  depend on the view, so every view found them): **62.8 M to 14.0 M allocations, 13.5 GB to 5.75 GB allocated,
  4.9 and 6.2 s to 1.7 and 3.1 s** (load 184 to 201 all four runs, so the wall figures are loose; the counts are not).
  Wall clock for the still frame was 396 to 105 ms (load 175 against 85) and 271 to 117 ms (load 125 both).
  **Not helped:** a scrub through six different frames of tipped lines (`--perf` in the app, mean frame 524, 327 and 263 ms before, 331, 480 and 331 ms after, load 40 to 50: no
  difference worth a claim), because each frame is a different drawing and the 64 MB does not hold six of them. With a cap three times
  larger an earlier run went 288 to 108 ms.
- **The cost, and the limit:** memory. The kept shapes are about 3 KB of JSON each; the process went from 197 MB to 298 MB resident
  on that drawing with the 64 MB cap (612 MB with a 120,000 shape cap, which is why it was lowered). A drawing whose tipped lines
  weigh more than the cap, or a scrub through many different tipped drawings, does not benefit: a scrub reads them in order, so
  first in first out finds nothing. Also still slow: 100 ms for the still frame, because the kept shapes are cloned out of the cache each
  frame and each is read into its typed form to draw. Keeping a typed form, or the drawn path of each piece, is the next step.
- **Look here if:** a tool turns a stroke into many pieces (stamps, hatching, dashes, variable width) inside the draw loop and
  keys nothing on the stroke. Hash the input stroke and keep the pieces.

### The scene builder copied every filled shape before reading it

- **The symptom:** a still frame of 40 layers (about 200 shapes) cost 14,035 allocations and 10.9 MB; 300 layers cost 54,000 and 39 MB.
- **The cause:** each fill and path shape was read with `serde_json::from_value(shape.clone())`: a whole copy of the shape's JSON
  (every point object, every handle) made only to be read and dropped.
- **The fix:** read it by reference (`T::deserialize(&Value)`). Nothing else changes, so the pictures do not.
- **Measured** (`native-perf scene`, load 20 to 50): 40 layer drawing, still frame **14,035 to 5,555 allocations** (-60%), 6.3 to 5.1 ms; a scrub of
  60 frames 842 K to 333 K allocations and 452 to 355 ms; 300 layers 54,041 to 22,241 allocations, 22.2 to 19.5 ms. In the app
  (`--perf`, 481 frames, load 75 to 127) the mean frame stayed at about 10 ms either way: here the saving is real but small next to the
  rest of the frame, so it is a clean-up that buys little on its own. Fourteen frames (seven documents, two frames each) exported before and after: byte identical.
- **Look here if:** `JSON.parse(JSON.stringify(x))`, `structuredClone` or `from_value(x.clone())` appears just to read a few fields.

### New measuring hooks that stay

`--stats` now prints `first frame N ms after launch`, `first picture N ms after launch`, `redraws: N in 5 s` with the stretches
of the frame, and `--perf` prints the stretches (`picture.scene`, `picture.draw`, `dock.show`). Cheap enough to leave on in every
build, and the way to see an idle app that is not idle.

## Native against Electron, same documents

| What | Native (release) | Electron | Load (native / Electron) |
|---|---|---|---|
| Start to first frame, no document | 224 ms median of 5 (212 to 338) | 4,426 ms median of 4 repeat launches to interactive (1,877 to 5,883; first launch 3,050) | 92 to 125 / about 70 |
| Memory at rest, no document | 264 to 272 MB resident, 62 threads | not measured (the harness does not report process memory) | |
| Memory with the 6.5 MB, 9,600 drawing document | 749 MB in the app (941 MB in the bench) | not measured | |
| At rest with a document open, 20 s | 40 ms CPU, no redraws | | 64 |
| Open the 40 layer x 240 key document | 705 to 768 ms on a worker thread (window stays live), 4.7 M allocations, 564 MB allocated | 202 ms busy on the page | 20 / about 70 |
| Open the 100 frame 2000 x 2000 sprite | 78 ms | 106 ms | |
| Save the 40 layer x 240 key document, worker | 2,664 ms before, 1,030 ms after (bench); 3,176 to 900 ms in the app | 333 ms held on the page, 1,345 ms wall | 20 to 200 / about 70 |
| Scrub the 40 layer x 240 key document, whole frame | 10.0 ms mean, 0 to 15 of 481 over 20 ms | 4.3 ms a move busy | 90 to 126 / about 70 |
| Pan and zoom, 20,000 lines on a page | 85 ms a view (a new flatten of every line per view) | main draw 0.2 ms (the bitmap cache is panned) | |
| PDF, 240 frames, 40 layers | 8.2 s, 1.47 GB resident | not measured | 200 |
| Lottie JSON, same | 7.3 s, 2.06 GB resident | not measured | 183 |
| GIF at half size, 240 frames, same | 6.5 s | not measured | 192 |

## Still slow, and where it is

- **Open** is a `serde_json` parse into a tree of `Value`s: 4.7 M allocations and about 940 MB resident for a 6.5 MB file (every
  point is a small map). Typed or packed points held as flat arrays after the load would cut memory by several times and the
  open with it. This is the biggest thing left and a change to the document type, not a quick fix.
- **Save, end to end** is still 3.3 s on that document against Electron's 1.3 s wall: the document is copied for the worker in
  slices on the window thread (about 2.4 s of it), then packed (0.9 s). The window never freezes (longest slice 5 ms) but a
  save is slower to finish. The copy is the same tree of `Value`s.
- **A tilemap bigger than the picture cache.** 4 layers of 400 x 400 tiles (6,400 x 6,400 px) cost 210 ms and 447 MB a still frame:
  each layer's bitmap is 164 MB, 4 of them are more than the 256 MB default cache, so every frame lays them again. 200 x 200 tiles costs 1.3 ms. Laying
  only the sparse part of an upper layer, or a bigger default budget on a machine with the memory, would fix it.
- **Pan and zoom on a very full page** (20,000 lines): about 85 ms a view, because each new view flattens every outline again.
  Electron pans a bitmap it already drew. Panning by a pure shift could reuse the flattened paths when the scale has not changed.
- **Exports of effects:** the CPU effect chain makes full-canvas float buffers per layer per effect (a 12 layer x 4 effect page at
  1280 x 720 allocates 1.4 GB a frame, 22 s of CPU for a 24 frame GIF) although the work itself is windowed to the ink. Cropping
  the picture to its ink window before the chain, aligned to the blur halving, would save most of it; kept out of this batch
  because it needs the pictures held to the render tolerance.
- **A chalk or charcoal line with a dry medium** was only measured through the grain-as-shapes path. The paper tooth
  path (GPU) was not part of this review.

## Not changed, and why

- **Idle redraws:** with a document open the window is not redrawn at rest (0 in 20 s, 40 ms CPU). The start screen redraws
  twice a second while the first-run hello is up (Quill's doze timer), about 3 ms a frame; no change.
- **The release profile** (no LTO, 16 codegen units) was not touched: rebuilds take 3 to 4 minutes on this machine and the
  gain could not be measured against the load.

Reproduce: `python3 native/scripts/perf-docs.py OUT`, then `native/target/release/examples/native-perf OUT/vec-stress.frameling all 5`
(build with `cargo build --release -p fl-render --example native-perf`), and `native/target/release/frameling OUT/vec-stress.frameling --perf`
or `--save-test out.frameling` inside `xvfb-run -a -s "-screen 0 1600x1000x24"`.
