A [clip](help:timeline-clips) can play three ways, and repeat as often as you like. Say it once on the clip and the timeline, your sprite sheets and your game animations all follow.

## Setting it

Click the clip in the clips row: its settings open in **Properties**, under **Clip**. Right-click gives the same choices as a menu. Resting the mouse on a clip tells you how it plays.

With Preview in front, a click leaves it there and offers **Show Clip settings**.

- **Plays:** **Forward**, **Backward** (reverse), **Back and forth** or **Back and forth, backward first** (it starts from the last frame).
- **Repeat:** **Forever** (it loops), **Once** (it stops and holds its last frame) or a number of **times**. Type the number in the box and press Enter. For back and forth, each direction counts as one (see below).

The clip shows a small sign for what it does: the loop arrows, back and forth arrows, or a backward arrow with the count.

## Back and forth

It plays to the end and then back again. Each end shows once per turn, so nothing stutters. Great for breathing, swinging and floating.

With back and forth, **each direction counts as one**, the same as in Aseprite. Take a clip of 4 frames:

- **Repeat 1** is there only: 1 2 3 4, and it holds the last frame.
- **Repeat 2** is there and back: 1 2 3 4 3 2 1.
- **Repeat 3** is there, back, there: 1 2 3 4 3 2 1 2 3 4.

**Forever** goes there and back for ever.

## Playing it

Pick the clip and press play. It plays the way you set it, so you see what a game will. The **Play back and forth** button in the timeline bar works for any clip with no direction of its own.

## In exports

- **Sprite sheets** (Godot, Unity, Phaser, PixiJS, CSS, JSON): each clip lists its frames in the order it plays. Phaser and CSS use their own repeat count for a forward clip that plays several times. Looping clips loop; the others hold their last frame.
- **GIF, APNG, video, Lottie and dotLottie:** exporting one clip bakes the order in.
- **PNG sequence, PDF and Illustrator pages:** these show each frame once, in the order the clip starts (a back and forth clip comes out 1 2 3 4, not 1 2 3 4 3 2 1), however often it repeats.
- **Back and forth in Godot and Phaser:** a back and forth clip that loops can use the game engine's own back and forth loop instead of listing every frame, which makes smaller files. In Godot the two end frames then show twice; Phaser plays it the same. Change it in **Preferences > Behaviour**, under *Back-and-forth clips in game engines*. Everything else always lists the frames.

A clip with nothing set plays forward.