# wheel-cute (board task tool-wheel-cute)

Done: the tool wheel restyled (paint.rs only, plus icon and colour per place in places.rs/host.rs, one new icon "swap" in extras.rs).
Picked: tiles. Round-cornered tiles on a circle, each with its little picture (the tool's own icon) and a small name, tinted by kind
(peach draw, grape choose and move, rose colours, mint sizes, sky undo/redo/view). A sticker in the middle shows what is in hand and turns
into the place the pointer is heading for. Honey is the pointer colour, as everywhere else in the app. A honey bead on the sticker's rim
shows the direction. Places pop open one after another (0.13 s each, 6 ms apart), the pointed-at place swells for 0.09 s. Reduce motion
(Preferences) turns both off. Soft shadows and a soft mist under it, no hard edges.

Variants shot (dark and light each): tiles (picked), candy (round bubbles with name tags outside, more colourful), quiet (tiles all in
the panel colour, only the little pictures coloured). Code for candy and quiet was removed once tiles won; the pictures are kept.

Files: before-*.png/mp4 (the old wheel), tiles-*.png (picked), candy-*.png, quiet-*.png, final-*.png and final-*.mp4 (the finished one,
opening and picking), final-calm-dark.png (Reduce motion on).
Script: native/scripts/wheel-shots.sh <still|clip> <dark|light> <out> (FRAMELING_WHEEL_STYLE is gone).
