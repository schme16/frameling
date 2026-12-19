When a layer [bends with the bones](help:rig-bend), Frameling guesses how strongly each part follows each bone. Most of the time the guess is fine. When a bend looks wrong (a sleeve that tears at the elbow, a tail that bends too early), paint it right.

1. Pick the bending layer, then **Rigging > Paint how much it bends**.
2. Pick the **bone** in **More** at the end of the tool bar, or **Ctrl+click** it on the canvas.
3. Paint. The colours show that bone's pull: **red** follows it fully, **blue** doesn't follow it at all, green and yellow are in between.

**The brush:**
- **More** makes the part under the brush follow the bone more. **Less** makes it follow less. Hold **Alt** to swap them for a moment.
- **Smooth** evens out sudden changes, so the bend is softer.
- **Size** and **Strength** change the brush. A gentle strength and a few strokes work best.

**Tip:** pose the character first (bend the elbow right over), then paint. You see the result as you paint.

Every point always follows its bones by 100% in total: take some pull away from one bone and the others get it. **Even out totals** (normalise) fixes points that don't add up, which can happen after deleting a bone. **Smooth all** softens the whole layer once, and **Start over** goes back to Frameling's guess.

Each stroke is one step to undo.