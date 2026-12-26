# The .frameling format

The types are in `native/crates/fl-format/src/types/` (`doc.rs`, `layer.rs`, `drawing.rs`, `shape.rs`, `anim.rs`). They
are the contract the canvas, tools, timeline, exports and files all build on, and `fl-format` is meant to be the shared
format crate Interactives reads, so it has no window or GPU code. Reading the file is `fl-format/src/load.rs` (and
`load/`), writing it is `fl-format/src/save.rs` (pure bytes in and out, so the tests and `fl-mascot` use them unchanged).

Units: positions are document pixels, origin top left, the stage is `width` x `height`. Time is whole frames at
`fps`, frame 0 first. Colours are CSS hex strings (`#rrggbb` or `#rrggbbaa`). Angles are degrees, positive clockwise
on screen.

## The file

A `.frameling` file is a zip (fflate) with:

| Entry | What it is |
|---|---|
| `manifest.json` | `{format: 'frameling', version, app, created, name}`. `app` is the app version that saved it, `created` the ISO time the file was first saved: a save over a drawing's own file keeps it (`created_of` in `fl-app/src/app/files/saver.rs`), and the same time goes on every entry of the zip. |
| `doc.json` | The `Doc`, with binary parts swapped for entry names (below). |
| `pixels/<id>.png` | One PNG per pixel drawing. `doc.json` holds the entry name in `pixels` instead of the bytes. |
| `audio/<id>.<ext>` | One entry per sound clip (stored, not compressed). `doc.json` holds the entry name in `data`. |
| `pictures/<id>.<ext>` | One entry per reference picture a layer still shows (`jpg` or `png`, stored as it came). `doc.json` holds the entry name in `data`. Pictures no layer shows are not written. |
| `preview.png` | A small picture of the first frame (the first that isn't empty), longest side 160 px or less, a few KB, with the drawing's background behind it (see-through where it has none). Stored, not compressed. Written on Save (`preview_png` in `fl-app/src/app/files/saver.rs`) for lists of files (Open recent, the welcome sheet); read without reading the rest of the zip (`embedded_preview` in `fl-app/src/app/files/pictures.rs`). Optional: a file from an older Frameling has none, a build that doesn't know the entry skips it, and the document never reads it. |

Tilemap drawings store `cells` as a plain number list in `doc.json`. Sounds on artboards that aren't open are packed
the same way (`pack_artboards` in `fl-format/src/save.rs`). `save_file` always saves `root_doc`
(`fl-format/src/save.rs`), so a symbol open for editing is put back first and `Doc.editing` is never written.

PNGs are kept per pixel block, by a weak link to it (`fl-format/src/reuse.rs`). Edits replace pixel blocks rather than
changing them, so an unchanged drawing is never encoded twice, which matters for autosave.

### A save that changes nothing leaves the file the same

Open a drawing, save it, and the file is the one that was there, byte for byte, so git (or a sync folder, or a backup)
sees no change where there is none. Three things hold it:

- **The time.** The manifest's `created` and the time on each zip entry are the time the file was first saved, not the
  time of this save.
- **The order of the fields.** The readers build every object afresh, in an order of their own. Once built, its fields are
  put back in the order the file had them (`fl-format/src/load/order.rs`: things in a list are matched by `id`, a field
  the file did not have goes last). So `doc.json` is written back in the order it was read in, whichever Frameling or
  tool wrote it. Only the order moves, never a value.
- **The writer.** The same document gives the same PNGs and the same squeezed bytes on every run.

A value the reader mends (a missing default filled in, a damaged field dropped) does change the text, once. Held by
`every_golden_saves_the_same` (`fl-format/tests/goldens.rs`: the second save of every case is the first, byte for byte),
`saving_again_changes_nothing` (`fl-app/src/app/files/steady_tests.rs`: every example, saved as the app makes it, opened
and saved again) and `a_save_that_changes_nothing_leaves_the_file_as_it_was` (`saver.rs`, through the real Save).

## Version and compatibility rules

- `FORMAT_VERSION` is 3. Every field added since the first commit is optional, so the version was not bumped until
  clip repeat counts changed meaning (see the clips note below): the version 1 step of `migrate` in `fl-format/src/load.rs` turns a version 1 file's
  back and forth repeat counts into the new ones, so every older file still opens and plays as it did. Version 3 is
  trimmed pixel drawings (see `PixelDrawing`): `MIGRATIONS[2]` changes nothing, because a whole-grid drawing is still
  a valid drawing. The bump is there because an older build would take a trimmed drawing for the whole grid and
  misplace it, so it refuses the file instead.
- A new field must be optional, and missing must mean "the old behaviour". Write it only when it isn't the default
  (the readers drop `onion: true`, `blend: 'normal'`, `s: 1` and so on), so files stay small and diffable.
- If a change can't be made optional, bump `FORMAT_VERSION` and add a step to `migrate` in `fl-format/src/load.rs`:
  each step turns a version n document into version n + 1, and `migrate` runs them in order. A missing step
  means "this file is too old" (`FileProblem`). The list has two steps today (1 to 2, clips; 2 to 3, nothing to change).
- A file whose manifest version is higher than `FORMAT_VERSION` is refused with "made with a newer Frameling".
- Older readers drop fields they don't know without a warning (the tween reader builds a new `Tween` from the fields it
  knows). Consequence for `Tween.slice` (added in `9611002`, after which no release was cut when this was checked): a
  file with cut tweens opens in an older Frameling, but each half of a cut span plays the whole easing curve over its
  own frames, so with a non-linear easing the motion eases twice instead of once. Positions at every key are still
  right; only the in-betweens of cut spans differ. Linear easing is unaffected. This is accepted: carrying the slice
  in a custom bezier would be exact only for bezier easings (bounce, elastic and back have no bezier form), would lose
  the named easing in the editor, and would make new readers read it back as a custom curve. Opening and saving in an
  older Frameling also removes the slices for good.
- Readers never trust the file. Anything odd is repaired or dropped with a plain-words warning, rather than failing
  the whole file. Only structural damage (below) refuses to open.

`fl-format/tests/goldens.rs` and the tests in `fl-format/src/save.rs` cover the round trip, the zip layout, friendly errors,
newer files, broken documents and repairs. Most crates also have a save and load test of their own fields.

## How loading checks and repairs

`loadFile(bytes)` returns `{doc, manifest, warnings}`; `parseFile` returns just the doc. All errors are `FileProblem`,
whose message is fit to show to a person.

Refused outright:

- Not a zip, no `manifest.json` or `doc.json`, unreadable JSON, `manifest.format` isn't `frameling`.
- Manifest version missing, not a whole number, below 1, or newer than this app.
- `width`, `height` below 1, `fps` not above 0, no `layers` array or `drawings` object.
- A pixel drawing whose PNG entry is missing, misnamed, undecodable or the wrong size. A tilemap drawing with a
  bad size (over 4,000,000 cells, or `cells` the wrong length).
- A layer of an unknown kind, or two layers with the same id.
- Entries over 1 GB unzipped are skipped, and only `manifest.json`, `doc.json`, `pixels/`, `audio/` and `pictures/` are unzipped. A pixel drawing's `x` and `y` are clamped to 0 or more (and at most 1048576).

Repaired, with a warning:

- A drawing that isn't an object or has an unknown kind is left out. Instances, text and particles that fail their
  reader, and anything in a shape list that is not an object with a `type`, are left out. Shapes of an unknown `type`
  are not repaired away: they are kept (see "Data the reader does not know" below).
- A cel pointing at a missing drawing, or at a drawing of the wrong kind for its layer, is dropped (the frames go
  empty). Cels are sorted by `start`; `start` is clamped to 0 or more and `length` to 1 or more.
- A symbol that can't be read is dropped (its instances then draw nothing).
- Tiles with a bad or duplicate key, or no frame whose drawing is a pixel drawing of exactly the tile size, are
  dropped. A tileset with a tile size outside 1 to 1024 is dropped. An optional `gridX`/`gridY` (0 to tile size minus 1, where a tile edge sits from the stage corner) outside that range is dropped. `nextKey` is raised past the highest key.
