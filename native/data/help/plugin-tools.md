## Tools

A plugin tool sits in the toolbox with the others (look for the puzzle piece or the icon it chose). Pick it like any tool. While it is picked, the plugin hears where you click and drag, and answers with a **preview** that Frameling draws for you, and, if you allowed it to change your drawing, the changes to make. Each change is one step, so **Undo** takes it back.

A tool that stops answering is left alone after a few tries, and Frameling says so.

A tool can also use a few extras:

- **Handles.** Round or square dots in its preview that you can drag, to stretch a star or move a point. Frameling draws them at the same size at any zoom.
- **Snapping.** A tool can ask for its points to **snap** like the built-in tools do: to guides, the page edge, the grid and other shapes, following your choices in **Snap** on the status bar. Hold **Ctrl** (Cmd on Mac) to leave a point where you put it.
- **Keys.** A tool can offer named actions such as "Finish the line". They show up in **Preferences > Keyboard** with no key to start with, so a plugin never takes a key you use. Give one a key and it works while that tool is picked.
- **Fonts.** A tool's preview can show text in a font you have installed.

## Shapes

A plugin can add a **kind of shape**, a star, a gear or a speech bubble, that remembers its settings. Frameling draws it as ordinary shapes you can move, colour and delete like any others. To change its settings, pick it and use **Change settings** in Properties (see [Shapes made by a plugin](help:plugin-shapes)). Frameling redraws it, as one Undo step, and keeps the size, turn and place you gave it.

## Guides

A plugin you allowed to **draw on the canvas** can show a grid, a ruler or a counter on top of your canvas. They are never part of your drawing or your exports, and they stay out of the way while you play the animation.

Shapes and tools snap to the straight lines and boxes of a plugin's guide too. It is one tick, **Plugin guides**, in [Snapping](help:snapping), and it goes off with the plugin or when you switch off its power to draw.

## Turn them off

**Edit > Plugins > Manage plugins...** has a switch for each power. Turning off **Add its own tools** takes the tool out of the toolbox straight away. See [What a plugin may ask for](help:plugin-permissions).