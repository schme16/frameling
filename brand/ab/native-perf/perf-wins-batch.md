## 2026-12-03 (the native app: panning a drawing of bristle lines, and what a save leaves behind)

Two board tasks, one batch. Pixels are held fixed throughout: every change below hands back the same values a fresh computation would, so a hit in a cache is the answer the slow path would have given. Proof is at the end of each entry.

**Read the load first.** Machine load average was 1 to 3 for every number in the tables (the other agents were idle). Every "before" and "after" is a median of 3 runs taken one after the other on the same files, the before and after built from the same tree with only these changes apart. The GPU is an RTX 4080 Super; the app runs under xvfb. Two documents:

- `undo-test.frameling`: the user's own drawing, 1920 x 1080, 55 lines, most with a bristle tip, 26 of them with paper tooth (chalk and charcoal).
- `vec-stress`: 40 layers x 240 keys, 9,600 drawings, a 6.5 MB file (the same document as the fourth batch).

### 1. Panning while zoomed in: a copy of the whole drawing and three recomputations on every frame

- **The symptom:** panning at 4x over the drawing cost about 32 ms a frame in the native renderer (scene build 24 ms, card 7 ms), 51 ms a frame in the real app under xvfb. The task said "every pan step rebuilds the big paper tooth pictures". In the native app that is not what happens: the card draws chalk and charcoal lines from their dabs at the view they are at, and 1,500 chalk lines panned at 4x cost 1.7 ms a frame (1.0 ms to build, 0.65 ms on the card). What was slow was the **bristle-tipped lines that have no paper tooth**. Taking the 24 plain bristle lines out of the drawing on their own cost 23 ms a frame; the 26 tooth lines on their own cost 0.08 ms.
- **The cause, in four parts** (measured by timing each part inside the frame, 24 bristle lines, zoom 4):

| Part of a frame | Before |
|---|---|
| Swapping each tipped line for its shapes (a deep copy of every shape in the drawing) | 5.9 ms |
| Reading each of those shapes' points out of the document tree into typed structs | 3.8 ms |
| Stroking each shape's path into its outline (the line's own width) | 3.9 ms |
| The join-seam pass over every filled shape | 4.2 ms |
| Everything else (moving the pieces to the view, cutting curves, building the list) | about 5 ms |

  A bristle is a handful of filled and stroked paths. The shapes were kept between frames, but every frame still copied them into a new drawing, re-read them, and re-stroked them, none of which depends on where the view is.
