A script works on the drawing that is open, and does what you'd do by hand, only faster.

## What it can do

- **Read** the drawing: what is picked, where you are, every layer, shape, marker and clip.
- **Change** it with `frameling.document.edit`: colours, layers, markers, clips, swatches, flips, pixels. All the changes in one call land together.
- **Press Frameling's own commands** with `frameling.app.run('edit.duplicate')`. That is how a script reaches nearly everything the app can do: layers, timeline, selecting, arranging, effects, tiles, rig and more.
- **Choose what a command acts on** with `frameling.app.set`: the frame, the layer, the picked shapes, the colours.
- **Say things**: `console.log` prints in the panel, and `frameling.ui.notify` shows a message.

Not sure what is there? **What you can use** in the panel lists every command, and you can search it.

## What it can't do

- **Open, save, import or export files.** A script could overwrite or send away your work.
- **Use the internet or read your files.**
- **Restart or update Frameling, or change its settings.**
- **Undo or Redo.** A run is one step already, and a run that goes wrong is taken back whole.
- **Go live, use your accounts or start a review.**
- **Press other scripts or plugin commands.**
- **Give a command a number or some text**, like "set the brush size to 30". Commands take no settings. Choose the frame, layer, shapes and colours with `app.set` first, or use an edit, which does take values.
- **Hold a pen.** A script has no pointer. A plugin can add its own tool.

**Good to know:** a command that needs something first (a picked shape, say) says so instead of doing nothing, and the script stops there with your drawing put back.