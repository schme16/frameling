An **app icon set** takes the frame you're looking at and draws it at every size an icon needs, then puts the lot in one zip. Each size is drawn fresh from your drawing, not shrunk from a big picture, so the 16 pixel one stays sharp.

## What goes in it

Tick what you want:

- **A PNG at every size:** 16, 32, 48, 64, 128, 256, 512 and 1024, in a **png** folder.
- **Windows icon (.ico):** one file holding 16 to 256.
- **Mac icon (.icns):** one file holding 16 to 1024.
- **iPhone, iPad and Android sizes:** an **ios** folder, and an **android** folder laid out the way Android Studio wants it (**mipmap-mdpi** and so on, plus the 512 Play Store picture).

## A favicon

**Favicon set** makes what a website needs: **favicon.ico**, two small PNGs, an iPhone touch icon, the 192 and 512 icons for Android, a **site.webmanifest** and a **head.html** with the lines to paste in.

**Put it on a site:** unzip the files next to your **index.html**, then paste the lines from **head.html** into the head of each page.

## A drawing that isn't square

Icons are square. **Show it all** keeps your whole drawing with empty margins at the sides; **Fill the square** cuts off what sticks out. You can change it any time in **Preferences > Behaviour**.

**Good to know:**
- It uses the frame you're looking at, so go to the frame you want first.
- A see-through background stays see-through. Untick **Transparent background** to paint your drawing's colour behind it.
- Icons look best when the drawing is simple and bold. Fine detail disappears at 16 pixels.

See also: [Exporting](help:exporting), [Sticker and emoji packs](help:export-stickers)