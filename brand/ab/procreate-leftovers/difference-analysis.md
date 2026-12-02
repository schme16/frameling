# Procreate against ours, brush by brush: how far off, why, and what closes it

Measured on the final import (branch `wip/procreate-leftovers`, label `fin2` in the lab) against the picture inside each Procreate file, both drawn along Procreate's own preview stroke. 126 brushes (the user's 16 and the wider 123, minus one-tap stamps, which have no stroke to measure). Every number is ours divided by Procreate's, so 1.00 is level, 0.50 is half as much and 2.00 twice as much. Crops are in the lab, not the repo: `procreate-lab/web/sheets/procreate-leftovers/` (sheets 1 to 7, each Procreate, before, after and a red/cyan overlay). The measuring scripts are `h/lo-axes.py` and `h/lo-axes-report.py`.

## What was measured

- **Width** along the stroke: the ink thickness (alpha over 12%) averaged over the first, middle and last third of the stroke Procreate drew.
- **Darkness**: mean coverage over the pixels between the stroke's top and bottom edge; **spread** is the standard deviation of that coverage (a solid stroke is near 0, a speckled one high).
- **Edge band**: how many pixels it takes to go from 20% to 80% coverage across the stroke (soft edge, large; hard, small).
- **Fine detail**: mean local contrast inside the stroke (the grain and bristle scale: ours below 1.00 is smoother or lower resolution).
- Taper shape is read from width at the start and end thirds; beads and spacing are by eye on the sheets (the numbers cannot see them).

## The whole row at a glance

| axis | median ours / Procreate | within 15% | 15 to 40% off | over 40% off |
|---|---|---|---|---|
| width, start | 1.00 | 66 | 41 | 18 |
| width, middle | 1.00 | 106 | 10 | 8 |
| width, end | 1.02 | 57 | 51 | 17 |
| darkness (mean) | 0.98 | 78 | 34 | 13 |
| darkness spread | 0.91 | 51 | 31 | 41 |
| edge band | 0.94 | 33 | 22 | 54 |
| fine detail | 0.72 | 18 | 21 | 60 |

The line is mostly the right size (the middle width is within 15% for 106 of 124 brushes) and the right strength. What is off is **fine detail** (median 0.72: ours is off by more than 40% in 60 brushes, mostly smoother, which is the user's "lower resolution"), **edge** character (ours is smoother and harder, or softer, than Procreate's ragged edge in 54 brushes), and the **start and end** of the stroke (taper shape: at the start 41 brushes are 15 to 40% off and 18 more than 40%; at the end 51 and 17).

## Causes, ranked by how many brushes each would move

| # | cause | brushes it touches | what it does to the picture | fix | rough cost |
|---|---|---|---|---|---|
| 1 | Procreate's own built-in papers are not in the files, so a drawn stand-in or no paper is used | 46 name one (plus 39 carry their own picture) | fine detail low (median 0.72), grain too coarse or smooth, darkness off by the paper's tooth | draw more clean-room stand-ins from the measurements already taken (Badspray, Textured Ink, Clay, Brick, Bonobo, Grunge are the six with none); scale them from `textureScale` as the files' own pictures are | one recipe is about half a day, six give 10 brushes |
| 2 | Procreate's own built-in tip shapes are not in the files (Ink, Ink2, Blotch, Scribble, Charcoal and so on) | 77 name one | edges too smooth or too round, beads inside the line, wrong bristle detail | draw the remaining named shapes as picture recipes as Blotch and Brick are | half a day per shape; Ink2 alone moves Ink Bleed 1, Ink Bleed 1 1, Rough Sketch and 3 more |
| 3 | The pen's jitter in a thumbnail: 37 brushes carry size or opacity jitter; with it off Ink Bleed 1 and Rough Sketch draw as even lines | 37 | beads, scalloped edges | left as flow-per-dab now (this branch); to match the thumbnails exactly the importer would drop jitter, which would make drawing less like Procreate, so it is not done | none further without the user's call |
| 4 | Taper start and end shape | 58 have a taper | start and end widths off by 15 to 60% | the cut-short four (Barely There, Basic 01, Teardrop Ink, Fuzzy ink) all share small max size + many stamps + jitter and Procreate stops them early; Inking Pens fade in softly instead of thinning to a point | needs a reading of why Procreate cuts these strokes; not found in two tries |
| 5 | The lab's pen speed (speed on size and opacity) | the Dry Brush family, HB Pencil, Dappled Metal, 6B Pencil, Sketch Pencil | The Dry Brush family, HB Pencil and Dappled Metal were drawn far too thin in the lab: the lab's pen ran at 0.98 on the speed scale where Procreate's preview runs at about 0.3 | **done in the lab** (sheet-ref.cjs now draws at 0.3); the importer needed nothing | done |
| 6 | Pressure on size is steeper in Procreate than a straight line | 39 have pressure on size of 0.5 or more | 6B Pencil and Velvet int are 20 to 25% wider at the shoulders; width at the start and end thirds | try a power on the pressure curve (about 1.5) for brushes whose curve is the plain diagonal, and check Coloring Pen stays level | a day, risk to the pens that match now |
| 7 | Opacity that pressure and speed give is not carried the way Procreate's thumbnail shows (Texture Brush, Flat Paint Speckles) | about 6 | darkness 2.5 times too high (Texture Brush) or 0.5 (Speckles) | needs Procreate's own paper to settle; the spec's thumbnail masks are only partly decoded | unknown |
| 8 | A stroke that fills the picture gives no size (Hatcher, Speckles) and Hatching's random turns are its own sequence | 3 | the whole stroke shape | none: Procreate's random numbers cannot be reproduced; Hatching's last two groups differ in angle because each dab turns by a different random amount (`shapeFlipXJitter` and `shapeRandomise` are both on, so a mirror is part of the draw) | not worth doing |

