## In Frameling

Press **Ctrl+E**, pick **Sprite sheet**, then the **PixiJS** card, and export into your project. You get `hero.png` and `hero.json`. The JSON lists every frame and an `animations` entry for each clip.

## In your code

```
const sheet = await PIXI.Assets.load('assets/hero.json');
const hero = new PIXI.AnimatedSprite(sheet.animations.run);
hero.animationSpeed = 12 / 60; // your frames per second, divided by 60
hero.loop = true;
hero.play();
app.stage.addChild(hero);
```

Frames you held for longer are listed more than once, so they play for the right time. Each clip's speed and loop setting are also in the JSON under `meta.frameling.animations`, if you'd rather read them than type them. A clip that plays backward or back and forth is listed in that order, and one that plays 3 times is listed 3 times with `loop` off (PixiJS has no repeat count).

## Pixel art

Pixel art goes out at real size. Set `texture.source.scaleMode = 'nearest'` (PixiJS 8) so it stays sharp when scaled.