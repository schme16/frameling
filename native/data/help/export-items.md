The [Export](help:exporting) window makes whatever you pick under **What to export**, and calls it whatever you type under **Name**.

## Pick what goes out

- **Frames** is the whole picture, every layer together: an animation, or one picture.
- **Layers** takes the drawing apart, so a hero's head, arm and sword each come out on their own. **File > Export > Export layers...** opens the window ready for this.
- **Artboards** sends out several [artboards](help:artboards) at once. It's greyed out while your drawing has only one. See [Exporting artboards](help:artboards-export).

## Layers

Tick the layers you want. The ones that are showing start ticked, and you can tick a hidden layer without showing it first. Then pick how they go out:

- **Together, as you see them** stacks the ticked layers as they are in your drawing and leaves the rest out: one picture, or one animation.
- **Each as its own file** makes a file for every ticked layer, named after it: `Hero-Arm.png`, `Hero-Sword.png`. The first time, Frameling asks whether they go into a folder or one zip file, and remembers.
- **All on one sheet** (with **Sprite sheet** picked) makes each layer a sprite of its own, named after the layer.
- **All in order, as one** (with a GIF, a video or a PNG sequence picked) makes each layer one picture, from the bottom layer up.

## Just the layers you've picked

Pick them in the **Layers** panel or the timeline (**Ctrl** or **Shift** and a click for several), right-click and choose **Export layers...**. The window opens with only those ticked. On a folder, **Export these layers...** takes everything in it. It's also **Export picked layers...** in **Layers and artboards > Layer**.

## Name

**Name** starts as your drawing's file name (`ss_meals` for `ss_meals.frameling`), or the name at the top of the window if you haven't saved it yet. Type another and the files use it just as you typed it; the line underneath shows what they will be called. With several files, the name goes in front: type `Knight` and you get `Knight-Arm.png`.

**Use the drawing's name** puts it back.

## Good to know

- On its own, a layer comes out whole: its see-through and effects are kept, but a mask or clipping from another layer is left off. **Together** keeps masks and clipping between the ticked layers.
- Picking **Layers** ticks **Transparent background**, so you get the layer and not the page behind it. Untick it if you want the page.
- The name, and which layers or artboards you picked, come back the next time you export the same drawing. Another drawing starts with its own name and **Frames**.
- [Saved ways out](help:export-ways) keep them too.
