**Lottie animation** saves a Lottie file that apps and websites play with the free Lottie players. Shapes stay shapes, so it's sharp at any size and small.

## File type

Under **File type** in the Export window:

- **Lottie (.json)**: one plain file that every Lottie player opens.
- **dotLottie (.lottie)**: a much smaller zip holding the animation and its pictures as files. Plays in the dotLottie players (LottieFiles, web, iOS, Android). Its **layout** is *Current* (default) or *Older*, for old players. Both keep the loop setting: *Current* as a tiny play script (the web player runs it when given a stateMachineId).

## What carries over

- **Drawings** become shapes: fills, outlines and line widths as they are.
- **Frame by frame:** each drawing shows for exactly the frames it's held, and one used again is stored once.
- **Symbols** become Lottie *precomps*, stored once however often they're used. Each copy keeps its place, size, turn, slant and fade.
- **In-betweens (tweens)** become keyframes with their easing. *Springy*, *Bouncy*, paths to follow and **morphs** get a few keys fitted to the motion. Sideways and falling motion is timed separately.
- **Puppets:** a bone part that only turns is one still shape with a few turn keys.
- **The camera** pans, zooms and turns (a few eased keys, not one per frame), and layers with depth move at their own speed.
- **Pixel and tile layers** become pictures inside the file, big enough to stay crisp.
- **Clips** become named markers, so a player can play one clip by name. Export one clip and it plays the way you set it, even backward, back and forth or a number of times, and the file does not grow. In a dotLottie file a clip that loops repeats, and the **Playback** tick lets you choose.
- **Text** becomes letter shapes, so no font files are needed. **Particles** become one small shape each. **Colour wash** recolours the copy's shapes.
- **Blend modes** stay as they are; **masks** and **clipping** become *track mattes*.
- **Fades:** a layer, folder or symbol copy you fade is faded as one picture, so overlapping shapes don't show through each other.
- **Effects:** Soften and Shadow become Lottie's own blur and drop shadow. Glow, Colour adjust, Outline, Pixelate, Film grain, Wave, Colour fringe, Dark corners and Motion blur have no Lottie version, so those layers become pictures. Tick **Draw Soften and Shadow as pictures** for players that skip Lottie's effects.

## Pictures from effects

Only the part an effect touches is saved. Under **Pictures from effects** in the Export window:

- **Balanced** (the default): WebP at twice the stage size. Looks like Sharpest at about half the size.
- **Sharpest**: PNG at twice the stage size. Biggest, plays everywhere.
- **Smallest**: WebP at the stage size, with edges a little soft on sharp screens.

A glow on something that moves is a new picture every frame, so put effects on layers that hold still.

## Good to know

- lottie-web's *canvas* player leaves effects out (its SVG player, the default, shows them, as do the dotLottie, iOS and Android players).