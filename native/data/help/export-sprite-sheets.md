A sprite sheet is one picture holding all your frames. 

Press **Ctrl+E**, pick **Sprite sheet**, then pick **where it's going**. Frameling saves the picture plus whatever that place needs, into a folder you choose.

## Where it's going

| Pick | You get | Steps |
| --- | --- | --- |
| **Godot** | Sprite frames (.tres) and a ready-to-play scene (.tscn) | [Godot](help:export-godot) |
| **Unity** | A JSON file and a small importer script that slices the sprites and makes animation clips | [Unity](help:export-unity) |
| **Phaser** | An atlas JSON and an animations JSON | [Phaser](help:export-phaser) |
| **PixiJS** | A spritesheet JSON with your animations in it | [PixiJS](help:export-pixi) |
| **Web page (CSS)** | A CSS file with a class per animation, and a page to try it | [CSS sprites](help:export-css-sprites) |
| **Any engine (JSON)** | The JSON atlas most tools read | below |
| **Just the picture** | Only the PNG | |

## Pixel art: real size

Pixel art on a sheet for an engine, a web page or JSON always goes out at **real size**: one art pixel is one pixel, so a 32 x 32 character is 32 x 32. Games scale it up sharply themselves. Nothing to pick. **Just the picture** keeps the size you choose.

## An animation, or separate sprites

- **An animation:** each **clip** (idle, run, jump...) becomes an animation with its own loop and speed. A clip that plays [backward, back and forth or a set number of times](help:timeline-clip-play) is saved that way. No clips? The whole timeline is one called **default**.
- **Separate sprites:** each frame is its own sprite, for icons, items or tiles. A **marker** on a frame names it ("coin"). Choose **All on one sheet** or **One PNG each**.
- **A frame on each artboard?** See [Exporting artboards](help:artboards-export).

## Sheet options

- **Tidy grid** puts every frame in a slot the same size. **Columns** sets how many per row (Auto makes it roughly square).
- **Packed tight** fits frames of different sizes together like a jigsaw, for the smallest picture (a *packed atlas*). Best with trimming on.
- **Padding** and **Edge bleed** (*extrude*) keep neighbours from bleeding into each other, and seams from showing when sprites are scaled.
- **Trim to what's visible:** cuts each frame down to the part you drew. Nothing shifts when it plays. See [Trim to what's visible](help:export-trim).
- **Power-of-two size:** rounds the sheet up to 64, 128, 256..., for older engines.
- **Store repeated frames once:** a frame the same as the one before isn't stored twice.

## Any engine (JSON)

`frames` says where each picture is, `meta` describes the sheet and `animations` lists each clip's frames. **Frames as a list** is a *JSON array*; **Frames by name** is a *JSON hash*.

```
{ "frames": [ { "filename": "run_0", "frame": { "x": 1, "y": 1, "w": 32, "h": 32 },
      "trimmed": false, "spriteSourceSize": { "x": 0, "y": 0, "w": 32, "h": 32 },
      "sourceSize": { "w": 32, "h": 32 }, "duration": 83 } ],
  "meta": { "image": "hero.png", "size": { "w": 256, "h": 128 }, "fps": 12 },
  "animations": { "run": { "fps": 12, "loop": true, "frames": [0, 1, 2] } } }
```

`frames` is already in the order the clip plays: a clip that plays backward or back and forth lists its frames that way, and one that plays 3 times lists them 3 times (with `"loop": false`). A clip that doesn't play plain forward also says what it was set to, as `"direction": "reverse"`, `"pingpong"` or `"pingpong-reverse"`, and `"repeat": 3`. They are there to read; don't apply them again.

Leave a layer out of every export by making it a [reference layer](help:reference-layers).