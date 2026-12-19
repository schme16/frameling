# wheel-wiggle (board task tool-wheel-wiggle)

Done: the tool wheel redrawn as the user asked. A wiggled circle in the middle (nine soft ripples, the theme picker's gentle sway), a plain
circle for each place with its little picture and name, and a line from each to the middle. The tool in hand is in the accent colour (circle and
line). The place the pointer is heading for lightens with a honey edge and its outline eases from circle to wiggle (0.2 s, a little spring), and
back to a circle when the pointer moves on; interrupting it mid-way carries on from where it is. After a pick the wheel melts for 0.5 s and the
picked circle fades from its own colour into the accent (0.22 s) before it goes. Reduce motion gives the end states with no morph or fade.

Decisions: hovered does NOT turn honey (honey only marks the aim, as everywhere in the app), so the accent is the only "selected" colour.
The melt after a pick exists so the fade can be seen at all (the ring used to vanish the instant the key came up).
Long names ("Paint bucket") drop to a third, smaller font size before being cut.

Code: wheel/wiggle.rs (shape maths, tested), wheel/paint.rs, wheel/mod.rs (Wheel.bye), wheel/ring.rs (Ring::since), app/host.rs (wheel_frame).
Script: native/scripts/wheel-shots.sh <still|pick|clip> <dark|light> <out> (new `pick` = picture taken PICK_WAIT seconds after the let-go).

Files:
- before-*.png / before-*.mp4: the previous wheel (tiles), from wheel-cute.
- after-idle-*.png: open, nothing aimed at (Brush in hand, accent). after-hover-*.png: heading for Eraser.
- after-pick-start-*.png: 0.05 s after the let-go. after-picked-*.png: 0.3 s after, the picked one settled into the accent as the rest melt.
- after-*.mp4 (H.264): opens, hovers Eraser then Redo (the morph both ways), picks Redo (the fade).
Help clip and poster re-shot in both themes (native/help/tool-wheel-*), words in data/help/tool-wheel.md updated.
