Pixel text is writing for pixel art: every letter on your pixel grid, in colour A, with no smoothing, so it never goes blurry. The words stay words, so you can click them later and type into them again.

## Type something

1. Click a **pixel layer** in the timeline.
2. Pick the **Text** tool (**T**) and click where the words should start. The little bar is your caret.
3. Type. **Enter** starts a new line.
4. Press **Esc** (or **Ctrl+Enter**) to finish. The words are kept on the layer as one undo step.

While you type, the arrow keys, the mouse and **Shift** move the caret and select. **Alt** and the arrows nudge the words one pixel.

## Change them later

Click finished words with the **Text** tool and they open for typing again, with their font and look on the tool bar. Change anything, then press **Esc**. Delete every letter and the words are taken off.

## Fonts and looks

- **Font**: **Classic** (5 pixels wide, 7 tall) and **Tiny** (3 by 5, capitals only) are little built-in pixel fonts. Below them are the fonts on your computer, turned into hard-edged pixels (**rasterized** with no anti-aliasing). A pixel font is crispest at the size it was drawn for.
- **Size**: whole steps for the built-in fonts (each font pixel a bigger block), pixels tall for any other. **Ctrl+Up** and **Ctrl+Down** change it while you type.
- **Bold**, **Italic** (any other font), **letter spacing**, **line spacing** and **line up**.

## Turn them into pixels

Painting and erasing go on the layer's pixels, under the words. To paint over the words themselves, use **Turn pixel text into pixels** (in the command palette, or **Draw > Brush and tool options**): every word on the layer at this frame is painted in for good, as one undo step.

## Good to know

- In the built-in fonts, accented letters lose their accent (é as e) and letters they lack show as a question mark. Any other font draws them all.
- Moving a pixel selection moves pixels, not words.
- What a click away from the words does (just finish, or finish and start new words there) is in **Preferences > Behaviour**, under **Clicking away from pixel text**.

Text on a vector layer is smooth, see [Text](help:text). For colours and the palette lock, see [the palette](help:palette).