- Tile extras are all optional and checked on the way in, so an odd or hand-edited file still opens: a tile's `collision` keeps only boxes and polygons with real numbers, clamped to the tile, with at least three corners enclosing some area; a tile's `data` keeps only names the tileset's `dataLayers` lists, fitted to their type; a tile's `terrain` is dropped when its terrain doesn't exist, and edges that touch a terrain that doesn't exist are dropped. An unknown `terrainMode` is dropped (the default is `corners-and-sides`). `nextTerrain` is raised past the highest terrain id.
- A sound whose bytes are missing, or with a duplicate id, is dropped.
- A variation whose original is missing (or is itself a variation) is dropped with a warning. Inside its overrides,
  anything malformed is left out: unknown or badly typed properties in a patch, `__proto__` style keys, layers
  made in the variation go through the ordinary layer reader (so cels at missing drawings are dropped too).
- An artboard that can't be read is dropped. If no artboard is the open one, the document's own content gets a new
  artboard (`artboard-open`) at 0, 0, so nothing is lost.
- `sharedLayers: true` (optional, never in older files): one layer stack for every artboard. A set-aside artboard then
  holds `content.cels` (layer id to cels) and `content.layers: []`; its cels go through the ordinary layer reader as the cels
  of the layer with that id, so cels at missing drawings are dropped. The flag is ignored when an
  artboard is a variation (the app never writes both). See docs/artboards.md.

Repaired quietly (defaults filled, values clamped):

- Layer `name`, `visible`, `locked` default; `opacity` is clamped to 0..1; `depth` to -0.9..100; `pixelSize` rounded,
  at least 1; unknown `label` dropped.
- Effects: unknown kinds dropped, values filled from the effect's defaults (`read_effects` in `fl-format/src/load/shapes.rs`), keys deduplicated by
  frame and sorted. Layers naming a missing folder leave it; folders no layer is in or under are dropped. A folder's `parent` is kept
  only when that folder exists; loops and self-parents are cut, and a chain deeper than 100 is cut at the top. `boardFolders` is checked the same way.
- Bones: a bone whose parent doesn't come before it becomes a root; duplicate ids are skipped; `length` at least 1;
  `s` clamped to `BONE_STRETCH` (0.25 to 3). A skin mesh with bad indices or weight counts is dropped (the layer
  keeps its plain bone bind).
- Tweens: unknown easing becomes `'linear'`, `spin` is rounded, a motion path needs two good points, shape hints
  are kept only on shape tweens, at most 26.
- Clip flow: transitions between clips that don't exist are dropped; triggers are cut to 60 characters; inputs, checks and fades are validated (see Clip flow below).
- Clips: `direction` is kept only when it is one of the four known words (and not `'forward'`); `repeat` only when it
  rounds to a whole number from 2 to 999 (`read_clip` in `fl-format/src/load/read.rs`, also used for artboards).
- Gradients that don't parse are removed from the shape (`clean_gradients` in `fl-format/src/load/shapes.rs`).
- Text and particles are read field by field with clamps and defaults (`read_text_shape` and `read_particles_shape` in `fl-format/src/load/shapes.rs`); particle defaults
  come from the shape's `preset`.
- Palette colours must be hex (`#rrggbb`, or `#rrggbbaa` for a see-through one), at most 256; ramps must point inside the palette. A six digit colour is fully solid and is always written back as six digits. On a layer with `paletteLock`, painting and Reduce to palette give each pixel its palette colour's own opacity (solid unless the entry has an `aa`); colour matching looks at the `rrggbb` part only. `dpi` outside 1..10000 is dropped.
  `inOut` is clamped to the length and put in order; `perspective` keeps at most two points. `exports` keeps only plain
  settings (no format means the entry is dropped), ways without a name or with a repeated id are dropped, and at most 12
  ways are kept (`read_exports` in `fl-format/src/load/read.rs`).

Stroke, fill and path shapes are otherwise passed through as stored.

## Data the reader does not know

Nothing a file holds is dropped because the app that opens it lacks the feature (a built-in feature turned off, a plugin,
a newer minor version). `read_ext` and `keep_unknown_shape` in `fl-format/src/load/read.rs`:

- `ext` (`Record<featureId, plain JSON>`) is allowed on the document, every layer, every drawing and every shape.
  It is copied on load and written back unchanged on save. Each feature's entry is checked: keys named `__proto__`,
  `constructor` or `prototype` are skipped, nesting over 24 deep, over 1,000,000 values or over 8 MB as JSON drops that
  entry (with a plain warning), entry names must match `[A-Za-z0-9][A-Za-z0-9._:-]{0,79}`. The owning feature validates
  its own entry when it is active. Lip sync writes `ext.lipsync = { used: true }` on the document.
- A font is a drawing with `ext.font`: one artboard a character, named after it (`a`, `space`, `nbsp`, `U+00AD` for one that can't be
  seen, `.notdef` for the missing-letter box). The entry holds the name, style, maker, licence, the lines (baseline, capitals, small
  letters, line gap), the spacing, and what single letters and pairs change, all in art pixels from the top left and all optional
  (`fl-font/src/info.rs`). An older Frameling keeps it untouched and shows the artboards.
- A shape of an unknown `type` goes to `VectorDrawing.kept` as `{ at, shape }` (`at` = how many known shapes came before
  it) and is written back in that place. It is never drawn or edited.

Layers of an unknown `kind` are still refused as a damaged file, and unknown plain fields outside `ext` are not kept.

## Types

"Added" is the commit that introduced the field. The whole history is 2026-11-11 to 2026-11-12, so it says which
feature brought it rather than a date that means much. Fields without a note were in the first format commit
(`6ebe31b`).

### Doc

