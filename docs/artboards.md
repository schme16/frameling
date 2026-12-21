# Artboards

Board task 14: "multiple nameable artboards (probably most useful for pixel artists, but have a think how it could be
done for animation too)".

An artboard is a named canvas inside one document, with its own size, background, place on the pasteboard and export
name. All artboards share the document's palette, swatches, symbol library, tileset, folders' look and fps. The code
is `fl-doc/src/boards/` (the model and the edits) and `fl-app/src/app/boards/` (the panel, the tool and the pasteboard); the A/B for animation is in `brand/ab/artboards/`.

## The format

Doc version stays 1. Two optional fields, so every older file opens unchanged, and a file without them is one
artboard (the document itself, at 0, 0, called "Artboard 1"):

| Field | Meaning |
|---|---|
| `doc.artboards` | `Artboard[]`, in list order (the panel, Play all and exports use this order). |
| `doc.activeArtboard` | The id of the open one. |
| `Artboard` | `{ id, name, x, y, exportName?, content? }`. `x`, `y` is its top-left on the pasteboard. |
| `Artboard.content` | `{ width, height, background, length, layers, clips, markers, flow?, audio?, guides?, inOut?, perspective? }`, only on the artboards that aren't open. |

**The open artboard's content is the document's own fields.** That one decision is what keeps the feature small and
safe: every tool, the timeline, onion skin, the renderer, undo and every exporter already work on `doc.layers`,
`doc.width` and so on, so they work on the open artboard without knowing artboards exist. Going to another artboard
swaps the two (`switchArtboard`): the open one's fields go into its `content`, the other's come out. The swap is a
*view* step (`update(..., { view: true })`): it dirties nothing, never shows in the History panel and Undo never stops on
it, but it stays in the stack so an earlier edit's patches still land on the artboard they were made on. Undo takes the
looks on top along with the edit before them; Redo puts the looks that came before an edit back first. A new look
clears Redo, since the steps waiting there were made on another artboard. Tests: `fl-doc/tests/artboards.rs`. Drawings stay in the shared `doc.drawings`, so pixels and shapes are never copied by a switch.

Content is measured from the artboard's own top-left, so a pixel drawing is exactly its artboard's art grid and
resizing one artboard never touches another's drawings.

