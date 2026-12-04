_Names of files, scripts and commands below are as of the date of each batch, before the Electron app was retired on 4 Dec 2026 (git history at `36ea6fc3`)._

## 2026-12-02, second batch (the native app: what the first review left slow)

The first review (batch one, same date) listed five things still slow. This batch takes each of them, measured before and after.
Four are fixed or improved; the fifth (memory on open) is measured properly and comes with a design for a board decision, because
the only big cut changes the document type.

**Read the load first.** The machine was shared with other agents the whole time (load average 20 to 270 while these ran), so every
row says the load it was taken at, and the work is counted as well as timed (allocations, MB allocated), because those do not move
with the load. Where the wall clock was too noisy, the same run is given with one thread (`RAYON_NUM_THREADS=1`), which is steadier.
"Before" is the first review's own binary, run back to back with "after" on the same document. Medians of 5.

Every picture below was checked: drawn before and after, the PNGs compared byte for byte (or, where said, difference counted). All
goldens and the whole native test suite pass.

### 1. A tilemap bigger than the cache: no longer laid again every frame

- **The symptom:** 4 layers of 400 x 400 tiles (6,400 x 6,400 px) on a window view cost 210 to 360 ms and 440 MB for one still frame.
  Each layer is 16 blocks of 16 MB; all 64 are 1 GB, the cache keeps 256 MB, and the cache drops the oldest first, which is always the
  next one wanted, so not one block was ever found again.
- **Two causes, two fixes.**
  - *The cache lost every block.* What the last frame drew is now kept even past the budget, up to three budgets' worth, and given
    back at the next trim once a frame no longer draws it (and straight away when an export ends). A frame that draws less than the
    budget behaves as before.
  - *Laying a block was slow.* Tiles are now copied across with whole numbers (every pixel's middle lands in the middle of a source
    pixel, so it is the same answer as the general version), a strip of tile rows to a thread, rows copied whole when the turn
    leaves rows as rows. A block with nothing in it that shows (empty cells, tiles with nothing painted) is not laid at all.
- **Measured** (tiles-big, 860 x 578 window, whole map in view):

| What | Before | After | Load |
|---|---|---|---|
| One held frame, wall | 232 ms | 7.4 ms | 229 / 218 |
| One held frame, one thread | 222 ms | 8.6 ms | 183 |
| One held frame, MB allocated | 440 | 0.1 | |
| Pan and zoom, 20 views | 4,502 ms | 143 ms | 169 / 160 |
| Pan and zoom, 20 views, one thread | 5,702 ms | 126 ms | 230 |
| Export frame 6,400 x 6,400 (scene and CPU) | 955 ms, 1,389 MB allocated | 498 ms, 945 MB | 160 |
| tiles-mid (3,200 x 3,200) pan and zoom, one thread | 2,323 ms | 548 ms | 268 |

- **Memory:** the whole map's bitmaps stay resident while it is on screen (676 MB for this extreme map, the same the frame itself
  needs). That is the price of not laying them again; the **kept drawings** setting (Small, Usual, Large, Huge) scales what is kept, and a smaller one keeps proportionally less.
- **What this does not do:** a map this big, zoomed far out, still lays and uploads every pixel of every tile although the screen
  shows a hundredth of them. Laying a coarser picture for a far zoom-out would change the pixels (the sampling is nearest), so it was
  left alone. The design that would fix it exactly is a board decision: lay only the source pixels the view can read, a pixel either
  side of each (cheap, exact, but the bitmap stays full size on the card).
- **Look here if:** a cache holds the answer to every frame but the budget is smaller than one frame's answers. Recency alone then
  throws all of it away.

### 2. Effects exports: no more full-canvas float pictures

- **The symptom:** a 12 layer x 4 effect page at 1,280 x 720 allocated 1.4 GB a frame, because every effect worked on, and made, a
  full canvas of four floats a pixel although its ink was a few hundred pixels across.
- **The fix:** a picture in the effect chain keeps only the rectangle that has ink, and every pixel outside it is see-through
  (which is exactly what it was). The conversion from bytes, the scan for ink, every step's output and the conversion back all work
  on that rectangle. The steps themselves were already windowed; they simply stopped allocating the rest. The blur still starts its
  window on a multiple of its halving, so every pixel stands for the same big ones as before.
- **Measured** (fx-heavy, 12 layers x 4 effects, 1,280 x 720):