- **The fix, two kept results** (nothing about the result changes):
  - *The drawing with its tips swapped is kept by its content* (128 bits of a hash over all of it, so a hit cannot be a stale one), as a shared copy (`Arc`). The same drawing gets the same copy back until it changes; a 48 MB budget, oldest out first, and a copy over half the budget is not kept. A side effect worth having: the copy is now the same object frame after frame, so what is keyed on its identity downstream can find it again (the card's part of the frame fell from 6 to 2 ms with no change of its own).
  - *A shape with a plain outline is drawn from what is kept of it*: its path (made once from the points, kept by what the points are) and its stroked outline (kept by the path, the line style and the scale it was stroked at). A pan does not change the scale, so it finds both. Only the matrix moves them. A dashed or headed line, or a shape that will not read, still goes the long way.
  - The seam pass now reads each fill's pieces on several threads when there are 32 fills or more, and joins them in the order the fills came, so the sort sees the same list. Small win (7.2 to 6.1 ms at 1x) and the same output.
- **Measured** (`pan-cost`, release build, 1400 x 900, the page slid from one corner to the other and back, 240 frames, median ms a frame; scene built plus the card finishing it):

| Zoom | Scene build before | Scene build after | Whole frame before | Whole frame after |
|---|---|---|---|---|
| 1x | 26.9 | 11.0 | 36.7 | 14.9 |
| 4x | 24.6 | 9.1 | 32.0 | 11.4 |
| 16x | 22.7 | 6.7 | 29.6 | 8.6 |

  In the real app (`FRAMELING_DAB_DEMO` sweep of the same pan, 120 frames, three runs each, all within 1 ms of each other):

| Zoom | App CPU a frame before | after | Scene build before | after | Wall a frame before | after |
|---|---|---|---|---|---|---|
| 2x | 26.9 | 12.8 | 22.7 | 8.7 | 51.5 | 36.3 |
| 4x | 25.5 | 10.0 | 21.3 | 6.3 | 50.6 | 34.4 |
| 8x | 25.9 | 9.5 | 21.7 | 5.8 | 51.7 | 34.1 |

  The wall time has a floor of about 26 ms under xvfb that no drawing can go under (an empty document panned the same way measures 26.0 ms), so the wall column understates the gain; the CPU and scene columns are what a real display would show.
- **Pixels:** 90 frames of the pan at 4x on `undo-test.frameling`, in both themes, full window screenshots from the before and the after binaries: 180 frames, largest difference in any channel 0, no differing values. `pan-cost` also keeps pictures along the pan (the card's, and the CPU's settled picture of the same view) for six documents at four zooms: byte-identical before and after. The whole native test suite (159 test binaries, including the golden renders, the seam tests and the posing tests) passes.
- **What would take it further:** the seam pass is now the biggest piece (4 to 6 ms at 1x). It works on view-space geometry matched on a grid of a thousandth of a pixel, so it cannot be moved by a pan without risking a different pixel; it would have to be made faster in place (the sort of about 10,000 pieces is 40% of it). The other "about 5 ms" is cutting curves into straight pieces at the view's own tolerance; cutting once in the shape's own space (as brush strokes already are) would change pixels at scales that are not whole numbers, so it was left.
- **Look here if:** your renderer swaps a styled object for its parts before drawing and does it again each frame, or turns a stroke into an outline each frame at an unchanged scale. The test is whether the work depends on where the view is: if not, keep the result by what the input is, not by the frame.

### 2. A save held every drawing as a tree until the file was written

- **The symptom:** saving the 9,600 drawing document took 220 to 245 ms for the second and third save (88 ms back before drawings were kept packed), peaked 45 to 130 MB above where opening peaked, and left about 330 to 360 MB resident afterwards, 250 to 290 MB more than before the save.
- **The cause, three things:**
  - Each drawing was opened, turned into its saved form (a tree), and kept, all 9,600 of them, until the whole document was written as text. The trees were far bigger than their text (about 10 times).
  - The saving threads opened every drawing through the shared cache of opened drawings, which also pushed out the drawings someone had been looking at (they are opened again on the next frame), and the cache's own size count is a quarter of the real size, so it held about 100 MB while saying 37.
  - Memory freed by one thread but made on another goes back to the system only when the thread that made it is asked to give it back. The pool of saving threads was never asked, and the piece cache for the next save held each squeezed piece in a block sized for four times as much, which pinned the allocator's pages.
- **The fix:**
  - Each drawing is written as its text (what doc.json holds for it) in the same job that opens it, and its tree is dropped at once. doc.json is made by joining those texts in order (the writer already did it in parallel stretches; it now copies the bytes it is given for a drawing it has text for). The text is the same bytes a single pass makes.
  - A pass that will not come back to a drawing (a save) opens it for itself and does not put it in the cache (`resolve_once`).
  - After a save of a document of packed drawings, the saving threads and the thread that saved give back what they freed; so does the idle trim when it lets go of 32 drawings or more. The kept pieces are copied to blocks of their own size.
- **Measured:**

| `vec-stress`, medians of 3 | Before | After |
|---|---|---|
| Save, first (cold) | 290 to 324 ms | 146 to 153 ms |
| Save, second and third | 220 to 245 ms | 74 to 80 ms (faster than the 88 ms of drawings never packed) |
| Most resident during open and 3 saves (the example, on mimalloc) | 555 to 648 MB | 490 MB (the open's own peak) |
| Resident after a save | 500 to 640 MB (326 to 360 once the one thread that asks has collected) | 145 to 170 MB (72 MB after the open) |
| **The real app**, `--save-test`: the worker | 318 ms | 161 ms |
| The real app, most resident | 887 MB | 776 MB |
| The real app, resident right after the save | 887 MB | 479 MB |

  `vec-big` (one frame, 20,000 lines): the most resident during a save 1,449 to 1,383 MB; the rest did not move (see below).
- **Same file:** the saved doc.json of `vec-stress` from the before app and the after app have the same md5 (6656a840abeff73ec40c409ff16e2e0b). All 231 golden files save to the same bytes packed or not (a test that was already there), and a new test saves a 150-drawing document packed and not and compares every entry.
- **Look here if:** you build a transformed copy of every part of a big document before writing it, or you read a big collection through a cache that your own save also fills. Write each part out and drop it; read for a one-off pass without going through the cache. And if your allocator keeps free pages per thread, say so to every thread after a big job.

### 3. The open's peak: 20 to 35 MB, and the rest is not done

- **Measured:** the text of doc.json (40 MB for `vec-stress`) is let go of as soon as it is read instead of at the end of the open. Peak while opening 510 to 490 MB in the example, 813 to 778 MB in the app (the app resting after the open: 384 to 374 MB).
- **Not done, and where the peak really is:** the file's text becomes a tree of 406 MB (460 resident after the parse, 498 after the repair, 511 after packing) before a single drawing is packed. Only reading one drawing at a time, repairing it and packing it, would bring the peak down to about the size of the text. It means the repairing step (`read_drawings`) working on one drawing with the warnings and the pictures kept apart, and a later pass for files from before drawing lineage working on packed drawings. The change is sound but not small; it wants its own round.
- **One more number:** a single 20,000 line drawing (`vec-big`) rests at 950 MB in the app, 600 MB above the empty app, because the drawing on screen is held as its tree. That is the next biggest thing on this list, and a different fix (the points of a line held as flat numbers in the tree).

### Not changed

- Chalk and charcoal lines on the card (the paper tooth path): already 1.7 ms a frame at 4x for 1,500 lines; nothing to fix.
- **Chalk-tipped lines without the paper tooth effect.** Taking the paper tooth off the 26 chalk lines of `undo-test.frameling` (so they are drawn as the many small shapes the grain is made of, the older path) makes a pan at 4x cost 283 ms a frame, before and after this batch alike (the 26 lines on their own). A chalk line with the paper tooth the chalk brush gives it is drawn on the card and costs nothing like that (0.08 ms for the same 26 lines), so a drawing made with the chalk brush as it comes is fine; a drawing whose lines lost or never had the tooth is not. It is the same kind of per-frame work as above on a bigger scale (every grain shape is moved and cut to the view every frame) and is the next thing to look at if that case matters.

Reproduce: `cargo build --release -p fl-render --examples` and `--features mimalloc --example open-peak`; then `native/target/release/examples/pan-cost doc.json card 1400x900 4 240 3 -` (the doc.json is the one inside the `.frameling` file), and `native/target/release/examples/open-peak doc.frameling both`. The real-app pan is `FRAMELING_DAB_DEMO` with `{"file": ..., "sweep": {"frames": 120, "zoom": [4,4], "pan": [0,0,-6800,-3770]}}` under `xvfb-run`; the save is `frameling doc.frameling --save-test out.frameling`.
