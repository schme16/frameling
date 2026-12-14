At the top of the tool strip is a switch: **Pixels** on the left, **Vectors** on the right. It lights the kind of layer you're drawing on, so you can always see whether your tools paint pixels or make shapes.

## Why it's there

The layer decides what your tools can do, not the workspace. The **Pixel** workspace is only a layout: a big palette and a real-size Preview. Pick a vector layer in it and Shade, Dither and Spray have nothing to work on. The switch shows you that, without opening the Layers panel.

## Change side

Press the other side. Nothing moves: the switch just says what your next stroke is. Draw, and the stroke lands on a layer of that kind right next to the one you are on, made for you if it is not there. That is [Draw pixels or vectors anywhere](help:draw-anywhere). If the layer already has its other half, pressing the side goes to it.

A tile or camera layer has no other half, so pressing a side goes to your top layer of that kind, or offers to make one (asked once, then remembered). A new pixel layer copies the square size of your other pixel or tile layer, else **New pixel layer size** in **Preferences, General**, and it tells you which. That starts at 1, so a pixel layer is as fine as the page; pick 8 or so there for chunky pixel art. The add-layer buttons follow the same rule.

## Pick a tool and it follows

Shade, Dither, Spray, the Magic wand and Slices only work on pixels, so picking one flips the switch to **Pixels** and your next stroke goes on a pixel layer beside the one you are on. Edit points and Shape hints flip it to **Vectors**. The Lasso becomes the Pixel lasso instead. Tools that work on both leave the switch alone.

## When tools are off

The switch has a gold outline in the Pixel workspace on a vector layer, which is when missing tools come as a surprise. A group that lost some says so beside its name (**3 off**). Rest on the lit side to read which tools they are.

**Hide them** leaves the tools off the strip, so it's shorter. **Grey them out** keeps every tool where it is, dimmed. Right-click the switch for that, or use **Preferences, General**.

**From the keyboard:** search for **Draw pixels** or **Draw vectors** in the command palette. **Go to a pixel layer** and **Go to a vector layer** really go there.

**Good to know:** on a strip that is one button wide, or lying along the top, the switch shrinks to two icons, with a gold number on the side that has the missing tools. On a tile or camera layer neither side is lit.

See also [The tool strip](help:tool-strip), [The Pixel workspace](help:pixel-workspace) and [Workspaces](help:workspaces).