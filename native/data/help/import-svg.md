An SVG from Illustrator, Inkscape or Figma comes in as vector shapes, not a picture, so you can animate them and export them again.

**Bring one in:** choose **File > Import > SVG or logo...**, or open it with **File > Open**, or drag it onto the window. An **.svgz** (a packed SVG) works too.

**What comes across:**
- Every picture layer, as a pixel layer, with its name, order, opacity, blend mode and whether it is showing.
- **Photoshop text, as text you can still edit.** Each text layer becomes a text layer with its words, font, size, colour, letter spacing, line spacing and alignment, sitting where it was. Click it with the **Text** tool to change the words.
- Groups, as layer folders, with their own opacity and blend mode.
- Clipping (a layer that only shows where the one under it does), and layer masks, which are applied to the picture.
- Layers that hang over the edge of the picture are cut at the edge.

**If a font isn't on your computer,** the text isn't dropped. It uses the nearest font you do have (a serif for a serif, a typewriter font for a typewriter font, otherwise **Inter**), and the list says which font was missing. Install it, then pick it in the **Text** panel to get the look back.

**What can't, and is said:**
- A Frameling text has one look for all its words, so words in mixed fonts, sizes or colours use the longest part's look. Underline, strikethrough, small capitals and fully justified text aren't there either. All capitals are typed out as capitals.
- Text in a box is broken into lines where the box broke it, since Frameling text has no box.
- Warped text, text running top to bottom or along a line, and text under a layer mask come in as a picture of the words.
- Adjustment layers (levels, curves and the like), layer styles (shadows, glows, strokes), and blend modes Frameling doesn't have (they come in as normal). Smart objects and shape layers come in as pictures of what they show.

A message says **See what was left out** and names the layers.

Good to know:
- RGB and greyscale files, in 8 or 16 bits, are read. For CMYK, use Image > Mode > RGB Color in Photoshop first. Frameling tells you if that's the case.
- Krita's own **.kra** isn't read yet: in Krita, choose File > Export and save an .ora or .psd.
- The first time you add a file to a drawing that already has something on it, Frameling asks whether to add it or open it as a new drawing, then remembers. Change it any time in **Preferences > Behaviour**.
- A file that is damaged, or isn't what its name says, gives a plain message saying why and changes nothing.

For a pixel animation instead, see [Bringing in Aseprite files](help:aseprite-import).