# The pixel brush engine

One engine draws every pixel brush that is not soft paint or a dry medium: `native/crates/fl-dab/`. The brush library, the picker and the
palette commands sit on it (`fl-doc/src/brush_library.rs`, `fl-app/src/app/brushes/`), and the saved brush is a pixel brush spec (`fl-dab/src/spec.rs`). Brush files from other
programs (card `brush-import`) are meant to land on this and not grow a second system. The clone stamp and the blur and sharpen
brushes did (`fl-dab/src/retouch.rs`, see the end of this page). This page is what they land on.

## The shape of a brush

`DabBrush` (`fl-dab/src/path.rs`). Colour is never part of it: the colour is the tool's, so one brush paints in any colour.

| Field | Meaning | Maps from |
|---|---|---|
| `tip` `'round' \| 'square' \| 'picture'`, `picture` (a `PixelStamp`, up to 32 by 32, or 256 by 256 when `soft`; `soft` makes each cell's see-through the amount of paint, in the colour picked, so a tip from a brush file keeps its shading, and a soft tip is saved packed as `cells: "z1:..."`, see `docs/brush-import.md`) | The shape one dab has | PS tip shape and sampled tips, Krita auto and predefined brushes, GIMP `.gbr` pixmap and mask |
| `size` 1 to 300 px, `hardness` 0 to 1, `angle`, `roundness` 0.05 to 1, `follow` | Size, edge, rotation, flattening, turning with the line | PS diameter, hardness, angle, roundness; Krita size, fade, rotation, ratio |
| `spacing` 0.01 to 4 (a share of the size) | Gap between dabs; follows the live size, so a thin end is not dotted | PS spacing, Krita spacing, Procreate spacing |
| `scatter` 0 to 2 (share of size), `sizeJitter`, `angleJitter` | Random position, size and angle per dab | PS shape dynamics jitter, scattering; Krita scatter |
| `flow`, `opacity` | Flow: paint per dab, builds up as dabs overlap. Opacity: the most any pixel gets in one stroke | PS flow and opacity, Krita flow and opacity, Procreate flow |
| `aliased` | Sharp pixels (all or nothing). The default, and a first-class switch | none: a pixel art switch |
| `taper` (`start`, `end`, `size`, `opacity`), left out for none | The line thins to a point at its ends whatever the pen does. Lengths in brush widths. The start is live; the end is drawn again when the pen lifts, from the dabs and the paint kept for the last stretch (`DabStroke.taperEnd`). Not for sharp pixels, wet paint, retouch or a coloured picture tip. Under a paper that stops the paint the taper's opacity thins the flow instead | Procreate taper |
| `dynamics` (routes) | What drives what. See below | PS Control menus and minimum values, Krita sensors, Procreate pressure/speed/tilt curves |
| `fadeLength` | Pixels of line a `fade` source takes to run out | PS Fade steps (steps are dabs, so steps times spacing times size), Krita fade sensor |
| `grain` (`paper`, `depth`, `scale`, `moving`, `thin`, `hold`) | A paper the paint catches on. `thin`: the paper multiplies each dab instead of stopping paint that cannot reach a pit (Procreate's way). `hold` (0 to 1, left out is 1): how much of the depth caps the whole stroke when the paper stays put | PS Texture (pattern, scale, depth, texture each tip), Krita texture, Procreate grain |
| `dual` (`tip`, `size`, `density`, `cut`, and optionally `laid`) | A second tip of dots the first is let through. With `laid` (a tip, its width as a share of the brush, spacing, scatter) it is instead a second brush laid along the line on its own spacing, and the first brush's paint is capped by it (a Procreate dual brush) | PS Dual brush (tip, diameter, scatter, count), Krita masking brush, Procreate dual brush |
| `wet` 0 to 1 | Carries colour from under the brush along the stroke, and mixes with the stroke's own paint | PS Mixer brush wetness and load, Krita colour smudge, Procreate blend |
| `blend` (any layer blend mode but Add; `normal` is paint over) | How the paint joins what is on the layer | PS brush Mode, Krita composite op, Procreate brush blend mode |

### Dynamics are a list of routes

`DynRoute = { from, to, amount 0..1, invert }` (`fl-dab/src/dynamics.rs`). At most 16, malformed ones dropped on read.

- Sources: `pressure`, `tilt` (lean, 0 upright to 1 flat), `twist`, `speed`, `direction` (heading round the compass), `fade` (1 at the
  stroke start to 0 at `fadeLength`), `random`. A source the device lacks (a mouse has no tilt) leaves its routes out, so a
  mouse gets the plain brush, never a missing one.
- Targets: `size`, `flow` (multiply: at source 0 the dab is `1 - amount` of its own; Photoshop's "minimum" is `1 - amount`),
  `opacity` (multiplies too, but it is the most this dab may leave on a pixel, a share of the brush's opacity: overlapping
  dabs do not build past it and a firmer dab later lifts it. Procreate's opacity controls land here),
  `angle` (adds up to a full turn), `scatter` (adds up to a whole size), `mix` (toward the back colour), `hue`, `saturation`,
  `lightness` (swing both ways round the middle of the source, so a `random` source is a plain jitter).
- Several routes to one target multiply (size, flow, opacity) or add (the rest). The options show the first route per target and say
  when a brush file brought more.
- A route can carry a `curve` (`fl-dab/src/curve.rs`): a list of 2 to 8 `[x, y]` points, x from 0 (first point) to 1 (last), y 0 to 1,
  joined by a monotone smooth line. It bends the source before the flip (`invert`), so the graph always reads as drawn. A straight
  curve is left out. Read with `cleanCurve`, which mends what is off (order, range, ends, crowded points) and thins a long list with
  `thin` (so a curve of any length comes in as its nearest 8 points). Krita's sensor curves land here (Photoshop's and GIMP's files carry none); Procreate's pressure curves land here too (`fl-import/src/brushes/procreate.rs`). Pass the points as 0 to 1, with the input on x.
- Mapping rule for importers: one control per property is one route. A "minimum" of `m` is `amount = 1 - m`. A curve goes in `curve` as its points, never flattened
  to a straight line (Krita's reader does this, see `routeOf`). Opacity and flow are both `flow` here, so
  a file that puts pressure on both gets one route, not two. The full mapping is in [brush-import.md](brush-import.md).
- `angle` is clockwise on screen. Photoshop's and GIMP's angles are counter-clockwise (Photoshop's checked in Photoshop), so both come in negated; the control numbers are in brush-import.md.
- The Pen page's pressure for size and flow is skipped when the brush has its own pressure or tilt route to that target, so it
  never counts twice (`drivesFrom`).
- The back colour is colour B, stored as `fillColor` (Photoshop's background).

### Texture, and why there is one mechanism

Grain and dual are small repeating tiles looked up one pixel at a time (256 by 256; a read and a mask each). Grain reuses the dry
media's paper tiles (`fl-dab/src/paper.rs`), so chalk and charcoal and the pixel brush share one set of papers, and one paper: the sheet's (`DrySettings.paper` in `fl-media/src/settings.rs`, chosen in the shared Paper group in `fl-app/src/app/tool_options/media.rs`). A grain's `paper` is optional; left out it follows the sheet, set it and the brush keeps its own (`fl-media/src/sheet.rs` has the rules, `DabParams.sheet` carries the sheet's paper into a stroke). The chalk and
charcoal look card should build on `grain_cut` in `fl-dab/src/texture.rs`. Grain cuts the paint of each dab (`add`) by the
paper's height: light paint lands on the peaks first, full paint always fills. (That matches the dry media, which take
pigment on the peaks. It used to be the other way round; the direction is invisible on the built-in papers and only shows
on a picture used as grain, where the paint now catches on the light parts, with Invert to swap it back: see the board
card grain-peaks-or-pits and the look look-grain-dir.) With sharp pixels the paper replaces the page's ordered
dither as the threshold, so grain makes whole pixels.

A paper that stays put (`moving` off) also holds back the **whole stroke**, not only each dab: a pixel can never take more
paint than `1 - depth x (1 - height)` of the brush's opacity, whatever crosses it. Without that, a brush that lays its
dabs a twentieth of a width apart fills its own valleys in a few passes and a chalk or pencil line comes out solid, which
is what Procreate's 6B Pencil showed up. A paper that moves finds fresh ground for every dab, so it holds nothing back
across the stroke. It lives in `DabStroke.touch` (the `ceiling`). Dual tiles are canvas-fixed with a per-stroke offset (so every stroke has its own
dots and one stroke is stable).

### Pictures: a tip you draw, grain and dots from an image

All three take a picture the person supplies, so all three go through `fl-app/src/app/brushes/pictures.rs` first: the file is capped at 12 MB, its
size is read from the header (PNG, GIF, JPEG, WebP, BMP) and the picture is refused above 8192 a side or 16 million pixels
*before* anything is unpacked, and an animation gives its first still through the page's decoder instead of the frame reader. The
same file goes on to be boiled down at once, so no big buffer outlives the call.

- **Picture tip editor** (`fl-app/src/app/brushes/tip_editor.rs`, grid maths in `fl-import/src/brushes/tip_grid.rs`): a grid up to 32 by 32
  to paint, rub out, fill, flip, turn and shift, undo, with the real brush shown beside it (`PixelTip`/`PixelStroke`). It starts blank,
  from the brush's own picture, from the pixel selection (`makePixelBrush`) or from a picture file (`gridFromPicture`: shrunk to fit,
  box averaged). It hands back a plain `PixelStamp`, so a saved brush, the brush file importers and the engine are unchanged:
  `stampFromGrid` keeps a full cell exactly full (plain tip), writes shades as a soft tip, and keeps colours as the picture's own
  (reduced to 256 by `tipFrom` when there are more). A picture with see-through parts is taken as its own shape; a solid one asks
  once (`brush.imageTipReading`: dark parts, light parts or the whole picture), and several colours ask `brush.pixelStampColours`.
- **Grain and dual from a picture** (`fl-dab/src/packed.rs`): `Grain.picture` and `Dual.picture` are a `TexturePicture`, a square of
  lightness 8, 16, 32 or 64 across (see-through counts as white paper), saved as base 64 (at most 5.5 KB). A grain read from a brush file may be 128 or 256 across (the whole tile, about 87 KB as plain base 64), so a photographed paper keeps its tooth. A picture is saved packed when that is shorter: the bytes squeezed (deflate) in base 64, as `data: "z1:..."`, the same packing a soft tip's cells get (`pack_bytes` and `unpack_bytes` in `fl-dab/src/packed.rs`; see `docs/brush-import.md`). The old plain base 64 is still read, and a picture is held in the form it is saved in, so an old brush saves packed the next time and the dab loop never unpacks anything (a tile is made once and kept). `grainTileFromPicture`
  evens the greys out (histogram equalising, like the papers) and repeats them into the 256 tile; the paint catches on the dark
  parts, as it does on a paper's low values. `dualTileFromPicture` lets paint through the darkest `density` of the picture, scaled 1,
  2, 4 or 8 times as far as it fits the tile. `invert` swaps light and dark. Both end as the same `Uint8Array(256*256)` the dab loop
  already reads, so nothing in the loop changed and there is no per-dab cost; tiles are made once and kept (at most 24).
- Not stored: the picture file itself. Only the boiled down greys, or the up to 32 by 32 tip, go in a brush.

## Not built, with the reason

- **A second brush with its own spacing and scatter** (PS dual with scatter and count): the dual tip is one tile of dots or a picture,
  not a second dab brush. Texture from a picture is built (see below).
- **Blend modes inside the dual tip** (PS dual's multiply/subtract/overlay): the dual tip is only keep and cut. The brush's own `blend` is built.
- **Smoothing, stabiliser per brush**: the Pen page's stabiliser stays per tool.
- **Brush tip editor** (drawing a tip in a window): the tip is made from a selection.
- **Affinity** brush files: nothing public.
- **Wet paint is not a full mixer**: the load drifts toward what it crosses and dabs mix with the stroke's own paint in proportion, but there is no separate bristle load, no dry-out and no paint amount that runs low (PS Mixer brush load and mix).

## Where each piece lives

`fl-dab/src/path.rs` (the brush, the tip sampler, `DabPath` that walks the pointer and makes dabs), `stroke.rs` (`DabStroke`: per pixel paint,
flow and opacity, crisp dither, palette snap, mirror, texture, colour), `dynamics.rs`, `curve.rs` (pen curves; the curve editor is
`fl-app/src/app/edit/curve_editor.rs`), `blend.rs` and `pblend.rs` (paint modes), `texture.rs`, `colour.rs`, `sense.rs` (pointer
to inputs, speed), `spec.rs` (what a saved brush is, read defensively), `fl-app/src/app/brushes/samples.rs` (picker thumbnails by the
real engine, with a pretend pen), `fl-app/src/app/tool_options/pixel.rs` (the options). Starters: `fl-app/src/app/draw/dab/starters.rs`.

Hard rules: a locked palette is applied last (`snap` after every colour step), so no hue swing, mix, wet colour or grain can make a
colour it did not have. A brush read from any file goes through `clean_dab`: ranges held, unknown things dropped, nothing trusted.

## Retouch brushes: the one hook they use

The clone stamp, the Blur brush and the Sharpen brush (`fl-dab/src/retouch.rs`) are dab brushes that paint a colour worked out from the picture
instead of a flat one. The engine has one extra input for this, `DabParams.pick(x, y, was, out)`: given the pixel as it was before the
stroke, write the colour this pixel should become. The paint share the dab put there then moves the pixel that far toward it
(`mix_towards` in `fl-dab/src/soft.rs`, colour and see-through together), so size, hardness, spacing, flow, opacity, the pen routes,
the selection and the palette lock all work as on any brush. A pixel is never painted over itself, so a clone of its own layer never smears.

Each tool keeps its own `DabBrush` (`fl-app/src/app/tool_options/retouch.rs`, so a wide soft blur does not move the pencil's one pixel) and shows the same
Pen, speed and fade options (`fl-app/src/app/tool_options/pixel.rs`). They hold the brush to their kind: no picture tip, no colour, no
texture. The clone stamp's source and offset live in `fl-dab/src/retouch.rs` (`stroke_offset`: aligned keeps the
offset between strokes, otherwise every stroke restarts from the source). Which of the two is the ask-once choice `clone.align`, asked after
the first stroke.

- **Thin lines.** A smooth dab under two pixels wide is drawn as a two pixel one with its paint scaled by `size / 2` (`samplerFor`), so a hairline shows wherever it falls and gets fainter as it thins, instead of vanishing when it sits between two pixel rows. Crisp (aliased) dabs snap to whole pixels and are left alone.
