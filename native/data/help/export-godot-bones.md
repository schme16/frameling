A sprite sheet bakes every frame into a picture. For a character with [bones](help:rig) you can send the skeleton and keep animating it in Godot.

## In Frameling

1. Press **Ctrl+E**, pick **Sprite sheet**, then the **Godot** card.
2. Under it, pick **Bones (editable in Godot)**. (Only shown when your drawing has bones.)
3. Check **Where the picture will live in your Godot project**. The parts go there too.
4. Press **Export** and choose that folder inside your project.

## What you get

- A scene (`.tscn`) with a **Skeleton2D** and a **Bone2D** for every bone.
- A picture for every part. Parts that follow one bone are **Sprite2D** nodes on that bone. Layers that [bend](help:rig-bend) are **Polygon2D** meshes with your [painted weights](help:rig-weights).
- An **AnimationPlayer** with every clip, at your frame rate. It plays the first one straight away.

Drag the `.tscn` into your scene. Edit any key, or play another clip:

```
$AnimationPlayer.play("walk")
```

## Good to know

- **Steady** and **Gentle** glides use Godot's own easing; others get a key on every frame. Held poses snap. [Squash and stretch](help:rig-stretch) becomes bone scale. Swapped drawings swap the part's picture.

## Symbols, camera and looks

- A [symbol](help:symbols) with its own bones comes as a node for each copy, with its own Skeleton2D and parts. Its place, fade and [timeline](help:symbol-properties) are keys. On a layer that follows a bone, the copy sits under that bone. With effects, masks or bends, it is drawn into the pictures.
- A symbol that fades is a **CanvasGroup**: it fades as one picture, so overlaps don't show through. Parts that can't be ordered, or use a blend mode, fade alone (the export window says why).
- Godot's **Compatibility** renderer draws a faded symbol a little darker. **Forward+** and **Mobile** match exactly.
- A symbol copied large gets bigger pictures (up to 4 times your export size) so it stays sharp.
- Each [layer folder](help:layer-folders) is a **Node2D** with its layers inside, nested the same way, so you can hide or script a whole folder. A hidden folder arrives hidden. Its fade goes on its node when its layers don't overlap, else on each layer, as do blend modes and effects. Layers on a bone stay under their bone.
- The [camera](help:camera) becomes a **Camera2D** with position, zoom and turn keys. Layers with a depth go under a **Parallax2D**.
- Camera and depth layers line up when your Godot window is the stage size times the export scale. For other sizes, attach the saved `-fit-window.gd` to the scene's root.
- A layer's fade is the node's modulate. **Add** and **Multiply** use a CanvasItemMaterial. **Screen**, **Glow brighter, plain**, **Take away**, **Brighten by dividing** and a symbol's colour wash use a tiny shader saved beside the scene (other modes draw normal).
- [Effects](help:effects) are baked into the part's picture, since Godot has none. So are **masks** and "clip to the layer below", when part and mask move together; otherwise they are left out.

The export window lists what was baked or left out for your drawing.