Things that walk "every layer in the document" now include set-aside artboards: `pruneDrawings` (so drawings on other
artboards survive), `allLayerLists`/`symbolUsage` (so a symbol used only on another artboard isn't "unused") and
`anyLayer` (rig lookups).

In the `.frameling` zip, set-aside artboards' layers go through the same layer reader as the stage's; their sounds
are stored as `audio/<id>.<ext>` entries like the open one's. Reading repairs what it can: an unreadable artboard is
left out with a warning, and if no entry is marked open, the document's own content becomes an artboard so nothing
is lost (`fl-format/src/load.rs`, `fl-format/src/save.rs`, tests in `fl-format/tests/goldens.rs`).

## One stack of layers for every board (`doc.sharedLayers`)

Frames on boards share one layer stack, as in Aseprite: layers one way, frames the other. `doc.sharedLayers: true` (optional,
missing in every older file) makes `doc.layers` the stack for the whole drawing, and a closed board keeps only its own cels
on each layer, in `ArtboardContent.cels` (a map from layer id to `Cel[]`), with `content.layers` empty. The open board's cels
are in `doc.layers` as always. `takeContent` and `putContent` do the swap: `putContent` builds a new array of the document's
layers holding the board's cels, so layer identity and every layer setting stay the document's and only the drawing swaps.
`content_of` (`fl-doc/src/boards/mod.rs`) and `board_layers` (`fl-doc/src/symbols.rs`) give a closed board's layers as that same view, read only.

- Adding, renaming, hiding, locking, reordering a layer, its blend, effects and folders: free, there is one stack.
- Deleting a layer drops its cels from every board and duplicating copies them (with their own drawings) on every board
  (`fl-doc/src/edit_core.rs`). `prune_drawings` (`fl-doc/src/boards/mod.rs`) counts the cels in `content.cels`.
- In the file only `cels` is written for a closed board (no copies of the layers), read back through the same layer reader so a
  cel with a missing or wrong drawing is left out with the usual warning (`fl-format/src/load.rs`).
- Variations lean on `content.layers`, so they are off while shared (`whyNoVariation`, `makeVariation` returns null), and the reader
  ignores the flag when a board is a variation (the app never writes both).
- Sheets (a sprite per board) keep a stack per board. Converting frames on boards to a sheet gives each board its own copy.
- An older file with a stack per board is never rewritten on its own: `share_layers` (`fl-doc/src/boards/shared.rs`) merges the stacks
  by kind, name and pixel size, behind the choice `pixel.shareLayers` and the command **Put the frames on one stack of layers**;
  `unshare_layers` undoes it on purpose. Tests: `fl-doc/tests/artboards.rs`.

## Pixel art (built)

- **Artboard tool** (Shift+W): drag on the empty pasteboard to make one, drag one to move it (Shift keeps it level),
  drag its edges or corners to resize it (the drawing stays put), Alt+drag to copy. Pixel art snaps to whole art
  pixels. Clicking an artboard opens it.
- **Draw on whichever you click**: any drawing tool pressed on another artboard opens it first (a pointer-down hook in
  the canvas engine), and the view moves by the distance between them so nothing jumps. Each artboard remembers the
  frame and layer it was left on.
- **The pasteboard** shows the other artboards behind the open one at their own frames, each with its name above it
  (`fl-app/src/app/boards/underlay.rs`).
- **Artboards panel**: list with thumbnails, click to open, double-click the row to fill the window and double-click
  the name to rename it (the same as the Layers panel; the name stops the double-click reaching the row), a search
  box once there are more than six (Enter opens the first match; **Find an artboard by name** in the command palette
  puts the cursor in it, `fl-app/src/app/boards/panel.rs`), the open row kept in view, drag (or the arrows) to
  reorder, rename, duplicate (with its own copies of the drawings), delete (the last one stays). Below: name, export
  name, size and background (or see-through). Buttons: New artboard, Fit all, Play all in order, Export artboards,
  Line up.
- **Onion skin and timeline** belong to the open artboard (they read `doc.layers`), and follow you: a press with any
  tool but the view tools and the Artboard tool on another artboard, or on its name above it, opens it first
  (`fl-app/src/app/boards/tool.rs`, called when the pen goes down), so the timeline, stage and tool all switch
  together. There is one source of truth: the open artboard is the one with no `content` (`doc.activeArtboard` only
  says which when that is ambiguous), and everything else, the timeline included, reads the document's own fields.
- **View**: Zoom to artboard, Fit all artboards (Ctrl+Alt+0), next and previous (Alt+PageDown, Alt+PageUp).
- **Export** ("Artboards" under "What to export" in the Export window, greyed while there's only one; "Frames" is the
  open artboard, the usual export):
  - Each as its own file: every ticked artboard through the chosen format and settings, named by its export name,
    into a folder or one zip (asked the first time, then remembered: choice `artboards.exportAs`).
  - Packed onto one sheet (Sprite sheet format): every frame of every ticked artboard trimmed and packed on one
    picture, with a JSON atlas (hash style) whose animations are the artboards and their clips as "artboard/clip"
    (`fl-export/src/pack.rs`, pure and tested).

## Animation: two ways it could work

**A. Shots (scenes).** Each artboard is a mini document: its own layers, timeline and length. Shown side by side on
the pasteboard, switched from the Artboards panel. "Play all in order" plays them back to back; export one, some or
all, each its own file, or joined into one film.

**B. Variations.** Artboards share one timeline and one set of layers; each is a camera-like crop (16:9, square,
tall) or holds an alternative version of the same animation.

**Recommendation: A.** It's the same model pixel artists need (a sprite per artboard, each with its own frames), so
one feature serves both, and it's what a story told in shots needs: different lengths and different layers per shot.
B's real use, one animation delivered at several sizes, is better served later by export presets or the camera than
by artboards. A/B: `brand/ab/artboards/ab.png` and `ab.mp4` (A built, B mocked).

### What's built for A

- Switching is the same as for pixel art.
- **Play all in order** opens a player window: each shot at its own size, fitted, for its own length, with a strip of
  shots to jump between and a loop switch. It never changes the document.
- **Export "All in order, as one"** (video, animation and Sprite sheet formats) builds one document with `joinShots`: the shots end
  to end, each a clip named after it, markers and sounds moved along, a shot's own stage colour as a filled layer
  underneath when they differ, one merged camera layer (the plain view where a shot has none), and in-betweens cut at
  each shot's end. Shots of different sizes are fitted (below). With Sprite sheet the boards are the frames of ONE sprite
  (`film_of` in `fl-export/src/artboard_export.rs`): the clips are dropped so the engine data has a single animation, `default`, with every
  frame of every ticked board in list order, and the range is always the whole film. Tested per engine format in
  `fl-export/tests/exportcmds.rs` and `export_run.rs`; loading the files in the real engines has no native equivalent yet.
- **Export "Each as its own file"** gives a file per shot.

### Shots of different sizes

The picture is the first shot's size (`joinShots` takes a `size` to override). A shot of another size is placed in it
by **camera keys**, not by copying or scaling anything: the joined film's one camera layer gets, for that shot, the
view `{ x: width / 2, y: height / 2, zoom: k }` (the shot's own camera keys have their zoom multiplied by `k`, which
is exact because zoom is a ratio), so every exporter and the renderer handle it with no new code. `fl-doc/src/boards/fit.rs` is the
pure maths (`fit_placement`), and the choice `artboards.fit` (Preferences > Behaviour, and the Fit/Fill buttons in the
player and the Export row) says which:

- **Fit (bars)**, the default: `k` is the smaller ratio, so the whole shot shows, centred. The bars are a layer on top
  of the shot's layers, drawn in stage space where the camera will put the picture's edges (one drawing per
  distinct camera view, so a still shot has one), which also hides whatever hangs off the stage. Colour: the first
  shot's background by default, or black or white (choice `artboards.barColor`); no bars if it is see-through.
- **Fill (crop)**: `k` is the larger ratio, no bars, the overhang is cropped.

A shot the same size as the picture is untouched, and if no shot differs and none has a camera, no camera layer is
added (the join is exactly as before). A shot's depth (parallax) layers scale by `k` to the power of their factor
under a camera, so on a fitted shot they sit a little off the plain fit; rarely visible. Play all in order uses the
same maths on its canvas. Each-as-its-own-file and the atlas never fit: every artboard keeps its size.

Checked by `fl-doc/tests/artboards.rs` and the picture goldens (the pixel colours of the bars, the crop and the hidden overhang have no native end to end check yet).

### Not done yet / later

- When exporting several, the Export dialog's own summary line and "A clip" still describe the open artboard (the
  Artboards row gives the joined total).
