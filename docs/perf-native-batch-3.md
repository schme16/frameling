_Names of files, scripts and commands below are as of the date of each batch, before the Electron app was retired on 4 Dec 2026 (git history at `36ea6fc3`)._

## 2026-12-02, third batch (the native app: what a save does again after a small change)

The user chose to measure native's save before deciding anything about the parked "reuse drawing text" option. This batch is that
measurement, and the three things it showed were being made again for nothing. Two are fixed; the third (the text of each vector
drawing) is still written afresh every time, on purpose, and the number for it is below so the decision has something to stand on.

**Read the load first.** The machine was shared with other agents the whole time. Every table says the load average it was taken at, and
the CPU time is given beside the wall time because it holds still when the wall clock doesn't. Medians of 3, "before" and "after" run
back to back on the same document with the same bench (`native-perf <doc> save-again`, new this batch).

### What a second save does again (the measurement)

The bench saves a document, moves one point of one stroke (or flips one pixel of one picture), and saves again, then compares the two
saves entry by entry. Before this batch the second save was the first save over again:

| Document | What changed | Entries in the file | Made again | Same bytes as the first save |
|---|---|---|---|---|
| vec-stress (40 layers x 240 keys) | one point | 1 (`doc.json`, 27.7 MB of text, 6.1 MB squeezed) | all of it | all but a few bytes of the text; the entry is one block |
| vec-big (20,000 lines on a page) | one point | 1 (18.1 MB of text, 5.0 MB squeezed) | all of it | same |
| pix-stress (2000 x 2000, 100 frames) | one pixel | 102 (100 PNGs, 1.05 MB) | all 100 PNGs, 527 MB allocated trimming and encoding them | 101 of 102 entries |
| layers-300, tips-mixed | one point | 1 | all of it | same |

- **Pictures** (the PNG of each pixel frame) were cut to their painted part and encoded again on every save, 99% of them for no reason.
- **The squeeze of `doc.json`** is most of a vector save and is one entry, so "copy the unchanged entries" has nothing to copy: the one
  entry changes whenever anything does. The cost has to be cut inside the entry.
- **Embedded pictures and sounds** are copied into the zip as they are (stored, no squeezing, just a CRC), so there is nothing to reuse:
  not measured separately because there is nothing in them that is worked out.

### 1. A pixel frame's picture, kept by the block it was made from

- **The cause:** each save trimmed every pixel drawing to its painted part and encoded it as a PNG again (525 MB of allocation and
  about 400 ms for 100 frames of 800 x 800), although a pixel block is never changed once it is in the document: an edit makes a new one.
