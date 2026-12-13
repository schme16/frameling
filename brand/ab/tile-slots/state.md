# tile-slots: state

Branch `wip/tile-slots`. Board task `tile-neighbour-slots`, option B of look-tile-neighbours-1 (right-click a copy for a menu, name on hover, no always-on labels).

Done (code written, being built and tested on the media server):
- `fl-doc/src/tiles/slots.rs`: pure model. Slots 1..9 (5 is the board itself), saved per artboard in optional doc field `tileSlots`
  (`{boardId: {"2": {board?, flipX?, flipY?}}}`). Set, flip, reset, share-with-every-artboard, fallbacks (board gone = same as this one).
- `fl-format`: typed `tile_slots`, reader `read_tile_slots` (drops odd answers), `tests/tile_slots.rs`, `docs/format.md`, withheld from reviewers.
- Render: `fl-app/.../canvas/extras.rs` `tile_copy_ops` draws the picked artboard (at the frame it was left on) and the flips.
- UI: `fl-app/.../tiles/slots_ui.rs` (hover name + hint, right-click menu through the shell's menu), host wiring in `host.rs`
  (right-click on a copy in tile mode opens the menu instead of painting with colour B).
- Commands: `tiles.slotsPick`, `tiles.slotsReset`, `tiles.slotsShare` (palette, Tiles menu, View > More view tools for the first).
- Help: topic `tile-neighbours` (+ link from `tile-mode`), picture `native/help/tile-neighbours-{dark,light}.png`.

Decisions:
- "Tile" = another artboard of the same drawing (sprites on boards included). Tileset tiles as slot sources are not done.
- "Use this layout for the set" is "Use this layout for every artboard": copies the layout to all boards (a board never shows itself by name).
- No thumbnails in the picker menu (the shell menu has names and ticks only).

Files here (all made on the media server with `native/help-media/shoot.py`, entries in `entries_more.py`; `HELP_EXTRA=1` adds the clip):
- `slots-menu-{dark,light}.png`: the right-click menu on the left copy, "Show another tile" open (this is also `native/help/tile-neighbours-*.png`).
- `slots-hover-*.png`: pointing at a copy: its name and "Right-click to change".
- `slots-after-*.png`: the left copy now shows "Road across" and the roads join up.
- `slots-pick-{dark,light}.mp4`: the whole pick, H.264, about 10 s.
Doc for the shots: `native/scripts/tile-slots-doc.py` (road set; `--plain` = no picks).

Left: commands `tiles.slotsReset` and `tiles.slotsShare` have no custom "why it is greyed" sentence, because the reasons golden
(`goldens/shell/reasons.json.gz`) has no bless command and goldens may only be changed that way. Add them there if wanted.