- A picture size other than the first shot's (the code takes one; there is no control for it yet).
- Transitions between shots, and a storyboard view of all shots as a strip.

## Variations (linked copies)

Built (board task `variations-linked`). B above, done properly: a **variation** is an artboard that follows another
artboard (its **original**) and stores only what it changes. The code is `fl-doc/src/variations.rs` (pure),
`fl-format/src/load/variations.rs` and `fl-format/src/variations.rs` (file reading, saving), `fl-doc/src/boards/variation_ops.rs` (store actions),
`fl-app/src/app/boards/panel.rs` (the panel part), tests in `fl-doc/tests/settle_variations.rs`. The file
format is in `docs/format.md` ("Variations").

**How it fits the one decision above** (the open artboard's content is the document's own fields): a variation is
edited like any artboard, and two directions of bookkeeping keep it linked, done by `settleVariations` which the
store runs after every change, **inside the same undo step** (the settlers in `fl-doc/src/settle/`):

- The **open** variation's overrides are worked out again from what is on the stage, against its original
  (`diffContent`). Nothing in the tools knows about it: draw, recolour, move a key, hide a layer, and the overrides
  follow.
- A variation that is **not open** gets its `content` worked out from its original and its overrides
  (`resolveContent`), so the pasteboard, thumbnails, Play all and every exporter read it like any artboard. Editing the
  original therefore flows into it, except where it overrides.