- **The fix:** the trimmed box and the PNG are kept, keyed by the address of the block (held as a weak link, so the cache never keeps
  pixels alive and a new block can't be mistaken for an old one) and the drawing's size and place. A hit gives exactly what a fresh save
  would have made, because it is the same function on the same bytes. Undo gets its old picture back for free. The first save does the
  pictures on several cores at once as well.
- **Also:** the copy a save works from used to copy every pixel block bigger than 2 MB, a piece a frame. A block can't change, so it
  hands over the block itself now, which is also what lets the save above recognise it.
- **Measured** (pix-stress, one pixel changed):

| What | Before | After | Load |
|---|---|---|---|
| First save, wall | 405 ms | 56 ms | 17 |
| Save after the change, wall | 411 ms | 4.7 ms | 17 |
| Save after the change, CPU | 411 ms | 6.4 ms | 17 |
| Save after the change, MB allocated | 527 | 3.5 | |

- **Look here if:** you encode images on save and the source pixels are immutable (or copy-on-write). Key the encoded result by the
  buffer's identity, not its content, and the check costs nothing.

### 2. A long entry squeezed in pieces, and the pieces seen last time not squeezed again

- **The cause:** `doc.json` of a big vector drawing is 18 to 28 MB of text and squeezing it (deflate level 6, one thread) took 430 to
  630 ms every save, 60% of the whole save. The file is one zip entry, so there is no unchanged entry to copy.
- **The fix:** cut the entry into pieces of about 256 KB where its own bytes say to (a rolling hash of the 64 bytes before the cut, so
  changing a number moves only the cut next to it, and never under 64 KB or over 1 MB), squeeze each piece on its own with a flush to a
  byte boundary, and join them with an empty final block into one deflate stream. Every reader opens it as it opens any deflate (the zip
  crate and the TypeScript loader both do: tested). Each piece is kept under its bytes (two 64-bit hashes, its length and its
  CRC must all agree), so a piece that comes round again is not squeezed again, and the new ones are squeezed on several cores. The zip
  is written by a small writer of our own (a zip is a few headers around the data), which is what let the squeezed stream go in whole;
  a file that would need Zip64 is written the long way as before.
- **The price:** each piece starts without the 32 KB of window a whole-file squeeze would have had, so the file is a little bigger:
  vec-stress 6,073 to 6,117 KB (+0.7%), vec-big 4,998 to 5,032 KB (+0.7%), layers-300 404 to 411 KB (+1.7%), tips-mixed 718 to 721 KB
  (+0.4%). (A preset window would give that back, but the pure-Rust deflate in use has no way to set one.)
- **Look here if:** your save squeezes one big blob. Cutting by content (not by size) is what lets an edit leave the other pieces
  alone: cutting every 256 KB would move every piece after the edit.

### 3. The writing of the text, on a few cores

- **The cause:** after the squeeze, the rest of a vector save was building each drawing's saved form (packing its points) and writing the
  whole document as text, one drawing after another on one thread: about 120 to 240 ms and 140 to 260 ms for vec-stress.
- **The fix:** drawings are packed on several cores, and `doc.json` is written in stretches of 64 drawings on several cores and joined
  with the same commas and colons (every value goes through the same writer, so the text is the bytes a single pass writes; every save
  golden still matches today's TypeScript byte for byte, and a new test checks the stretches against one pass).
- **A save takes a part of the machine, not all of it:** all of this runs on its own pool of half the cores (two to eight), so a save is
  a short burst on some cores and leaves the rest to the window.

### Measured, all of it together

Save as the worker does it (pack the entries, then squeeze and write the zip), release build, the same document before and after.

| Document (what changed) | | Before | After | Load |
|---|---|---|---|---|
| vec-stress (one point) | first save, wall | 933 ms | 222 ms | 13 to 16 |
| | save after the change, wall | 911 ms | 147 ms | |
| | save after the change, CPU | 911 ms | 526 ms | |
| vec-big (one point) | first save, wall | 526 ms | 218 ms | 16 to 60 |
| | save after the change, wall | 515 ms | 145 ms | |
| | save after the change, CPU | 515 ms | 149 ms | |
| pix-stress (one pixel) | first save, wall | 405 ms | 56 ms | 17 to 18 |
| | save after the change, wall | 411 ms | 4.7 ms | |
| layers-300 (one point) | first save, wall | 70 ms | 28 ms | 71 to 83 |
| | save after the change, wall | 68 ms | 16 ms | |
| tips-mixed (one point) | first save, wall | 72 ms | 36 ms | 83 |
| | save after the change, wall | 72 ms | 15 ms | |

- **The first save uses more CPU than before** (vec-stress 932 to 1,108 ms of CPU across the threads) because the same work is spread
  over cores with some overhead; the wall time is a quarter. The save after the change uses about half the CPU.
- **After one moved point, 1 of the 89 pieces of `doc.json` was squeezed again; after one flipped pixel, 1 of the 101 pictures was
  made again** (the bench says so under "kept after save 1").
- **Memory:** the bench's peak resident memory on vec-stress went 1,240 to 1,309 MB (+6%: the drawings are packed ahead of the loop and
  the text is written in stretches before it is joined). What the saves keep (pictures and squeezed pieces) is about the size of the
  file, only for the last few saves, and never over 256 MB; it goes when the drawing does.
- **Not in these numbers:** the little preview picture a save renders and the undo steps it writes into the file (both in the app's save
  only, the bench calls the file writer directly), and the window thread's slices that copy the document for the worker (the app
  measures those with `--save-test`; not re-run for this batch).

### 4. A lookup that was a search

- Each entry added to the file looked through all the entries already there to see if the name was taken, so a drawing with thousands
  of pictures did thousands of times thousands of comparisons. It is an index by name now. Not measured on its own (the 100 frame
  document is too small to show it).
- **Look here if:** you build a list and check for duplicates by scanning it.

### What this batch did not change

- **The text of each vector drawing is still written afresh on every save.** In vec-stress, after the above, writing the text is most of
  what is left of a save (101 ms of 125 ms in the last run, the squeeze and write 24 ms). The parked option (reuse an unchanged drawing's text, as autosave does in the
  Electron app) would cut most of it, at the price of the promise that a saved file is exact even if something changed a drawing in
  place. The decision is still the user's, and it is still parked.
- **The document type** is untouched (that waits on the memory decision).

### Reproduce

`python3 native/scripts/perf-docs.py OUT`, then `cargo build --release -p fl-render --example native-perf` and
`native/target/release/examples/native-perf OUT/vec-stress.frameling save-again 3`. It prints save 1 (nothing kept) and save 2 (after
the change) split into pack and zip, the file size, how many pictures and pieces were kept and made new, and which entries differ.
The tests that hold it: `cargo test -p fl-format` (the save goldens, `tests/reuse.rs`, the unit tests in `reuse.rs` and `save.rs`) and
`npx vitest run test/native/saved-by-rust.test.ts` (today's TypeScript loader opening the files saved from kept pieces and pictures).
