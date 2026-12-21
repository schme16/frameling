# Several drawings open at once: tabs in one window

Board: `fb2-several-files`. The user chose tabs in one window (`q-several-files-tabs`).
Mock-ups of where the tab row sits: `brand/ab/tabs-plan/`.

**Status (14 Dec 2026): stage 0 and stage 1 are built** (branch `wip/tabs`). The user's answers: the row sits under the menus (A); only
Ctrl+Tab and Ctrl+Shift+Tab switch, plus the list button at the row's end (Ctrl+1 stays Zoom to 100%); Open, recent, examples, drops
and the command line always make a new tab, and an untouched blank page is reused; reopening the tabs on launch is an ask-once choice
(`tabs.reopen`, listed in Preferences > Behaviour). Where it lives: `fl-doc/src/store.rs` (`park`, `unpark`, `Parked`), `fl-app/src/app/tabs/`
(`model.rs`, `view.rs`), `fl-app/src/app/files/ctl_tabs.rs`. Per-tab copies are in `autosave/tabs/<doc id>/`, the open tabs in
`autosave/session.json`. Not built yet: stage 2 (whole layers, `ClipExtras`, the longer-layer question), the shared undo budget, and most of
stage 3 (per-tab pixel selection and folds, drag to reorder, tab right-click menu).

## What Sarah wants

Several drawings open together, and copy and paste of selections and whole layers between them. Copying a selection
already goes through the app's own clipboard (shapes, pixels, tiles), and that clipboard belongs to the app, not to a
drawing, so it carries over from one tab to the next with no extra work. What is missing is the tabs themselves, safe
saving of each one, and copying whole layers.

## How the app holds one drawing today

One `Rc<RefCell<Store>>` is shared by well over a hundred places (every tool, panel, the timeline, canvas, files, quests).
The Store holds the document, its pictures (`blobs`), the undo and redo stacks, the view's state (`UiState`: frame,
active layer, selected shapes, zoom, pan, file path, unsaved flag, plus tool and colours), and a few counters that
caches watch: `doc_version`, `version`, `loads` and `stamp()`. It already has a way to put a whole drawing aside and work
on another one with its own history: `enter_nested` (a tile being edited). `Store::load` replaces everything and bumps
`loads`, and a dozen places (canvas refit, timeline cache, tile state, flow, rig, pet, quests) reset when `loads`
changes. That is exactly the behaviour a tab switch needs.

### Per drawing (goes with the tab)

- In the Store: the document, pictures, undo and redo, frame, active layer, selected shapes, zoom and pan, file path,
  unsaved flag, light table, onion settings, `doc_version` and the stamp's id.
- In the document itself (saved with it): guides, the active artboard, the symbol edit stack (`editing`, memory only),
  tile mode is not (see below), tileset, palette, swatches.
- Outside the Store, in the app: canvas turn and flip, "auto fit" flag, the clip being looked at (`canvas`); the open
  tile (`nested`, in the Store); pixel selection and any lifted pixels (`draw/pixel`), a transform in progress,
  the timeline's open and shut folders and scroll, tile mode (`ViewOpts.tile_mode`, Shift+T) and the tile brush.
- In files (`files/ctl.rs`): `autosaved` (which version the recovery copy has), `seen_version`, `changed_at`, the save
  in progress (`Busy`), the window title.
- Keyed by the drawing's id: versions library and its baseline, timelapse, live share and review, the remote door.

### Per app (stays when you switch)

Tool, colour A and B, brush, tool options, preferences, remembered answers (`choices`), dock layout and workspace,
the recent list, the clipboard (shapes, pixels, tiles), recent colours, the brush library, Quill and quests progress,
shortcuts, theme, plugins.

## Data model: one Store that can park drawings

Two shapes were possible.

- **One Store per tab.** Cleanest on paper, but every holder of the `Rc` would have to follow the active tab: well over
  a hundred places. Rejected.
- **One Store, with the other drawings parked** (chosen, and what the board plan said). The Store stays the single
  handle. Switching swaps the active drawing for a parked one. Nothing that edits a drawing changes.

New in `fl-doc/src/store.rs`:

- `Parked`: the document, blobs, undo and redo stacks, the per-drawing part of `UiState`, `follow`, the nested tile
  edit if any, `doc_version`, the Store-uid it was using, and the Store's `last_patches`/join state cleared.
