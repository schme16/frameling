Drawing every frame by hand is lovely for squash and stretch, but when something just needs to **glide, grow, turn or fade**, let Frameling draw the frames in between. Animators call these *in-betweens*, or *tweens*.

1. Draw something. (A drawing that only lasts one frame gets held for about a second, so there is room to move. Drag the end of its cel in the timeline to change how long.)
2. Press **Ctrl+Shift+T** (or right-click the cel and choose **Make in-betweens**).
3. Frameling makes an end key and moves the playhead there. **Move, resize or turn** the drawing there.
4. Press play.

If the drawing wasn't a [symbol](help:symbols) yet, it becomes one, because in-betweens move symbols. That goes for pixel art too: see [Symbols from pixel art](help:symbols-pixel).

**Even quicker:** click a frame between two drawings in the timeline, and a little [In-betweens? offer](help:tween-offer) appears there. One click makes them.

In the timeline, in-betweens show as a purple band with an arrow from one key to the next. A dashed line means the keys have come apart, so nothing moves until they touch again.

What moves: position, size, turn, slant, see-through and colour wash. Choose how it speeds up and slows down with [easing](help:easing), or send it along a curve with a [path](help:motion-paths). **Extra spins** adds whole turns on the way.

While you're between two keys, the canvas and the selection box show the in-between. If you **drag, resize or turn** it there, Frameling asks the first time what you'd like:

- **Make a key here**: this frame becomes a key with your change, and the glide goes through it. The motion before the change stays just as it was: the easing, the extra spins and the path are shared out between the two halves, so nothing speeds up or jumps.
- **Change the key before**: the same move goes to the key where the glide starts.

A [morph](help:shape-tweens) can't be cut in two, so there Frameling asks you to change one of its two keys instead. Change your answer any time in **Preferences > Behaviour**. The numbers in the Properties panel always belong to the key where the glide starts (it says so while you're between keys).