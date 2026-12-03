Camera panel in the native app: where the camera looks on this frame, and how far each layer is from it
The Camera section of Properties is still a stand-in that says "Not in the native app yet". Electron's panel (`src/camera/CameraPanel.tsx`, about 90 lines) is small, and everything under it already exists natively: the camera tool and its options bar, the `camera.add`, `camera.lookThrough`, `camera.reset` and `camera.pick` commands, `fl_doc::camera` (views, keys, `parallax_factor`, `set_camera_key`).

Build the panel in `native/crates/fl-app/src/app/camera/` (new) and plug it in over the stand-in:
- No camera yet: the friendly explainer and an "Add a camera" button.
- With a camera: "Look through the camera" and "Look through it while playing" switches, a note when the camera layer is hidden, and a "Where it looks on frame N" group with X, Y, Zoom (%) and Turn (degrees) fields. Changing one on a frame with no key makes a key there (say so under the heading), with the undo labels Electron uses ("Move the camera", "Zoom the camera", "Turn the camera"), coalesced per field and frame.
- "Whole stage again" and "Move it on the canvas" buttons.
- The in-betweens section when the camera layer is the active one (the same section Properties shows for a symbol).
- "Distance from the camera (parallax)": one number per layer, step 0.25, tip "Moves at N% of the camera's speed".
- Inside a symbol: the one-line "The camera belongs to the main scene" note.
Tests for the field edits (pure functions where possible), a help topic update (`camera`, dark and light pictures), before and after pictures in both themes. Take its row off the `ALLOWED` list in `native/crates/fl-app/tests/not_yet.rs` and `camera` off `ALLOWED_PANELS` in `native/scripts/command-coverage.sh`.
Cost: about half a day.
