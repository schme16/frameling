# tabs (fb2-several-files), v1

Branch `wip/tabs`. Built on the media server (wt-tabs, target-tabs); nothing run on this PC.

## Done
- `fl-doc` Store::park / unpark (Parked), tests in `fl-doc/tests/park.rs`.
- `fl-app/src/app/tabs/` model (pure) and view (the row under the menus, placement A) and the Drawings list popup.
- `files/ctl_tabs.rs`: open into a new tab (blank untouched page reused; same file switches), switch with a copy of unsaved work first,
  close per tab (unsaved question about that tab only), quit sheet for several unsaved, per-tab recovery copies in
  `autosave/tabs/<doc id>/`, `autosave/session.json` and the ask-once `tabs.reopen` choice (also under Preferences > Behaviour).
- Commands `tabs.next` (Ctrl+Tab), `tabs.prev` (Ctrl+Shift+Tab), `tabs.list`; File menu entries; Ctrl+W still `file.close` (the tab).
- Help topic `tabs`.

## Decisions
- doc_version only ever goes up across a switch (a cache watching it alone still sees a new drawing); uid is per drawing.
- Switching waits while a copy is being cut (Asking, Choosing, Copying); a file being written (Writing) does not block it. The save's end finds its tab by drawing id.
- The window lands lifted pixels and half-drawn gestures before a switch (`App::land_for_switch`).
- Pixel selection, canvas turn/flip, timeline folds and the tile mode are not kept per tab (stage 3).

## Not in v1
- Whole-layer copy and the longer-layer question (stage 2), shared undo budget, drag to reorder, tab right-click menu.

## Looks (board)
- `tabs-row-dark.png`, `tabs-row-light.png`: the row with three drawings open (Paper doll puppet in front, Village tiles unsaved, Bouncing ball). Made with `--show tabs`.
- `tabs-switch-and-close-dark.mp4`, `tabs-switch-and-close-light.mp4` (H.264, yuv420p, 1280x800, 11 s): Ctrl+Tab twice, click two tabs, Ctrl+W on the unsaved one, Save changes? asks about that drawing only, Don't save, the tab closes and the next one comes forward.
- Help pictures: `native/help/tabs-dark.png`, `tabs-light.png`.

## How to re-run on the server
Sync with rsync to `~/frameling-build/wt-tabs/`, `CARGO_TARGET_DIR=~/frameling-build/target-tabs`, run under `flock -s ~/frameling-build/time.lock` and `xvfb-run`.
