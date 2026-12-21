# help-shots2 (board task 26): state

Done (everything staged, not committed; the gh-account hook blocks agents):
- The right-dock crops were wrong for two reasons. (1) `shoot.py` started the 'right' and 'left' crops at the canvas top, which moved down
  44 px when the tool options went along the top: they now start under the menu bar (`dock_top`), and `maxh` limits a crop's height.
  (2) The right dock is one scrolling Properties list, so a panel was shown wherever the list happened to be. New `panel <id>` verb in the
  `--cmd-file` (cmd_feed.rs, `DockModel::reveal_at_top`): brings a panel forward (never hides it, unlike `view.panel.*`) and scrolls its
  heading to the top, asking again for 12 frames because sections grow once drawn. `entries.panelise` turns every `crop="right"` entry
  (or one with `panel=`) into a filming that does it; a picture becomes the last frame (`still`). `after=[...]` adds steps (scrolling).
- palette-picture: the native file dialog cannot be answered on a hidden display, so the shot hung for ever. `FRAMELING_PICK_FILE` makes
  `Picker::pick_file` return that file; make-docs.py writes sunset.png. The "Colours of a picture" window now opens in the middle (it opened
  at the top-left corner).
- crash-notes: last-crash.json is written into the settings folder (`files=` on an entry) and the command run in the live window, with reports on.
- curves-levels: pixel workspace, More contrast picked. tile-values/tile-terrains: Water tile picked, scrolled to its values/terrain.
- selection-numbers cut before Symbol and motion (that section shows a debug-build "widget id twice" warning from `Id::unique("sy-make")`).
- shoot.py runs each shot in its own process group and kills the group on a timeout (the hung app used to outlive its shot).
- Re-shot, both themes: 49 entries (all right/left crops, panels, artboards, effects, quill, tileset, palette, preview, crash, curves).
  Before | after sheets (dark): sheet-1..9.png here.

Not done / gaps (board tasks 30 and 31):
- pixel-brush-curves: the native pixel brush has no response-curve editor ("Pen, speed and fade" never ported), so the clip now films
  `pixelbrush.feel` stepping with its messages. pixel-brush-dynamics shows only the plain More dropdown.
- crash-notes help describes Quill's offer; the native app has a plain card and window (Quill's `crash.offer` line is unused).
