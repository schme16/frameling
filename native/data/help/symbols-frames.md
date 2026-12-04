A symbol can hold a whole animation. Draw a walk or a coin spin on one layer, turn it into one symbol, and it plays itself, in the same timing, wherever you place it. It works on pixel and vector layers alike.

**Make one:** pick the layer and press **Shift+F8** (**Tools > Symbols > Make a symbol from the whole animation**), or right-click a frame and choose **Make a symbol from the whole animation**. Every drawing on the layer goes in, with the same holds and gaps, and the symbol loops.

**Just part of it:** pick drawings on the timeline (click, **Shift+click** more, or drag a box) and the symbol takes the stretch from the first to the last. The rest stay on the layer.

**Plain F8:** on a layer with several drawings, Frameling asks once whether you want **The whole animation** or **Just this drawing**, then remembers. Change it any time in **Preferences > Behaviour**. **Make a symbol from just this drawing** is always in the command palette.

**Where it goes:** the symbol sits on a vector layer, held for as long as the animation runs. Pixel art that filled its layer turns that layer into the vector one; otherwise the symbol gets a new layer just above and the other keys stay put. Nothing moves on screen. **Ctrl+Z** puts it all back.

**Then:**
- Move, turn, fade and tween it like any symbol. In the properties you can play it once, hold one frame, or start it on a later frame.
- **Double-click** it to change a drawing or add one. Every copy changes.
- Every export plays it: videos, GIF, sprite sheets, Lottie and the rest.

## Good to know

- Empty drawings leave a gap, and pixel art is trimmed to what's painted, so it turns around the middle of the whole animation.
- A bones layer can't become a symbol: it holds poses, not drawings.
- On a vector layer a selection on the canvas still means just those shapes, and nothing is asked.

See [Symbols from pixel art](help:symbols-pixel), [Symbols](help:symbols) and [In-betweens](help:tweens).