## Worst first: the brushes furthest from Procreate on any axis

| brush | width start / mid / end | darkness | spread | edge | detail | before (dev) to after: start / mid / end | the usual suspects (from the file) |
|---|---|---|---|---|---|---|---|
| Soft Round Blender | 0.18 / 0.12 / 0.23 | 3.73 | 0.53 | 0.05 | 0.25 | 0.18 / 0.12 / 0.23 | built-in paper Preset-Bonobo; built-in tip Preset-Mess; jitter; taper |
| C04. 9m Stippler / TOMB of NULL | 0.12 / 0.10 / 0.11 | 1.29 | 0.84 | - | 1.83 | 0.12 / 0.10 / 0.11 | - |
| Dirty Old Sponge | 1.19 / 0.99 / 1.32 | 1.29 | 0.16 | 0.13 | 0.08 | 1.19 / 0.99 / 1.32 | built-in paper Artery-Clay; built-in tip Acrylic-Dab-6; jitter; taper |
| Texture Brush - Add Texture As Needed | 0.72 / 0.91 / 0.71 | 2.39 | 4.44 | 0.06 | 2.73 | 0.73 / 0.90 / 0.71 | built-in paper Artery-Charcoal-Corse; built-in tip Preset-Hard |
| Dry Brush - Flat Paint Hatcher | 0.31 / 0.33 / 0.31 | 0.51 | 0.46 | - | 2.08 | 0.31 / 0.33 / 0.31 | built-in paper Pocket-Recycled-Paper; built-in tip Artery-Orbs; jitter; taper |
| Rough Liner | 1.32 / 1.05 / 1.39 | 0.74 | 1.65 | 11.02 | 4.13 | 1.52 / 1.21 / 1.59 | built-in paper Preset-Paper-Mush; taper |
| Gouache - Round | 1.19 / 0.94 / 1.21 | 0.82 | 3.10 | 23.88 | - | 1.19 / 0.94 / 1.21 | built-in paper Pastel-Board-Fine; built-in tip Preset-Hard; jitter; taper |
| Streaky Marker | 1.18 / 1.04 / 1.10 | 1.41 | 0.34 | 0.05 | - | 1.18 / 1.04 / 1.10 | built-in tip Preset-Flat-Marker; taper |
| Barely There | 0.38 / 2.37 / 0.78 | 2.60 | 1.12 | 0.23 | 1.05 | 0.40 / 2.42 / 0.79 | taper |
| Messy Flat Oil | 1.05 / 0.90 / 1.02 | 0.76 | 0.85 | 13.50 | 3.48 | 1.05 / 0.90 / 1.02 | built-in paper Dry-Acrylic-Wash; built-in tip Preset-Flat-Brush2; taper |
| Scribble Mini | 0.50 / 0.56 / 0.27 | 0.85 | 0.78 | 0.64 | 0.38 | 0.50 / 0.56 / 0.27 | built-in tip Preset-Soft |
| Flat Oil | 1.16 / 0.96 / 1.11 | 1.20 | 0.35 | 0.39 | 0.19 | 1.16 / 0.96 / 1.11 | built-in paper Preset-Canvas |
| Stars | 0.70 / 0.77 / 0.50 | 0.47 | 0.80 | 0.33 | 0.49 | 0.70 / 0.77 / 0.50 | built-in tip Preset-Soft |
| Dappled Metal Brush | 1.62 / 1.25 / 1.60 | 0.90 | 0.75 | 2.23 | 0.20 | 1.59 / 1.25 / 1.60 | built-in tip Pocket-Brick; speed on size; jitter |
| Round Oil | 1.19 / 1.03 / 1.24 | 1.02 | 0.40 | 0.30 | 0.25 | 1.19 / 1.03 / 1.24 | built-in paper Preset-Canvas; taper |
| Pastel Stick | 0.86 / 0.97 / 0.83 | 0.88 | 1.43 | 0.22 | 4.35 | 0.99 / 1.09 / 0.94 | built-in paper Artery-Charcoal-Corse |
| Sketch Pencil | 0.42 / 0.40 / 0.41 | 0.90 | 1.15 | 0.55 | 1.32 | 0.42 / 0.40 / 0.41 | built-in paper Procedural-Noise; speed on size; jitter; taper |
| Simple Oil Blender | 1.23 / 0.91 / 1.33 | 0.77 | 0.53 | 7.22 | 0.78 | 1.23 / 0.91 / 1.33 | built-in paper Preset-Canvas; jitter; taper |
| Gouache - Flat | 1.17 / 0.94 / 1.20 | 0.90 | 2.46 | 8.72 | - | 1.17 / 0.94 / 1.20 | built-in paper Pastel-Board-Fine; built-in tip Preset-Oval; jitter; taper |
| Noise Brush | 0.84 / 0.77 / 0.81 | 2.17 | 2.07 | 0.27 | 0.93 | 0.84 / 0.77 / 0.81 | built-in paper Artery-Noise; built-in tip Preset-Soft |
| C05. Pattern Stippler / TOMB of NULL | 1.22 / 1.03 / 0.98 | 2.04 | 0.62 | 3.45 | 0.45 | 1.22 / 1.03 / 0.98 | - |
| Gouache - Dry Brush Flat | 1.13 / 0.85 / 0.97 | 0.71 | 0.44 | 4.81 | 1.50 | 1.13 / 0.85 / 0.97 | built-in paper Pastel-Board-Fine; built-in tip Preset-Flat-Brush2; jitter; taper |
| Ballpoint Pen | 0.71 / 0.87 / 0.67 | 1.28 | 0.66 | 0.27 | 0.56 | 0.71 / 0.87 / 0.67 | built-in paper Artery-Noise; built-in tip Preset-Medium-Hard; jitter; taper |
| F02. Color Spray / TOMB of NULL | 1.00 / 0.88 / 1.02 | 0.82 | 0.82 | 9.41 | 0.57 | 1.00 / 0.88 / 1.02 | - |
| Camouflage | 0.77 / 1.01 / 0.78 | 1.30 | 1.80 | 0.79 | 0.19 | 0.77 / 1.01 / 0.78 | built-in tip Preset-Soft |
| Broken | 0.50 / 0.97 / 0.35 | 1.15 | 0.92 | 1.28 | 0.52 | 0.50 / 0.97 / 0.35 | built-in tip Preset-Soft |
| The HB Pencil | 0.82 / 0.71 / 0.83 | 0.60 | 0.70 | 2.56 | 1.30 | 0.82 / 0.71 / 0.83 | built-in paper Pocket-Munched-Paper; built-in tip Pocket-Scribble; speed on size; taper |
| Sketch brush | 0.43 / 0.73 / 0.37 | 0.90 | 0.92 | 0.66 | 0.98 | 0.43 / 0.73 / 0.37 | built-in paper Pastel-Board-Fine; built-in tip Artery-Charcoal-Macro; taper |
| Square Roses | 0.59 / 0.97 / 0.66 | 0.79 | 0.83 | 0.64 | 0.40 | 0.59 / 0.97 / 0.66 | built-in tip Preset-Soft |
| Dry Ink v2 | 1.13 / 0.96 / 1.32 | 1.14 | 0.67 | 0.31 | 0.58 | 1.13 / 0.96 / 1.32 | built-in paper Artery-Splatters; built-in tip Preset-Blotch; jitter; taper |
| Dry Ink v2 | 1.13 / 0.96 / 1.32 | 1.14 | 0.67 | 0.31 | 0.58 | 1.13 / 0.96 / 1.32 | built-in paper Artery-Splatters; built-in tip Preset-Blotch; jitter; taper |
| Round Oil Dry Brush | 1.35 / 1.09 / 1.29 | 1.02 | 0.50 | 0.78 | 0.36 | 1.50 / 1.20 / 1.43 | built-in paper Preset-Canvas; taper |
| Teardrop Ink | 0.59 / 0.98 / 1.21 | 1.04 | 0.71 | 0.44 | 0.56 | 0.60 / 0.99 / 1.23 | taper |
| Circle Paint Brush | 0.82 / 0.96 / 0.80 | 0.74 | 1.45 | 3.98 | - | 0.81 / 0.97 / 0.79 | built-in paper Pocket-Recycled-Paper; built-in tip Preset-Mess; jitter; taper |
| Dry Brush - Flat Paint Speckles | 0.95 / 1.00 / 0.99 | 0.74 | 0.49 | - | 0.24 | 0.95 / 1.00 / 0.99 | built-in paper Preset-Brick; jitter; taper |
| A01. Drafter / TOMB of NULL | 1.10 / 1.04 / 1.16 | 1.03 | 0.44 | 0.27 | - | 1.10 / 1.04 / 1.16 | - |
| Gouache - Wet | 1.41 / 0.94 / 1.22 | 1.01 | 0.71 | 1.57 | 0.38 | 1.41 / 0.94 / 1.22 | built-in paper Pastel-Board-Fine; built-in tip Preset-Mess; jitter; taper |
| Graphite ink | 0.69 / 0.81 / 0.83 | 0.99 | 1.11 | 0.42 | 1.75 | 0.70 / 0.82 / 0.84 | taper |
| Texture Wild Colour Scatter | 1.20 / 1.06 / 1.31 | 1.41 | 0.83 | 0.54 | 0.54 | 1.22 / 1.07 / 1.33 | jitter |
| Dry Brush Pen | 1.35 / 1.03 / 1.39 | 1.03 | 1.19 | 1.39 | 0.34 | 1.35 / 1.03 / 1.39 | built-in paper Artery-Textured-Ink; built-in tip Preset-Chinese-Ink; taper |
| Inking Pen 1 | 1.08 / 0.94 / 1.12 | 1.07 | 0.57 | 0.36 | 0.70 | 1.10 / 0.94 / 1.12 | built-in paper Artery-Splatters; built-in tip Preset-Blotch; jitter; taper |
| Inking Pen 1 | 1.08 / 0.94 / 1.12 | 1.07 | 0.57 | 0.36 | 0.70 | 1.10 / 0.94 / 1.12 | built-in paper Artery-Splatters; built-in tip Preset-Blotch; jitter; taper |
| Pastel Stick Big | 1.04 / 0.91 / 0.98 | 0.86 | 0.69 | 2.00 | 2.27 | 1.04 / 0.92 / 0.98 | built-in paper Pastel-Board |
| Iridescent Flower | 0.74 / 1.01 / 0.84 | 0.92 | 0.73 | 1.34 | 0.37 | 0.74 / 1.01 / 0.84 | built-in tip Preset-Soft |
| Triangle Paint Brush | 0.85 / 0.92 / 0.68 | 0.77 | 1.34 | 2.56 | - | 0.93 / 1.01 / 0.74 | built-in paper Pocket-Recycled-Paper; jitter; taper |

