## In Frameling

Press **Ctrl+E**, pick **Sprite sheet**, then the **Phaser** card, and export into your game's assets folder. You get three files:

- `hero.png`: the sheet,
- `hero.json`: where every frame is (a JSON hash atlas),
- `hero-anims.json`: one animation per clip, with speed and looping. A clip that plays a number of times uses Phaser's own **repeat**. Backward and back and forth clips list their frames in that order, so each end shows once. If you would rather have Phaser's own **yoyo** (smaller data, and it plays the same) for a back and forth clip that loops or goes there and back a whole number of times, choose it in **Preferences > Behaviour**, *Back-and-forth clips in game engines*.

## In your game

```
preload() {
  this.load.atlas('hero', 'assets/hero.png', 'assets/hero.json');
  this.load.animation('hero-anims', 'assets/hero-anims.json');
}
create() {
  const hero = this.add.sprite(200, 150, 'hero');
  hero.play('run');
}
```

The atlas key must be the file's name (`hero` here), because the animations point at it.

## Pixel art

Pixel art goes out at real size. Add `pixelArt: true` to your game config so Phaser keeps it sharp when scaled. Use Phaser's **WebGL** renderer for pixel art (the default, `type: Phaser.AUTO`): it draws every frame exactly as Frameling does. Phaser's Canvas renderer can make a scaled sprite one pixel too big at the edges, and no game setting fixes that.