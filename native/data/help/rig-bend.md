Some things don't come apart into neat pieces: a tail, a noodle arm, a whole character drawn on one layer. Let those **bend**.

Pick the layer and choose **Rigging > Bend this layer with the bones**, or choose **Bends with the bones** for it in the Rig panel.

Frameling lays a fine mesh of triangles over the drawing and ties each point to the nearest bones, more strongly the closer it is (*automatic weights*). Points near one bone follow it exactly; points near a joint blend between the two, so elbows and knees bend smoothly. It works on vector drawings and pixel art alike.

**Tips:**
- Draw the bones first, along the middle of the shape, then bend it.
- If it bends in the wrong places, [paint how much it bends](help:rig-weights).
- If you add bones later, choose **Bends with the bones** again to refresh the weights.
- Pixel art keeps its crisp pixels as it bends.
- SVG exports put bent layers in as pictures, since SVG can't bend shapes. Every other export shows exactly what you see.