Library panel in the native app: every symbol, with a picture, to place, rename, edit and tidy
The Library tab is still a stand-in that says "Not in the native app yet". Electron's panel (`src/symbols/LibraryPanel.tsx`) lists every symbol in the drawing, sorted by name, each with a small picture of its first frame.

Build it in `native/crates/fl-app/src/app/edit/` (beside `symbol_panel.rs`) and plug it in over the stand-in:
- A row per symbol: picture (drawn the way `drawings/` draws its thumbnails, fitted with the same padding for every frame), name, "used N times", double-click the name to rename (`renameSymbol`).
- Place it: drag a row onto the canvas, and a "Place" button for those who do not drag. Dropping onto the canvas needs a drag that leaves the panel, which the dock's panel drag already does for panels; the canvas has to take a symbol drop (`placeInstance`).
- Row actions: Edit (opens it, `symbols.edit`), Duplicate, and "Delete unused symbols" (`symbols.deleteUnused`, which exists) with the count of unused ones.
- Empty library: the friendly explainer and a "Make a symbol" button (`symbols.make`).
- While painting a tile ("nested tag"): the one-line "You're painting a tile right now" note.
- A symbol cannot be placed inside itself (`wouldNestInItself`): grey the row with the reason.
Tests for the sorting, the usage counts and the no-nesting rule, a help topic update (`symbols`, both themes), before and after pictures. Take the stand-in row off `ALLOWED` in `native/crates/fl-app/tests/not_yet.rs` and `library` off `ALLOWED_PANELS` in `native/scripts/command-coverage.sh`; when both Camera and Library are built the stand-in mechanism in `dock/panel.rs` can go.
Cost: half a day to a day, most of it the drop onto the canvas.
