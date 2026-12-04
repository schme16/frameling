Every pixel sprite is built one of four ways. The **chip** at the start of the pixel bar says which, for example **One picture** or **Animation, 23 frames**.

| Way | What it is | The layout |
|---|---|---|
| One picture | One board, one frame | The timeline folds away, with a **Make it move** button |
| An animation | One sprite, frames on the timeline, clips name the moves | Timeline and [Preview](help:pixel-preview) |
| Frames on boards | One board per frame, they play in order | The [Artboards](help:artboards) panel up front |
| Sprites on a sheet | One board per sprite, each can have its own frames | The Artboards panel up front |

## Changing it

Click the chip, or run **Layers and artboards > Change how this sprite is built...**. Each way says what it would do, and why one is not possible. It is one undo step.

- **Timeline frames to boards**: every frame becomes its own board, side by side. Clips are not kept on boards.
- **Boards to timeline frames**: every board becomes frames on one timeline, in order. Layers are matched by name (frames that share one set of layers already match), and the boards must all be the same size. If one is not, you are told which.
- **Frames on boards and a cast on a sheet** swap by changing what the boards are called.
- **Make it move** turns a one-picture sprite into an animation with four frames and a first clip.

The way is saved in the file. Older files and files from other programs are worked out from what is in them.

## Quill notices

Add a second frame to a one-picture sprite and the timeline comes back. Add a second board and Quill asks once whether they are frames of one sprite or different sprites, then remembers. In Export, Quill says in one sentence how the sheet is built, with a link to change it.