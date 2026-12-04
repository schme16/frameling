A **script** is a few lines of JavaScript that do something in your drawing so you don't have to: turn the picked shapes red, put a marker every 12 frames, copy a shape along a trail. You don't need to know JavaScript to start. The examples are real scripts, so change a number and run it again.

## Write one and run it

1. Press **Ctrl+Shift+J** (or **View > Panels > Scripts**). Scripts opens in the drawer along the bottom, a tab beside the timeline, because lines of code are wide.
2. Press **New**, or choose one under **Start from an example...**.
3. Press **Run** (or **Ctrl+Enter** in the box).

What happened shows under the box. If something went wrong you get the **line** it went wrong on, and the box jumps to it.

## Give it room

A long script wants a wide place. Press **Own window** (top right of Scripts) and it gets a window of its own over the canvas, as wide as you like. **Back in the drawer** puts it away again. You can also drag the Scripts tab out of the drawer, and drag the edge of the drawer to make it taller.

## Put it on a key

Every script you save is a **command**. Find it in the command palette (**Ctrl+K**), or under **Edit > Scripts**. In the panel, under **Use it anywhere**, press **Set a key** and press the keys you want. It can go in any menu you like too: see [Change the menus](help:change-the-menus).

## Safe to try

- A run is **one step in Undo**, however much it did.
- If a script goes wrong halfway, **your drawing is put back how it was**.
- If one never finishes, Frameling stops it after a few seconds. **Stop** ends it any time.
- A script has no internet and can't reach your files.

## What it can use

Everything is on the `frameling` object. **What you can use** in the panel lists it, and every command a script can press. Click a line and it goes into your script. See [What a script can and can't do](help:scripts-reach).

## Typed it, or found it?

A script you typed runs straight away. One you pasted, opened from a file or found inside a drawing stops and shows you what it does first. See [Scripts from somewhere else](help:scripts-safety).

**Good to know:**

- Scripts are kept with Frameling, so every drawing can use them. Under **More** you can keep one **inside the drawing** instead, so it travels with the file. The first time you make one, Frameling asks which you'd like.
- Outgrown the panel? **Make it a plugin** turns the same code into a plugin, nothing rewritten. See [Making a plugin](help:making-plugins).