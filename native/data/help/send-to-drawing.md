Got two drawings open in tabs? You can copy things from one into the other.

## Drag it onto the tab

- **A layer:** drag its row in the Layers panel, or in the timeline's layer list, up onto the other drawing's tab. Picked several layers? Drag one of them and they all go.
- **A folder:** drag the folder's row the same way. It arrives as a folder, with every layer and folder inside it.
- **Shapes:** select them on the canvas with the **Select** tool, then drag them onto the tab.
- **An artboard:** drag its row in the Artboards panel onto the tab.

The tab lights up and says **Let go to copy it here**. Let go, and a copy goes into that drawing. What you dragged stays where it was.

## Start a new drawing with it

Let go on the **+** at the end of the tabs, or anywhere on the empty part of the row after it, and Frameling asks whether to **make a new drawing** that starts with what you dropped. It opens in its own tab with a copy of it, set up like the drawing it came from: the same page size, speed, length, background and swatches. An artboard brings its own page size.

## Or use the menu

Right-click a layer or an artboard and choose **Copy to another drawing...**, or a folder and choose **Copy the folder to another drawing...**. For shapes, use **Edit > Copy selection to another drawing...**. With more than two drawings open, Frameling asks which one.

## What comes along

Everything it needs comes with it: its drawings on every frame, the symbols it uses, the pixels of pixel layers, and the tiles a tile map uses. All of it gets new names inside, so nothing clashes with what's already there.

- Layers go above the layer you're on there, in the same folder as it.
- A tile map's tiles join that drawing's tile set. A tile that's already there, with the same name and the same pixels, is used as it is, so copying a second map doesn't fill the tile set with doubles. If the two drawings use different tile sizes, Frameling says so: make them match first with the **tile size** button in the [Tileset panel](help:tileset).
- Shapes go onto the drawing you're on there, or onto a layer of their own when that can't take them.
- If the layers run longer than that drawing's animation, Frameling asks once whether to make the animation longer or cut them to fit.
- It's one step: **Ctrl+Z** in that drawing takes it all back out.
- The first time, it takes you to the other drawing. A message offers **Change** if you'd rather stay where you are.

## Not yet

A variation stays put, because it shares its drawings with the artboard it came from: detach it first.
