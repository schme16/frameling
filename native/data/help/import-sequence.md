Pictures made somewhere else, like a scanned run of drawings, a render from another tool or a clean-up pass, come in as the frames of one animation. Frameling's own **PNG sequence** export comes back in the same way, so a round trip out and in works.

**Bring them in:** choose **File > Import > Pictures or a zip, as frames...** and pick several pictures or one zip, or choose **File > Import > Folder of pictures, as frames...**. You can also drag several pictures onto the window.

Before anything happens, a window shows what it found: how many pictures, the first and last names, their size, and what it left out. Cancel changes nothing.

**The order.** Names are sorted the way you'd expect, by the numbers in them, so frame2 comes before frame10. If numbers are missing from the run (7 to 9, say), it tells you, because the animation will jump there.

**The speed.** Pick the frames per second and how long each picture is held (2 is "on twos"). A drawing you add to keeps its own rate. **Play it backwards** reverses the order.

**What it leaves out, and says so:**
- Files in the folder or zip that aren't pictures (notes.txt, Thumbs.db).
- Pictures it can't read. It names them and carries on with the rest.

Good to know:
- PNG, JPG, WebP, BMP and GIF are read. A GIF gives its first picture only; for an animated one use [Bringing in pictures](help:pixel-import).
- If the folder holds more than one run (walk-1, walk-2 and jump-1, jump-2), you can pick one or take all of them in name order.
- Pictures of different sizes sit in the middle of a frame as big as the biggest.
- The first time you bring something in while the drawing already has something on it, Frameling asks whether to add it to this drawing or open it as a new one, then remembers. Change it any time in **Preferences > Behaviour**.
- It is one undo step, and takes up to 2,000 pictures.

To go the other way, see [Exporting](help:exporting).