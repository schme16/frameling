Make a **font of your own**: draw each letter on its own artboard, then export a font file you can install and type with, or a bitmap font for a game.

**Start one:** pick **File > New pixel font...**, or the **Pixel font** card under **Start from an example** on the New drawing screen. Give it a name and pick how big each letter is. You get an artboard for every character on a plain keyboard, 95 of them.

**Each artboard is one character, named after it.** The artboard called `a` is the letter a, `A` is the capital, `?` is the question mark, and the space is called `space`. Want another? Make an artboard and name it `é`. Any other name is left out of the font.

**Draw:** click an artboard and draw with the pencil, like any pixel art. Any colour counts as ink. A faint letter shows which artboard is which, until you draw on it. Don't need them all? Leave the rest empty: they're left out.

## The Font panel

It opens when you start a font, and lives in **View > Panels > Font** after that.

- **Try it:** type any words to see them in your font as you draw.
- **Letters:** every character, and which are drawn. Click one and its artboard fills the window, ready to draw. **See every letter** takes you back.
- **Add characters:** accents, curly quotes, money signs, or any you type.
- **Letter size:** make every letter bigger or smaller later. Nothing is stretched: room comes and goes on the right and below, or above with **New rows go above the letters**.
- **Lines:** the **baseline** is the line letters stand on; tails hang below it. They show on the open artboard.
- **Spacing:** letters are as wide as you drew them, plus a gap. Give one letter a little more room, or tick **Same width for every letter** for a monospaced font.
- **Pairs (kerning):** type two letters, such as AV, and slide them closer.
- **Name and licence:** what the font is called, who made it, and whether anyone may use it.

## Export

Press **Export font...** in the panel, or pick **File > Export > Export font...**

- **Font file (.ttf):** install it and type with it, or use it on a web page or in a game. It's sharpest at its own height and whole multiples of it: a 16 pixel font at 16, 32, 48.
- **Bitmap font (.fnt and .png):** all the letters on one picture with a list of where each is (the BMFont format). Pick **Plain text** for most engines, or **XML** for Phaser. Letters come out white so a game can tint them, or keep the colours you drew in.

**Good to know:**
- **Two artboards with the same name?** The first in the list is used, and the panel tells you.
- **Never making a font?** Turn off **Font maker** in **Preferences > Features** and all of it goes away.

See also [artboards](help:artboards) and [starting a pixel sprite](help:pixel-new).
