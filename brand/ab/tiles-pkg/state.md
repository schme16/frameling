# tiles-pkg: state

Branch `wip/tiles-pkg`. Two tasks.

## Task 22: remember "tiles in the way" (build)

Status: done and tested on the media server (goldens for the new choice, four commands and help words regenerated from the Rust side). Not committed if the gh-account hook blocked it: changes are staged.

- Answer order when moved, pasted or sent tiles would cover others: the drawing's own `tileOverwrite` (replace / keep / ask), else the
  remembered choice `tiles.overwrite` (Preferences, Behaviour, "Tiles in the way"), else ask (today's behaviour, the default).
- `fl-doc/src/tiles/cover.rs`: pure pick logic, `set_cover` (one undo step), tests.
- File: optional top-level `tileOverwrite` (typed in `fl-format/src/types/doc.rs`, read and validated in `load/build.rs`, withheld from
  reviewers, `docs/format.md`, `fl-format/tests/tile_overwrite.rs`). Old files have none and use the preference.
- Sheet: Replace them / Keep what's there are now rememberable, Cancel is for this time only. New `rememberOff` on a choice makes the sheet
  start with "Remember my choice" unticked, so nobody turns on Replace by accident.
- Select tool options: "When tiles are in the way" with four buttons (Use my preference, Replace them, Keep what's there, Ask me each time).
  Same four as commands `tiles.coverMine/Replace/Keep/Ask` (palette, Tiles menu).
- Help topic `tile-select` updated.

Shots (dark and light each):
- `tiles-overwrite-sheet-*.png`: the question sheet when moved tiles would cover others. Replace them and Keep what's there can be remembered; Cancel is this time only; "Remember my choice" starts unticked.
- `tiles-overwrite-prefs-*.png`: Preferences, Behaviour, the "Tiles in the way" row on "Ask me" (default).
- `tiles-overwrite-prefs-kept-*.png`: the same row set to "Keep what's there".
- Not shot: the Select tool options buttons (the tool options panel would not come up in the headless run). Covered by commands and tests.

## Task tile-neighbour-slots: mock-ups only (no feature built)

All over a real shot of tile mode's 3 x 3 view (colours of the outer slots nudged to show they hold other tiles). Both themes.

- A (`neighbours-a-*.png`): a small button on the slot's corner when you hover it opens the picker right there; every outer slot always wears its name as a label.
- B (`neighbours-b-*.png`): no labels; hover a slot to see its name, right-click it for a menu (Show another tile, Same as this one, flip, use this layout for the set).
- C (`neighbours-c-*.png`): the canvas stays clean (name only on hover); a Neighbours card in the dock holds a small map of the 9 slots, a dropdown for the picked slot, a flip tick and "use this layout for every Bench tile".