- `Store::park(&mut self) -> Parked` and `Store::unpark(&mut self, Parked) -> Parked` (put one in, hand the current one
  back). Both refuse while a group of changes is open (`groups_open > 0`) or a stroke is mid-way; callers switch only
  between gestures.
- Each drawing keeps its own **uid** and **doc_version** (the Store's `stamp()` is `uid << 40 ^ doc_version`).
  This matters: if two tabs shared one uid, tab A at version 5 and tab B at version 5 would share a stamp, and any
  cache keyed by stamp would show the wrong drawing.
- `loads` is bumped on every switch, so canvas, timeline, tiles, flow, rig, pet and quests reset as for an opened file.
  The canvas needs one small rule: after a switch to a tab it has seen, restore its zoom and pan (`pull_view`) instead of
  fitting the page.
- Tool, colours and brush stay put (`load` already keeps them).
- Settlers and guards are closures on the Store, so they stay installed and work on whichever drawing is in front.

The tab list itself (order, which is active, names, the parked drawings) lives in a new `fl-app/src/app/tabs/`
folder: `model.rs` (pure: order, which tab is next after a close, duplicate names), `view.rs` (the row), `commands.rs`.
Parked drawings stay in the packed form the Store already uses (`enable_packing`), so a parked vector drawing costs
little. Pictures are shared byte arrays.

## What changes in files (`files/ctl.rs`)

The seams are already there: `After::Load`, `After::Make`, `After::CloseDrawing`, `After::Quit`, and `guard()` that asks
about unsaved work.

- **Open, New, templates, import, recent, drag and drop, command-line paths** become "put in a new tab". `After::Load`
  and `After::Make` stop calling `Store::load` on the open drawing and call `tabs.open(...)`, which parks the
  current drawing and loads the new one. No unsaved question is needed.
  - If that file is already open in a tab (same `path_key`), switch to it and say so.
  - If the front tab is empty and untouched (never edited, never saved, blank), the new one takes its place, like a
    browser reusing a blank tab.
- **Close tab** (`After::CloseDrawing`): asks about that tab only if it is unsaved (`guard()` per tab). The tab to its right
  comes forward, else the left. Closing the last tab leaves one blank untitled tab and the welcome screen, as closing
  does now. Ctrl+W (`file.close`, already bound) becomes Close tab.
- **Save, Save as, Send a copy, versions** act on the front tab only. The save worker takes a snapshot of the Store
  over several frames, so switching while a snapshot is being cut would tear it. Switching waits (a frame or two) while
  a copy is being made, or restarts the copy (it already restarts when the drawing changes).
  The save's "finished" step finds its tab by document id: the front tab gets `mark_saved`, a parked tab has its
  parked path and unsaved flag updated.
- **Window title**: the front tab's name, with the unsaved dot, as today (`window_title`). The tab shows the same name;
  a tooltip gives the full path. Two tabs with one name show the folder too ("Cat (Sarah)").
- **Autosave and recovery**. Today there is one slot (`autosave/current.frameling` + `.json`) and one set of "kept"
  copies. With tabs, each unsaved drawing needs its own: `autosave/tabs/<doc id>.frameling` + `.json`, plus
  `autosave/session.json` (tab order, paths, which was in front). The front tab is copied every 60 s as now. A tab is
  copied when it is parked if it has unsaved changes, because a parked tab cannot change, so that one copy keeps it safe.
  On launch, "Recover unsaved work" lists every copy found and can bring each back as its own tab. The old
  `current.*` slot is still read, so copies from an older build or Electron are still found. Saving or closing a tab
  clears its own copy only.
- **Quit with several unsaved**: one sheet that lists each unsaved drawing with Save, Don't save, and a Cancel for all
  ("Save all" and "Don't save any" at the foot). Don't save keeps the week-long recovery copy for each, as today
  (`What::Keep`). Quit also waits for any save still being written.
- **Restart** (`set_reopen`) reopens every tab by path, not just the front one.

### Open: new tab, or replace?

Recommended: a new tab, always, with no question. Replacing the front drawing is what people had to do before, and a
tab costs nothing. An ask-once question here would make every first-time user think about a thing they should not have
to think about. If the user wants it, it can be a preference ("Open puts the drawing: in a new tab / in place of the
front one").

## Keys and commands

All as commands with palette entries; the help audit and the shortcut-clash check cover them.

| Command | Keys | Note |
|---|---|---|
| Next / previous drawing | Ctrl+Tab, Ctrl+Shift+Tab | also Ctrl+PageDown / Ctrl+PageUp |
| Close drawing | Ctrl+W | already `file.close`; now closes the tab |
| Jump to drawing 1 to 9 | clash: Ctrl+1 is "Zoom to 100%" (`view.zoom100`) | see open questions |
| Open drawings list | none | a "Drawings" submenu in File (next to Open recent), and the palette lists them by name |
| Close other drawings, Reveal file, Copy path | tab right-click menu | later |
| Reopen closed drawing | not Ctrl+Shift+T (it is `tween.make`) | later; uses the recovery copies |

Middle-click on a tab closes it. A tab shows a close cross when it is in front or hovered, and a dot when unsaved.
The row takes the dock's own tab look (rounded top, yellow when in front) so it reads as familiar.

## Dragging a tab out into its own window

Not in v1, and probably not at all. A second window means a second copy of the whole app state, and everything shares
one `Rc` on one thread. If Sarah's need is "see two drawings side by side", a later option is a split view of two tabs
in one window.

## Memory limits

Each tab brings its own undo history (capped at 192 MB per drawing today, `HISTORY_BYTES`). Ten big drawings could
hold gigabytes. Plan:

- Parked vector drawings stay packed; parked pictures are shared byte arrays, so they cost what the file costs.
- A shared undo budget across all tabs (suggested 384 MB). When over, the oldest steps of the least recently used tab
  go first. The front tab always keeps its newest 10 steps (`ALWAYS_KEEP`).
- A gentle toast at 10 open drawings ("Lots of drawings open. Frameling may slow down. Close some if it does.").
  No hard limit.
- Measure with `/perf`: switch time with two 200 MB drawings open (target: one frame of our own work, plus one redraw),
  and memory with ten tabs of a typical drawing.

## Copying whole layers between tabs

What exists: `duplicate_layer` (copies a layer and its drawings in one drawing) and `layer_to_artboard` (copies a layer
to another artboard of the same drawing, with its own drawing copies, and leaves behind things that point at other layers).
Layer-to-tab is the same operation with a second document as the source, so it should reuse their shape: a pure
function that, given the source document and blobs, a layer id and the target document, makes the new layer, its
drawings, the byte copies (`BlobCopy`), and whatever the layer needs added to the target.

**What a layer brings with it**

| Thing | What happens |
|---|---|
| Cels and their drawings | New ids; drawings copied (packed ones unpacked first); shared drawings stay shared among the copied cels |
| Pixel drawings (RGBA) | Bytes copied. The layer keeps its own pixel size |
| Symbols its shapes use (`instance.symbolId`) | The symbol's definition is added to the target (nested symbols too). A symbol that already has the same id and the same content is reused, else added under a new id |
| Tilemap layer: tiles it uses | The used tiles (their frames, collision, data, terrain) are added to the target's tileset and the cells' tile keys are remapped. Tile size must match, else the paste says why and stops |
| Pixel palette | Pixels are RGBA, so nothing is needed. A layer with a palette lock keeps the lock only if the target palette has those colours; else the lock is dropped, with a note |
| Swatches | Not needed (colours are inline). Later: "add its colours to my swatches" |
| Gradients, effects, blend, opacity, mask flags | Inline in the layer: kept |
| Pair (vector plus pixel halves) | Both halves go together, as duplicate does |
| Folder, "clip to layer below", bone attachment, mask, a camera layer | Point at other layers: left behind, and the toast says what was dropped (as `layer_to_artboard` does) |
| Bones layer (rig) | Its own bones come along; layers bound to it do not |
| Timing | Frame numbers are kept. If the layer is longer than the target, an ask-once question: extend the drawing / trim the layer. If the frame rates differ, nothing is retimed (mentioned in the toast) |
| Stage size | Same top-left position; no scaling |
| Shapes with a "words on a curve" source | Already handled within a selection by `fresh_copies` |

Paste is **one undo step in the target** (`Paste layer`). The same "bring along" step is needed for selected shapes (a
selected symbol instance pasted into another drawing would otherwise point at nothing) and for tile cells, so the
clipboard holds the extras it needs at copy time (`ClipExtras`) and the paste adds what the target lacks.

Entry points: Layer menu "Copy layer" and "Paste layer" (palette and the layers panel's right-click), and
"Copy to drawing >" in the layer's right-click menu with the open tabs listed (does the copy, switches to that tab, pastes).

## Delivery in stages

Each stage ships alone, with its tests, commands, help topic (with picture and clip in both themes), and a look for the
tab row.

**Stage 0: the store can park a drawing (no UI).** `Store::park`/`unpark`, per-drawing uid and version. Tests (in
`fl-doc/tests`): park then unpark gives back the same document, the same undo and redo (undo works step by step and
redo is intact), the same frame, selection, zoom and pan; the stamp differs between two drawings at the same version;
`loads` bumps; refused while a group is open; a nested tile edit parks and comes back; packed drawings stay packed;
undo labels and `history_for_save` match before and after.

**Stage 1 (v1, the smallest useful slice): tabs for opening and switching, safe, with selection copy between them.** The tab row
(from the look the user picks), New, Open, recent, examples, drag and drop and the command line all open in a new tab,
click or Ctrl+Tab switches, Ctrl+W closes with the unsaved question for that tab, per-tab recovery copies and the
quit sheet, the title and `Drawings` list, and copy and paste of selections across tabs (pixel and plain vector, which
needs only a check that paste works on a swapped drawing). Tests: `tabs::model` (order, next after close, duplicate
names, same-file-open finds the tab); a ctl test for open-in-new-tab, close with unsaved Save / Don't save / Cancel,
quit with two unsaved, a save finishing while another tab is in front, autosave of a parked unsaved tab, recovery
finding two copies; a canvas test that a switch restores zoom and pan; a copy-paste test between two stores' worth of
drawings.

**Stage 2: whole layers and the things shapes point at.** `layer_into_document` pure function, `ClipExtras` for symbols and
tiles, Copy layer / Paste layer, "Copy to drawing", the ask-once question for a longer layer. Tests: every row of the
table above, one at a time, in `fl-doc/tests`; the pasted layer renders the same pixels in the target as in the source
(golden); one undo step takes it all back.

**Stage 3: polish.** Per-tab pixel selection and timeline folds, drag to reorder, tab right-click menu, duplicate-name
labels, reopen closed, restore all tabs on launch, hover thumbnail card (if variant C), overflow list for many tabs,
share and review ending cleanly when its tab closes.

## Risks

1. **Caches keyed by version without `loads`.** Anything that watches `doc_version` but not `loads` could show the
   wrong drawing after a switch. Mitigation: unique uid per drawing, `loads` bump, and a pass over every `doc_version` user
   (the grep lists about 15) before Stage 1 ships; a test that switches tabs with each panel open.
2. **A save in progress while switching.** The snapshot reads the Store over several frames (see `Busy::Copying`).
   Mitigation above; test it.
3. **Mid-gesture switches.** A stroke, a lifted pixel selection, a transform session, a text box being typed in. v1 lands
   or cancels these before parking, the way pressing a tool key does today.
4. **Things that follow the drawing's id** (versions baseline, timelapse, live share and review, remote door, Quill, quests).
   A switch looks like "opened a new drawing" to them. Check each one reads sensibly; share/review should end or ask.
5. **Memory** with many big drawings (above).
6. **Shortcut clashes.** Ctrl+1..9 (`view.zoom100`), Ctrl+Shift+T (`tween.make`).
7. **Recovery format.** Per-tab files change the folder shape the Electron app used; old copies must still be read.
   The format of the `.frameling` file itself does not change.
8. **Tests and harnesses** that call `Store::load` and assume one drawing (the roundtrip tests, shot scripts) need a
   check, since `load` into the front tab and "open in a new tab" are now two different things.
9. **The remote door and scripts** act on the front tab; they should be told which tab is in front.

## Open questions for the user

1. Where the tab row sits: A (under the menus), B (in the title row), or C (browser-style above the menus).
2. Jumping straight to a tab: leave Ctrl+1..9 as zoom 100% and only offer Ctrl+Tab and the list, or take Ctrl+1..9 for tabs
   and move "Zoom to 100%" elsewhere (Ctrl+0 is Fit), or use Alt+1..9 (Alt+1 to 3 are hold 1 to 3).
3. Open: always a new tab (recommended), or a preference to open in place of the front drawing.
4. Should the app remember its tabs between runs (reopen them all on launch)?
5. Layer pasted into a shorter drawing: ask once (extend / trim), or always extend.
