Dragging is quick, but sometimes you want an icon at exactly 64 by 64, or a button 200 pixels from the left. Select something and type it instead.

Select something and **Position and size** turns up in Properties, straight after **Colours**. Fold it away if you don't use it; it comes back the next time you select. Or press **Ctrl+K** and search **Type an exact position and size**, which opens it and puts the cursor in **X**.

## Shapes

Select one shape or several and the boxes appear:

- **X** and **Y** are where the left and top of the selection's box are.
- **Width** and **Height** are how big the box is. **Keep proportions** (on to begin with) makes typing one change the other too, so nothing squashes.
- **Turn by** turns the selection that many degrees clockwise about its middle. **Slant by** leans it sideways the same way.

Press **Enter** or click away to make it happen; one box is one step in **Undo**. They use the units you chose in **Preferences > General > Units**, so millimetres and inches work too.

**Turn by** and **Slant by** say "from where it is now", because a plain shape doesn't remember an angle: type 15 and it turns 15 degrees, and the box goes back to 0. A [symbol](help:symbol-properties) does remember its angle, so its own **Turn** and **Slant** show the angle it has.

## Pixels

Select pixels with the [Select tool](help:pixel-select) and the same boxes count **whole pixels of the art**, not of the page. **X 3** is the fourth column of the sprite, wherever it is on the page and however big it is zoomed. On a layer drawn at 8 page pixels to each art pixel, X 3 sits 24 pixels across the page.

You can move, stretch and turn pixels this way. **Width** and **Height** repeat or skip whole pixels, so every colour stays one of your own. **Slant** isn't there: it would smear the pixels.

## Good to know

- A symbol on its own has its own boxes in the same place, which show its angle and size as numbers (**Width** and **Height** are a percentage of the drawing inside it).
- Pixels moved off the edge of the picture are dropped.