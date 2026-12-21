## In Frameling

Press **Ctrl+E**, pick **Sprite sheet**, then **Web page (CSS)**. You get:

- `hero.png`, the sheet,
- `hero.css`, with a class for every frame and for every clip,
- `hero.html`, a page that shows each clip playing. Open it in a browser to check, and copy from it.

## On your page

```
<link rel="stylesheet" href="hero.css">
<div class="hero hero-run"></div>
```

The second class picks the clip. Loops keep going; clips that don't loop stop on their last frame. A clip that plays 3 times uses CSS's own `animation-iteration-count`. Backward and back and forth clips list their frames in that order (CSS's `animation-direction` would show each end twice, or a step late). Swap the class to change clip.

## Good to know

- Animations keep every frame whole, so **Trim to what's visible** is off for them.
- Pixel art gets `image-rendering: pixelated`, so you can make it bigger with `zoom` or `transform: scale()` and it stays sharp.
- With **Separate sprites**, each frame gets a class named after its marker (`hero-heart`), which makes icon sets easy.
- Two clips whose names would make the same class ("Idle" and "idle") get a number on the second one (`hero-idle-2`). A document name that starts with a digit gets `sprite-` in front, so "2D Hero" gives `sprite-2d-hero`.