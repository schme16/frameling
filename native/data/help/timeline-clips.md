One file can hold many animations. A character might have an **idle**, a **run** and a **jump**. Mark each as a **clip**, a named range of frames, and games and sprite sheets can find them by name.

## Making a clip

1. In the **clips row** (just under the numbers), drag across the frames you want.
2. Type a name (like *run*) and press Enter.

## Using a clip

- **Click** a clip to play just that part. Playback and the first and last frame buttons stay inside it. Click it again to go back to the whole animation.
- A **short clip** shrinks to a small icon, or just a coloured bar when it is only a frame or two, so it never covers its neighbour. Rest the mouse on it for its name, or zoom in the timeline. Tab reaches each clip; **Enter** picks it and **F2** renames it.
- **Double-click** to rename it. Right-click for more: **Duplicate clip**, which way it plays, how often it repeats, delete.
- **Duplicate clip** copies the clip, drawings and all, onto the end of the animation as **Run copy**. Paint on the copy and the first one stays as it was, so it's the quick way to start a new pose or a variation.
- **Plays** and **Repeat** are saved with the clip: forward, backward or [back and forth](help:timeline-clip-play), and forever (a run cycle), once (a jump) or a number of times. A game engine reads them too.

> Frames in your animation that are not in any clip still play and still export. Clips just give them names.

When you export a sprite sheet or a game animation file, each clip becomes its own animation. Clips belong to the main scene, so they are hidden inside an open symbol: see [markers](help:timeline-markers).