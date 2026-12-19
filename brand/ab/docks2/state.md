# docks2 state (board task panels-responsive-docks)

Branch wip/docks2, worktree /mnt/109313D2109313D2/projects/frameling-wt/docks2. Server: ~/frameling-build/wt-docks2, target-docks2 (delete both when done).

Done
- Survey of all 31 panels, side and bottom, small and large, dark (survey.md, before-sheets/).
- Shared rule in `native/crates/fl-app/src/app/dock/flow.rs` (is_wide, cols_for, split_widths, Two, assign, columns) with tests; ui.rs re-exports COLUMN_W, is_wide.
- Panels moved onto it: Preview, Palette, Layers, Effects, Artboards, Colours (uses cols_for); wrap fixes in Align, Repeat, Artboards, Preview;
  Particles, Layers, Effects, Artboards, Preview added to FILLS_WIDTH in dock/ui.rs.
- Survey tools: native/scripts/dock-survey.sh; dock demo verbs side-<panel>, +select (dock/demo.rs, host.rs calls demo::select each frame until it takes).
- Looks: look-<group>-<theme>.png in this folder (preview-palette, layers-effects-artboards, align-wrap; dark and light).

Not done: Properties keeps one column (drag-to-reorder depends on it); Tool options, Tileset, Quill, Position left as they were.
Next if continued: Quill's Room tab picture clips in a short dock; Position's fields could be 3 across when wide.