Both are cheap: resolving and diffing keep unchanged layers, keys and shapes as the very same objects (memoised), and
the store skips it entirely in a document with no variations. The settler is also **incremental**: the store hands it
the change's immer patches (`SettleContext`), and `touchOf` reads from them which drawings were written, whether the open
artboard's own fields or key lists changed, and which set-aside artboards' content changed. A variation whose original
did not change and that nobody wrote a drawing of is not looked at; a drawing-only edit re-diffs just the touched
drawings (`IncrementalDiff`) or re-resolves just the touched ones (`IncrementalResolve`); an edit that touches key lists
or anything unclear (the whole `drawings` table, the artboard list) does the full pass. On a 9,600-key document
(40 layers x 240 keys, one drawing per key) the settling now costs about 0.03 ms. What is left per edit is copying the `drawings` table (the numbers were printed by a TypeScript perf test; no native equivalent yet). A variation that is **not open** keeps a copy only of the drawings it overrides, so the table is
at most twice the original's however many variations there are: editing a drawing of the original went from 16 ms
(one variation) and 55 ms (four) to 2 ms in both.

**Own drawings.** The **open** variation's keys all point at its own drawings in `doc.drawings`,
`<original id>~<artboard id>`, which are the original's object with a different `id` until an edit replaces it (immer
copies on write, so the original is never touched, and a tool that writes `doc.drawings[drawing.id]` lands on the
right one). A variation that is **closed** points a key at its own copy only when it overrides that drawing; every other
key points straight at the original's drawing, so the original's edits reach it with no work and no table entry
(`resolveContent` with `all` false, the default). Opening one (any `switchArtboard`, or a file that was saved on a
variation) makes the settler give every key its copy (`openAliasing`; a few tens of milliseconds for 9,600 keys, one
immer patch per copy), and closing it drops the copies nobody overrides. A vector recolour is stored
as shape property patches (so geometry edits to the original still arrive); a pixel or tile edit makes the variation's
drawing for that key its own (`replaced`) and tools work on the whole drawing in memory. **In a file** such a drawing is
saved as what changed (`variation_diffs` in `fl-format/src/save.rs`): the changed pixels as a few small PNG rectangles
(`pixels/diff_<id>.png`; `changedRects` finds them: changes close together share a rectangle, far apart ones get their
own, joined while that is cheaper than another zip entry and capped at 8; one rectangle is `DrawingOverride.diff.rect`,
several are `diff.rects`), or the changed tile slots as pairs (`diff.cells`); when the changes cover most of the
drawing it is stored whole as before. Two scars in opposite corners of a 64 x 64 key are two tiny PNGs, where one
bounding rectangle would have covered most of the picture and been stored whole. On opening, `applyDiffs` rebuilds the whole drawing
from the original's. A 60-frame 64 x 64 pixel animation with a small scar painted on every key adds about 15 KB to a
600 KB file (it added 606 KB before).

**Actions** (`fl-doc/src/boards/variation_ops.rs`, each one undo step): `make_variation` (also from a variation: same changes, same
original), `setVariationSize` (square, wide, tall or any size; the original is framed by a camera: its own camera keys
are zoomed, or a "Framing" layer is added; Fill or Fit, the choice `variations.frame`), `resetDifference` (one
item), `resetVariation` (all), `detachVariation` (a plain artboard keeping what it shows), `changeVariation` (for code
that edits a set-aside variation, which would otherwise be overwritten by the next resolve). `listDifferences` is what
the panel shows: grouped by layer, a recolour across many keys on one line, each with where to jump and how to reset.