| Field | Type | Notes |
|---|---|---|
| `format` | `'frameling'` | |
| `version` | number | `FORMAT_VERSION` |
| `lineage` | `true` | Optional. Set when a document is made (`fl-doc/src/new_doc.rs`) and kept on saving: every shape carries lineage (`origin`) from the start, so keys with no shared lineage are unrelated. Missing in older files until they are opened: reading one upgrades it once (`upgrade_lineage` in `fl-format/src/load/build.rs`, part of loading, no undo step), so in memory and from the next save it has the flag. Read as `true` or dropped (then upgraded like an old file). |
| `id`, `name` | string | `id` is stable across saves (used for the .flplay link and versions). |
| `width`, `height` | number | Stage size. |
| `fps` | number | |
| `dpi?` | number | Missing = 96. For sizes in mm, cm, in, pt. Added with onboarding (`977be97`). |
| `length` | number | Frames, at least 1. |
| `animated?` | boolean | Optional. True = an animation (timeline, frame rate and animation tools shown). False = a still picture: those are tucked away, and any frames stay in the file. Missing = what every older file meant: animated when `length` is above 1. Turning it off never deletes frames. See `fl-doc/src/animation.rs`. |
| `background` | Color or null | null = see-through. |
| `layers` | `Layer[]` | Bottom first. |
| `drawings` | `Record<Id, Drawing>` | Cels point here; several cels can share one drawing. |
| `clips` | `Clip[]` | Named frame ranges. |
| `markers` | `Marker[]` | Named moments. |
| `swatches` | `Swatch[]` | |
| `tileset?` | `Tileset` | Tiles (`cd7bd81`). |
| `palette?` | `DocPalette` | Pixel palette; missing = starter palette (`6f256d0`). |
| `folders?` | `Record<Id, LayerFolder>` | Layer folders (effects, `ebd1163`). |
| `symbols?` | `Record<Id, SymbolDef>` | (`828d4a8`) |
| `editing?` | `EditFrame[]` | Symbol edit stack. In memory only, never saved (`828d4a8`). |
| `flow?` | `ClipFlow` | Clip state graph (`f587827`). |
| `audio?` | `AudioClip[]` | (`0b554d4`) |
| `pictures?` | `ReferencePicture[]` | The pictures reference layers show: `{id, name, data, mime, width, height}`. Bytes in `pictures/<id>.<ext>`; `width` and `height` are as the picture shows (a phone photo's turn already applied). Shared by every layer and shot that names the id. |
| `guides?` | `Guide[]` | Ruler guides, never exported (`b5f0737`). |
| `notes?` | `CanvasNote[]` | Notes left on the canvas: `{ id, x, y, text, pin?, frame?, layer?, board?, by?, at?, done?, replies? }`. `pin` is `'page'` (the default), `'frame'` (with `frame`) or `'layer'` (with `layer`). Read by `read_notes` (`fl-format/src/load/read.rs`), which drops what is malformed. Never exported: every way out passes the document through `without_notes` (`fl-doc/src/pose.rs`). An older Frameling ignores the field. |
| `marks?` | `CanvasMark[]` | Marks drawn over the picture (arrow, circle, sketch, words): `{ id, kind, pts, color?, w?, text?, pin?, frame?, layer?, board? }`. `kind` is `'arrow'`, `'circle'`, `'scribble'` or `'text'`; `pts` is a flat list of stage pixels (an arrow is tail then tip, a circle two opposite corners of its box, a scribble the stroke's points, a text mark its top left). `color` (default red) and `w` (line thickness in screen pixels, default 3) are written only when they differ. `pin` works as it does for notes. Read by `read_marks` (`fl-format/src/load/read.rs`), which drops what is malformed. Never exported: every way out passes the document through `without_notes`, which takes marks out with the notes (no test of its own for every format yet). An older Frameling ignores the field. |
| `selections?` | `SavedSelection[]` | Selections saved under a name: `{ id, name, kind: 'pixels', width, height, cover }` or `{ id, name, kind: 'shapes', layerId, ids }`. `cover` is a pixel selection's cover over the art grid (0 to 255 each, so a feathered edge comes back feathered) as runs, base64: for each run one value byte then its length in 7 bit pieces, the top bit of a piece meaning another follows (`encode_cover`, `decode_cover` in `fl-pixel/src/saved.rs`). Read by `read_saved_selections` (`fl-format/src/load/read.rs`), which drops what is malformed, a repeated id and any pixel one whose runs do not add up to `width` x `height`; at most 60 are kept. Never exported, and a reviewer is not sent them. An older Frameling ignores the field. |
| `inOut?` | `{start, end}` | Play range, inclusive (`9edd74d`). |
| `perspective?` | `{points: {x, y}[]}` | One or two vanishing points, never exported (`4dfae46`). |
| `exports?` | `{last?: {settings, way?}, ways?: {id, name, settings}[]}` | How the drawing was last exported (what Export again repeats) and up to 12 named ways ("the sprite sheet"). Settings are the Export window's choices as plain data (`trim?`, a boolean, is "Trim to what's visible": missing = off, so older files and ways export as they did). Missing = never exported; old files have none. |
| `artboards?` | `Artboard[]` | (`d7cd660`) |
| `activeArtboard?` | Id | Missing = the first (`d7cd660`). |
| `boardFolders?` | `Record<id, {id, name, parent?}>` | (20 Dec 2026) The folders artboards are in. An artboard's `folder?` is the one it sits in directly, and `parent` is the folder that one sits in. They only tidy the list: they don't change the picture, the order or an export. An older Frameling leaves them out when it saves. |
| `sprite?` | `{way}` | How a pixel sprite is built: `picture`, `animation`, `boards` (artboards are the frames) or `sheet` (artboards are separate sprites). Missing = worked out from the document (`infer_way` in `fl-doc/src/boards/way.rs`), so old files open unchanged. Never added to a file that does not say it. |
| `tileOverwrite?` | `"replace" \| "keep" \| "ask"` | What this drawing does when moved, pasted or sent tiles would land on other tiles (the tile Select tool): put them down over the old ones, leave the old ones, or ask each time. Missing = use the person's own preference (Preferences, Behaviour, "Tiles in the way"). Never added to a file until it is set; an answer the reader does not know is dropped on open. See `fl-doc/src/tiles/cover.rs`. |
| `tileSlots?` | `{ boardId: { "1".."9": { board?, flipX?, flipY? } } }` | Tile mode's neighbour slots: which tile shows in each of the 8 places round the open artboard, saved per artboard. Slots are numbered like the 3 x 3 view (1 2 3 / 4 5 6 / 7 8 9; 5 is the board itself and never appears). `board` is another artboard's id to show there; `flipX` and `flipY` mirror what shows. A slot that says nothing is not written, and a drawing without the field repeats the open board in every slot, as tile mode always did. A pick of a board that is gone shows the open one. The reader keeps only slots 1 to 9 except 5, a non-empty `board` and flips that are `true`; an empty or odd answer is dropped. Withheld from reviewers. See `fl-doc/src/tiles/slots.rs`. |

### Artboards

`Artboard` is `{id, name, x, y, exportName?, content?}`. `x`, `y` is its top left on the pasteboard. The open
artboard's content is the document's own fields; the others hold theirs in `content`, an `ArtboardContent`:
`{width, height, background, length, layers, clips, markers, flow?, audio?, guides?, inOut?, perspective?}`.
Palette, swatches, symbols, tiles, drawings and fps are shared by all artboards. Missing `artboards` = one artboard.
See `docs/artboards.md`.

#### Variations (linked copies)

An artboard may also carry `variationOf` (the id of another artboard, never itself a variation) and `overrides`.
Such an artboard has **no `content` in the file**: it is the original's content with the overrides on. Both fields
are optional, so older files open unchanged. An older Frameling, which doesn't know them, reads the variation as an
artboard it can't read and leaves it out with a warning (the original is untouched).

```
VariationOverrides = { stage?: Patch, layers?: ListOverride<Layer, ListOverride<Cel>>, drawings?: { [originalDrawingId]: DrawingOverride },
                       audio?: ListOverride<AudioClip>, palette?: DocPalette }
Patch              = { set?: { [property]: value }, del?: property[] }       // only what changed
ListOverride<T,S>  = { items?: { [id]: { patch?: Patch, sub?: S } }, removed?: id[], added?: T[], order?: id[] }
DrawingOverride    = { replaced?: true, patch?: Patch, shapes?: ListOverride<Shape>, view?: Patch, diff?: DrawingDiff }
DrawingDiff        = { rect?: Rect, rects?: Rect[], cells?: [slot, value, slot, value, ...] }   // file only
Rect               = { x, y, w, h, pixels: "pixels/diff_<id>.png" }
```

- `stage` patches `width`, `height`, `background`, `length`, `clips`, `markers`, `flow`, `guides`, `inOut`,
  `perspective`.
- `audio` is by sound clip id: `items[id].patch` changes `volume`, `muted`, `start` or `name`; `removed` are the
  original's clips this variation leaves out; `added` are clips made in it (their bytes in `audio/<id>.<ext>`, `data` names
  the entry, as for any sound). `palette` is `{ changes: [{ from, to }] }`: the pixel palette colours this variation changed, `from` the original's colour and `to` its own. Pixels of the original in a changed colour show in the new one; everything else follows the original. An older file's whole palette (`{ name, colors }`) is read as changes.
- `layers` is by layer id. `items[id].patch` changes layer properties (`visible`, `opacity`, `name`, `blend`, ...);
  `items[id].sub` is the same shape for that layer's cels (`start`, `length`, `tween`, ...; a cel's `drawingId`
  names the original's drawing or one the variation made). `added` are layers (and cels, shapes) made in the
  variation; `order` is only written when the order is not "the original's, then the added ones".
- `drawings` is by the *original's* drawing id: a recolour is `shapes.items[shapeId].patch.set.fill`, a changed camera
  key is `view`, a drawing the variation redrew whole (pixels, tiles) is `replaced: true`. In a file a redrawn
  drawing also has `diff` when the change is smaller than the drawing: `rect` is the changed rectangle (a PNG of just
  that rectangle in `pixels/diff_<id>.png`), `rects` is up to 8 of them when the changes are far apart (a file with one
  change keeps writing `rect`; readers take both, at most 64 rects) and `cells` the changed tile slots. Such a drawing is not in `drawings`;
  reading builds it from the original's drawing and drops `diff`. Without `diff`, the whole drawing is stored in
  `drawings` as `<original id>~<artboard id>`.
- **Which drawings are in `doc.drawings`.** Drawings made in the variation are ordinary entries. A drawing it redrew
  whole is stored as `<original id>~<artboard id>`. Every other `<id>~<artboard id>` entry in memory is worked out
  from the original and never written.
- **Resolution.** Things not named follow the original, including things added to it later (a layer the original
  gains appears in the variation after the layer before it). Ids (layers, cels, shapes) are shared with the original
  on purpose: an override is "that layer, there".
- **Saving.** If the open artboard is a variation, the file is written as if its original were open and
  `variationOpen` names the variation, so it opens on it again. Reading does the reverse and resolves every
  variation (`resolve_after_load` in `fl-format/src/load/variations.rs`).

See "Variations" in `docs/artboards.md` for how they are kept in step while editing.

### Guide

`{id, axis: 'x' | 'y', at}`. `'x'` is an up-and-down line at x = `at`.

### Layers

`Layer` is `VectorLayer | PixelLayer | TilemapLayer | CameraLayer`. Every layer has (`BaseLayer`):

| Field | Notes |
|---|---|
| `id`, `name`, `visible`, `locked`, `opacity` (0..1) | |
| `cels` | Sorted by `start`, never overlapping. A frame with no cel is empty. |
| `onion?` | false = left out of onion skin (`b6d4329`). |
| `reference?` | Shown while drawing, left out of every export (`c4c91b3`). |
| `picture?` | `LayerPicture`: a reference picture this layer shows, drawn by the editing canvas only (never by `renderFrame`, so never exported). `{x, y, scale, turn?, shots}`: the middle of the picture in stage pixels, stage pixels per picture pixel, degrees clockwise about the middle, and `shots: {picture, start, length?}[]` in order of `start` (a shot holds until the next one, or for `length` frames). One placement per layer. A shot naming a picture that isn't in `Doc.pictures` is dropped on reading. |
| `bind?` | `LayerBind`, attached to a bone (`0b554d4`). |
| `blend?` | `BlendMode`, missing = normal (`ebd1163`). |
| `effects?` | `LayerEffect[]` (`ebd1163`). |
| `clipToBelow?` | Clip to the layer below (`ebd1163`). |
| `mask?` | `'show' \| 'hide'`: a mask layer, never drawn itself (`ebd1163`). |
| `folder?` | Key of `doc.folders` (`ebd1163`). |
| `depth?` | Parallax distance from the camera, missing = 0, kept above -0.9 (`f587827`). |
| `label?` | Timeline colour, one of `LAYER_LABELS` (`f2492a4`). |
| `pair?` | Id of the other half of a pair: a vector layer and a pixel layer made by drawing, shown as one row in the Layers panel, whose cels keep the same starts, lengths and offsets (`fl-doc/src/settle/pairs.rs`, kept by the settler in `fl-doc/src/settle/`). Both halves name each other. On reading, a link the other layer does not return, or one that joins two layers of one kind, is dropped, so a file without the field, or with a stale one, opens as plain layers. No format version change. |

Per kind:

- `VectorLayer` (`kind: 'vector'`): `drawMode?: 'object' | 'merge'` (merge drawing, `e2de242`), `rig?: Rig` (makes it a
  bones layer, `0b554d4`).
- `PixelLayer` (`kind: 'pixel'`): `pixelSize` (document pixels per art pixel, whole, 1 or more), `paletteLock?`
  (`6f256d0`), `slices?: Slice[]` (named rectangles on the sprite, see below; optional, no version bump).
- `TilemapLayer` (`kind: 'tilemap'`, `cd7bd81`): `pixelSize`.
- `CameraLayer` (`kind: 'camera'`, `f587827`): draws nothing; the first visible camera layer frames playback and
  every export.

### Slices (pixel layers)

`PixelLayer.slices` is an optional list of named rectangles on the sprite, in the layer's art pixels (0, 0 is the layer's
top left): `{ id, name, x, y, w, h, center?, pivot?, color? }`. `center` (`{ x, y, w, h }`, inside the slice) makes it a
9-patch: the border around it keeps its size when the picture is stretched. `pivot` (`{ x, y }`, may sit outside) is where
the sprite turns and sits. The reader keeps a slice with a name and a size of 1 or more, rounds its numbers, drops a
damaged centre or pivot, and renames a repeated id. A slice that changes between frames has optional `keys`, sorted:
`{ frame, x, y, w, h, center?, pivot? }` with `frame` a timeline frame of the board, each key holding from its frame until
the next (before the first key the slice sits at the first key). The slice's own `x`, `y`, `w`, `h`, `center` and `pivot`
always equal its first key, so a reader that does not know about keys still sees the first place (the reader repairs
this). Aseprite keys import this way, at the timeline frame where each Aseprite frame starts. Exports gather the slices of every visible
pixel layer of the board and write them into the engine data (see the sprite sheet export).

