Three small jobs for the end of a project: a **JPEG** for a form that won't take a PNG, a **WebP** for a chat or a web page, and a **contact sheet** that puts every frame on one page.

## JPEG picture

Saves the frame you're on. JPEG has no see-through, so the background is painted in (white, if your drawing has none). Drag **Quality** to trade sharpness for file size: **90** looks the same to most eyes and is a lot smaller than a PNG.

JPEG blurs hard edges a little, so it suits paintings and soft shading better than pixel art or text. For those, pick [PNG](help:exporting) or WebP.

## WebP picture

One frame gives a plain still WebP. A whole animation or a clip gives a **moving WebP**, which plays by itself in browsers and most chat apps, with soft see-through edges that a GIF can't do.

- **Lose nothing (lossless):** every pixel stays exactly as drawn. It's on to begin with for pixel art, and it makes bigger files.
- **Quality:** for everything else. Lower is smaller but blurrier.
- **Loop forever:** untick it to play once.

Frames that look the same as the one before are stored once and just show for longer, so a slow animation makes a small file.

## Contact sheet

Every frame as a small picture on one page, with its number under it and the name of your drawing on top. It's the quick way to look over a whole animation, or to send one picture to someone for a review.

Pick **Small**, **Medium** or **Large** pictures, how many to put in a row (**Automatic** makes a page about the shape of a sheet of paper), a light or dark page, and whether to show the numbers. A clip's frames come out in the order the clip plays them.

**Good to know:** a page can only be so big. If it's too much, the footer says so; choose smaller pictures or one clip at a time.

Go to **File > Export** and pick one, or open the command palette and type **JPEG**, **WebP** or **contact sheet**.

See also: [Video, GIF and APNG](help:export-video-gif-apng), [Exporting](help:exporting)