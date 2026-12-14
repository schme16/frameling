# wheel-active (board task wheel-motion, follow-up on wip/wheel-active)

The user's note: "the currently active tool (if present on the picker) should start pre-selected, and show as active".

Done:
- When the wheel opens and the tool in hand is one of its twelve places, that place starts out chosen: in the accent colour (as the
  in-hand tool already was), wiggled with the honey edge from the first frame, shown in the middle, and the line under the ring reads
  "<Tool>: in hand now, let go to keep it". If the tool is not on the ring, nothing is chosen, as before.
- Pre-selected means: it is the aimed place until the pointer goes anywhere (past the dead zone). Aiming elsewhere wins. Having gone out
  and come back to the middle, nothing is chosen (a let-go there puts it away, as before).
- Let go (held longer than a tap) without moving, or click in a left-open ring without moving: picks the in-hand tool, so the ring
  fans in with it landing in the middle. The host runs nothing for it (picking the tool already in hand changes nothing).
- A quick tap still leaves the ring open; flick, pen barrel and Esc are unchanged.
- Help: data/help/tool-wheel.md says it (475 words); help clips tool-wheel-{dark,light}.mp4 and posters re-shot; help goldens re-blessed.

Code: wheel/ring.rs (Input.in_hand, Open.pre, pointing, update), wheel/mod.rs (Frame.tool, place_of_tool), wheel/paint.rs (hover starts
at 1 for the chosen place; the "in hand now" words), app/host.rs (passes the tool, skips re-running the tool in hand).
scripts/wheel-shots.sh: new AIM2="dx dy" for where the clip's second flick goes.

Files here: open-{dark,light}.png (just opened, brush in hand: the brush place is accent and chosen), clip-{dark,light}.mp4 (open with
the brush shown active, aim the pencil then the eraser, let go: eraser taken; real speed, H.264).
