# Tool bar survey (before the change)

What the bar along the top of the canvas holds today (`tool_options/bar.rs`, `plan()` and `hint()`), against what only the Tool options
panel holds (`tool_options/*.rs`, `rig/options.rs`, `tiles/options.rs`, `boards/panel.rs`). "Panel only" lists the controls; plain tips
are left out.

"Bar says look in the panel" marks the cases where the bar's own text sends you to the Tool options panel
("More about this tool is in the Tool options panel." or "This is a pixel layer. Its options are in the Tool options panel.").

## Vector layer (or any layer for tools that ignore the layer kind)

| Tool | In the bar today | Panel only | Bar says look in panel |
|---|---|---|---|
| Brush | brush picker, Size, Grain grows (dry tips), Steady | Brush from selection, stick choice, Smoothing, Pressure changes thickness + How much, Pointy start/end, Hold to tidy + Hold time, stabilizer style, pressure/tilt switches, Mirror drawing, Paper | no |
| Pencil | Line, Thickness, Steady | Hold to tidy, stabilizer style, pen switches, Mirror drawing | no |
| Eraser | Rub out, Size/Reach, Steady | stabilizer style, pen switches, Mirror drawing | no |
| Rectangle | Outline, Corners, Merge shapes | On a plane, Dashes/arrows/width fold, Mirror | no |
| Ellipse, Line, Pen | Thickness/Outline, Merge shapes | On a plane (not Line), line style fold, Mirror | no |
| Polygon | Sides, Outline, Merge | same as Rectangle | no |
| Star | Points, Dip, Outline, Merge | same as Rectangle | no |
| Select, Lasso, Polygon select | Picks | Select all/invert/etc buttons | no |
| Magnetic lasso | Picks, Cling | same | no |
| Edit points | nothing | Make corner / Make smooth / Delete point / Shape the width | yes |
| Shape builder | nothing | Dragging across, Joined shape wears | yes |
| Paint bucket | Close gaps, Fill on top, All layers | none | no |
| Eyedropper | Only the layer I'm on | none | no |
| Text | Font, Size, Weight, Line up | spacing, on a curve, animations, Convert to shapes | no |
| Transform | line of words | numbers readout, Apply, Put back, Pivot to the middle | no (text), but nothing usable |
| Gradient | line of words | none (colours are in the Colours panel) | no |
| Motion path, Shape hints | line of words | none (no panel options) | no |
| Record a move | nothing | Detail, Keep it as, Face the way it goes | yes |

## Pixel layer (every option sat in the panel)

| Tool | In the bar today | Panel only | Bar says look in panel |
|---|---|---|---|
| Brush, Pixel brush | nothing | brush picker, parts, Size, Spacing, Edges, Hardness, Brush from selection, Shape/scatter/flow fold, Mirror, pen switches | yes |
| Pencil | nothing | Size, Pixel perfect, pointer anchor, Mirror, pen switches, Pencil pointer | yes |
| Eraser | nothing | Size, anchor, Mirror, pen switches | yes |
| Shade | nothing | Each pass makes it, Size, Pixel perfect, Mirror | yes (default line) |
| Dither | nothing | Pattern grid, Size, Mirror | yes (default line) |
| Spray | nothing | Size, Mirror, pen switches | yes (default line) |
| Soft brush, Airbrush, Highlighter, Soft eraser, Smudge | nothing | picker, Size, Hardness, Flow/Strength, Builds up (airbrush), edge note, pen switches | yes (default line) |
| Chalk and charcoal | Grain grows | Medium, Paper, Size, Pressure, Edge | partly |
| Clone stamp | nothing | source, Copy from, When you lift the pen, Size, Hardness, Spacing, Flow | yes (default line) |
| Blur brush, Sharpen brush | nothing | Size, Hardness, Amount, Spacing, Flow | yes (default line) |
| Rectangle, Ellipse, Line | nothing | Filled, Thicker outline, Outline thickness, On a plane, Mirror | yes |
| Paint bucket | How alike, Only touching, Smooth edge | Mirror note | no |
| Select, Lasso, Polygon, Magnetic, Magic wand | nothing | Selection mode, Colour match (wand), Only touching (wand), Cling (magnetic), Select all/Invert/Deselect/Flip buttons | yes |
| Gradient | nothing | Colours, Dither, Shape, Covers, Where it's see-through | yes (default line) |
| Slice | nothing | Show slices, Open the Slices list | yes (default line) |
| Text | nothing | pixel text fields | yes |

## Tile layer

| Tool | In the bar today | Panel only | Bar says look in panel |
|---|---|---|---|
| Tile brush, Tile rectangle, Tile fill, Tile eraser, Pick tile | nothing | Painting with + thumbnail, Flip left-right, Flip up-down, Turn, Auto edges, New tile | yes (default line) |
| Tile select | nothing | Move/Copy to layer, Clear, When tiles are in the way | yes |

## Rig tools

| Tool | In the bar today | Panel only | Bar says look in panel |
|---|---|---|---|
| Add bone | nothing | Bone tool switch, Add next bone, Remove bone, Attach parts, Rig panel | yes |
| Edit bone | nothing | Bone tool switch, name, Add next bone, Pin, Remove bone, Pick the one above/below | yes |
| Remove bone | nothing | Bone tool switch, Bones hanging from it | yes |
| Pose | nothing | Dragging a bone does, Squash and stretch, Pin, Save pose, Mirror, Reset | yes |
| Paint how much it bends | nothing | Bone, Brush, Size, Strength, Smooth all, Even out totals, Start over | yes |

## View tools

| Tool | In the bar today | Panel only | Bar says look in panel |
|---|---|---|---|
| Camera | line of words | Whole stage again, Look through the camera | no |
| Hand | line of words | Zoom in/out, Fit, 100%, Centre | no |
| Zoom | line of words | Zoom in/out, Fit, 100%, Centre | no |
| Notes | line of words | New notes belong to | no |
| Artboard | nothing | Fit all, New artboard, board fields | yes |
| Marks | nothing | Draw, Pen colour, Thickness, New marks belong to, Show marks, Clear this frame, Clear all | yes |

Summary: only the vector drawing tools, selection (vector), bucket, eyedropper and Text put anything in the bar. Every pixel, tile,
rig, retouch, soft-brush, marks and artboard tool sends you to the panel.
