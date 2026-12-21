# tool-wheel state

Branch wip/tool-wheel (worktree ../frameling-wt/tool-wheel). Build and test only on the media server (wt-tool-wheel, target-tool-wheel).

Done (code written, not yet built when this was first written; see the log below for the latest):
- fl-pen: BarrelAction::ToolWheel ("wheel", "Open the tool wheel").
- app/wheel/{ring,places,paint,mod}.rs: the ring (port of Barro radial.rs), places and wheel.json, picture, per-frame glue.
- host.rs: wheel_frame / wheel_pick / wheel_prefs; the command view.toolWheel; pen.suppress while the ring is up.
- Preferences > Pen and tablet: Tool wheel section (prefs/wheel_section.rs), search row pen.wheel.
- commands.json view.toolWheel (key backtick), menus.json (View), help.json + data/help/tool-wheel.md, tablet ACTIONS.
- help-media entry tool-wheel in entries_live2.py.

Decisions:
- A place is a command id (tools.pencil, edit.undo...), plus wheel.bigger / wheel.smaller (the wheel's own).
- Vector and pixel layers each have their own twelve; tilemap and the rest use the vector set.
- Hold key is fixed at backtick; the pen button is picked in the Pen buttons rows.

Next: build, cargo test --workspace on the server, shoot help media (tool-wheel dark and light) into native/help, record look mp4s into brand/ab/tool-wheel/.

## Update (later the same night)
- Built and shot on the server; the ring works in the real app (hold, flick, tap-click, Preferences section). Help clip in native/help/tool-wheel-{dark,light}.{mp4,-poster.png}.
- Command, help topic (words in extras.rs, TOOL_WHEEL_HELP) and View menu entry are native-only additions in extras.rs and shell/mod.rs, NOT in data/registry JSON, so the frozen TS goldens (counts, parse, search, keys, menus) are untouched.
- Look videos: brand/ab/tool-wheel/look-dark.mp4 and look-light.mp4 (full window, made by native/scripts/tool-wheel-clip.sh).
- Presses are the wheel's only while it is up and the frame it goes (pen.suppress).