| What | Before | After | Load |
|---|---|---|---|
| Export frame, wall | 422 ms | 246 ms | 270 |
| Export frame, one thread | 519 ms | 316 ms | 270 |
| MB allocated a frame | 1,426 | 478 | |

- The 478 MB left is the 13 full-size pictures the passes draw and read back as bytes, and the blur's own windows.
- **Pictures:** frames 0, 5, 13 and 22 at scales 1 and 0.6: byte identical. A new test runs six chains (blur, glow, shadow with
  fractional offsets, outline, adjust, pixelate, wave, fringe, motion blur, vignette, grain) on pictures with ink in the middle, at a
  corner, touching every edge and none, and holds `apply` to the same bytes as running the whole picture a step at a time.
- **Look here if:** `Img::new(w, h)` for a canvas inside something that only changes a part of it.

### 3. Pan and zoom on a very full page

- **The symptom:** every new view cut every brush outline into straight pieces again (about 33 allocations and 37 KB a stroke), and
  put every stroke's path for that view in the cache, where nothing ever found it again.
- **Two fixes.**
  - *Cut once in the outline's own space.* The pieces are cut fine enough for the view's scale taken up to the next quarter of an
    octave, kept, and each new view only moves them. A pan reuses them, and so does a zoom of a few per cent. At 1, 2, 4 and 0.5 (the
    scales exports use most) the cut is exactly what the view would make, so those pictures are unchanged.
  - *Keep a stroke's path in a view only once the view has held for a frame.* A view that is moving writes nothing to the cache; the
    still frame after it fills it once.
- **Measured** (vec-big: 20,000 lines on a 1,280 x 720 page, 20 views, 15,500 strokes visible a view):

| What | Before | After | Load |
|---|---|---|---|
| Pan and zoom, one thread | 4,787 ms | 2,693 ms | 263 / 211 |
| Allocations, 20 views | 10.2 M | 2.4 M | |
| MB allocated, 20 views | 11,464 | 4,039 | |
| Pan and zoom, all threads, wall | 1,292 ms | 1,205 ms | 188 / 186 |
| Pan and zoom, all threads, CPU | 8,665 ms | 6,460 ms | |
| One held frame | 30 ms | 30 ms | |

  The wall clock on all threads barely moved here: with the cutting gone, what is left per stroke (reading the stroke to key it,
  moving 300 pieces, building the op) is the same on every thread, and the machine had none to spare. On an idle machine this should
  show more than it did here; it was not possible to get one.
- **Pictures:** at scales that are not a step (0.6, 2.5) the cut is a little finer than the view needs, so the edges can differ. Counted on four of the
  heavy documents at scales 0.6 and 2.5: at most 9 of 255 on any pixel, on 0.03 to 1.7 per cent of pixels, none over 9, mean 0.0003
  to 0.014. At scale 1 every picture is byte identical. Both the old and the new cut are within the 0.03 pixel flatten tolerance of
  the true curve.
- **What would take it further:** the 13 KB path a stroke carries in the scene is a copy moved into the view. An op that carried the
  cut outline and a matrix (so nothing is copied per view) is a change to the scene's `Fill` op that every back end reads; it is
  written up in the open items as a board decision.

### 4. Save, end to end

- **The symptom:** 3.3 s end to end on the 40 layer x 240 key document, 2.4 s of it the slices that copy the document for the
  worker, one slice a frame of 3 ms.
- **What the copy really costs:** all of it in one go is 360 to 420 ms of work (3.6 M allocations), so a slice a frame at 3 ms is
  mostly waiting for frames, not copying.
- **The fix:** when nobody has touched the window for half a second, a slice is 12 ms; the first key, click, scroll or move of the
  pointer takes the next frame back to 3 ms. A save started with the keyboard or the menu is therefore as gentle as before for its
  first half second and quick after it.
- **Measured** (`--save-test`, the real app under xvfb, so every frame is a software one; load 35):

| What | Before | After |
|---|---|---|
| End to end, three runs | 3,074 / 2,940 / 3,795 ms | 1,973 / 1,967 / 3,329 ms |
| Slices on the window thread | 53 to 57 | 19 to 21 |
| Longest slice | 3.0 ms | 12.1 ms |
| Worker | 959 ms | 953 ms |
| Frames while saving over 20 ms | 1 to 2 | 13 to 24 (only the idle ones) |

  The frames over 20 ms are the 12 ms slice on top of a software frame that is already 10 to 20 ms in xvfb; on a card the frame
  is a few milliseconds, so the same slice fits in one.
