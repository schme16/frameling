Checked in Unity 6.6 (6000.6), in a project with the **2D Sprite** package and in a new 3D project without it. Other versions are untested: the 2D Sprite package says it works with Unity 2019.4 and later, so that is the oldest to expect, but we haven't tried it.

With the 2D Sprite package (2D projects have it) the importer cuts the sprites the current way. Without it, it still compiles and cuts them the older way, so your project never gets stuck on a script error. To get the package anyway, open **Window > Package Manager > Unity Registry > 2D Sprite**.

## In Frameling

1. Press **Ctrl+E**, pick **Sprite sheet**, then the **Unity** card.
2. Pixel art goes out at real size by itself.
3. Leave **Include the importer script** ticked the first time. It adds two small files, `FramelingSheetImporter.cs` and `FramelingSheetImporter.asmdef`. A project only needs one copy of the pair, so untick it for later exports.
4. Press **Export** and choose a folder **inside your project's Assets folder**, for example `Assets/Sprites`.

## In Unity

1. Switch to Unity. The small script reads the `.json` beside your picture and cuts it into sprites. Pixel art is set to sharp (point) filtering with no compression.
2. Next to the picture you'll find an animation clip for each of your clips (`hero_run.anim`...), with your loop settings. Looping clips use Unity's *Loop* wrap mode and the others hold their last frame (*Clamp Forever*). Backward and back and forth clips have their sprites in that order, so they play right in an Animator, and one that plays 3 times has the sprites 3 times.
3. Drag a clip onto a sprite in your scene, and Unity sets up the Animator for you. Or open the picture's arrow to see every sprite.

Export again any time: sprites keep their identity, so scenes that use them don't break.

## Good to know

- One sprite unit is the height of a frame, so a 32 pixel character is one unit tall.
- Keep the `.cs` and `.asmdef` files together in one folder. The `.asmdef` is how the script knows whether the 2D Sprite package is there.
- Only keep one copy. If another `FramelingSheetImporter.cs` is in your project (an older one in `Assets/Editor`, say), Unity's Console shows a warning naming it. Delete that older file, and its `.asmdef` if it has one: two copies cut every sheet twice, and two `.asmdef` files can stop scripts compiling.
- A sheet exported as separate sprites has no clips, so you get the sprites and no animation clips.