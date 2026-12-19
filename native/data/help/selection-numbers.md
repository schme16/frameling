Dragging is quick, but sometimes you want an icon at exactly 64 by 64, or a button 200 pixels from the left. Select something and type it instead.

Select something with the **Select** or **Transform** tool, and the bar above the canvas has **X**, **Y**, **W** and **H** to type in. **Position and size** in Properties has the same boxes with room for more: turning, slanting and a symbol's scale. Press **Ctrl+K** and search **Type an exact position and size** to go straight to it.

Click a box and type: the whole number is picked, so typing replaces it. **Enter**, **Tab** or a click away makes it happen. The up and down arrows step it by one. The boxes follow along while you drag.

## Shapes

Select one shape or several and the boxes appear:

- **X** and **Y** are where the left and top of the selection's box are.
- **Width** and **Height** are how big the box is. **Keep proportions** (the little chain in the bar, on to begin with) makes typing one change the other too, so nothing squashes.
- **Turn by** turns the selection that many degrees clockwise about its middle. **Slant by** leans it sideways the same way.

One box is one step in **Undo**. They use the units you chose in **Preferences > General > Units**, so millimetres and inches work too.

**Turn by** and **Slant by** say "from where it is now", because a plain shape doesn't remember an angle: type 15 and it turns 15 degrees, and the box goes back to 0. A [symbol](help:symbol-properties) does remember its angle, so its own **Turn** and **Slant** show the angle it has.

## Pixels

Select pixels with the [Select tool](help:pixel-select) and the same boxes count **whole pixels of the art**, not of the page. **X 3** is the fourth column of the sprite, wherever it is on the page and however big it is zoomed. On a layer drawn at 8 page pixels to each art pixel, X 3 sits 24 pixels across the page.

You can move, stretch and turn pixels this way. **Width** and **Height** repeat or skip whole pixels, so every colour stays one of your own. **Slant** isn't there: it would smear the pixels.

## Good to know

- A symbol on its own also has **Scale across** and **Scale down**: how big it is as a percentage of the drawing inside it.
- Pixels moved off the edge of the picture are dropped.