### Cels

`Cel` is `{id, start, length, drawingId, tween?, autoHold?, name?, offset?, runFrom?}`. `length` is the exposure (1 = on ones). `tween` makes
in-betweens to the next key on the layer when it starts right where this one ends (`828d4a8`). `autoHold` (`cd5f717`)
means the hold reaches the next key and gives way when someone draws on a later frame of it. `offset` is `{x, y}` in
document pixels (right and down positive): where the key's drawing sits, so a breathe or a head bob moves a part
without a new drawing per position. Missing means not moved; a zero move is never written; numbers are rounded to a
thousandth and held within 16384, and anything that isn't a pair of numbers is dropped on open (`clean_offset` in
`fl-format/src/load/read.rs`). On a pixel layer the editor keeps it to whole art pixels. In-betweens run from this key's offset to
the next key's while the key has a tween (a missing one counts as 0). Only vector layers without bones and pixel
layers use it (not cameras, bones layers or tilemaps). Every renderer and export shows it through `pose_at` (`fl-doc/src/pose.rs`), which wraps
the drawing in the same posed group a bone-attached layer uses; `cel_offset_at` (`fl-doc/src/pose.rs`) is the one place that
works the offset out. `runFrom` (December 2026) is how many frames the drawing's emitters had already run when this key began: a
key cut out of a hold of particles (a new key made by drawing on a held frame, or by moving the held drawing) carries on the spray
instead of starting it again. Only written when the drawing holds particles; missing means 0, and anything but a number over 0 is
dropped on open (capped at a million). An older Frameling ignores it and starts the emitters at the key. A folder has no offset of its own: moving a folder (Frameling's "Move the whole folder together")
sets the offset of every layer under it on that frame, so the group moves as one.

**Version.** A file that uses an offset anywhere (stage, symbols, artboards, what a variation changes) is saved as
version 4 (`OFFSET_FORMAT_VERSION`); a file that doesn't stays version 3, so nothing changes for anyone not using it.
(A file with any points in it is saved as version 5 for packed points, see below, which covers almost every drawing.)
`version_for` in `fl-doc/src/offset.rs` decides. An older Frameling refuses a version 4 file with the "made with a newer
Frameling" message. That is on purpose: opening it anyway would drop the offsets without a word, draw every moved part
in the wrong place, and take the moves out of the file for good on the next save. `NEWEST_FORMAT_VERSION` is the
newest this build opens. `fl-doc/tests/offset.rs` covers the round trip, the repair of odd values and the version.

drawing ("eyes sad"): optional, tidied by `clean_cel_name` (`fl-format/src/load/read.rs`: spaces folded, 60 characters at most)
and written only when there is one, so a file with no names is the file it always was. The format version stays 3: an
older Frameling builds each cel from the fields it knows and drops `name` without a warning, so the file opens and plays
the same there, just without the names. Copying or pasting keys does not carry a name; duplicating a layer does.

### Drawings

`Drawing` is one of:

- `VectorDrawing`: `{id, kind: 'vector', shapes, pose?}`. Shapes paint in order, index 0 at the back. `pose` is the
  bone pose at this key on a bones layer (`0b554d4`).
- `PixelDrawing`: `{id, kind: 'pixel', x?, y?, width, height, pixels: Uint8ClampedArray}`. RGBA of the block that is
  held: `width` x `height` art pixels at (`x`, `y`) from the top left of the layer's art grid (`ceil(doc.width /
  pixelSize)` by `ceil(doc.height / pixelSize)`); missing `x` and `y` are 0. A drawing holds only the painted part
  (every pixel that is not fully see-through is inside the block), so a 24 x 24 sprite on a 2000 x 2000 page is 2 KB,
  not 16 MB. A blank drawing is 0 x 0 with no bytes. Older files, and tile frames (always exactly one tile), are the
  whole grid at (0, 0), which is still valid. A PNG in the file holds the block, and `doc.json` has `x` and `y` beside
  it (left out when 0). A blank drawing has `width: 0, height: 0, pixels: ""` and no PNG entry. Edits replace the
  array, never mutate it. Code that wants the whole grid (fills, selections, filters) calls `gridPixels(d, gridW,
  gridH)` and writes a grid-sized result with `drawing_from_grid` (`fl-doc/src/tl/pixels.rs`), which trims it. The block is
  trimmed after every edit, when a file is opened (older files too) and when one is saved; tile frames are never
  trimmed. Variation changes (`DiffRect`) stay in grid coordinates and are worked out over both drawings' blocks.
  Optional `texts` (15 Dec 2026): pixel text kept as words, drawn over the block in order, later ones on top. Each is
  `{id, text, x, y, color, style}`: `x` and `y` are the anchor in the layer's art pixels (not from the block, which moves as
  it is trimmed), `color` is hex, `style` is `{font, scale, size, bold, italic, spacing, lineGap, align}` where `font` is
  `classic`, `tiny` or any font's name. `parts?` (20 Dec 2026) gives stretches of the words a look of their own, as on `TextShape` but
  counted in characters and with `scale?` and `bold?` in place of `weight?`. They are turned into pixels when the picture is drawn (`fl_text::pixel::KeptText`,
  `fl-render/src/pixels.rs`), never stored as pixels. On opening, an entry with no id, a repeated id, no words or a colour
  that isn't one is left out with a warning, and `x`, `y` are clamped to plus or minus 1048576. Older versions keep the
  field but don't draw it.
- `TilemapDrawing` (`cd7bd81`): `{id, kind: 'tilemap', columns, rows, cells: Uint32Array}`. Row by row; 0 is empty,
  otherwise a tile key in the low 28 bits (`TILE_KEY_MASK`) plus `TILE_FLIP_X`, `TILE_FLIP_Y`, `TILE_FLIP_D` (the
  same bits Tiled uses). Edits replace the array.
- `CameraDrawing` (`f587827`): `{id, kind: 'camera', view: {x, y, zoom, rotation}}`. Centre in stage pixels; zoom 2
  shows half as much. Missing view values read as the stage centre, zoom 1, no turn.

### Shapes

`Shape` is `StrokeShape | FillShape | PathShape | InstanceShape | TextShape | ParticlesShape`. All have an `id` and an
optional `group` (shapes sharing a group select and move together and never merge; `e2de242`).
All also have an optional `origin`: the id of the shape this one was copied from when a new key was made (`cloneDrawing`),
kept through later copies, so every copy of a shape in later keys shares one lineage (`origin ?? id`). A selection follows
the same shape from key to key by it. Missing in the first shape of a line. Documents from before it existed are upgraded when they
open (see `lineage` in Doc): in each layer, walking the keys in time order, a key with no `origin` anywhere whose shape count
equals the key before gets each shape's `origin` from the shape at the same place when the kinds match (the rest stay roots),
and `lineage: true` is set. Keys that already had `origin` keep it, repointed at the older line. (The place-matching fallback in
`followSelection` stays for documents held in memory without the flag.) Paste and
Duplicate make a shape of its own (no `origin`). A non-string or empty `origin` in a file is dropped on reading. Ignore it
when comparing two drawings for "same look" (as `id` is ignored).

- `StrokeShape` (`type: 'stroke'`): `points: {x, y, p}[]` (p = pressure 0..1, 0.5 without a pen), `brush:
  BrushSettings` (`size, thinning, smoothing, streamline, taperStart, taperEnd, capStart, capEnd`, and `tip?`), `color`,
  `opacity`. Kept as input points so it re-renders losslessly. **Brush tips** (`brush.tip`, all optional, missing = a plain
  line, so older files read unchanged): `kind` is `'chalk' | 'charcoal' | 'watercolour' | 'stamp'`, and the rest depend on it:
  `amount` and `grain` (chalk and charcoal: how much grain, 0 to 1, and how coarse, 0.5 to 3; on a dry medium `streak` 0 to 1 overrides how much the stick's bumps streak along the line, and `paper` (`smooth`, `fine`, `medium`, `laid` or `rough`, optional) is a paper this brush keeps for itself: the line then carries that paper in its Paper tooth effect, and without it the sheet's paper as it is when the line is drawn; read only on a tip with a `dry` medium; watercolour: `amount` is the edge
  strength), and for a stamp `shape` (`dot | leaf | star | diamond | dash | heart | paw | custom`), `spacing` (a share of the
  brush size), `jitter`, `angle` (`follow | upright | random`), `scatter`, `custom` (a made-from-a-selection stamp as closed
  outlines, flat `[x, y, ...]` lists centred on 0 and 1 unit across, at most 90 points in all) and `seed` (set when the line is
  drawn, so the random parts stay put). Four more kinds are the brushes you build yourself (`fl-geom/src/tip_ribbon.rs`), each
  field optional: `'nib'` (`roundness` 0.05 to 1, `nibAngle` -90 to 90 degrees, `flat` true = a rectangle nib instead of an oval one (a square at `roundness` 1; missing = oval), `angle` `upright` = fixed on the page or
  `follow` = measured from the line), `'bristle'` (`count` 3 to 60, `stiffness` 0 to 1, `amount` = dry gaps, `body` -1 to 1 = how fat each bristle is next to its gap (below 0 clear tines, above 0 closing into solid paint), `tone` 0 to 1 = how far bristles run lighter and darker than the colour in broad streaks, `seed`), `'along'`
  (`custom` is the drawing, up to 240 points, 4 digits, and `fit` `stretch | repeat`) and `'edged'` (`custom` is the sides,
  `pieces: { start?, end?, inner?, outer? }` the other drawings). A stamp also takes `turn` (0 to 1, random spin), `fixedSize`
  (true ignores pen pressure) and `gapVary` (0 to 1). `along` and `edged` with no usable drawing read back as a plain line.
  Any tip can also carry `matte` (0 to 1, missing or 0 = none): the line is stored with a Colour adjust (paler, chalkier) and a faint Film grain in its `effects`, both editable in the Effects panel, and its colour stays solid so it covers what is underneath. Gouache is a solid bristle tip with `matte: 1`. A tipped line that carries any effect is kept whole by `with_tips` (`fl-geom/src/tips.rs`) so the effect runs on all of it.
  A tip is read by `read_tip` (`fl-geom/src/tip.rs`), on open and when a saved brush is
  read: anything that is not a tip makes the line plain, numbers are held to their range. The line keeps its points; the
  fills and lines a tip draws are worked out by `fl-geom/src/tip_shapes.rs` when drawing and exporting (`pose_at` swaps them
  in, see `fl-doc/src/pose.rs`), never stored. A saved brush (`fl-doc/src/brush_library.rs`) and a shared brush file hold the same `tip`.
  A pixel brush made from a selection is not in the document: it is the picture tip of the shared pixel brush (`pixel_stamp_from` in `fl-pixel/src/stamp_from.rs`). The old tool setting `pixelStamp` was only read once, to move an older Brush's picture there (no native equivalent yet).
  Saved and shared brushes (`fl-doc/src/brush_library.rs`, file `*.frameling-brushes.json`, still version 1) have a `tool`: `'brush'` (the
  default, so every old file reads as before) or `'pixel'`, which holds `pixel` instead of `brush`: a pixel brush spec (`fl-dab/src/spec.rs`) that is
  one of `{ kind: 'dab', dab }` (the Pixel brush: `tip`, `picture`, `size`, `hardness`, `angle`, `roundness`, `follow`, `spacing`,
  `scatter`, `sizeJitter`, `angleJitter`, `flow`, `opacity`, `aliased`, and since the second slice `dynamics` (a list of `{ from, to, amount, invert }` routes), `fadeLength`, `grain`, `dual` and `wet`; a `picture` (`PixelStamp`) has an optional `soft: true` (each cell's see-through is the amount of paint, in the colour picked; an older Frameling reads it as a plain picture), set by brushes brought in from GIMP and Photoshop files, see `docs/brush-import.md`; every field optional on read, with a default and a range, and a file from before the second slice reads as a plain brush; see `docs/pixel-brush.md`),
  `{ kind: 'soft', tool, size, hardness, flow }` or `{ kind: 'dry', medium, paper, size, hardness, press }`. An older Frameling
  skips a `'pixel'` brush as unreadable and keeps the rest. The brush in use is the `frameling.pixelBrush.v1` setting.
  Both kinds may carry an optional `pair`: the other half of the brush, when it was made on both sides. A `'brush'` preset's `pair` is a
  `PixelSpec`, a `'pixel'` preset's is a vector brush (the same fields as `brush`). Left out, the other half is worked out from this one
  when a layer of that kind needs it (`to_pixel` and `to_vector`, `fl-app/src/app/brushes/translate.rs`) and the preset is never changed for it, so
  swapping to the other kind of layer and back loses nothing. A pair that is rubbish or of the wrong kind is dropped on read. The
  `frameling-brushes` file stays version 1: an older Frameling ignores `pair`, and if it rewrites the file the pair is dropped and
  rebuilt by translation. Saved brushes live under `frameling.brushPresets` in the same shape. The brush list is one list for both kinds
  of layer; a vector starter and a pixel starter that draw the same thing are one brush with two halves (no native equivalent yet for the merged pairs and the old pixel ids that still open them).
- `FillShape` (`type: 'fill'`): `paths: SubPath[]` (even-odd), `color`, `opacity`, `gradient?` (`e352d32`; `color`
  stays as its first stop).
- `PathShape` (`type: 'path'`): `paths`, `fill: Color | null`, `stroke: {color, width, join, cap} | null`, `opacity`,
  `fillGradient?`, `strokeGradient?` (`e352d32`). The stroke can also carry, all optional (a missing one is a plain
  line, so older files read unchanged, and bad values are dropped on open by `cleanStrokeStyle`):
  `dash?: number[]` and `dashOffset?` (dashes and gaps, in **line widths**, so they scale with the line; a dash of about
  0 with round caps is a dot), `arrowStart?` / `arrowEnd?` (`'triangle' | 'open' | 'dot' | 'bar'`, on every open subpath),
  `arrowSize?` (line widths, default 4) and `widths?: {at, w}[]` (width along the line, `at` 0 to 1, `w` times `width`).
  `fl-geom/src/line_style.rs` turns these into plain shapes for the writers; see `fl-geom/tests/line_style.rs` for
  what each format does with them. It can also carry `trim?: {start, end, offset, order?}` (a line that draws itself:
  percents of the line's length; the part between `start` and `end` shows, `offset` slides it, `order` is `'inOrder'`
  to treat several outlines as one long line, missing = each the same; whole line = missing). A `StrokeShape` takes the
  same `trim?` on the shape. Cleaned on open by `cleanTrim`. Between two drawing keys joined by a classic tween the trims
  of the same shape (found by `origin`) blend at the eased progress (`fl-doc/src/trim_tween.rs`); the timeline shows it as
  the "Draw on" row (`trim`). See `fl-geom/tests/trim.rs`.
- `StrokeShape`, `FillShape` and `PathShape` take an optional `axes?: {rotation, skew}` (15 Dec 2026): the way the shape was turned, in
  degrees, the same two numbers a transform keeps (the box lies along the turn, then the slant). It only tells the selection box which way to
  lie: the box is always worked out from the shape's real points along those axes, so a stale value costs a box at an odd angle and never a wrong
  one. Missing means upright, so older files read exactly as before (and an older Frameling keeps the field in `rest` and writes it back).
  Set by `transform_shape` (`fl-doc/src/shape_geom.rs`), which carries the old axes by every turn, slant, flip and stretch; a quarter or half
  turn of square axes counts as upright, and a slide or an equal scale leaves it alone. Taken away by anything that edits the shape's points
  (Edit points, moving or deleting picked points, a rub-out, a join or cut). Cleaned on open by `clean_axes` (`fl-format/src/load/shapes.rs`):
  two finite numbers, the skew short of 89 degrees, otherwise no field. Text, particles and symbol instances use their `transform` for the same
  job. See `fl-format/tests/shape_axes.rs`.
- Stroke, fill, path, symbol and text shapes take an optional `repeat?: Repeat`: `{kind: 'grid', cols, rows, dx, dy}`
  (rows and columns, steps in document pixels, either sign), `{kind: 'ring', count, cx, cy, sweep?, turn?}` (round a
  centre; `sweep` degrees, missing = 360, a full ring; `turn: false` keeps each copy upright, missing = turned to
  follow the ring) or `{kind: 'mirror', x, y, angle?, point?}` (across the line through the point at `angle` degrees,
  missing = 90, up and down; `point: true` reflects through the point). The copies are never stored: `fl-doc/src/repeats.rs`
  makes them when the drawing is posed (like tipped lines, so the canvas and every writer that reads `poseAt` see them),
  after the shape, with ids `<id>~r<n>`. At most 400 shapes in all. A copy can't be clicked and isn't a snap target.
  The centre and the line are in document pixels and stay put when the shape moves, so moving the shape changes the
  ring's radius or the copy's distance from the line. Cleaned on open by `clean_repeat` (`fl-geom/src/repeat.rs`), which
  drops one that makes no sense. An older file has none. See `fl-geom/tests/repeat.rs`.
- `SubPath` is `{points: PathPoint[], closed}`; `PathPoint` is `{x, y, c1?, c2?}` (cubic controls arriving at it).
- **Points in the file are flat numbers** (`fl-format/src/packed.rs`). In memory a point is an object, as above. In a saved
  file every point list is written as a list of numbers instead: a stroke is `x, y, p, x, y, p, ...`, and a curve point
  starts with which controls it has (0 none, 1 just `c1`, 2 just `c2`, 3 both), then its own `x, y`, then those
  controls. `{"x":1,"y":2,"p":0.5}` is seven things for a parser to make (an object, three key strings, three numbers);
  `1,2,0.5` is three, and a curve point drops from seventeen to seven. Nothing is rounded and nothing is guessed: the
  numbers are written exactly as they were, so the drawing that comes back is the drawing that was saved, to the last
  decimal place. On the 40 layer by 240 key stress animation it takes `doc.json` from 34.9 MB to 27.4 and halves the
  parse. It covers a stroke's `points`, the subpaths of a fill or a path, and the curve words follow
  (`onPath.curve`); the shapes a variation adds in its overrides, and the undo steps in `history/`, stay objects. The
  reader takes both shapes (a point list whose first item is a number is packed), so every file ever saved still opens,
  and a shape of a kind this build doesn't know is kept and written back exactly as it came. A damaged packed list
  loses its tail rather than the whole shape. See `fl-format/tests/packed_files.rs` and `packed_lint.rs`.
- `Gradient` is `{kind: 'linear' | 'radial' | 'angular' | 'diamond', stops: {at, color}[], from, to}` in document pixels, so it moves with
  the shape. Linear runs `from` to `to`; radial is a circle round `from` out to `to`; angular (conic) sweeps once round `from`,
  clockwise on screen, starting in the direction of `to` (stops 0 and 1 meet there), so how far `to` is only places the handle.
  `angular` is new: `read_gradient` (`fl-format/src/load/shapes.rs`) accepts it, and an older Frameling that meets one drops it and shows
  the shape's plain colour. Writers with no conic gradient: SVG and PDF (and so Illustrator) cut it into 90 wedges of plain colour;
  Lottie keeps the shape's plain colour (see `ANGULAR_NOTE` and the `gradientAngular` row in `fl-export/src/carries.rs`).
  `diamond` steps out from `from` in a square turned on its corner: `to` is the corner on the way out (stop 1 sits there, and the
  last colour carries on past it), so turning `to` round `from` turns the diamond. It is a straight gradient in each of four
  mirrored quarters (`diamondQuarters`), and a point is `(|along| + |across|) / distance` of the way out (`diamondAt`). Also new,
  and dropped by an older Frameling the same way. Canvas formats draw the four quarters exactly; SVG makes a pattern of four
  pieces with a straight gradient each; PDF cuts the shape along the two axes and shades each piece (so Illustrator gets four
  gradient fills); Lottie keeps the shape's plain colour (see `DIAMOND_NOTE` and the `gradientDiamond` row in `fl-export/src/carries.rs`).
- `InstanceShape` (`type: 'instance'`, `828d4a8`): `symbolId`, `transform: Transform2D`, `opacity`, `tint?: {color,
  amount}`, `play: 'loop' | 'once' | 'single'`, `firstFrame`. `Transform2D` is `{x, y, scaleX, scaleY, rotation,
  skew}`, applied translate, rotate, skew, scale around the symbol's origin.
- `TextShape` (`type: 'text'`, `46a6fbb`): `text`, `font`, `size`, `weight` (100..900), `italic?`, `color`, `align`,
  `lineHeight?` (missing 1.2), `letterSpacing?`, `opacity`, `transform`, `animators?: TextAnimator[]`,
  `outlineWidth?` and `outlineColor?` (15 Dec 2026: a line round the letters, drawn under them, `outlineWidth` of it showing
  outside; missing or 0 is none, clamped to 500, a bad colour reads as black),
  `parts?` (20 Dec 2026: stretches of the words with a look of their own, `{from, to, font?, size?, weight?, italic?}[]`, counted in
  letters as a person sees them, in order and never overlapping; anything missing follows the text, and an older Frameling shows the
  words in the text's own look; read by `read_text_parts`). A
  `TextAnimator` is `{id, kind: fade|slide|scale|rotate|typewriter|wave, by: letter|word|line, direction?, start,
  duration, stagger, order?, amount, angle?, ease?, seed?, on?}`.
  `onPath?: TextOnPath` runs the words along a curve (text on a path): `{curve: SubPath, source?, side?, flip?, start?,
  offset?}`. `curve` is the line in the text's own space (before its transform), kept inside the text so it draws,
  hits, exports and saves with no lookup; `source` is the id of the line or shape in the same drawing it follows (a
  change to that shape works `curve` out again in the same undo step, `fl-doc/src/settle/path_text.rs`; with no source, or one
  that is gone, the words keep the curve they have). `side` is `'outside'` (missing: clockwise round a closed curve, on
  top of an open line) or `'inside'` (anticlockwise with the tops in, or under an open line); `flip` turns the words
  the other way round; `start` is where the line of words begins as a fraction of the curve's length (missing 0; with
  `align: 'center'` it is where the middle sits); `offset` is the baseline's distance from the curve in pixels. Lines
  of the text join into one run. An older Frameling ignores the field and shows the words on a straight line; a curve
  with fewer than two points, a non-number, or more than 5000 points is dropped on reading (`readOnPath`) and the words
  stay as text.
- `ParticlesShape` (`type: 'particles'`, `46a6fbb`): an emitter worked out from `seed` for every frame on its own (no
  step simulation), so scrubbing, playback and exports agree. Fields: `transform`, `emitter: point|line|area`,
  `width`, `height`, `rate`, `burst`, `emitFor`, `prewarm?`, `life`, `variance`, `speed`, `direction`, `spread`,
  `gravity`, `wind`, `drag`, `wobble?`, `sizeStart`, `sizeEnd`, `colorStart`, `colorEnd`, `colorBy?`,
  `opacityStart`, `opacityEnd`, `spin`, `sprite` (dot, soft, square, star, spark, streak, confetti, flake, symbol),
  `symbolId?`, `seed`, `max?` (missing 2000), `opacity`, `preset?`, `stretchFlight?`. Speeds are pixels per second, times seconds.
  `stretchFlight: true` (December 2026) means the spray stretches, flips and turns with `transform`: launch speeds go through it, and
  gravity, wind and wobble keep their direction and grow with its size. Missing means the older reading: the transform turns the
  direction and sizes the sprites but the flight stays in stage pixels. The first stretch or turn of an emitter sets it and divides
  `speed`, `gravity`, `wind` and `wobble` by the size it already had, so the emitter looks the same at that moment. Anything but
  `true` is dropped on open.

### Symbols and tweens (`828d4a8`, shape tweens `f587827`)

- `SymbolDef`: `{id, name, layers, length, origin: {x, y}, frameLabels?}`. Its layers use `doc.drawings`. Content is in
  symbol space (stage space when the symbol was made). `frameLabels` (`0b554d4`) names frames, for mouth charts.
- `Tween`: `{kind?: 'classic' | 'shape', ease, slice?, spin?, path?, hints?}`. Missing kind = classic (instances move
  between the two keys' transforms, opacity and tint). `'shape'` morphs one key's drawing into the next. `slice`
  (`[from, to]` within 0..1, optional) is the part of the easing curve the span plays; it is set when a span is cut in
  two by a property key so both halves together move exactly as the one span did (`tween_ease` in `fl-doc/src/ease.rs`).
  Drawing on an in-between with "make a new key" (`fl-doc/src/tween_cut.rs`, `fl-app/src/app/draw/edit.rs`) cuts a tween the same way.
  The timeline shows no diamond for a cut key on a row where nothing was set (`passes_through` in
  `fl-app/src/app/timeline/tracks.rs`): the two halves are classic tweens with the same easing and slices that meet, and the
  row's value there equals the key before plus the key after blended by the uncut curve at that point, to 1e-6. A row
  whose value differs there keeps its diamond. This is display only; the document keeps the cut key.
- `Easing`: `linear, easeIn, easeOut, easeInOut, backIn, backOut, elasticOut, bounceOut` (the names Interactives uses),
  or a cubic bezier `[x1, y1, x2, y2]`.
- `MotionPath`: `{points: PathPoint[], orient}`. `ShapeHint`: `{id, from, to}`.
- `EditFrame` (in memory only): `{symbolId, instanceId?, layers, length, frame, activeLayerId, matrix}`. While
  `Doc.editing` is set, `layers` and `length` are the open symbol's and each frame keeps what it replaced.

### Look: blend, effects, folders (`ebd1163`)

- `BlendMode`: the canvas modes plus `'add'`.
- `LayerEffect`: `{id, kind: blur|glow|shadow|adjust|outline|pixelate|grain|wave|fringe|vignette|motionblur, on?, values, keys?}`. `values` holds numbers
  and hex colours; `keys: {frame, values}[]` animate the numbers (linear between keys, held outside).
- `LayerFolder`: `{id, name, visible, opacity, blend?, effects?, parent?}`. `parent` is the id of the folder it sits in
  (missing = on the stage), as deep as you like (`MAX_FOLDER_DEPTH`, 100, only stops a damaged file; a Frameling before 20 Dec 2026 cuts a chain deeper than 8 at the top). A layer's `folder` is the folder it sits in directly; every layer under
  a folder, in folders inside it too, sits next to the others in `layers`, so the flat list reads like the tree walked in
  order. Files from before folders could nest have no `parent` and open unchanged.

  The last five (film grain, wave, colour fringe, dark corners, motion blur) were added later: an older build opens a file
  that has them without those effects (unknown kinds are dropped on read), and a file from before them has none. Their
  settings are all optional on read and take their defaults (`EFFECTS` in `fl-doc/src/effects.rs`). Grain's moving pattern is
  worked out from the frame and the `seed` and `change` settings, never stored.

- Shapes can carry `effects?: LayerEffect[]` too (every kind of shape: stroke, fill, path, instance, text, particles). It is
  the same list a layer has, run on that shape alone before the layer's own effects. Optional: a file from before has none and
  writes back without the field, and an older build ignores it. `keys` are not kept (a shape's effects are the same on every
  frame); a bad list or kind is dropped on read (`with_shape_effects`, `fl-format/src/load/shapes.rs`). A shape with effects is left out of
  merge drawing (`mergeable`, `fl-geom/src/merge.rs`).

See `docs/effects.md`.

### Clips, markers, swatches, palette, tiles

- `Clip`: `{id, name, start, end, loop, direction?, repeat?}`, frames inclusive. `loop` repeats forever. When it is
  false the clip plays `repeat` times (a whole number from 1 to 999, missing = once) and holds the frame it ends on.
  `direction` is `'forward'` (missing), `'reverse'`, `'pingpong'` or `'pingpong-reverse'`. Forward and backward count
  whole passes. Back and forth counts **each direction as one**, like Aseprite: with 4 frames, repeat 1 is there only
  (1 2 3 4), 2 is there and back (1 2 3 4 3 2 1), 3 is there, back, there (1 2 3 4 3 2 1 2 3 4); the turn frames show
  once, and it holds the frame its last direction ends on. Forever goes round 0..n-1, n-2..1 without end.
  **Format 1** counted whole trips there and back (repeat N = 2N directions, and no repeat = one trip), so opening a
  version 1 file doubles the repeat of every back and forth clip (a clip with `loop: false` and no repeat gets 2); loops,
  forward and backward clips are untouched, and artboards' clips are migrated too (`double_bounce_repeats` in `fl-format/src/load.rs`). Old
  files have neither field on plain clips and play forward, exactly as before. The rules and the maths are in
  `fl-export/src/clip_play.rs` (`directed_position` for playback, `baked_positions` for exports, `still_positions` for stills).
  Exports: GIF, APNG, video, animated SVG and sheet frame lists bake the order and the repeats; a PNG sequence, PDF and
  Illustrator pages hold each frame once, in the order the clip starts (`stillPositions`). Godot and Phaser can use their
  own ping-pong for back and forth clips (preference `export.clipEngineBounce`, default baked): Godot's SpriteFrames
  `"loop": 2` (LOOP_PINGPONG) and the AnimationPlayer's `loop_mode = 2` for a clip that loops, Phaser's `yoyo` for a loop
  or an even number of directions. In Godot those show each end twice (checked in 4.8), so the default bakes; Phaser 3.90's yoyo plays
  the same as the baked list (each end once, checked in the real engine).
  `Marker`: `{id, name, frame}`. `Swatch`: `{id, name, color}`.
- `DocPalette`: `{name, colors, ramps?}`; `ramps` lists where each ramp starts.
- `Tileset`: `{tileWidth, tileHeight, tiles, nextKey, gridX?, gridY?, dataLayers?, terrains?, terrainMode?, nextTerrain?}`. `Tile`: `{key, name, frames: {drawingId, duration}[], collision?, data?, terrain?}`. Keys
  are never reused, so maps keep pointing at the right tile.
  - `collision`: `{shapes, oneWay?}`; a shape is `{kind: 'box', x, y, w, h}` or `{kind: 'polygon', points}` in art pixels from the tile's top-left corner.
  - `dataLayers`: `{name, type: 'bool' | 'int' | 'float' | 'string'}[]`, the named values every tile can carry; a tile's `data` is `{[name]: value}`.
  - `terrains`: `{id, name, color}[]` (ids are never reused); `terrainMode`: `'corners-and-sides'` (the default, missing), `'corners'` or `'sides'`. A tile's `terrain` is `{id, bits?}`, where `bits` says which terrain touches each of `right`, `bottom-right`, `bottom`, `bottom-left`, `left`, `top-left`, `top`, `top-right`.
  - While a tile is open for editing, these three live in the tile document's `ext['tiles.props']` and are written back with Done.
  - The Godot export writes them as a physics layer, custom data layers and one terrain set (see `fl-export/src/tileset.rs`).

### Clip flow (`f587827`)

`ClipFlow`: `{start?, transitions, positions?, inputs?, anyFirst?}`. `ClipTransition`: `{id, from, to, when: 'end' | 'trigger' | 'now',
trigger?, conditions?, blend?}`. Frameling's own playback ignores it (Try it in the Clip flow panel plays it); game engine exports and
Interactives read it as a state machine.

All of these are optional, so older files read unchanged (an older Frameling reads a `now` arrow as `end`, and ignores the rest):
- `inputs`: `{name, kind: 'toggle' | 'number', start?}[]`, named values the game sets. Names are unique, 40 characters at most, at most 32 of them.
  `start` is missing for off or 0.
- `conditions`: `{input, op: '>' | '>=' | '<' | '<=' | '==' | '!=', value: boolean | number}[]` on an arrow; all must hold. A toggle uses `==`
  or `!=` with a boolean. A check on an input that no longer exists is kept (it never holds, and the panel and exports say so).
- `when: 'now'`: the arrow goes the moment its conditions hold (with no conditions it never goes). `'end'` and `'trigger'` also need their conditions.
- `from: '*'` (`FLOW_ANY`): an "Any clip" arrow, from every clip except its own target. `positions['*']` places its box in the panel.
- `blend`: seconds of fade into the next clip, 0 to 5 (missing = a straight cut).
- `anyFirst: false`: a clip's own arrows are tried before the Any clip ones (missing = Any clip first). The first ready arrow wins.

The rules (`pick_transition`, `condition_holds`) are pure functions in `fl-doc/src/flow.rs`; `read_flow` in `fl-format/src/load/read.rs` validates the fields.

### Bones (`0b554d4`, stretch `d31ae80`)

- `Rig`: `{bones, poses?}`. Parents come before children.
- `Bone`: `{id, name, parent?, x, y, angle, length, pin?}` in rest position.
- `Pose`: `Record<boneId, BonePose>`; `BonePose` is `{r, x?, y?, s?}` (turn, joint move, stretch within
  `BONE_STRETCH`).
- `SavedPose`: `{id, name, pose}`.
- `LayerBind`: `{rig, bone, mesh?}`. With only `bone` the whole layer follows it; with a `SkinMesh` (`{points,
  triangles, bones, weights}`, flat arrays) it bends by weight.

### Sound (`0b554d4`)

`AudioClip`: `{id, name, start, volume?, muted?, data: Uint8Array, mime, duration?}`. `start` may be negative.

## The Interactives package (.flplay)

The native app doesn't write or open this package yet (no native equivalent yet). It was written by the Electron app (`playablePackage`, git history at `36ea6fc3`), a zip with media type `application/vnd.frameling.playable+zip`:

| Entry | What it is |
|---|---|
| `manifest.json` | `PlayableManifest`, below. |
| `atlas.png` | Every different picture once, trimmed and packed with 1 px padding and 1 px edge bleed. Stored, not compressed. |
| `source.frameling` | The editable document, unless it was left out. Players ignore it. |

`manifest.json` (`format: 'frameling-playable'`, `version: 1`):

- `app` (`'Frameling'`), `appVersion`, `name`.
- `width`, `height`: stage size in document pixels. `scale`: atlas pixels per document pixel.
- `fps`, `frameCount`: frames 0 to `frameCount - 1`. `documentFrames?`: see Clip `direction` below.
- `pixelArt`: draw with nearest-neighbour scaling. `background`: colour baked in, or `null` when see-through.
- `atlas`: `{image: 'atlas.png', width, height}`.
- `cells`: `{x, y, w, h, ox, oy}` per picture, in atlas pixels; `ox, oy` is where the trimmed picture sits in the
  whole frame (`width * scale` by `height * scale`).
- `frames`: the cell index for each frame. Held frames repeat a cell. Every clip starts and ends on cells of its own.
- `clips`: `{name, start, end, loop, runs}` counted from the package's first frame, clipped to the exported range.
  Names are made unique by adding `_`. `runs` is `{cell, frames, ms}[]`.
- `markers`: `{name, frame}`, sorted, within the range. Names may repeat.
- `layers`: `{name, kind, visible, opacity, pixelSize?}`, reference layers left out. Information only; frames are
  already flattened.
- `source`: `'source.frameling'` or `null`.
- Clip `direction` and `repeat` are not in the package: the Interactives player's clips are `{name, start, end,
  loop}` and play forward, looping or once. A clip that plays another way is baked: its frames in play order (once
  through for a loop, all the passes for N times, up to 5000 frames) are added to the end of `frames`, and the clip's
  `start`, `end` and `runs` point at them. Markers inside it are repeated where those frames are. `documentFrames` is
  then the number of frames the document itself has (the rest are baked passes), for a player that wants the whole
  animation without them. The flow's `frames` is the baked length and its `direction`/`repeat` are left out for such
  a clip. The `.frameling` source inside has the settings.
- `flow?`: when the document has a clip flow, `{start, states: {name, loop, frames, direction?, repeat?}[], inputs?: {name, kind, start}[], transitions: {from?, any?: true, to, on:
  'end' | 'trigger' | 'now', trigger?, conditions?, blend?}[]}` by clip name (`flow_manifest` in `fl-export/src/flow.rs`). `transitions` are in the
  order they are tried (the first ready one wins); an Any clip arrow has `any: true` and no `from`. Older readers ignore it.

Changes stay additive: a new field is optional, and anything that would break an older player bumps `version`.
The round trip (opening a `.flplay`'s source and saving back into it) has no native equivalent yet.

## Plugin packages

`fl-plugins/src/manifest.rs`. A plugin is a folder or `.zip` holding `manifest.json` and one script. A zip made by
"compress folder" with one shared top folder is unwrapped. Only `.json` and `.js` entries are read; the package may be
at most 8 MB unzipped and the script 2 MB. Frameling keeps an installed plugin as a small zip of the manifest and the
script (`packPlugin`).

`manifest.json` (`parseManifest` checks it and fills gaps):

| Field | Rule |
|---|---|
| `id` | Required. Lower case letters, numbers and dashes, 3 to 60 long, not starting or ending with a dash. Stays the same across versions. |
| `name` | Required, up to 60 characters. |
| `version` | Default `0.0.0`. |
| `description`, `author` | Optional, cut to 300 and 80 characters. |
| `main` | The script inside the package, default `main.js`. Must end in `.js` and contain no `..`. |
| `permissions` | Any of `document.read`, `document.edit`, `export`, `panels`, `network`. An unknown one refuses the plugin. |
| `network` | Required with `network`: https origins only (no http, credentials or wildcards). |
| `apiVersion` | Default 1 (`PLUGIN_API_VERSION`). Higher than the app's refuses the plugin. |

An update that asks for nothing new installs without asking again (`samePermissions`). The API, the sandbox and the
threat model are in `docs/plugins.md`.
