Artboard variations on an animation that has a camera
Making a variation of an artboard at another size (square, tall, wide) refuses when the animation has a camera of its own: "...cutting a variation to another size needs each of the camera's keys zoomed. That comes later in the native app. The speed and the background work now." (`fl-doc/src/boards/variation_ops.rs`, the `Err` near line 313). Electron zooms each camera key so the new size frames the same picture.

Port the key-zoom: for each key of the camera layer, scale its view by the ratio of the new frame to the old one (the same fit the page uses) so the camera still shows what it showed. Held to Electron's output by a golden written by `test/native/*.gen.test.ts` (a camera with pan, zoom and turn keys, cut to each variation size). Then take the guard and its row off `ALLOWED` in `native/crates/fl-app/tests/not_yet.rs`.
Cost: a couple of hours for the port, the rest is the golden.
