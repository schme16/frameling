# panel-fixes state (board tasks 28 and 29)

Branch wip/panel-fixes, worktree /mnt/109313D2109313D2/projects/frameling-wt/panel-fixes. Server: ~/frameling-build/wt-panel-fixes, target-panel-fixes
(delete both when done). Surveys: native/scripts/dock-survey.sh with DOCS= (tiles-doc.py, rig-busy-doc.py, slices-doc.py).

Done
- Task 28: the red boxed text was egui's debug "widget id used twice" warning. `Id::unique("sy-make")` was used by the "Make the selection a symbol"
  chip and the "Make in-betweens" chip, which show together when a plain shape is picked. Now `sy-make-symbol`, `sy-make-camera`, `sy-make`.
  Two more same-file reuses made distinct (quill-doodle-done, timelapse-not-now). Tests: `dock/idcheck.rs` reads egui's warning back out of a
  frame's shapes; the symbol panel is drawn in each state and fails with the old ids; a source scan fails when a file writes one
  `Id::unique("words")` for two widgets (a short allow list of data keys and exclusive branches).
- Task 29: Position and size (cells per row 2 / 3 / 6 by width, `flow::cells_per_row`, `edit::widgets::Cells`), Tileset (tiles left, the
  picked tile's parts and terrain right, `flow::Two`), Tool options (brush: picture and picker left, size and actions right; other tools keep a
  460 column; panel added to FILLS_WIDTH), Quill's Room (drawn in a scaled layer when the dock is too short, `room::RoomMap`, never under half
  size). Slices and Rig busy states shot with new docs (native/scripts/slices-doc.py, rig-busy-doc.py).

Look sheets: look-<panel>-<theme>.png here (before | after; side 230 / 460, bottom 200 / 300).
