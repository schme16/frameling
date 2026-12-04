# "Not in the native app yet": the sweep

Found by reading every user-facing string in `native/crates` for the waiting phrases, and by asking the running app which of the
registry's 1038 commands have no handler and which panel ids are only a stand-in (`native/scripts/command-coverage.sh`).
Rough cost is for one person, including the tests, a help line and pictures: **S** under 2 hours, **M** half a day, **L** a day or more.

The headline: **no command is greyed for lack of a handler any more** (0 of 1038), and every panel but two has a body.
What was left were stale greyed menu rows and notes.

## Built or removed on this branch

| # | Placeholder | Where it shows | What Electron does there | Cost | Plan |
|---|---|---|---|---|---|
| 1 | "Change the tools..." greyed, "not in the native app yet" | Right-click the tool strip | Opens the Change the tools panel | S | **Built.** The panel already existed (`view.toolbarBuilder`); the menu row now opens it |
| 2 | "Make in-betweens (tween)" / "Remove in-betweens" greyed | Right-click a drawing in the timeline | Makes or removes in-betweens for that drawing | S | **Built.** Same code as the palette command, aimed at the drawing that was clicked |
| 3 | "Make a symbol from the whole animation" greyed | Same menu | Turns the layer's drawings into one looping symbol | S | **Built** |
| 4 | "Make it bounce / wobble / float / pop in / shake / fade in" greyed (6 rows) | Same menu | One-click motions | S | **Built.** Runs the `motion.*` commands; greyed with a reason only when there is no drawing, the layer is not drawn, or the drawing already has in-betweens |
| 5 | "Effects and blend..." greyed | Right-click a layer | Brings the Effects panel forward | S | **Built.** New `Hub::show_panel`, done by the host between frames |
| 6 | "See-through, blend and effects..." greyed | A folder's menu | Picks the folder's first layer, brings Effects forward | S | **Built** |
| 7 | "Move, size and turn the picture" greyed | Right-click a layer that holds a reference picture | Starts placing the picture on the canvas | S | **Built.** Runs `reference.place` |
| 8 | Clip section of Properties: stand-in saying "Not in the native app yet" | Properties, and "Show how it plays in Properties" on a clip | Which way the picked clip plays and how often | S-M | **Built.** `timeline/clip_panel.rs`; edits go through the clip menu's own ops |
| 9 | "This tool's options are not in the native app yet" | Tool options for a tool with no `match` arm | "This tool has no options." (only Shape hints reaches it) | S | **Fixed.** Says what Electron says |
| 10 | "This layer is a pixel layer. The brush, pencil and eraser for pixels ... come to the native app" and the same for the paint bucket | Tool options on a pixel layer | Pixel options | S | **Removed.** Unreachable: pixel layers get their own pixel options before these lines |
| 11 | "Tips come to the native app with the brush work." | Vector brush options | Nothing (the tip picker is in the brush picker) | S | **Removed.** Stale: the tip editor and picker exist |
| 12 | Greyed "Plain brush" select, "Brush libraries come to the native app with the brush work" | Brush options, only when no brush library is loaded | Brush picker | S | **Removed.** The library is always there in the app |
| 13 | Greyed "Pen feel, grain and parts" select | Pixel brush options | The pen's feel rows | S | **Removed.** The rows sit right below it (`pen_options`) |
| 14 | `prefs/later.rs`: "Arrives with the streaming tools" on every Streaming row | Preferences > Streaming, only when the streaming parts did not start (a test, a picture of the window) | Real rows | S | **Reworded.** The page is real in the app; the greyed fallback now says "Off while the streaming tools are not running." |
| 15 | Greyed "Not in the native app yet." row | Preferences > Diagnostics, any row without its own code | Real rows | S | **Removed.** Every row has its own code now |
| 16 | `NOT_YET` constants (`shell/commands.rs`, `timeline/grid_menus.rs`, `timeline/layer_menu.rs`) and the "is not in the native app yet" toast | Palette, menus, greyed commands | n/a | S | **Removed.** What is left is `NO_HANDLER` ("This can't be used right now") for a command taken away while the app runs |
| 17 | "(not here yet)" | Preferences > Menus, a menu entry naming a command that does not exist | n/a | S | **Reworded** "(not a command any more)" |
| 18 | "Comes in a later version of the new Frameling", "is not made by this version yet" | Export dialog / errors for a format that is not live | Every format is live, so unreachable | S | **Reworded**, no "later" |
| 19 | "Bones aren't in the new Frameling yet" and "Drawings bent by bones are left out for now" | The notes after an export | Nothing: the renderer never reports them any more (bones and bent drawings are drawn, SVG writes the mesh) | S | **Removed** the two dead notes |
| 20 | Stale doc comments (Quill "not in the native app yet", question sheet, general page, SVG bent drawings) | Source only | n/a | S | **Fixed** |

## Still waiting on a big job

| # | Placeholder | Where it shows | What Electron does there | Cost | Plan |
|---|---|---|---|---|---|
| A | Camera panel: stand-in "Not in the native app yet" | Properties > Camera | Look through the camera, X / Y / Zoom / Turn on this frame, "Whole stage again", in-betweens, distance from the camera (parallax) per layer | M | **Own task** `native-camera-panel` (body in `new-tasks/`). The camera tool, `camera.*` commands and parallax maths already exist |
| B | Library panel: stand-in "Not in the native app yet" | The Library tab | Every symbol with a picture, drag onto the canvas, rename, duplicate, edit, delete unused | M-L | **Own task** `native-library-panel` |
| C | "Play all in order isn't in the native app yet. Export the artboards in order as one film instead." | Artboards panel, "Play all" | A window that plays each artboard one after another | M | **Own task** `native-shots-player` |
| D | "...cutting a variation to another size needs each of the camera's keys zoomed. That comes later in the native app." | Artboards > make a variation, when the animation has its own camera | Zooms every camera key | M | **Own task** `native-variation-camera` |
| E | "A stamp made from shapes comes to the new Frameling later" | Brush from selection, on a vector layer | Makes a stamp from vector shapes | M | Left to the **brush, tip and stick task** (told to leave the brush model alone) |

The stand-in mechanism itself (`dock/panel.rs`, heading "Not in the native app yet") stays until A and B are built, and goes with them.

## Not placeholders, left as they are

* "Left out for now" notes in the SVG, PDF and Lottie exporters for a shape kind they have never heard of. Unreachable today (every
  shape kind is handled); they are the honest answer if a new kind is added before its export.
* "for now" in unrelated sentences (a skipped welcome screen, an FFmpeg hint, a mask that cuts nothing).

## How it stays fixed

* `native/crates/fl-app/tests/not_yet.rs` scans every `crates/*/src` line that is not a comment for the waiting phrases. The allow-list
  holds exactly rows C, D, E and the stand-in heading (A, B), each with its task id. A stale allow-list entry fails the test too, so the list can only shrink.
* `native/scripts/command-coverage.sh` starts the built app on a hidden display and fails if any registry command has no handler or any
  panel other than `camera` and `library` is a stand-in.
