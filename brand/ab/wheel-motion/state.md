# wheel-motion (board task wheel-motion)

Done: the tool wheel's open and goodbye redone as the user asked.
- Open: the wiggly middle fades in (0.09 s), then the places and their lines fan out from under it, a touch after one another round the
  ring (whole open 0.28 s, eased out).
- Pick: the rest fan back in to the middle; the picked circle flies straight over the middle (0.2 s), grows into the middle's wiggle in the
  accent colour and replaces the tool shown there; then the middle and the landed circle fade (all done 0.29 s). A quick action (undo, bigger...)
  flies over and fades without becoming the "tool in hand". Esc / let go on nothing: all fan in, the middle fades.
- Reduce motion: appears and goes at once. A flick that picks mid-open starts the goodbye from where the open had got to.
- The 0.5 s melt/linger (BYE_FOR, BYE_HOLD, melt, pop, opened) is gone.

Code: wheel/motion.rs (pure timing maths, tested), wheel/paint.rs, wheel/wiggle.rs (outline_blend), wheel/mod.rs (Wheel.last_look: what the
ring drew last, so the goodbye shows the old tool in the middle), app/host.rs (wheel_frame).
Debug builds only: FRAMELING_WHEEL_SLOW=6 runs the motion six times slower (wheel-shots.sh SLOW=6, modes opening and pick for stills).

Files here: after-{dark,light}.mp4 (real speed: open, aim two tools, pick), after-slow-*.mp4 (6x slower), open-slow-*.png and pick-slow-*.png
(stills mid-open and mid-pick, slowed), calm-*.mp4 (Reduce motion).
