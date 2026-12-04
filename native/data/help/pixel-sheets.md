Open a picture with several sprites on it (see [Bringing in pictures](help:pixel-import)) and choose **How to cut it**.

- **One picture**: the whole thing is one frame.
- **Grid**: give the **cell size**, or the number of **rows and columns**. **Margin** is the empty border around the sheet and **spacing** is the empty space between cells. The preview outlines and numbers every cell, so you see right away if it is off by a pixel.
- **Find the gaps**: Frameling finds the sprites by the empty rows and columns between them (see-through pixels, or the colour of the top left pixel when the picture has none). Raise **Gap needed** to keep a sprite with loose bits in one piece, or **Ignore specks** to drop stray dots. Sprites in a row share the row's height, so their feet line up.
- **From a JSON**: a JSON file that comes with the sheet says exactly where each frame is. Frameling reads the ones it writes itself, **Aseprite** (File > Export Sprite Sheet with the JSON data), **TexturePacker**, **Phaser** and **Pixi** atlases. Trimmed and turned frames are put back the way they were, and the animations (tags) and Aseprite slices come across. Pick it with the button, or drop the picture and its .json on the window together.

**Frame order** says which way the cells play: across then down, down then across, or either backwards. **Leave out empty cells** drops the unused cells at the end of the sheet. When the cells are not all one size, **Smaller pieces sit** says where they go on the bigger frame (bottom middle suits characters).

---

Back to [Bringing in pictures](help:pixel-import).