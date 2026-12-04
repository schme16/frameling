These work on the drawing on this frame of the pixel layer you're on. Find them in **Tools > Arrange, group and transform** or the command palette.

- **Flip drawing left to right** and **upside down** mirror it around its own middle, so it stays where it is. Perfect for a character that walks both ways.
- **Turn right**, **Turn left** and **Turn round** are exact quarter and half turns: every pixel lands on the grid, nothing changes colour.
- **Turn drawing by any angle...** opens a preview with a slider. Normally turning pixel art smears it into a mess of new in-between colours. Frameling first blows the drawing up with an edge-smoothing scale (Scale2x, three times), then turns it and picks one colour per pixel, so diagonals stay clean and every colour is one of yours. This is the idea behind the *RotSprite* method.

Anything turned off the edge of the page is cut off, so leave a little room.