- **Not done, and why:** sharing the document with the worker instead of copying it needs a document that can be cloned for the price
  of a pointer. The document is a `serde_json::Value`, which cannot. That is the same change that cuts memory (item 5), so it is
  there.

### 5. Opening: where the memory really goes

**A correction first.** The 940 MB in batch one was the bench holding two trees at once (each open ran with the last result still
alive). Opened once, the 6.5 MB, 9,600 drawing document is **493 MB resident, 532 MB at its peak**, and the app with it is about
750 MB because the app alone is 264 MB. The bench now says `peak` (the kernel's high-water mark) beside `rss` so this cannot
happen again, and `native-perf <doc> shape` prints the breakdown below.

- **Where it goes** (the file is 6.5 MB zipped, 39.7 MB of JSON): a `serde_json::Value` is **72 bytes** because the map keeps its
  keys in file order (`preserve_order`, needed so a saved file's fields come out where the TypeScript puts them), and every number,
  string, array element and map value takes one. The tree has 672,000 maps with 2,055,000 entries, 1,507,000 numbers and 404,000
  array elements. Counted by the bench: about 213 MB of map entries (an 8 byte hash, a 24 byte key and a 72 byte value slot each),
  66 MB of heap blocks for the keys (`x`, `y`, `p`, each its own allocation), 47 MB of hash tables, 29 MB of array elements; the
  other 130 MB or so is the allocator's slack. Most of it is the points: `x` and `y` of 576,000 of them, 230,000 pressures and
  115,000 pairs of `c1` and `c2` handles.
- **Tried, and ruled out as the memory fix:** a different global allocator. With `mimalloc` the resident size is the same (499 MB)
  because the bytes are real, not allocator waste. It does cut time, though: open **570 to 352 ms** and the whole-document clone
  **360 to 211 ms** (load 200, back to back, three runs each); save, scene and zoom did not move. It is one line and one dependency,
  so it is offered below rather than slipped in.
- **No change made to the document type**, because every way to a big cut touches what the rest of the code sees:

| Option | Memory for this document | Cost |
|---|---|---|
| Drop `preserve_order` (a `Value` becomes 32 bytes) | 490 to about 230 MB | saved files' field order changes; needs the order put back on save from a table |
| Keep each drawing as its zipped text until a frame or an edit needs it | 490 to about 120 MB, open 570 to about 150 ms | 382 places in 135 files read `["drawings"]`; they would go through one `store.drawing(id)` |
| A compact tree of our own (interned keys, 16 byte nodes, numbers inline) with `Value`'s read API | 490 to about 190 MB | the whole code base reads `Value`; a conversion at the edges first, then migrate |
| `mimalloc` as the global allocator | same memory, open and clone about 40 per cent quicker | one dependency (a C build on three systems) |

  The second row is also the way to a cheap save: a drawing held as one shared, unchanging block can be handed to the worker by
  pointer, so the copy for a save becomes a copy of the list of drawings, not of their points.
  **Recommendation:** `mimalloc` now (it is the one that fits an afternoon), then the drawing accessor, which pays for itself three
  times (memory, open, save).

### New measuring hooks that stay

- `native-perf <doc> clone` (the whole-document copy a save makes), `native-perf <doc> shape` (the tree broken down by kind and by
  key), a `peak` column beside `rss`, and `NATIVE_PERF_BUDGET_MB=<n>` to see what a bigger picture cache would buy
  (`tiles-big` held frame: 52 ms at 256 MB, 9 ms at 2 GB, before the working-set change).

### What this batch did not change

- **Idle redraws, the release profile, a chalk line's paper tooth on the card:** as in batch one.
- **The scene op that carries a path per view** (item 3) and **a far zoom-out of a huge tilemap** (item 1): both need a decision,
  written up above.

Reproduce: `python3 native/scripts/perf-docs.py OUT`, then `native/target/release/examples/native-perf OUT/tiles-big.frameling all 5`
(build with `cargo build --release -p fl-render --example native-perf`); add `RAYON_NUM_THREADS=1` for the steady number. The save
runs with `native/target/release/frameling OUT/vec-stress.frameling --save-test out.frameling` inside
`xvfb-run -a -s "-screen 0 1600x1000x24"`.