Full numbers for all 126 brushes are in `procreate-lab/web/sheets/procreate-leftovers/axes-fin2.json` (and `axes-dev2.json` for the development engine under the same lab). Some brushes (the stamp patterns, Soft Round Blender, which Procreate draws as a smear) are measured poorly by a width: read those on the sheets.

## What this branch moved (final row, development against this branch, same lab)

Mean absolute difference to Procreate's picture, all 118 brushes with a stroke: 16.42 before, 16.26 after (a rough guide only: the pictures are judged by eye). The 16 improved by eye and by number: Lineart (2.96 to 1.76), Airbrush (3.44 to 3.20), Velvet int (5.86 to 4.64), Inking Pen (1.81 to 1.56) and Inking Pen 1 (2.10 to 1.85), Ink Bleed 1 1 (0.93 to 0.88), Halftone Halo (6.37 to 5.16), Round Oil Dry Brush, Rough Liner, Triangle and Circle Paint, Pressure Square Smooth (8.67 to 4.10), Smudge brush. Two small moves the wrong way, both under 0.5: Rough Sketch (1.57 to 1.64) and 6B Pencil - Sketch (1.24 to 1.26), where the line is now even and Procreate's ragged edge is the difference.

## Fixes worth a task (cost, what each moves)

1. **Draw Procreate's Ink2 and Ink shapes** (Ink Bleed 1, Ink Bleed 1 1, Rough Sketch, Dry Ink 1 and v2: edge band and beads): half a day, 6 brushes.
2. **Six missing papers** (Badspray for the three Fluffs, Textured Ink for Lineart and Dry Brush Pen, Clay, Brick, Bonobo, Grunge): about three days, 10 brushes; each also moves fine detail, the user's "lower resolution".
3. **Pressure-size curve steeper than linear** (6B Pencil, Velvet int, Graphite ink start and end thirds): a day, up to 39 brushes, with a risk to the pens that now match.
4. **Why four strokes are cut short** (Barely There, Basic 01, Teardrop Ink, Fuzzy ink): they share a small max size, 9 to 12 stamps a step and jitter; a limit on stamps a stroke is the best guess and cannot be tested without Procreate. Needs the user's iPad, or leave.
5. **Dense core of the 6B Pencil**: ours is solid where Procreate shows pin holes; the pencil paper stand-in holds 5% back and Procreate's own paper is what is missing.
