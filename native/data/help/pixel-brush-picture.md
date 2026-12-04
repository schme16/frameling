A **picture tip** is a little drawing of your own that the [Pixel brush](help:pixel-brush) stamps along the line. The editor is where you make one, or change the one you have.

**Open it:** pick the Pixel brush, set **Stamp shape** to **Picture**, and press **Draw a picture...** (or **Edit the picture...** when you have one). Or open the command palette and type **picture tip**.

**Draw on the grid:**
- **Draw, Rub out, Fill:** click or drag. Right-click rubs a cell out as you go.
- **In my colour:** only the shape counts, and the brush paints it in the colour you have picked, like any other brush. **Its own colours:** the brush stamps the picture just as drawn, which needs two or more colours.
- **Paint strength:** below full, a cell is a soft shade, so a tip can have a gentle edge. **Crisp edges** makes every shade full or empty.
- **Width** and **Height** change the canvas, up to 32 by 32. **Flip across, Flip down, Turn** and the arrows move the whole picture. **Swap paint and gaps** makes the shape the hole. **Undo** and **Redo** are Ctrl+Z and Ctrl+Shift+Z.
- The two pictures on the right are the real brush: one dab, and a short stroke, with your own spacing and settings.

Nothing changes until you press **Use this tip**. Escape throws the changes away.

**Start from something else:** **Start from the selection** uses the pixels you have selected. **Start from a picture file...** takes a PNG, GIF, JPEG, WebP or BMP, shrinks it to fit and opens it on the grid so you can tidy it.
- A picture with see-through parts is taken as it is: its shape, and its colours if it has several. Frameling asks once whether it should paint in its own colours or yours, then remembers.
- A solid picture (a photo, a black drawing on white) has no shape, so Frameling asks once which part is the brush: the dark parts, the light parts, or the whole picture. Change either answer in **Preferences > Behaviour**.
- Pictures are checked before they are read. A file over 12 MB, with more than 16 million pixels (about 4000 by 4000), or not a picture is turned down with a note saying why. An animation gives its first picture.

**Size:** the first tip you make sets the brush size so the picture goes down pixel for pixel. After that the **Size** slider scales it.

**Keep it:** press **Save as...** in the brush picker and the picture goes with the brush. For a picture as the paper or the dots, see [paper and dual tip](help:pixel-brush-texture).