**Sound and palette** are overridable. Sound is a list override like layers (`overrides.audio`: a clip's volume, mute,
start and name as patches, clips left out, clips added, with their bytes in the zip beside the others). The palette is
overridden per colour (`overrides.palette`, `fl-doc/src/variations.rs`): a list of `{ from, to }`, `from` being
the colour in the original's palette. `docPalette(doc)` gives the open variation's (the original's with the changes on),
the palette panel and pixel commands write it through `setVariationPalette` (only colour edits; adding, removing and
moving colours is the original's and is refused with a note), and `artboardDoc` gives the variation its palette for
export. The pixels follow the same list: a variation shows the original's pixel drawings with the swaps made
(`recolourDrawing`), so a recolour stores no pixels, a drawing only becomes `replaced` when painted in. Colours the
original adds, removes or moves flow through; when the original recolours a colour the variation changed, the settler
re-points the change to the new colour (`paletteRenames`), so it stays the variation's own. Files from before (a whole
palette) are turned into changes when read (`migrateLegacy`).

**Limits, on purpose.** Symbols, tiles, swatches and layer folders are shared with the original, and the shared palette
can only be changed from the original. A change that writes any of them while a variation is open is **refused whole**
by a store guard (`guard_variations` in `fl-doc/src/variations.rs`, with the sentence "Swatches are shared with the original.
Change them there, or detach this variation."), so nothing is lost or leaks into the original. The one exception is
**adding** swatches: they are shared and harmless, so a change whose swatches are the old ones with more at the end
goes through (renaming, recolouring, removing or reordering one is still refused). Opening a symbol or a
tile for editing is refused up front the same way (`sharedEditNote`). Detaching a variation with its own palette
keeps its pixels' colours, but the palette list goes back to the shared one. A size override frames the picture with a camera at the moment it is set; if the
original is resized later, the variation's zoom is not recomputed (it is an override). Deleting an original turns
its variations into plain artboards; duplicating a variation makes a plain copy.

**Bones.** Layer ids repeat across an original and its variations, so `any_layer` in `fl-doc/src/rig.rs` looks for the
bones layer a layer is attached to in that layer's own list first (`bindRig` passes the layer); without that, a closed
variation read through the whole document found the original's skeleton. Poses, bones, attachments and weights made in a
variation are overrides like any layer or drawing property (`fl-doc/tests/settle_variations.rs`).

**Looking through the camera** is remembered per artboard (`fl-app/src/app/camera/mod.rs`), so making a square variation turns it on for that variation only. The choices are kept in the
view settings (saved with the other view settings under document id and
artboard id, so they survive a restart on this machine; the newest 300 are kept, older saves without it open with none
chosen). They are not stored in the `.frameling` file.

**Export.** Nothing special: an exporter asks `artboardDoc(root, id)`, which returns the resolved variation. "Each as
its own file", "all in order, as one" and the atlas therefore work, and the Export dialog's **This artboard and its
variations** ticks the family.

## Pixel sprites: the four ways

A pixel sprite is built one of four ways: **one picture**, **an animation** (frames on the timeline), **frames on
boards** (one artboard per frame, played in order) or **sprites on a sheet** (one artboard per sprite). The file may say
which in `doc.sprite.way`; when it does not, or no longer matches (a "picture" that now has two frames), `wayOf` works
it out (`infer_way` in `fl-doc/src/boards/way.rs`). Conversions are plain functions on a document, one undo step each: `frames_to_boards` (each
frame of a one-board sprite becomes a board named Frame 1, Frame 2..., with its own copy of the drawings; clips are not
kept), `boards_to_frames` (boards of one size, layers matched by name, end to end on one timeline, a clip per board for a
sheet; variations, differing sizes and non-pixel layers are refused with the reason). Frames on boards and sprites on a
sheet swap by changing the label only. Export starts on the way: frames on boards as "all in order, as one", a sheet as
"packed onto one sheet" (`fl-export/src/artboard_export.rs`), and Quill's sentence at the top of the Sprite sheet options follows
the mode that is picked.

## The panel and the Layers panel's list

The Layers panel's rows are `PieceRow` (`fl-app/src/app/timeline/piece_row.rs`: grip, picture, name, buttons, the ... menu,
drag marks, keys), drawn by `fl-app/src/app/timeline/layers.rs`. The Artboards panel (`fl-app/src/app/boards/panel.rs`) doesn't
use the shared row yet (it did in the TypeScript app): it draws its own rows with the thumbnail, the size in the row, the variation
tag and indent, and the menu's Zoom to and variation items.
