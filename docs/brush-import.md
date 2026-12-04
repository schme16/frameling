# Brush import

Brush files from other programs become pixel brushes (`DabBrush`, see [pixel-brush.md](pixel-brush.md)) in the person's own
brush library. The command is **Add brushes from a file...** (`brush.addFile`, under **Tools > Saved brushes** and in the
palette); it takes Frameling's own `.json` brush files too. Code: `native/crates/fl-import/src/brushes/`, the library side
`add_imported` in `fl-app/src/app/brush_import/library.rs`.

An imported brush is a pixel brush made on the pixel side only, and the brush list is one list for both kinds of layer, so it is on a vector
layer too: there it is drawn through `to_vector` (`fl-app/src/app/brushes/translate.rs`; a picture tip becomes a stamp traced from the picture), and
what a vector line cannot draw of it (a dual tip, wet paint, flow, a blend mode...) is said in one line under the Brush picker, with the controls greyed
(`kept_on_vectors` in `fl-app/src/app/brushes/translate.rs`). The importers' reading of files is unchanged; only where the result lands is new.

## What is read

| Format | App | State | Read from |
|---|---|---|---|
| `.gbr` | GIMP | Done. Version 1 and 2, grey and colour (1 to 4 bytes a pixel). Version 3 (CinePaint 16-bit float) is refused with a reason. | GIMP's `devel-docs/gbr.txt` |
| `.gih` | GIMP | Done, with a loss: the first picture of the pipe is the brush, and the note says how many more there were and how GIMP picks between them. | `devel-docs/gih.txt` |
| `.vbr` | GIMP | Done. Circle, square and diamond, versions 1.0 and 1.5. | `devel-docs/vbr.txt` |
| `.abr` v6, 7, 9, 10 | Photoshop | Done. Sampled, computed and (as a round tip) bristle and airbrush tips, with the shape, scatter, texture, dual brush and transfer settings. Checked against real files exported from Photoshop 2026. | Adobe's descriptor notes, AbrKit's `docs/ABR.md` (MIT), real files |
| `.abr` v1, v2 | Photoshop | Done to the layout, **checked only against files built to that layout**: no real old file turned up. | Adobe's Photoshop 6 notes (as AbrKit writes them up) |
| `.kpp` | Krita | Done for the pixel brush engine. A PNG with the settings in a `preset` text chunk. The tip picture is **not** in the file (Krita names it), so a lone `.kpp` brings in only the generated (round or square) tips and says so for a picture tip. | The options Krita documents, and real presets from Krita's own CC0 default bundles |
| `.bundle` | Krita | Done. A zip of presets and the tip pictures they name (`.png`, `.gbr`, `.gih`). An SVG tip, and every brush engine that is not the pixel brush (and the smudge one, which comes as its tip with a note), are left out and counted in the file's note. | Real bundles shipped with Krita |
| `.brush`, `.brushset` | Procreate | Done. A zip of one or more brushes: an Apple keyed archive of settings (`Brush.archive`), the tip (`Shape.png`) and grain (`Grain.png`) pictures. **Size, spacing, scatter, turning along the line, the tip's way round and the press on opacity were checked against Procreate's own picture of the stroke (size is measured off it); the newer spacing, the other pen controls, grain and wet mix were not, and are guesses.** Scatter was checked twice: the first reading made inking pens arrive as wide clouds, and it now goes with the spacing (see the table). See [Procreate](#procreate-brush-brushset). | topsd's format notes (CC BY 4.0), three real free files, Procreate's handbook for the names |
| `.sut` | Clip Studio | **Not done, on purpose.** A SQLite database with the settings in it, found by others. Units and the pen-control blobs are not settled and no free real file turned up. | |
| `.afbrushes` | Affinity | **Not done, on purpose.** Nothing public found at all, and no real file. | |

No GPL code was read or copied (Frameling is MIT). GIMP's own loader is GPL, so the GIMP formats come from the format
descriptions GIMP publishes, and from the brushes that ship with GIMP (CC0, per `gimp-data/LICENSE`). Fixtures and their
origin: `native/fixtures/brushes/` (`abr/NOTICE.txt`, `krita/NOTICE.txt`). Krita's code is GPL and was not read either: its formats come from
the files Krita writes (its default bundles are CC0).

## The rules every reader follows

- **Untrusted input.** A brush file comes from the internet. Every read goes through `Reader` (`fl-import/src/brushes/bytes.rs`), which never goes
  past the end; sizes are checked against what is really in the file before anything is allocated; depth, item counts, side
  lengths, pixel counts and brushes per file are capped (`MAX_FILE_BYTES` 64 MB, 1000 brushes, 8192 pixels a side for a
  Photoshop or Krita tip, 24 million pixels a tip, 24 levels of descriptor, 100000 descriptor items). Nothing is executed. A damaged
  file ends in a plain message (`BrushProblem`), never a crash: `readBrushFile` does not throw.
- **Unpacking has a ceiling** (`fl-import/src/brushes/inflate.rs`, `zip.rs`). A deflate stream can say a billion zeros in a few kilobytes, so the
  compressed bytes go in 1 KB at a time and the output is counted after each slice: the work stops when the ceiling is
  passed, not after the memory is spent. Ceilings: 16 MB for a preset's settings, 32 MB for one zip entry, 256 MB for all the
  entries of one file, 4096 entries a zip, 16 MB of XML. A tip PNG may not unpack to more than its header says it should
  (checked before it is decoded), is refused over 8192 pixels a side, 24 million pixels or when interlaced. Zip64 and
  password-locked zips are refused. Names in a zip are only compared, never turned into paths.
- **XML (`fl-import/src/brushes/xml.rs`)** is read by a small reader of our own: no DOCTYPE is followed, no entity is ever defined by the file, no
  outside lookups, 32 levels of nesting, 100000 elements.
- **Everything goes through `clean_dab` (`fl-dab/src/spec.rs`).** Readers build a plain object and `clean_dab` holds every range and drops what it
  does not know, the same as a brush from any other file.
- **Say what was lost.** Each `ImportedBrush` carries `dropped` (a setting the file had and Frameling has no place for) and
  `changed` (it came as the nearest thing). The dialog shows both under the brush, and a brush with neither says **Came in
  whole**. A file-level `notes` line says how many brushes of a set could not be read.
- **Show it before it lands.** The dialog (`fl-app/src/app/brush_import/window.rs`) lists every brush with its tip and a sample stroke from the real
  engine, a tick each, **Only the whole ones**, and the group name. Nothing is added until **Add**.
- **A bitmap tip is a picture tip, made the way one from a selection is** (`fl-import/src/brushes/tip.rs`): area-averaged down to the 32 by 32 a
  picture tip holds, the empty margin trimmed (so `size` means the part you can see), and the colours cut to the 256 a saved
  brush keeps. A grey tip (all of Photoshop's sampled tips, GIMP's masks) becomes a **soft** tip (`PixelStamp.soft`): each
  cell's see-through is how much paint it lays down, in the colour picked, so the shading stays. A colour tip (a GIMP pixmap)
  keeps its own colours (`keep`).
- **Landing.** `addImportedBrushes` adds them as pixel presets in a group named for the set, keeping names (a taken name gets
  a number), and they are saved with the rest, so they survive a reopen (`add_imported` and its tests in `fl-app/src/app/brush_import/library.rs`).

## Mapping

GIMP: tip is the picture; `spacing` percent is `spacing`; `aliased` is off. `.vbr`: circle is a round tip, square and diamond
are square (a diamond is a square at 45 degrees; a flattened one can only be a flat rectangle, and says so); `radius` is half
the `size`; `aspect ratio` is `1 / roundness`; the star's points and spikes are dropped with a note.

Photoshop (descriptor keys as in the files): `Brsh` is the tip (`computedBrush` round with `Hrdn` hardness, `sampledBrush`
picture, `dBrush` and `dTips` round with a note); `Dmtr`, `Angl`, `Rndn`, `Spcn` (when `Intr`) are size, angle, roundness,
spacing. `Angl` turns counter-clockwise on screen and Frameling's angle clockwise, so it comes in negated (as GIMP's does). A sampled tip's `Dmtr` is across the whole picture, so `size = Dmtr x visible share`.

- A Control menu number (`bVTy`): 1 fade, 2 pen pressure, 3 pen tilt, 4 stylus wheel (dropped: no such input), 5 and 6
  direction (`follow` for the angle; 5 is "initial direction" and comes as the same, with a note), 7 and 8 pen rotation
  (`twist`). One control is one route; `amount = 1 - minimum` (size's minimum is the preset's `minimumDiameter`, the others
  are the `Mnm` of the group). A fade's `fStp` steps become `fadeLength = steps x spacing x size` pixels.
- Jitters: size `szVr` is `sizeJitter`; angle `angleDynamics` is `angleJitter`; scatter `scatterDynamics` jitter is `scatter`
  (held to 200%); opacity `opVr` and flow `prVr` are both flow (a `random` route for the jitter), with a note for opacity;
  mix `mxVr` is `mix`. Pressure on both opacity and flow is one route, not two.
- `useTexture` is `grain` (no paper of its own, so it follows the sheet; `textureDepth`, scale, and `TxtC` "each tip" as `moving`), with a note that the
  pattern picture is not kept. `dualBrush` with a sampled (textured) second tip is `dual`: round dots no bigger than a quarter
  of the brush, density 60% (more with a count), `cut` for subtract; the second tip's own picture, spacing, scatter and blend mode
  are dropped with a note. A plain round second tip is left out altogether (a field of dots would look nothing like it), with a note.
- `toolOptions` (only when `brushPreset`): `flow` and `Opct` are flow and opacity.
- Dropped with a note when on: roundness jitter and control, flip jitter, count and count jitter, scatter and wetness
  controls, colour dynamics, wet edges, noise, build-up, brush pose, brush group, smoothing.
- A group (`useTipDynamics`, `useScatter`, `usePaintDynamics`) that is switched off is ignored, as Photoshop ignores it.

Krita (parameter names as in real presets; `.kpp` and `.bundle` share one reader, `fl-import/src/brushes/krita.rs`): the tip is the preset's
`brush_definition`. An `auto_brush` is a round (`circle`) or square (`rect`) tip: `diameter` is `size`, `ratio` is `roundness`,
`angle` (radians) is `angle` in degrees, `hfade` and `vfade` averaged are `hardness` (1 is hard), `antialiasEdges="0"` on a
hard edge is `aliased`. The `soft` and `gauss` mask kinds come as a fixed softness (25% and 20% hardness) with a note, as their
falloff curve is not kept. A `png_brush` or `gbr_brush` is a picture tip from the bundle: `size` is the picture's visible size
times `scale`. A grey picture is a **mask** (dark is paint, as Krita treats it), a colour picture with see-through keeps its own
colours (unless `ColorAsMask`), and a light shape on see-through uses the see-through as the shape, with a note. A `.gih` pipe
takes its first picture, with the pipe's count in a note (a pipe that says more pictures than it holds, as Krita's fairy dust
one does, is read and the note says so). `spacing` is `spacing` (automatic spacing keeps the saved value, with a note).
`FlowValue` and `OpacityValue` are `flow` and `opacity`.

- Dynamics: each option (Size, Opacity, Flow, Rotation, and the rest) is on when its `Pressure<Name>` flag is true; Opacity and
  Flow also when their `<Name>UseCurve` is true (the flags real presets use for those two). The sensor is the `<Name>Sensor`
  text: `pressure`, `xtilt`/`ytilt`/`declination` (tilt), `speed`, `drawingangle` (direction; for Rotation it is `follow`),
  `rotation` (twist), `fuzzy`/`fuzzystroke` (random), `fade` (its `length` in dabs, as `fadeLength` pixels); a list of sensors is
  one route each. A sensor's curve is kept as the route's `curve` (`route_of` in `fl-import/src/brushes/krita.rs`): the lowest and highest the line
  reaches give `amount = 1 - low / high`, `invert` is on when it ends lower than it starts, and the bend between is the points
  held to 0 to 1 across that range, so a jump early in Krita jumps early here. Points out of range or out of order are mended,
  a curve that starts after 0 or stops before 1 holds its end heights out to the edges, and a straight curve leaves the route
  without one. More than 8 points are thinned to the nearest 8, with a note. The route is scaled to the curve's own high point, so a
  curve that tops out below full (at half, say) scales the brush's own size, flow or opacity by that height instead
  (`height` from `routeOf`), with a note: a half-height size curve gives half the saved size, which is what multiplying
  the setting by the curve does. Several sensors on one option each scale it, as Krita multiplies sensors. Opacity dynamics
  come as flow dynamics, with a note.
- Scatter keeps its `ScatterValue` and drops (with a note) a pen control on it. `Texture/Pattern` is `grain` (no paper of its own, so it follows the sheet;
  `Strength`, `Scale`, random offset as `moving`), with a note that the pattern picture is not kept.
- Dropped with a note when on: Softness, Sharpness, Roundness, Spacing, Flip, Darken, Colour mixing, Airbrush rate, Hue,
  Saturation and Value dynamics, the sensors `ascension`, `distance`, `time`, `perspective` and barrel pressure, a masking brush,
  eraser mode, a blend mode other than normal, airbrush mode, density and randomness of a generated tip, spikes, a tip's
  brightness and contrast adjustment, a smudge brush's smudging.
- Left out altogether, and counted in the file's note: presets from any other engine (sketch, spray, bristle, grid, shape,
  clone, deform, curve, hatching, filter, particle, round marker), a preset with an SVG tip, and a preset whose tip picture is
  not in the bundle.

Procreate (`fl-import/src/brushes/procreate.rs`, with `bplist.rs` for the property lists; the whole story, with what was checked, is [below](#procreate-brush-brushset)): `Shape.png` is the picture tip (white paints; `shapeInverted` flips it; a tip that is white all over is a square), `size` is measured off `QuickLook/Thumbnail.png` (Procreate's own picture of the stroke), falling back to `paintSize x 100 x visible share`,
`spacing = plotSpacing / visible share`, `scatter = (shapeScatter + plotJitter) x plotSpacing / visible share`, `shapeRotation` 0.5 or more is `follow`, and `shapeRandomise`, or any `shapeScatter` on a tip that does not follow the line, is a full `angleJitter`.
The `dynamics<Source><Target>` keys (pressure, tilt, speed, roll against size, opacity, hue, saturation, brightness) are routes, with their curves; jitter keys are
`sizeJitter` and `random` routes; `Grain.png` is `grain.picture`; `dynamicsMix` is `wet`. A built in shape that is not in the file comes as a round tip, with a note; a built in grain gets the nearest paper Frameling draws itself when its name says what tooth it has, and none when it does not. A dual brush's second brush (`Sub01`) comes as a `dual.laid` second tip laid along the line (see below). Taper, count, glaze, bleed, metallic, wet and burnt edges,
a blend mode and the smoothing keys are dropped with a note when the brush uses them.

## Known doubtful

- **Krita's `hfade`/`vfade` and the sensor enable flags** were read from Krita's own presets (the default round brush is
  `hfade` 1; the "Opacity" and "Flow" brushes switch those on with `UseCurve`), not from Krita's documentation of the file, and
  not checked by painting the same stroke in Krita. The direction of a turned tip is taken as clockwise, unchecked. `ScatterValue`
  is taken as a share of the brush size. A fade's `length` is taken as dabs.
- **Krita curves are kept, but not checked against Krita.** `Basic-5 Size`'s flow curve (it jumps to nearly full by a 7%
  press) comes with that jump, and its size curve with its late rise, as the route curves the engine draws. Frameling joins the
  points with its own smooth line, which may differ a little from Krita's between two points. A curve that tops out below 1 scales the
  brush by its height (see above), which matches Krita's flow and opacity multiplying with their curves and the Size option
  being "the curve for how it is affected"; no preset we hold has such a curve, so this is tested on made-up presets only.
- **`SizeValue` (the strength beside the size curve) is not applied.** Every real preset we hold has it at 1, so nothing shows
  how Krita combines it with the curve. A preset that sets it to anything else comes at its saved size, with a note. A real
  preset with `SizeValue` below 1 and a known stroke in Krita would settle it.

- **Photoshop and GIMP files carry no curves.** A real Photoshop 2026 `.abr` keeps, for each control, only the control menu, the
  jitter, the minimum and the step count (see `photoshop_dynamics.abr`), and GIMP's `.vbr` has no pen controls at all, so there is
  nothing for those readers to keep or flatten. If a Photoshop file with a curve turns up, its key is not read yet.

- **The direction of an angle.** Photoshop's `Angl` is **counter-clockwise on screen, checked in Photoshop 2026** (27.7, on
  Windows, 2026-11-17): a round tip at 120 px, roundness 15%, angle 30 stamped once leans up to the right, its long axis at
  -30.1 degrees in screen (y down) coordinates. AbrKit's note said clockwise and the importer followed it until then, so
  every angled or flattened Photoshop tip came in mirrored. The importer now negates `Angl`, and the version 1 and 2 angle
  with it (assumed to be the same convention; no old file was checked). GIMP's `.vbr` angle is taken as counter-clockwise
  too, still unchecked against GIMP. It only shows on a flattened or square tip, or a picture tip.
- **The control numbers** 5 to 8 come from AbrKit's list and one real file; 1 to 3 are confirmed by real files.
- **Dual brush and texture** are the engine's nearest things (a field of dots, five papers), not a copy. A Photoshop brush
  built on them looks like itself in spirit only, and says so.
- **Colour dynamics** are dropped. The key names are now known, read from Photoshop 2026's brush tool settings with colour
  dynamics switched on (the same descriptor a preset saves, but not yet seen inside a saved `.abr`): `useColorDynamics`
  (on or off), `clVr` (foreground/background jitter: an object with `bVTy` control, `fStp`, `jitter` and `Mnm ` minimum, as
  the other dynamics), `H   ` hue jitter, `Strt` saturation jitter, `Brgh` brightness jitter, `purity` (-100 to 100, a fixed
  shift, not a jitter) and `colorDynamicsPerTip` (each dab, or once a stroke). All are percent units. They could map to the
  `hue`, `saturation`, `lightness` and `mix` routes; Frameling has nothing for once-a-stroke or for purity.
- Version 1 and 2 `.abr` have no real fixture.
- **Procreate: the newer spacing is not settled by anything we hold** (size is now measured off the file's own stroke picture), and the pen controls, the grain, the wet mix and the blend numbers are read by their key names only. The full list, with what was checked, is in [Procreate](#procreate-brush-brushset).

## Procreate (`.brush`, `.brushset`)

Built in `procreate.rs` (the mapping) and `bplist.rs` (binary and XML property lists, and Apple's keyed archives). Procreate does not publish the format. It was read from three real free files, from topsd's notes (CC BY 4.0), from CSP2PC (MIT) and from Procreate's own handbook for what each setting is called, and it was checked by drawing each file's stroke again and laying it beside Procreate's own picture of it. No copyleft code was read. The sources are in the evidence table further down.

How sure each line is: **Seen** (opened in a real file, or checked against the thumbnail), **Two sources**, **One source**, **Guess** (from a key's name, or from what a converter's author did).

### The container

A zip. A `.brush` has the brush at the top; a `.brushset` has a list, `brushset.plist` (the set's name and the brush order), and one folder per brush, named by a UUID and laid out like a `.brush`. The single `.brush` layout is **Seen** in all three files. The `.brushset` layout has **not been seen by us** (topsd saw it in a real set), so the set reader is written to the notes and to the single-brush layout: it takes the set's name and order from any list in `brushset.plist` (binary or XML) that names the brush folders, and when there is no list, or it cannot be read, it takes every folder that holds a `Brush.archive`, in name order, and says so in the file's note. A brush inside a dual brush (`Sub01/`) or a reset copy (`Reset/`) is not a brush of its own. Built to this layout in `fl-import/tests/brushes.rs`, and **not checked against a real set**.

| Part | What it is | How sure |
|---|---|---|
| `Brush.archive` | The settings. An Apple binary plist (`bplist00`) in `NSKeyedArchiver` form: a `$objects` list, a `$top` root, values that point at each other by `UID`, `UID(0)` meaning nothing, arrays as `NS.objects`, the date as `NS.time`. Root class `SilicaBrush`. About 220 keys in the 2020s file (219 counted), 44 in the 2015 ones, 260 across every era in the round trip PR, so every key is optional and has a default | Seen, and two sources |
| `Shape.png`, `Grain.png` | The tip and the grain. 8 bit grey, **white paints** (1024 pixels square in 2015 files, 2048 in the 2020s one) | White paints: **Seen** (Plain Stitch's white stitch is the white stitch in its thumbnail; Seed's all white tip is the ribbon in its thumbnail). The grain's way round is **a guess** |
| `shapeInverted`, `textureInverted` | Flip those. Sequins has `shapeInverted` true and a dark sequin on white | The shape flag is **Seen** (the thumbnail shows the round sequin, not the square). The grain flag is **a guess** |
| `bundledShapePath`, `bundledGrainPath` | A built in tip or grain, **named but not in the file**. `Brush-Preset-Blank.png` is the blank grain in all three files: it catches nothing, so a brush with it has no grain whatever its `grainDepth` | Seen |
| `QuickLook/Thumbnail.png` | The stroke Procreate drew for its own library: white on see-through, 440 by 276 in the old files, 1060 by 324 in the new one | Seen |
| `Sub01/` (with its own `Brush.archive`, `Shape.png`, `Grain.png`) | The second brush of a dual brush | Seen in Graphite ink (a plain disc, `dualBlendMode` 10). Read as a second tip laid along the line, or left out with a note when it changes nothing |
| `Reset/`, `Signature/` | A copy to reset to, the author's signature picture | One source; the signature folder was seen in the new file. Not read |

### What Procreate does as it opens a file (the load rules)

Procreate fixes a few things in the settings as it decodes a brush (`initWithCoder:`, taken from the app's own loading code, board doc
`procreate-rev-engineer-spec` section 2.2). `apply_load_rules` in `fl-import/src/brushes/procreate.rs` does the same first, so the
rest of the reader sees one settled set of keys: `extendedBlend`, when the file has it, is the blend mode (even a 0), else `blendMode`; a
`dualBlendMode` of 3 (Add) is 0 (Normal); a missing `textureOrientation` is read from `grainOrientation`; each missing `pencilTaper...` is read from
its `taper...` twin; a missing `dynamicsWetAccumulation` is read from `dynamicsSmudgeAccumulation` (0.5 when that is missing too); an old
`dynamicsPressureSpeed` sets the four response settings the file leaves out. A file's `Brush-Preset-Blank.png` as a tip is a solid white square
(as a grain it is no grain), and a `Reset/` folder is never a brush. **Seen** in the user's lab files: only the blank tip (Pixel Perfect's Texture
Colour, now a square, where it had been a round) and the dual `3` in a built case; no file there leaves out a pencil taper, an orientation or the
wet setting, or carries the old speed, so those rules are held by tests alone. Nothing reads the orientation, the wet setting or the four response
settings yet: they are here so the tasks that do (grain, wet mix, pressure) start from Procreate's own values.

### What the thumbnail settled

Every file carries Procreate's own picture of a stroke. Seen with the engine's own stroke code (the A/B sheet script, no native equivalent yet; the sheets it drew are in `brand/ab/procreate-import/`; `cargo run --release -p fl-import --example procreate_ref` draws the same strokes), drawn along the same path (read off the thumbnail) at the size the thumbnail shows, the first guess from the research notes and what the importer does now:

| Key | First guess | Now | What settled it |
|---|---|---|---|
| `plotSpacing` | `spacing` = the number | `spacing` = the number / the share of the tip picture you can see | **Plain Stitch.** Its stitches sit 35.2 px apart in the thumbnail (five in a row), the whole tip picture is 62.5 px across, and the stitch is 0.544 of it. 35.2 / 62.5 is 0.563, and the file says 0.551. So Procreate counts spacing in the whole picture, and ours counts in the visible part (`size`), so ours is 0.551 / 0.544, about 1.01. The first guess, 0.551 of a stitch, ran the stitches together into a line (see the picture). Sequins (1.006, one sequin apart in the thumbnail) agrees. |
| `shapeScatter`, `plotJitter` | `scatter` = the number | **Two different things.** `plotJitter` ^ 1.5 x 0.19 / the visible share is `scatter` (how far a dab is thrown off the line; the throw grows faster than the slider, see "Graphite ink's width" below). `shapeScatter` is `angleJitter` (how far the tip is turned at random), up to the whole way round at 1. Only in a file from before Procreate 5 (no `shapeCount` key) does `shapeScatter` also throw, x `plotSpacing` | **Graphite ink, Dry Ink v2 and Sequins together.** Dry Ink v2 has `shapeScatter` 1 and `plotJitter` 0 and its picture is a clean thin line: scatter throws nothing. Graphite ink has `plotJitter` 0.54 and its picture is a loose cloud of specks about half as wide again as its tip: jitter throws, by a share of the width, whatever the spacing (its spacing is 0.015). Sequins is a 2015 file with scatter 0.877, no jitter, and sequins above and below the line, each at its own angle: the old scatter did both. The readings before this one tied scatter to the spacing to fit Sequins and Dry Ink v2, which left every jittered brush as a tight band. |
| `shapeRotation` | `angle` | 1 is `follow` (the tip turns along the line), 0 is not | **Plain Stitch** (1.0): the stitches turn along both of its strokes. Ours is on or off, so 0.5 and up follows, and a value between says so in the brush's notes. So this key is not a fixed angle. |
| `shapeInverted` | a flag | flips which part paints | **Sequins**: the thumbnail shows round sequins, so the dark part of the square picture paints. |
| `dynamicsPressureOpacity` 1.0 | a route, pressure to flow | a route, pressure to `opacity` (the most a dab may leave on a pixel), amount 1 | **Seed and Background.** Seed's ribbon fades in over about 280 px and out over a similar length. As flow, the fade was far shorter than Procreate's, because Seed lays about twenty dabs on every pixel and they build straight back up. As opacity the fade is the pressure, however close the dabs. Shenbot's Background (pressure on opacity 1, dabs 2% apart) is a light wash in Procreate's picture and was a solid band as flow. Under a gritty stand in paper it stays flow: see the papers below. |
| `paintSize` | `size` | **The size is measured off `QuickLook/Thumbnail.png`**, Procreate's own picture of a stroke with this brush: down each column, the longest unbroken run of paint is one dab across the line, and the ninth of ten of those runs is the brush's width (divided by how much of its own size a dab lays across the line: a picture tip's shorter side, times `roundness`). `paintSize` x 100 x the visible share is only the fallback, for a file with no picture. | **Measured, after `paintSize` was shown to be no use.** `paintSize` genuinely cannot say: the same brush in Shenbot's set and as a loose file carries 0.114 and 0.229 and draws an identical picture, and 6B Pencil - Sketch (0.114) and Dry Ink v2 (0.81) are 17 and 16 pixels thick in theirs. The picture can: a column's longest run is one dab, so a gap between scattered dabs does not widen it, and the three brushes whose dabs were measured by hand when the scatter was settled come out at 57 (hand: 57), 219 (190) and 27 (34). It is Procreate's own picture of the brush, which is what an artist picked the brush by, so the brush arrives looking like its picture. The brush says the size was measured, and a picture the stroke fills top to bottom, or one under 8 pixels, is refused rather than trusted. |

Sequins' thumbnail is **exactly half** as bright as its tip picture (five percentiles of the stroke's see-through against the picture's all land on 0.50, 0.51). That was a puzzle until the tips were read as light (below): a tip's greys go through the screen gamma before they are paint, which darkens the mid greys by about that much.

### The tip, and what else the pictures settled the second time

The first readings were tuned one number at a time against the thumbnails and kept going wrong on the next brush. The second went the other way: a small renderer outside the app (numpy, the file's own pictures at full size) tried each reading of a key against Procreate's picture until the stroke came out the same, and only then was the importer changed. What that found:

- **A tip is light, not a number.** `Shape.png` is 8 bit grey with the usual screen gamma, and Procreate paints with it as light: paint = (v / 255) ^ 2.2. Graphite ink and Velvet int are 20 in 255 all over where they look black. As the plain number that is 8% of paint on every dab, and at a hundred dabs a pixel it was a solid band. As light it is under half a percent and is trimmed off with the margin.
- **A tip keeps up to 256 pixels across** (`MAX_SOFT_STAMP`; a tip you draw by hand stays at 32). At 32 the scratches of Graphite ink and the bristles of Velvet int were a smudge; at 128 Graphite ink's specks were still a little soft. A saved soft tip is packed: its cells as bytes, squeezed (deflate), in base 64, as `cells: "z1:..."` (`fl-dab/src/packed.rs`), so Graphite ink's tip is 3.6 KB in a saved brush where the list of numbers was 26 KB at 128 (and would have been 100 KB at 256). The old list of numbers is still read, and read tips are held packed, so an old brush saves packed the next time. Only a soft tip is packed (and only while every cell fits a byte).
- **A grain picture is packed the same way.** A grain (or dual) picture from a brush file is up to 256 by 256 bytes, about 87 KB as plain base 64 (`TexturePicture.data`). It is now saved as `data: "z1:..."` when that is shorter, using the same packing as a tip (`pack_bytes` and `unpack_bytes` in `fl-dab/src/packed.rs`, which the tips use too). Basic 01's grain goes from 87 KB to 13 KB. Barely There's grain is close to pure noise and only squeezes to 79 KB, so it stays big; a picture that will not squeeze is left plain. The plain form is still read (`cleanPicture` turns it into the packed form, so an old brush saves packed the next time), a packed string of the wrong length or one that is made up is refused before anything big is made, and tiles are made from the picture once and kept, so drawing is no slower.
- **A small dab takes a smaller copy of the tip.** A tip drawn at a quarter of its size was sampled from four cells, skipping most of the picture, so a stroke of small dabs shimmered. `pictureOf` now also keeps the tip halved once and twice (each cell the average of four), and a smooth dab drawn under half a pixel a cell takes the halved one, under a quarter the twice halved one (`level_for` in `fl-dab/src/spec.rs`). Only a tip bigger than 32 (so one from a file) has them; a tip drawn by hand and pixel art sample as they were, and a crisp dab always does.
- **`paintOpacity` is where the slider was left**, like `paintSize`. The Sketch pencil is saved at 53% and its picture is black. So a brush comes at full strength and says where the slider was.
- **Speed runs the other way from pressure**: a positive `dynamicsSpeed...` fades or thins the line as the hand goes faster. Read the same way round as pressure, a slow hand drew a fainter 6B Pencil.

**The dual brush** is read now. Frameling's own `dual` was a field of dots fixed to the page, which cannot carry a second brush that has its own tip, size, spacing and scatter along the line, so it got a second form: `dual.laid` (`fl-dab/src/path.rs`). A second `DabPath` lays the second brush's dabs along the same line into a mask, and the first brush's paint on each pixel is capped by what the mask holds there, which is Multiply on the whole stroke. A brush with no `laid` dual pays one `null` check per pixel for it, and nothing else (timings in the commit). `Sub01` goes through the same tip reading as the main brush (light, gamma 2.2, the pixel budget, sizes checked before they are allocated), and its `plotSpacing`, `shapeCount`, `plotJitter` and `shapeScatter` are read the way the main brush's are. A plain disc stays a round tip.

What was **not** checked: the size against the first brush (it is the ratio of the two files' `paintSize` times `maxSize`, and how much of each picture shows), and how the two are combined. Only Multiply is laid; a file that asks for another `dualBlendMode` (Graphite ink's is 10, a brush with no dual has 0) says so. Graphite ink's second brush comes out eight times as wide as the first, so it lets everything through: that is left out with a note, because drawing it changes nothing. Tried by hand, a second brush half as wide or narrower thins Graphite ink's cloud to a band and moves it further from Procreate's own picture (shape distance 0.030 at the file's size, 0.137 at half, 0.333 at 15%), so the file's size is the one that fits, not a narrow disc. A textured second tip has no real file yet, so that path is tested on built files only.

### Papers: where Frameling's fell short, and what was done

Asked straight: is the paper system the limit? Partly. Looked at brush by brush against Procreate's pictures:

- **A grain picture was boiled down to 64 pixels.** That is right for a picture you pick (a saved brush stays small), and wrong for a 2048 pixel photograph of paper: Barely There came out as a few grey lumps where Procreate draws a wisp of specks. A grain read from a file now keeps the whole tile, 256 across (`MAX_FILE_TEXTURE_SIDE`; about 87 KB in a saved brush).
- **A grain picture stays put**, whatever `textureMovement` says. Barely There is nearly stamped (0.16) and only a paper that stays put and holds the stroke back gives its sparse wisp; one that moved filled it in solid. (A stand in paper still follows the movement: that is what keeps the Inking Pen smooth.)
- **Frameling's papers are tidy patterns**: a ruled grid, an even speckle, made for chalk on pixel art, with their bumps spread evenly from pit to peak. A photographed paper has fibres lying one way, bumps at several sizes at once, and is mostly mid height. So the laid paper that stood in for Pastel Paper drew Shenbot's Background as a tartan. A soft paper (pastel, watercolour, cotton) is now drawn from a recipe of its own (`stand_in.rs`: wavy fibres across the sheet with a fine tooth over them, 256 across, seamless), and its stand in tip is softer (hardness 0.3). Canvas and linen keep the laid paper.
- **More stand ins, drawn from recipes** (`stand_in.rs` for papers and `stand_in_tip` for tips; nothing is copied from Procreate, each was matched by eye against Procreate's own picture of a brush that uses it). A name picks one, first match wins:

  | Procreate names | Stand in |
  | --- | --- |
  | paper `Brush-Artery-Charcoal-Corse` (6B Pencil) | `charcoalPaper`: grit in clumps at several sizes. Stays gritty (paint on the peaks first), depth 0.7, holds the stroke back only 0.15, so the middle is dark with scattered pin holes and the ends are sparse specks. It is a `fine` paper (grain field `fine`, smooth and under 1 only): each page pixel reads a 2 by 2 patch of the paper at twice the detail and averages what each patch catches, so the dust comes out soft grey like Procreate's picture (6B Pencil's detail axis 2.1 times Procreate's, now 1.0) instead of black and white dither |
  | paper `Brush-Artery-Splatters` (Dry Inks, Inking Pen) | `splatterPaper`: nearly all tooth with scattered pin pricks, same way of working as charcoal, depth 0.98. Only for a brush with `textureFilter` off (Dry Ink 1, speckled in Procreate's picture); with it on (the Inking Pens, solid in theirs) the pricks would be smoothed away, so those keep the plain grit |
  | paper `Brush-Preset-Pastel-Paper` (Background) | `pastelPaper`: a fine even tooth two to five pixels across, a little longer along the line than down it, with a faint knit over it (rows of stitches 14 pixels apart, 20 across, half a stitch along on each row), poured into the spread of heights Procreate's picture shows where the pressure is full. It replaces the long fibres for pastel: those read as smeared streaks. Watercolour, cotton and the other soft words keep the fibrous paper |
  | paper words canvas, linen, weave, cloth | `canvasPaper`: a basket weave whose threads wander and vary, not a ruled grid, drawn with threads 8 pixels apart and blown up a quarter (`scale` 1.25, smooth): the lattice in Procreate's picture of Simple Oil Blender, the one of the six brushes that name Canvas that shows it, is 11 across by 9 down, where the first draw's 8 was too fine; depth 0.7. Tried and left: catching like grit (peaks first, holding back 0.12) made that picture's middle solid and its ends break into dashes as Procreate's do, but the ink totals of all four canvas brushes got further off and Round Oil's soft start went ragged, so it needs more than one picture of a weave Laid keeps Frameling's own laid paper |
  | tip `Brush-Preset-Blotch` under a soft paper (Background) | a blotch with a ragged soft edge |
  | tip `Brush-Preset-Blotch` under any other paper (the inking pens) | a round with a rough, nearly hard edge |
  | tip `Brush-Pocket-Brick` (6B Pencil) | a blunt rounded block with a rough edge |

  The brick is square, not an oblong: a first try twice as long as it was tall drew the 6B Pencil's stroke twice as wide as Procreate's, because the tip turns with the line and Procreate's brush has a scatter. What the picture of the stroke shows is the blunt, rubbed edge, so that is what is kept. `Brush-Preset-Ink2` (Ink Bleed) is not drawn: its stand in was not clearly closer, so it stays a plain round. The rough edge of a tip is coarse on purpose: a 40 pixel pen is the 128 pixel stamp shrunk threefold, and finer specks vanish.
- **`textureScale` is not carried to a stand in.** It is about Procreate's own picture of the paper. Applied to ours it made three pixel blocks.
- **Tried and dropped: glaze** (a pixel takes its darkest dab, so dabs never build up). It would explain soft edges, but it turned Velvet int and Graphite ink grey where Procreate's are black, so Procreate's dabs do build up.

A paper can be scaled smoothly (`Grain.smooth`, off for every old brush and for pixel brushes): the tile is blown up once with bilinear filtering, to a seamless `256 x scale` square that is kept beside the other tiles, and the scale may have a fraction (0.25 to 8). The importer now uses it for every grain picture (see "How big the paper is" below).

What is still short, and would need engine work to close: the stand ins are a handful (charcoal, splatter, pastel, fibre, canvas, laid; blotch, brick, a rough round) where Procreate has dozens of named papers and tips; and a tip is kept at 128 pixels.

### How big the paper is

The first lab could not say what `textureScale` and `textureZoom` mean: the three brushes with a grain picture drew the same at most scales. A second batch of files (37 brushes with their own `Grain.png`, `textureScale` from 0.35 to 2.58) settled the size. Method: take the stroke's picture, and for each guess of the magnification slide the brush's own `Grain.png` (resized by it, tiled, both sides high-passed) over the inside of the stroke, and keep the guess where the two match best. A true size gives a sharp peak (0.9 to 0.99 correlation); a wrong one gives noise (0.1 to 0.3). `h2/ncc.py` in the lab.

| Brush(es) | `textureScale` | `textureZoom` | Picture | Grain | Paper in the picture, picture pixels per grain pixel | That divided by scale |
|---|---|---|---|---|---|---|
| 20 of Albaharu's texture brushes (stroke widths 42 to 199, grains 784 to 2048 across, `grainDepth` 1) | 0.826 | 0 | 1060 wide | whole | 0.581 to 0.587 | 0.704 to 0.711 |
| Barely There (rolling 0.16, not 1) | 0.775 | 0.26 | 1060 wide | 2048 | 0.52 to 0.58 (a thin stroke, one peak 0.34 against noise 0.15) | about 0.7 |
| Lace brush | 1.0 | 1 | 327 wide | 1339 | 0.219 | 0.219 |

1060 / 1500 is 0.7067 and 327 / 1500 is 0.218, so: **Procreate draws every preview stroke on a canvas 1500 pixels wide and shrinks the picture to the width the file carries (1060 for most files, 327 for The Triumvirate and Pixel Perfect), and a grain pixel is `textureScale` canvas pixels across.** Linear in the scale: three scales (0.775, 0.826, 1.0) and two picture widths agree to 1%, and a power law fitted to them comes out at 1.03. The size comes from the pictures here, not from the grain's own size: 784, 901, 1500, 1840 and 2048 pixel grains at one scale gave one magnification. The paper is fixed to the picture, one slide fits the whole stroke, for every `textureMovement` measured (1, and 0.16 for Barely There).

The importer carries it as `scale = textureScale x (picture width / 1500) x (grain pixels / kept tile pixels)`, smooth (`fl-import/src/brushes/procreate.rs`): a grain kept at 256 across from a 1840 pixel picture has seven grain pixels in each kept one. The brush's own size is measured off the same picture, so paper and brush keep the proportion they have in Procreate's. Without a picture the usual 1060 is taken.

**Checked again, on the user's report that Sweater and Fancy Flower look "a little bigger" than Procreate's (Dec 2026): the size is right, the paper starts in a different place.** Each brush's own paper picture was laid over Procreate's picture of the stroke at every scale (a match of the stroke's middle against the tiled grain, `h/t2-allscale.py` in the lab). For all 26 brushes whose picture matches at all (the Albaharu textures, Lace brush, Garnet Rose and others) the best scale is the importer's to within 1%, in the TypeScript engine and the native one. What differs is where the paper starts: in Procreate's picture the tile's first row sits at the picture's bottom edge (tile row = picture row minus the picture's height, the same for every tile size tried, across 0), where ours starts at the top. A knitted or brocade photo is not the same size all the way down (the sweater's stitches are 65 pixels across near its bottom and 85 near its top), so a stroke over a different stretch of it reads bigger or smaller. The lab's `PAPER_ORIGIN=1` draws with Procreate's start, and then the stitches line up. Nothing in the importer changes: on a real page the paper's start is arbitrary.

**What `textureZoom` means is not settled.** Every picture in a file is Procreate drawing at the brush's `previewSize`, once, so no picture shows a brush resized. The paper's size in the picture does not depend on `previewSize` (Albaharu's is 0.506 at zoom 0, Lace's 0.3 at zoom 1, Barely There's 0.687 at zoom 0.26) nor on `paintSize` (Albaharu's run from 0.22 to 1), and it is the same at zoom 0, 0.26 and 1. So zoom is not a switch that changes the paper at the size drawn. The two readings left ("zoom is how much the paper grows with the brush size", or its reverse) differ only when the brush is resized, which needs a stroke drawn in Procreate at two sizes. Until that is seen the paper keeps its size when the brush is resized (what the engine does), and a note on the brush says when Procreate's Zoom is above 0 that Procreate may have made it grow and shrink. No engine option was added for it: an option nobody can test against Procreate would be a guess in the format.

The tile is kept 256 across, so a grain that Procreate shows at its full size (a 2048 pixel photograph at 0.55 picture pixels a grain pixel) is blown up four times from the tile and loses what is finer than a few pixels: Oldman, Sweater, Birdy Pattern and Garnet Rose now have Procreate's size of motif and stitch, soft where Procreate's is sharp, and Stars and Camouflage lose their small stars and mesh. A bigger kept tile needs the engine's tile to grow past 256, and was left.

**Rolling or stamped.** The claim that a grain picture stays put whatever `textureMovement` says stands for rolling (1: the 21 brushes measured, 20 of them 0.9 and over, slide to one fixed position) and for 0.16 (Barely There: one position fits, 0.34 against noise 0.15). Fully stamped (0) has one brush with a picture (Pixel Perfect's Texture Wild Colour Scatter), whose 64 pixel grain at 0.28 picture pixels a pixel is finer than the 327 pixel picture can show, so nothing was seen. It is left alone.

Checked on the 16: Barely There's ink in the picture was a third of Procreate's before (0.34) and is a third over now (1.33), the profile a little closer and the middle of the stroke heavier; Basic 01 and Graphite ink did not move, and none of the other 13 changed. By eye Barely There is a darker, narrower line than Procreate's grey broken wisp: the scale was right, the kept tile cannot hold the fine specks.

### Taper, and the pen Procreate draws its pictures with

The start and end of nearly every picture is taper, not pressure. Ink Bleed 1 has no pressure on size at all, and its picture is a line that thins to a point at both ends. So:

- **Taper is `DabBrush.taper`** (`start`, `end` in brush widths, `size`, `opacity`, and the optional `shape`, `fade`, `pressure` added in Dec 2026, below). The start is drawn live; the end is drawn when the pen lifts (`DabStroke.taperEnd`), as Procreate does it.
- **The pen's set is the one read** (`pencilTaper...`; `taper...` is the finger's and is the fallback). Ink Bleed 1 and its copy differ only in `pencilTaperStartLength` (0.26 and 0.59) and their pictures differ: the copy takes twice as long to reach full width.
- **A length of 1 is 530 pixels of the picture** (half its width), whatever the brush's size: Ink Bleed 1 (17 px, start 0.26) is full width a fifth of the way along an 817 pixel stroke, Dry Ink v2 (14 px, end 1) starts thinning a third of the way along, Graphite ink (80 px, start 0.86, end 1) peaks just before the middle. It is kept in brush widths (530 x length / the size it came in at), so it grows with the brush.
- **`taperVersion` 0 keeps one length for both ends.** Velvet int, Basic 01, the 6B Pencil and Dry Ink v2 have a start of 0.016 or 0 and an end of 0.5 or 1, and all four pictures grow from a point over the length the end gives.
- **A taper's fade counts only when the taper leaves a tip, and then only at the end the file gives a length for.** The key is `pencilTaperOpacity`. Five brushes ask for a full fade and their pictures say three different things. The Inking Pen, Inking Pen 1 and Dry Ink v2 (taper size 0.829, so a tip is left) end grey and wide: Dry Ink v2 is solid until about half way into its taper and greyer and greyer after, and fading by `opacity x size` (0.83) takes the lab's error along the stroke from 0.145 to 0.067 (Inking Pen 1 from 0.159 to 0.057, Inking Pen from 0.094 to 0.041). The 6B Pencil and Dry Ink 1 (size 1, down to a point) are as dark at the tip as in the middle, and a fade made their error worse (0.075 to 0.33 and 0.05 to 0.19). Shenbot's Background (size 0, so only a fade) has no fade at all: its picture is the pressure and nothing else (see below). So the fade is `opacity x size` for a size above 0.01 and under 0.95, and nothing otherwise. Only one taper size (0.829) is on the "fades" side, so how it grows between 0 and 0.95 is a guess. And Dry Ink v2's start is solid where its end is grey: its file gives a start length of 0 (the start taper it has is borrowed from the end, see above), so a start the file does not give does not fade (`Taper.startOpacity` 0). The Inking Pens' starts, borrowed the same way, fade or not about equally well, so one rule is used for all.
- **The size allows for it.** The picture is drawn with the taper on, so its widest point can be short of the brush: a short picture is the start of a stroke still inside its start taper (Teardrop Ink: 177 pixels of 530), and two long tapers that meet in the middle never let the full width through (the 6B Pencil comes in at 220, not 139). The measured width is divided by the most the tapers let through.
- **The pen in the pictures** presses as a half sine over a stroke 817 pixels long, from x 116 to x 937 of the 1060 pixel picture, and a short picture is the first part of the same stroke with the pen still down. (This was first written as the square root of the half sine, read off Coloring Pen's width. That width is the pressure after the file's own pressure curve, which bends: Coloring Pen's has a middle point at (0.289, 0.552), and the importer applies it. A half sine through that curve gives Coloring Pen's width to within about three pixels (a half sine to the power 1.25 is a little closer, and worse for Background, so the plain half sine is used); the square root went through the curve a second time and drew it a third too fat in the rise.) A wide brush's picture also runs half a width past each end of the stroke (Background's is 66 to 1000), so the pressure has to be counted from the stroke's own ends, not from where the paint shows. The lab's harness (`h/sheet.cjs`, outside the repo) still draws with the square root and stretches the pressure over the visible paint; a copy with the half sine and the true ends (`FIXPEN=1 PENK=1`) scores the brushes with pressure on size or opacity closer (Coloring Pen's shape error 0.038 to 0.019, Inking Pen 1 0.034 to 0.023) and the two brushes whose tapers were fitted to the old pen (6B Pencil, Barely There) further off, which is for their tapers to be looked at again.
**Pressure lag, measured and not added.** Older files carry `dynamicsPressureSizeSpeed` and `dynamicsPressureOpacitySpeed` (0.19 in the 6B Pencil, 0.3 in Velvet int, Fuzzy ink, Basic 01, Teardrop Ink and Barely There, 0.6 in Background; 0 in Coloring Pen, Dry Ink v2, the inking pens, Dry Ink 1 and Graphite ink). If they were a lag on the pressure, a brush with the key would swell later along the stroke than one without. Tested by drawing every brush along the preview pen's path with the pressure run through a one pole follower (time constant in pixels of line, and a lead as well) and comparing the width along the stroke with Procreate's picture, rise and fall halves apart. It does not hold:

- The brushes **without** the key show the same residual as the ones with it. Rise half, best time constant: Coloring Pen 50 to 100 px, Inking Pen 1 100, Inking Pen 100 to 150, Graphite ink 50 (all key 0), against 6B Pencil Sketch 100, Velvet int 50, Fuzzy ink 100 (key 0.19 to 0.3). Fall half, best is a lead of 50 to 100 px nearly everywhere. That is the shape of the pressure curve at the ends, not a delay.
- The sign is not even the same inside a pair: 6B Pencil and 6B Pencil Sketch have the same key (0.19) and the same file; the Sketch wants a lag of 100 px and the 6B Pencil a lead of 100 px. Dry Ink v2 (key 0) wants a lead of 100 px too.
- Background (0.6, the biggest) rises faster than ours, not slower.
- A lag of 100 px makes the error worse for the 6B Pencil (0.08 to 0.15) and Velvet int (0.10 to 0.14), and better only for Fuzzy ink (0.24 to 0.13).

So the keys are not read as a lag, and nothing was added to the engine. What they are is not known (Procreate's Apple Pencil pane has a speed that goes with pressure; the number may be how much speed changes the pressure response, and the preview pen runs at one speed). **Dry Ink v2 was never a lag case**: its keys are 0. It came in at 26 pixels because it has a wet mix, and a wet brush never had its end taper drawn, while the size was divided by a taper that did not come. The end taper is drawn for a wet brush now (the colour picked up on the second laying is near enough the first), and Dry Ink v2 ends in a point at the size it came in at.

**The speed keys again, with the right pen (a second, shorter try).** The first try above drew with the square root pen, which put the same bend into every brush, so it was run again with the half sine. A lag of 40 pixels makes every brush worse, the keyed ones and the unkeyed alike (ink along the stroke, mean over the 16: 0.089 with no lag, 0.105 at 40 pixels, 0.14 at 100; Coloring Pen, key 0, 0.065 to 0.104, and 6B Pencil Sketch, key 0.19, 0.048 to 0.085). Two other readings were tried on the pressure: a power on it (a gamma, which is what the tabulated curves already are) and the lag in distance. The power splits the brushes the right way for some (6B Pencil 0.19, Basic 01, Teardrop Ink and Fuzzy ink, key 0.19 to 0.3, are all a little closer with the pressure to the power 0.8) but not for the rest: the 6B Pencil Sketch has the same 0.19 and wants a power of 1.25, and Dry Ink 1 and Graphite ink with key 0 want 0.8 too. The keys do not go with the size curves either (the 0.3 brushes share one curve, with a middle point at (0.586, 0.471), but so does nothing with 0.19, and Ink Bleed's (0.286, 0.586) has a speed of 0.009). So nothing fits across the brushes, and the keys stay unread. What is ruled out: a lag or lead in pixels of line, a power on the pressure, and a link to the curve's shape.

**The 6B Pencil's silhouette and edge, measured and not changed.** On the corrected preview pen (a plain half sine, the path fixed at 116 to 937; the old square root of a half sine counted each file's own pressure curve twice) the 6B Pencil's picture is a long blunt band: about 140 pixels thick at the fattest, 47 at the start and 57 at the end, where ours came to a point at both ends. Drawn with the brush at 165 pixels and a taper that takes 30% of the width (the file says 100%), the width along the stroke fits to 0.028 left and 0.038 right (the current reading: 0.160 and 0.090) with the right ink (1.00). Any single rule that gets there ("a taper that also fades takes less width": 0.75, 0.5, 0.3 of it) helps the 6B Pencil, Dry Ink 1 and Dry Ink v2, and hurts both Inking Pens (0.052 to 0.078 at 0.5), whose tapers are short and are fitted at full. A rule keyed on the taper's length would fit and would not be explained, so it was not shipped. Taper fits made on the old pen should be refitted on the corrected one before they are trusted. The interior is not lighter in Procreate's picture (its ink in the middle is 0.978 of black, ours 0.967) and the pin holes are the same size (about a pixel, in both). What does differ is the edge: Procreate's is a soft, hairy fringe of partial greys about 3.5 rows deep, ours a coarse, binary one (the step from one column to the next has a spread of 4.2 pixels in ours and 1.7 in Procreate's; 1.8 rows deep against 3.5). The weights of the stand in paper's clump sizes (five mixes) change the step by under 0.5, so they are not it. What drives it is the paper stopping paint (`thin` off): with the paper thinning every dab instead (`thin` on, depth 0.8), the edge is the same hairy soft fringe (step 1.1, 4.6 rows), but the sparse specks at both ends and the pale pinpricks in the middle go. A mix of the two is what Procreate's picture shows, and it has not been made.

**Velvet int's soft cloud** is the faint dust round the edge of its claw (`Shape.png` is four stripes with a speckled halo). The tip curve (`TIP_GAMMA`, light not a number) sends a faint speckle to nearly nothing, which is right for a pen and wrong for a big soft brush: in Procreate the dust is a haze where a few dabs reach and the stripes build the black middle. A tip now also keeps a floor of 0.4 of its straight value (`TIP_HAZE`), but only when that adds a halo (the tip's reach, as a share of half its longer side, grows by 15% or more) and the brush is 40 pixels across or more. A tip that turns at random sweeps a cloud as wide as its reach, so the measured size comes down by the extra reach (121 to 95 pixels). Checked by the lab's reference renderer first (a gamma of 1.7 gave a grey halo, a positional jitter gave hairs, a per dab opacity gave a mottled middle; none gave the smooth cloud) and then in the engine: the cloud's width at the fat middle is 133 pixels beside Procreate's 127, with 106 pixels at half strength (106 in Procreate) and 80 at nine tenths (89). The other 15 brushes are pixel for pixel as they were, except Dry Ink v2 above. The glaze reading (dabs never building up) stays dropped. The right hand half of Velvet int was fatter than Procreate's because the lab's preview pen was wrong, not the importer: on the corrected pen (a plain half sine, the path fixed at 116 to 937) its width along the stroke is 0.075 left and 0.080 right (the old pen 0.092 and 0.120), and a longer or shorter taper for a version 0 file makes it worse (1.17 times: 0.083 and 0.082; 0.85 times: 0.080 and 0.091). Nothing was changed.

**Shenbot's Background: why ours was lighter, and what it is.** Ours reached 0.89 at its darkest where Procreate reaches 0.99, and Procreate rose faster. It was not the paper (the paper reaches full height) and not how dabs build up (at 2% spacing a pixel gets fifty dabs and sits on its ceiling). It was the taper: Background asks for a taper over the length of its end (`pencilTaperEndLength` 1, size 0, opacity 1), the importer made it a taper at both ends (a taper from an older file is borrowed from the end), and a fade of 530 pixels at the start of a 111 pixel brush kept the middle of the stroke from ever reaching full strength. With the pen's pressure right (above) and no taper at all, the stroke's strength along its length is the pressure alone: the root mean square gap from Procreate's picture, per 40 pixel slice, fell from 0.237 to 0.053 (and the darkest pixel went from 0.89 to 1.00). A short fade at the end was tried too (111 pixels: 0.060; 266: 0.087; 530: 0.162), so there is none. What is still short: Procreate's pixels are more spread than ours at low pressure (at 0.3 pressure the middle of the stroke runs from 0.15 to 0.75 where ours is a narrow band round 0.35: its paper looks like a threshold that the pressure pushes paint over, where ours multiplies the pressure by the paper's height), the stroke is a little wider in ours (108 pixels against 91 to 96 at half strength), and its edge is hairier.

**Background's paper, measured.** Straightened along the stroke, with the slow changes taken out, the middle of Procreate's picture is a faint knit: rows of stitches about 14 pixels apart, about 20 pixels along a row, every other row half a stitch along (autocorrelation peaks of 0.19 at a step of 20 across, 0.15 to 0.16 at 7 to 11 across and 13 to 15 down), and 30% of its power is rows. The importer's `pastelPaper` now has a knit with those numbers added to its fine tooth (and its heights poured into the spread of Procreate's picture where the pressure is full: a quarter of the stroke above 0.9, half above 0.8). Measured the same way on the importer's own picture, the autocorrelation peak at 20 across is 0.13 (Procreate's 0.19), the share of the power in features of 1 to 3 pixels 34% (Procreate's 32%), 3 to 7 pixels 25% (30%) and 7 to 17 pixels 37% (34%), and the stroke's strength down the middle 0.72 against 0.73 (0.95 and 0.95 at its 90th percentile). By eye it now has the same dark rows with lighter beads between them; Procreate's are a little wavier. The knit is the importer's own recipe from numbers; none of Procreate's picture is kept.

**Barely There: tried, not settled.** Its picture is two clumps with a gap of about 50 pixels between and a dark wedge at its end; ours is a thin line that grows into a faint blob, with 36% of Procreate's ink (203 against 566 in the lab's units) and about half the width. Looked at and ruled out: the density of dabs (Procreate stamps eleven times at each 0.1% step; ours cannot go under half a pixel a step, but changing the flow or the spacing changes nothing, because every pixel is already at the paper's ceiling); the start taper (a brush with a start of 0.016 has it borrowed from the end, and without it ours is a sparse line that fades toward the end, where Procreate's darkens); the grain's brightness (Basic 01 shares its grain settings, and turning the grain the other way up gives Barely There 644 against Procreate's 566 but takes Basic 01's ink from 7774 to 37 against 8978); the contrast baked into the grain (293 with it off); the grain moving between dabs (665, and solid black where Procreate's is grey) and its scale (815). A grain depth of 0.5 gives about the right amount of ink (526) but there is no key that says 0.5. The gap and the wedge could be a low and a high patch of the paper's own picture (Procreate's grain has its own scale, rotation and offset, none of which has settled units here), in which case nothing is wrong except that its place on the page cannot be known. The importer was left alone.

### What is still a guess

Each of these is read by its key's name, with nothing to compare against. Where one changes what a brush does, the brush's own notes say so (and a brush that has none of them says nothing).

- **`plotSpacingVersion` 1 and up.** One source (gddg) says the number is stored squared there; that would read a continuous brush as beads and was not taken. Spacing from 2015 files (no version key) is plain, **Seen**. A newer file's is read as plain too. **Tried 2 Dec 2026, not taken as a flat factor (taken for stamps that stand apart, see "Size and spacing from the spec").** ToonCraft's own switch says the older curve is 1 over the square root of two as far, and on every Procreate-made brush whose stamps sit apart in its own picture (Bullseye, Halftone Halo, the stipplers, Meadow's French Knot and Running Stitch, Plain Stitch) the gap between stamps came out 1.4 to 1.75 times what the plain number gives (1.5 in the middle; counts read as 1). But times the square root of two the 3D stitches (Satin Fill, Long and Short, Lattice), which Procreate draws as solid fills, gain gaps they do not have (ncc 0.95 to 0.78 for Satin Fill), the stampers that sit far apart lose their phase against the picture, and the whole corpus's ink against Procreate's goes from 0.95 to 0.91. Wide gaps want more than 1, close ones want less, so a single factor is not the answer, and there is no clean reading to take. A brush with a newer file's spacing above 6% says what was seen. 
- **Pen controls.** `dynamics<Pressure|Tilt|Speed|Roll><Size|Opacity|Hue|Saturation|Brightness>`: a value from 0 to 1 is the route's `amount` (a negative one, from one source, turns it over); the curve (`...Curve`, strings like `"{0.0, 0.0}"`) is the route's `curve`; roll is pen twist; opacity is flow. Only the press on opacity was seen to act (Seed), and only as a straight line. **Pressure and opacity, measured 2 Dec 2026** on 134 Procreate-made brushes that use it: the file has two (`dynamicsPressureOpacity` and `dynamicsPressureOpacityTransfer`) and published readers split on which is opacity and which is flow. Reading the first as flow (the decoder's name) fits the 77 brushes that only have the first clearly worse than as opacity (ncc 0.759 against 0.795, ink 1.30 times Procreate's against 1.13), so the first stays opacity. The second was never read. Read as opacity it helps Streaky Marker, the fluffs and the airbrushes (paler ends) but greys Base color, Pressure Round and Coloring brush, which Procreate draws solid (Base color brush ncc 0.66 down to 0.55). Read as flow (ProCraft's and ToonCraft's reading) those stay solid and nothing gets worse; the pale ends of the soft ones come from the thin dabs of a soft tip, which the native reader has (`soft_round`) and this one does not. The keys of a route that is under 2% are ignored.
- **Jitter.** `dynamicsJitterSize` is `sizeJitter`; the other jitters are `random` routes (opacity jitter to `opacity`, or to `flow` under a gritty stand in paper). `plotJitter` is in the table above. The 0.25 is by eye: Graphite ink (0.54) is a loose cloud, Basic 01 (1.67) has a ragged edge but is one stroke. A brush that throws its dabs has its size measured off the whole reach of the cloud in the picture, less the throw.
- **A named built in paper gets one of Frameling's own when its name says what tooth it has.** `bundledGrainPath` names one of Procreate's own papers, which is not in the file. **Grit** (charcoal, coarse, chalk, sand, graphite) gets Frameling's fine paper at 0.75 of the depth, catching the way Frameling's papers do (peaks first, `grainCut`), holding the whole stroke back only a little (`hold` 0.12), with the opacity controls as flow: so the soft edge of the tip and a light touch break into specks and a firm stroke fills in nearly solid. That is Procreate's picture of the 6B Pencil, which is 97% covered in the middle with pin holes through it and ragged at the edge. **A weave** (canvas, linen, laid) gets the laid paper at 0.7 of the depth, thinning the paint (`thin`). **A soft paper** (pastel, watercolour, cotton) gets a fibrous paper drawn for the job, at full depth (see Papers below). Both follow `textureMovement` like a grain picture. A stand in tip for such a brush is a round one with a soft edge (hardness 0.65), because the edge is where a paper shows. A name that says nothing about tooth still gets no paper. Splatters counts as grit: Shenbot's Inking Pen names it and is smooth, but only because its grain is stamped (movement 0.04), so every dab finds new paper; Dry Ink 1 names the same paper, rolling, and is rough all through.
- **`shapeRandomise`** (a toggle) is a full random turn for every dab. `shapeScatter` is in the table above. `shapeCount` (0 to 1) is the file value times 16, rounded, at least 1: 1 to 16 stamps at each step, each turned its own way: Frameling lays one dab a step, so the steps come that many times closer. (It was 1 + round(15 x value), which read 0.0625 as two. That value is Procreate's own save of a count of 1: 38 brushes carry exactly one sixteenth, of every kind, from ballpoints to blenders, and the others sit at k/16 too. Beside Procreate's pictures, a count read as 1 puts 1px Spaced Scale's single stamp where it is and C01's stamps 1.9 widths apart where they sit; as 2 it doubled both.) Velvet int (count 0.72, a rake of bristles, scatter 1.1) is a dense dark leaf in Procreate's picture and was a few combed hairs without it.
- **Graphite ink's width, splatter and grey.** Beside Procreate's own picture, measured down the stroke (the ink in a column and how wide the middle 80%, 96% and 99% of it spread), the first reading was a third too wide in the body and a cloud of soft specks, and grey (the darkest ink 0.93; Procreate's is full black, 56% of its ink pixels fully dark). Three readings did that, found by drawing the brush with one thing changed at a time. **The throw**: a straight 0.25 x jitter threw its dabs 0.155 of the width, but the best fit is under 0.05; Basic 01 (jitter 1.67) fits 0.41. So the throw is 0.19 x jitter ^ 1.5 (Basic 01 0.41, Fuzzy ink 0.39, Graphite ink 0.09). **The size**: it was read from the cloud's whole reach, less 1.5 x the throw, so a throw that was too big made the dab 132 pixels; with the smaller throw it is 106, and the fit is flat between 106 and 120. A throw under 0.1 is no longer read as a cloud for the size. **The grain**: a grain picture 0.16 deep (under a quarter) is left out, with a note: at that depth Frameling's paper holds the whole stroke back to about 0.9 and greys it, where Procreate's shows nothing. Drawn without it the line reaches full black. Together the lab's score for Graphite ink (ink in a column plus the three spreads, against Procreate) went from 53 to 29, and the whole set of 16 went from 318 to 298 (Dry Ink 1 and Fuzzy ink are a little further off, 15.6 to 17.3 and 19.6 to 20.0, because their small throw is smaller). **The specks, and what the throw is not.** Looked at again beside Procreate's picture (the ink across the line, over four seeds, in windows along the stroke). Across the line the ink matches already: the middle 50%, 90% of it are 41 and 85 pixels wide in both. What differed is that Procreate's specks are crisp black dots (56% of its ink pixels fully dark) and ours were a soft grey haze (40%). Procreate paints a tip without smoothing it down, so a speck smaller than a pixel is still a whole dark pixel, where the smoothing (and the smaller copy a small dab takes) turned it into a faint grey. A dab can now say `sharp`: its tip is sampled cell by cell as saved, no blending, no smaller copy. The importer sets it only for a tip that is mostly empty (under a tenth of its cells with paint: Graphite ink 4%, Velvet int 14%, every solid or soft tip 30% and up), because a solid shape looks the same either way. Graphite ink's dark share goes from 40% to 57%, and the other fifteen brushes are pixel for pixel as they were. The throw's *distribution* was tried five ways at matching widths (the engine's even disc, even across the line only, gaussian, exponential, two sided exponential): all five fit the profile across the line to within the noise between seeds (0.035 against 0.002), so the dense middle band is not the disc. It is the tip's own big cluster of scratches near its middle, which every dab lays near the line. A throw of 12 pixels (0.11 of the width) matches the thin tail of ink beyond 48 pixels (12% of it, Procreate's 13%) a little better than the 9 pixels the formula gives (10%), but not by more than the seeds differ, so the formula was left alone. Procreate's far flung specks (up to 78 pixels from the line, 3% of the ink) are not reached by any of them without fattening the body, and are **not explained**: a dual brush on Graphite ink (see below) is the likeliest source.
Not fixed: Velvet int is still too wide (its score 55) and has no throw at all, so it is not this reading; its edge in Procreate is a soft haze that the tip's faintest greys build up, which the trimming of near empty cells takes away.
- **Grain.** A `Grain.png` keeps up to 256 pixels across as a repeating paper and **thins the paint** (`thin`: each dab is multiplied by the paper, and the paper caps the stroke), with its own greys kept as they are and `textureBrightness` and `textureContrast` baked in. Basic 01 lifts its grain by 0.75, which is why it is a dense stroke at full depth; before, every grain picture was spread evenly from black to white like Frameling's own papers, which shredded it. It always stays put (see Papers below). Its size is `textureScale` of Procreate's 1500 pixel preview canvas (see How big the paper is). Which way round light and dark catch, what `textureZoom` does when the brush is resized, and the depth when a file has no `grainDepth` (0.8) are still guesses.
- **Wet mix.** `dynamicsMix` is `wet` at the same amount (`dynamicsLoad` and `dynamicsWetAccumulation`, which are not mixing, are not read). One source (CSP2PC's author) guessed the same grouping.
- **Blend mode.** `extendedBlend2`, then `extendedBlend`, then `blendMode` (the newer keys hold the modes the old one has no room for, and the three agree wherever more than one is set). The numbers: 1 Multiply, 2 Screen, 3 Add, 4 Lighten, 5 Exclusion, 6 Difference, 7 Subtract, 9 Colour dodge, 10 Colour burn, 11 Overlay, 12 Hard light, 13 Colour, 14 Luminosity, 15 Hue, 16 Saturation, 17 Soft light, 19 and 34 Darken, 26 Divide. The procreate-brush-decoder and notes made by taking the app apart agree on this table; one converter swaps 13 and 14 and says it is unsure, and was not followed. **Not seen in a picture**: Procreate's picture of a stroke is drawn on nothing, so a blend mode cannot show in it. Frameling's brushes carry all of these (Add as Glow brighter, plain). Linear burn, Behind, Hard mix, Vivid, Linear and Pin light and Lighter and Darker colour have no brush blend, so they are dropped with their name. In the files seen: Multiply, Add, Darken, Hard mix, Pin light and Lighter colour.
- **Fixed tip angle (`shapeAngle`).** Radians, turned anticlockwise on the screen, so it comes as `-angle x 180 / pi` degrees. Radians is certain from the values: the angles people choose are quarter turns and the file holds 1.571, -1.57, -4.719, -6.286 (minus a whole turn), where a fraction of a turn would hold 0.25, -0.25 and -1. The direction is a published reading and **no picture can show it**: of the 282 Procreate-made brushes, none has a lopsided tip at a fixed angle that is not a quarter turn and that does not also follow the line, turn at random or follow the pen's direction. Eldest Born's comb, the nearest, follows the pen's direction as well. So a lopsided tip at an odd angle may lean the wrong way, and the brush's notes say so. (`shapeOrientation`, the editor's quarter turns of the picture, is still not read.)
- **A dual brush** is the second brush laid along the line as a mask (see above), with its size and its blend mode named as unchecked. The size against the first is a ratio, so the pixels per unit of `maxSize` (256 in two readings, a 128 radius in a third: the same thing) cancel out, and of the 16 duals in the Procreate-made files seen, the Meadow ones are the same size as their first brush in any reading and the rest are 7 to 158 times wider in either, where a plain dual lets everything through: no picture can tell the readings apart. The dual's blend number is named from the same table as above (Graphite ink's 10 is Colour burn). Only Graphite ink has one among the files seen, and it changes nothing there.

### What is left out, with a note

The taper's tip shape (`...TaperShape`), count jitter, flip jitters, `shapeAzimuth` and `shapeRoll`, the smoothing keys (the stabiliser is the tool's), `dynamicsGlaze` and the `rendering*` modes, bleed and blur, `metallic*`, `burntEdges*`, `wetEdges*`, secondary colour and per stroke colour jitter, the tip getting rounder with pressure or tilt (only when its minimum is under 1). These are named only when a brush really uses them (a number over a hair, a flag on). A Procreate brush is three brushes in one (paint, smudge and erase: `smudge*`, `erase*`): only the paint one comes across, and that is said in the help, not on each brush. Ours with nothing to fill it from: `aliased` and `hardness` (a Procreate tip is a picture; a built in shape that is not in the file comes as a hard round tip), `fadeLength`. Over `MAX_ROUTES` pen controls are cut with a note.

### Limits

Brush settings are capped at 2 MB unpacked, each picture at 32 MB and 24 million pixels, the property list at 50,000 objects, 32 levels, 4,096 characters a string and 200,000 steps (a file that names the same big array again and again is stopped by that last one), and a whole file's pictures at 256 million pixels (a set of full size tips stops with a note, not after a minute's work). Zip limits are the ones in the rules above.

### Free real files, and how the rest could be checked

The three files used as fixtures (`native/fixtures/brushes/procreate/`, `NOTICE.txt` names each, its source and its licence) are the only ones checked against. More:

| Pack | Licence | How to get it | What it is good for |
|---|---|---|---|
| [Versluis stitch and sequin brushes](https://www.versluis.com/2015/01/procreate-stitch-and-sequin-brushes/): 12 single `.brush` files, 2015 (used: Sequins, Plain Stitch) | CC0 (stated on the page) | Direct links on the page | The old, small key set (44 keys). Inverted tip, scatter, spacing over 1 |
| `Seed.brush` in the [CSP2PC repo](https://github.com/Leon-Schoenbrunn/CSP2PC) (used) | MIT | In the repo | The new, full key set (219), 2048 pixel tip. Mostly defaults, so it names keys more than it shows values |
| [Catherine's Basic Procreate Brushes](https://coborski.itch.io/catherines-basic-procreate-brushes), `cats-basics.brushset`, 18 MB, 2024 (**not opened**) | CC0 (stated on the page) | itch.io, by the page's download button (no direct link) | A `.brushset`, so the set layout and `brushset.plist`, and six modern brushes. **The first thing to try, to check the set reader** |

What the thumbnail cannot settle (size, pen controls, grain, dual, wet mix) needs **two exports of one brush that differ by one slider** (from someone with Procreate), which names the key and its direction in one go. Also open: whether `.brushlibrary` has the same layout (one source says unknown). Lead only: Procreate's own older official sets, said (in the PR in the evidence table) to be on `download-assets.procreate.art`; the licence on them was not looked at, and they would be for checking against, not for the repo.

## Clip Studio Paint and Affinity: what is known, and not yet checked

**Nothing in this section is built, and none of it has been checked against Frameling's engine.** It is what could be found in
public, written down so the next person starts from it and does not repeat the search. Neither maker publishes the format, so
everything below comes from other people reading files. (Procreate was in this section until it was built and checked: see [Procreate](#procreate-brush-brushset).)

How sure each line is:

- **Seen**: found by opening a real file during this research. Three Procreate files; nothing for the other two.
- **Two sources**: two readers that did not copy each other say the same.
- **One source**: said once. Treat it as a hint.
- **Guess**: inferred from a name, or from what a converter's author did. Not evidence.

No GPL or AGPL code was read, the same rule as above. (CSPBrushExtract, the best known `.sut` tool, is AGPL, so only its README
was read.) The one piece of code that was read (CSP2PC) is MIT, and topsd's notes are CC BY 4.0.

### Where the evidence comes from

| Source | What it is | Licence | How far to trust it |
|---|---|---|---|
| [topsd/procreate-format](https://github.com/topsd/procreate-format) `docs/brushes.md` | Notes on `.brush` and `.brushset`, with a label on every claim and the sample files named | CC BY 4.0 | Best of the lot: honest about what it did not decode. Its checks were on real, public files, three of which were re-opened here |
| [Leon-Schoenbrunn/CSP2PC](https://github.com/Leon-Schoenbrunn/CSP2PC) (`csp2procreate.py`, `Seed.brush`) | Turns a `.sut` into a `.brush`: the only working code found that reads one **and** writes the other | MIT | Real code against real files, but a hobby tool: it takes the first settings row only, and its own number handling is inconsistent (see below) |
| [Brushfactory](https://brushfactory.co/formats/brush), [and `/sut`](https://brushfactory.co/formats/sut) | Format pages from a brush site's own parser | n/a | One vendor, says "built against the applications' own source and real files", cannot be checked, lists no settings |
| [CSP Brush Info](https://kenevans.net/opensource/CSPBrushInfo/Help/Overview.html) | A reader of CSP's own settings files and `.sut` | not checked | Says plainly its guesses may be wrong, and that it saw CSP 1.8.8 on Windows 10 only |
| [luce-procreate](https://github.com/dymokomi/luce-procreate), [gddg](https://github.com/smallertrixie/gddg) | Procreate readers | MIT or Apache; none stated | Tested **only on files their own scripts made**, so they show the layout and prove nothing about values |
| [Pipelines-Plugin PR 23](https://github.com/groot99-droid/Pipelines-Plugin/pull/23) | A byte for byte round trip of 1,071 real `Brush.archive` files, 260 distinct keys | n/a | Real files, so the layout and the key count are solid. It says itself that nothing was opened in Procreate and "many stroke rules are inferred from key names and thumbnails" |
| Procreate's [Brush Studio handbook](https://help.procreate.com/procreate/handbook/brushes/brush-studio) | What each setting is called on screen | n/a | The names a person sees, not the file's keys |

### Clip Studio Paint (`.sut`)

| Claim | How sure | Source |
|---|---|---|
| A `.sut` holds a SQLite database | **Two sources**, and working code | CSP Brush Info; Brushfactory; CSP2PC |
| It is **not** a bare SQLite file. CSP2PC finds the database by searching the file for the text `SQLite format 3` and reading from there on, so there are bytes before it that nobody wrote down | One source (inferred from that code) | CSP2PC |
| Tables `Node` (the brush: `NodeName`, `NodeVariantId`, `NodeInitVariantId`, ...) and `Variant` (one row of settings per variant, a column per setting) | Two sources | CSP Brush Info; Brushfactory |
| The `Variant` columns **differ between Clip Studio versions**, so a reader has to ask the database which it has | Two sources | CSP Brush Info ("changes with the versions"); Brushfactory |
| Tip and texture pictures are in table `MaterialFile` (`_PW_ID`, `FileData`). `FileData` is a plain tar of PNGs; some are wrapped in Celsys's own `.c2f` container | One source for the tar and the wrapper | Brushfactory. CSP2PC finds the picture another way, by scanning the blob for a PNG, which agrees that a PNG is in there |
| A `.sut` can hold several tips (one `MaterialFile` row each) | One source | CSP2PC makes one brush per row |
| Pen controls (pressure, tilt, speed, angle) are in **binary blobs** in the `*Effector` columns, big endian, not in plain columns. Brush angle flags: `0x10` pen direction, `0x20` barrel rotation, `0x40` stroke direction | Two sources agree on blobs; the flags are one | Brushfactory; CSP Brush Info ("partially decoded", and the layout changes by version) |
| `.sutg` holds several brushes | One source | `brush_converter` notes |

**Settings.** Column names that CSP2PC reads, all `Brush...`: `BrushSize`, `BrushInterval`, `BrushFlow`, `BrushRotation`,
`BrushRotationRandomScale`, `BrushRotationInSpray`, `BrushRotationRandomInSpray`, `BrushUseSpray`, `BrushSprayBias`,
`BrushPatternOrderType`, `BrushRevision`, `BrushUseIn`/`BrushUseOut`, `BrushInLength`/`BrushOutLength`, `BrushInRatio`/`BrushOutRatio`,
`BrushUseWaterColor`, `BrushMixColor`, `BrushMixAlpha`, `BrushRotationEffector`. One source, so names only.

The **units are the open question**, and the one working reader does not know them either. It treats `BrushFlow` as 0 to 1 in one
place, 0 to 100 in another and 0 to 1000 in a third. It turns `BrushInterval` into a spacing by dividing by `BrushSize` and then
multiplying by a "fudge factor" it picked by size, which is what someone does when the numbers do not line up. Take that as
the honest state of things: a size in pixels, an interval in pixels, and the rest unknown.

Mapping, by what the Clip Studio screen calls them, so **guesses**: brush size and interval are `size` and `spacing`; rotation and
random rotation are `angle` and `angleJitter`; flow is `flow`; spray is `scatter`; the start and end fade-in and fade-out are our `fade` source
at the start, with **no end taper** on our side; the water colour and colour mixing group is `wet`. The tip picture is probably
dark-paints (CSP2PC inverts the brightness and multiplies by the see-through to get a Procreate tip), which matches how Krita and GIMP masks work and
would suit the soft tip: one source. **No equivalent**: Clip Studio's multiple-brush and pattern sequencing, vector and ruler
behaviour, correction (stabilising), the watercolour edge and the layer composite it chooses. **Ours with nothing to fill it**:
`grain` (CSP2PC found no paper in the file to read), `dual`, curves (they are in the effector blobs, which no source decodes),
`hardness`, `aliased`.

**What a real file settles.** The units of every column; what comes before the SQLite header; whether a `Variant` has more than one
row and which is current; and the effector blobs, which hold every pressure, tilt and speed curve. Without those a `.sut` would bring
in a tip, a size and a spacing and **lose every pen control**, which is most of what makes a Clip Studio brush that brush. The ask:
two or three `.sut` files from **different Clip Studio versions** (the columns move), ideally with the matching pictures of the Sub
Tool Detail window, and a pair that differ by one setting.

Real files: no CC0 pack was found. Free ones exist on the makers' own terms (check each before keeping a copy): [5x free brushes for
Clip Studio Paint](https://ed-of-all.itch.io/5x-free-brushes-for-clip-studio-paint) (itch.io, pay what you like), [a free pack on
Gumroad](https://lonelyshootingstar.gumroad.com/l/FREEBRUSHPACK), and anything from Clip Studio ASSETS (needs an account). None was
downloaded or opened. Clip Studio also reads Photoshop `.abr`, so a pack that ships both already works through the Photoshop reader.

### Affinity (`.afbrushes`)

Nothing public was found. Searches turned up the file extension sites (which only say "a brush file for Affinity Photo and Designer, raster
or vector", with a generic type and no header or magic bytes), Serif's forum (a staff reply that it is a cross app sharing format, not
something to open elsewhere), and tutorials for importing it. No reverse engineering write up, no open source reader, no format
note. Whether it is a zip, a Serif container or something else is **not known**, and no file was available to look at. The one useful
fact is on the Affinity side: Affinity imports Photoshop `.abr` for its raster brushes, so a pack that ships both formats
already comes in through the Photoshop reader. A pack that is `.afbrushes` only does not.

A real file would settle all of it, and the first question is only what the first bytes are. Ask for one free pack in
`.afbrushes`, and if the maker also ships the same brushes as `.abr`, that one too: the pair gives a free comparison of Affinity's
settings against ones we already read. Free packs found, none opened and none stated CC0: [Frontier Scum brushes](https://makedatanotlore.itch.io/frontier-scum-brushes)
(says free for personal and commercial use, no licence needed). Do not plan on this one until a file shows that it can be read.

## Adding another format

Write `read_x_file(bytes, file_name) -> ImportResult` that throws `BrushProblem` for a bad file and builds each brush with
`clean_dab` (`fl-dab/src/spec.rs`); add it to `sniff` and `read_brush_file` in `fl-import/src/brushes/mod.rs` and its ending to `IMPORT_EXTS`. Tests go in
`fl-import/tests/brushes.rs`: real files as fixtures where there are any, files built to the layout, a damaged one and a hostile one.
Krita's `.kpp` and `.bundle` are the example of a format that needs an unpacking ceiling (`inflate.rs`, `zip.rs`).

## Looks

The sheets in `brand/ab/brush-import/` were drawn with the TypeScript importer, one stroke for every real file in
`native/fixtures/brushes` beside its name and settings (no native script for the sheet yet). For one file,
`cargo run -p fl-import --example brush_json -- file.abr [index]` prints what it reads as. The help picture is made by
`native/help-media/shoot.py` (the `brush-import` entry in `entries_draw.py`).

`cargo run --release -p fl-import --example procreate_ref -- <out dir> <label> <file>...` draws the stroke Procreate drew for
each brush in a file again with the real importer and stroke engine (no screen), to lay Procreate's own picture beside the
first guess and the current mapping (the sheets from the TypeScript days are in `brand/ab/procreate-import/`). It is how the units in [Procreate](#procreate-brush-brushset) were settled.

## The native app

The dated notes below were written while the TypeScript app still ran beside the native one, so "the TypeScript", "Electron" and the names of its files are as of then (git history at `36ea6fc3`). Lab scripts named `h/...` or `procreate-lab/...` live outside the repo.

The native app (`native/`) reads the same files into the same brushes: `native/crates/fl-import/src/brushes/` is a line for line port
of the TypeScript importer, and `fl_dab::value` writes a brush out as `clean_dab` gives it. `native/goldens/brushes` holds what today's
code makes of the sample files, of a set built by the TypeScript golden writer and of the user's own Procreate brushes (results
only, never the files); `cargo test -p fl-import --test brushes` holds the port to them. Change a reader here and the goldens need
regenerating (the TypeScript golden writer (`NATIVE_GOLDENS=1`, gone with the TypeScript; the goldens are frozen now)).

Where it differs: **Add brushes from a file...** takes the formats above (not Frameling's own `.json` yet), a brush file dropped on the
window (or handed over on the command line) opens the same window, and the brushes land in the pixel brush picker under their group
after the starters, kept in `brushes.json` beside the other settings. The window and stroke were laid side by side with both apps while the TypeScript one still ran (no native script for that now).

### Where the native Procreate reader moved on from the TypeScript (Dec 2026)

The Electron app is being retired, so the native reader (`native/crates/fl-import/src/brushes/procreate.rs`) was fixed where the lab
showed it wrong, and the TypeScript was left alone. The expected results in `native/goldens/brushes` for the Procreate cases that
changed were rewritten with `UPDATE_BRUSH_GOLDENS=1 cargo test -p fl-import --test brushes`, which lists what it moved. Measured against
Procreate's own pictures of 121 strokes (profile, core and ink error of `procreate-lab/h2/score3.py`, lower is better, drawn by
`native/crates/fl-import/examples/procreate_lab.rs`): **mean 0.975 before, 0.839 after**; the 22 files with a 327 wide picture 1.613 to 0.976.

- **Sizes and lengths are in pixels of a 1060 wide picture** (`PREVIEW_WIDTH`), whatever picture the file carries. Procreate draws every
  preview on one canvas and shrinks it, so a 327 wide picture showed a brush 3.24 times smaller and the brush came 3.24 times too small
  (and its taper, in pixels of the picture, 3.24 times too long). The measured width, the picture's run of ink and the paper's scale
  (`paper_scale`) are all taken to that width first. Coloring brush 2.80 to 0.70, Lineart brush 1.41 to 0.46, Base colour brush 1.14 to 0.42,
  Detailing brush 1.59 to 0.85; the 99 files with a 1060 picture draw the same pixels.
- **A hairline can be one pixel** (`MIN_SIZE` 1, was 6). 1px 12.5 to 4.0, Line 3.2 to 1.0. Two stamps (D01 Grime Stamp 2.0 to 3.3, D02 Fiber Stamp 2.6 to 3.9, one
  tap each in Procreate) score worse only because the lab draws a stroke where Procreate tapped once, and the old floor of 6 happened to draw more of it.
- **A stroke that fills the picture gives its height as a lower bound** (it gave no size, and the brush came at the paint size slider's
  guess). Flat Paint Speckles 2.14 to 0.53 and a stroke of the built set 3.4 to 2.1, with a note saying the brush is probably bigger still. Flat Paint Hatcher
  (stripes with gaps, not a filled picture) and the stipplers C05 and C06 (the cloud measures as the blob) are not fixed.
- **Procreate's round presets have an edge to match their name** (`Brush-Preset-Soft`, `-Medium`, `-Ultra-Soft`...) when the brush has
  no paper: Airbrush 1.68 to 1.13 once the width is fixed (0.95 before everything, when a hard edge on a brush 64 across was nearer by the
  numbers than a soft one 97 across; by eye the soft edge is the right picture), Line (ultra soft) 2.2 to 1.0, Smudge brush 0.53 to 0.42. Hard
  is still 1; Soft is 0.25 and Medium-Hard 0.75, which no brush without paper tests (the ink profile sees an edge poorly).
- **A taper's fade is limited by the opacity range** (`maxOpacity` less `minOpacity`): Coloring brush keeps 79% at the least and shows no
  fade in its picture, where the inking pens (range 1) show it fully. Coloring brush 0.70 to 0.36 after the width fix (its fade had been strong, now it is a fifth of that).
- **The dual brush is read but not laid.** The second brush's `paintSize` x `maxSize` over the first's comes out 8, 17 and 158 times
  wider (Graphite ink, The Eraser, Dappled Metal), and it is where the second brush's own slider was left, like `paintSize`. Laid at 0.6
  of the first's width the three score 0.49, 0.53 and 1.71 against 0.22, 0.10 and 1.47 with none, at 0.3 they score 1.07, 1.55 and 2.55,
  and at the first's width or wider they are level with none, so none was better than leaving it out. A note says so. What would settle it is two saves of one dual brush with only the
  second brush's size moved (`procreate-dual-size`).
- **The taper unit is settled, not its per brush wishes.** 530 pixels a unit of length scaled by the picture width is the best of
  0.1 to 1.4 times (error over all 121 brushes 0.974 at 0.1, 0.915 at 0.5, 0.863 at 1, 0.883 at 1.4; the 29 tapered brushes 0.577 before and 0.408 now). No key tells apart the brushes that
  want more or less: Barely There, Basic 01 and Velvet int carry the same taper keys and want 1.4, 0.1 and 0.1 times.

### Size and spacing from the spec, tried against the preview stroke (Dec 2026)

The spec (board doc `procreate-rev-engineer-spec`) gives exact readings for size, spacing, count, angle, randomise and jitter. Each was drawn in
the lab along Procreate's own thumbnail stroke (`go-ref.sh`), Procreate beside what it was before and what the spec says, and looked at at full
size (`procreate-lab/web/sheets/procreate-size/`). Only what visibly matched Procreate better was taken. Both readers (TypeScript and
`fl-import`) do the same.

- **Taken: sizes in pixels of a 1060 wide picture, in the TypeScript too.** The native reader already did this (above); the TypeScript
  measured a 327 wide picture in its own pixels, so those brushes came 3.24 times too small. Pictures not shaped like the preview canvas (the
  2015 files' 440 by 276) are left as they were in the TypeScript.
- **Taken: the size from the file's numbers, where the picture cannot be measured.** `size_cap`, `preview_slider`,
  `tip_diameter`: a tip is `lerp(minSize, maxSize, s) x 256` pixels across (both capped by the spacing, 1 unit when close, 16 from 2%), with `s`
  the slider Procreate draws its picture at (the spec's preview rule, `previewSize` for a stamp). It is used for a file from Procreate 5 on
  (it has `plotSpacingVersion`) when the picture gave no width (a stamp, a stroke that fills it), when the stamps stand apart (spacing 0.5 and
  up), or when the measure came out under three quarters of it and the brush has no taper (a pattern with gaps in it reads as thin
  strands). **Seen:** Flowers Pattern, Scribbles, Garnet Rose and Stars are the size Procreate shows (they were half as big),
  Bullseye, Hatching, Halftone Halo, Square Target and the stipplers C01 to C06 and D01 have their real stamp size (C05 and D01 were 23 and 6),
  F02 and C06's sprays have Procreate's width, Dappled Metal is nearer. **Not taken:** a brush with a taper keeps the picture's size. Messy,
  Soft Round Blender and Flat Oil are short pictures of a stroke's start where the numbers give twice what Procreate shows, Thin Fluff,
  Smallest Fluff and Pastel Stick Big are within a third either way (the haze round a tip is left out of its visible share), so neither reading is
  clearly better and the picture stays. The measure is also all that decides a file from before Procreate 5.
- **Taken only for stamps that stand apart: steps the square root of two further.** With the tip at its real size, Bullseye, Hatching, Halftone
  Halo and the stipplers (spacing 0.5 and up, a newer file, size from the numbers) sit like Procreate's picture, where the plain number put them
  a third too close (C02 had twice Procreate's stamps). Everywhere else it is **not taken**: the Meadow 3D stitches (Satin Fill, Long and Short,
  Lattice, Running Stitch) open gaps Procreate does not have, and Square Target (0.144) came out sparser than the picture. The spec's `stepAt` (a
  half pixel and a 1.5/128 of the radius added on) opened them further still. Hatching, with the factor, runs a little short of
  Procreate's gaps (3 clusters where Procreate has 4), so the true factor is between 1 and the square root of two for it. **Settled 2 Dec 2026
  (see "Pixelated edges and Hatching" below): the factor is 1.35, together with counting the step from the average width of the two dabs.**
- **Not taken: `shapeCount` as `floor(raw x 15) + 1`.** It would double the stipplers' stamps (C02 3 to 2 a step, C03, C04), and they were
  already more crowded than Procreate's picture with `round(raw x 16)`. It stays.
- **Not taken: `plotJitter` as a throw of `(hypot(rx, ry) + 1) x plotJitter` pixels.** It makes the haze round Thin Fluff, F02 and Speckles too wide
  (Speckles fills the picture), and C06's wider cloud is the only one it helps. The throw stays at `jitter ^ 1.5 x 0.19`.
- **Not taken: `shapeRandomise` as one random turn for the whole stroke.** Every brush with it in the lab also has a scatter (Hatching, Square
  Target, Inking Pen) or a round tip (Background, Gouache Wet), so no picture can tell a turn a dab from a turn a stroke. It stays as it was.
- **Already so: `shapeAngle`** is read in radians, turning the tip anticlockwise, since the 2 Dec reading. The sign is not
  seen in any picture (the lab's brushes with an angle are round or at a quarter turn).

### The eye measure, and what the first measure missed (Dec 2026)

The first lab score (profile, core and ink error) said Flat Paint Speckles, Airbrush and Dappled Metal had improved, while by eye they were
still far from Procreate's pictures. It adds up the ink down each column, so it can't tell a hard dark bar from a soft fade of the same weight,
tiny dots from big ones, or a solid line from a speckled one. `eye.py` (in git history at `36ea6fc3`, no native equivalent yet) looked at what the eye does, and
`compare.py` scores every brush with it and lists what moved (lower is closer, 0 is the same picture):

- **mass**: where the ink sits, blurred at four scales (how big it is, how soft its edges are), as a share of Procreate's own ink.
- **grain**: how strong the detail is at five sizes of speck, in the stroke only (tiny dots against big dots, smooth against speckled).
- **edge** and **solid**: how wide the edge fades across the line, and how much of the line is as dark as ink gets (a soft airbrush never is).
- **section**: the across-the-line profile of both, lined up on their middles.
- **ssim** (structural similarity, blurred and shrunk three ways) and **ink** (the total, as a ratio).

Over the 121 brushes the mean went **0.532 to 0.496**, no brush got worse, and eleven got closer: Airbrush 0.64 to 0.20, Halftone Halo 1.38 to
0.84, Dappled Metal 1.10 to 0.72, 1px 1.44 to 0.26, Smudge brush 0.37 to 0.20, Scratched Fluff 0.77 to 0.27, Thin Fluff 0.63 to 0.21,
Smallest Fluff 0.47 to 0.11, Sketch brush 1.08 to 0.86, Thick Fluff 0.40 to 0.34, Line 0.61 to 0.60. Ranked worst first, Halftone Halo was 5th
and Dappled Metal 10th of 121 before (Airbrush 39th), which is how the user sees them; after, Halftone Halo is 19th, Dappled Metal 29th and
Airbrush 101st. Flat Paint Speckles is 38th and did not move (below). `prep.cjs` (also in git history at `36ea6fc3`, no native equivalent yet) made the lab's inputs from the files,
`procreate_lab` draws, `compare.py` scores, `sheet.py` makes the before | after | Procreate pictures.

What differed, and what was done:

- **Airbrush** was a dark bar with a hard edge where Procreate's is a soft bell that peaks near 0.85 and fades along both sides. Every dab laid
  full paint, and with 15 of them over each pixel the middle saturated into a flat top. A soft round tip with no paper (the Soft and Ultra-Soft
  presets) now lays each dab thin, `1 - 0.01^spacing` of its paint, so a run of dabs one tip wide lays 99% and the stroke builds to a bell.
  Procreate's "transfer" (`dynamicsPressureOpacityTransfer`, which was never read) sets that paint by the pen's pressure, which is why its picture is
  paler where the pen was lighter. Under 12 pixels across (Line, the hairlines) a tip is a fine line and keeps full strength.
  Smudge brush (the same cause) came closer too.
- **Halftone Halo** (the big dots; the picture you sent is this brush) was tiny dots in rings where Procreate's are big. Its tip is a halftone
  drawn about 3000 pixels across, so Procreate's picture shows only the middle of one dab, and the brush came in at the 300 pixel limit. The
  reader now finds how far apart the marks of a pattern tip sit in the picture against in the tip (`pattern_size`, an autocorrelation along the
  rows), and for a tip drawn bigger than the page brings in the middle of it at 2000 pixels (`PATTERN_MAX`). The format now holds a pixel brush up
  to 2000 pixels (`SIZE_RANGE`); Frameling's own sliders still stop at 300 (`SIZE_SLIDER_MAX`), and every other reader still clamps to 300 (`clean`;
  only Procreate's uses `clean_wide`), so no other brush file reads differently.
- **Dappled Metal** was a grey cloud where Procreate's is a speckled scatter with a black core. The speckle is its dual brush, painted with
  Procreate's built in **Gouache-Splatter** tip, which the file only names. Three changes: a stand-in splatter tip (`stand_in.rs`, a round of
  small blots, thick in the middle and thinning to the rim, matched against the dual brush's own stroke picture in the file); the dual brush is
  now laid, sized from its own picture (`Sub01/QuickLook/Thumbnail.png`, measured like the first brush's) and stamped 2.7 times bigger through the
  first (matched by eye); and it is laid **through each dab** (`LaidTip::each`, new in `fl-dab`) and not once as a mask over the whole line, since
  every dab then speckles its own way, so where dabs pile up the line fills in to black and only the fringe stays speckled, as in Procreate's
  picture. Under such a speckled second brush a faint paper ripple and the pen's opacity controls are left out (they greyed the whole line).
  The Eraser and Graphite ink (dual brushes with no stroke picture of their own for the second brush) are left as they were.
- **Hairlines** (1px, Sketch brush, Line): a line shrunk into a 327 wide picture is a faint smear a pixel or two wide, and its run overstated
  it (1px came as 6 pixels). A line four pixels across or less is now measured by its ink, as the width it would have solid.
- **Fluffs** (picture tips whose only pen control is transfer) build up the same way as the airbrush; four of them came much closer.
- **Flat Paint Speckles** did not move. Its picture is a black mass with small holes and a ragged edge; ours is a blobbier, greyer mass. Its paper
  is `Brush-Preset-Brick`, which is not in the file and was not drawn (a gritty stand-in made it fuzzier, not closer), and its pen controls
  fade the line where Procreate's stays black. Dropping the opacity controls for it alone made it closer (0.65 to 0.58), but the same change
  over all the brushes helped some and hurt others, so it stays as it was.
- **Still off, among the ten worst:** Noise Brush and Texture Brush (the stand-in paper is coarser and sparser than Procreate's noise; a
  base flow of 0.3 to 0.5 helps them, and is not a rule yet), Texture Colour and Texture B (a stamped pattern at a size that is not read),
  Hatcher (a bristle tip drawn far past the page), and C01, D01, D02 (one tap in Procreate, a stroke in the lab).

Goldens moved on purpose (`UPDATE_BRUSH_GOLDENS=1 cargo test -p fl-import --test brushes`, read the list): the seven synthetic dual brush cases
`pro-dual-*` in `cases.json.gz` (the dual brush is now read and laid, or left out with its reason in new words), and in `lab.json.gz` the
Procreate files cats-basics (a dual brush note), Burgerpantzzz Fluff (flow and transfer), Essential Illustration Pack (Airbrush and Smudge flow),
Halftone Halo (the pattern size), Lofi and Pixel Perfect (a hairline measured by its ink, 4 and 6 pixels to 2) and The Triumvirate (Dappled
Metal's dual brush). Nothing but Procreate's reader moved.

### Taper, redone at Procreate's own stroke (Dec 2026)

Drawn along Procreate's exact thumbnail stroke (the lab's `go-ref.sh`), judged by eye on the full final import against Procreate's picture.
Sheets are in the lab (`web/sheets/procreate-taper2/`), not the repo, since they carry the user's brushes.

**Kept up with native (the Electron importer had fallen behind):**

- **Smallest size 1, not 6, and a hairline measured by its ink.** 1px, Line and Sketch brush are one or two pixel lines in Procreate; they came as 6.
- **A soft round tip (Soft, Ultra-Soft presets, no paper) is soft and builds up dab by dab** (`softRound`, `SOFT_BUILD`), as native does: Airbrush was a hard dark bar, now a soft bell. Smudge brush came closer too.
- **A taper's fade is limited by the opacity range** (`maxOpacity - minOpacity`): Coloring brush keeps 79% at the least and was grey where Procreate is black.
- **Opacity controls have no room when the range is nothing.** Detailing brush has `minOpacity` = `maxOpacity` = 1 with speed on opacity at 1, and came out nearly invisible; Procreate draws it black. So when the range is under 0.05 the pen's opacity controls are left out (Flatfill Square and Round, Maru's, were greyed by the same thing and are now solid, as Procreate's). A range with some room is left as it was: scaling Background's pressure fade by its 87% range made its ends worse.

**New in the taper (TS and native, `taper` gains three optional fields; a taper without them draws as before, and Frameling's own 120 brush-hash check is unchanged):**

- **`shape`** is Procreate's tip shape: how far along the taper (0 at the tip, 1 at full) is raised to a power, `1 - 0.984375 x shape` for a sharp tip and `1 / (1 + 0.6666666 x shape)` for a blunt one. Teardrop Ink (shape 0.533, power 0.475) fills out much sooner than a straight ramp, and its start now matches Procreate's width to about 2 pixels.
- **`fade`** is the power the opacity loss climbs by (2.5), so a moderate fade stays light until near the tip. `opacity` is now the loss at the tip: `pencilTaperOpacity ^ 2.5 x opacity range` (it was `opacity x size`).
- **`pressure`** (`taperPressure`) lets the pen's pressure down along the taper as well, so the line is thinner than the taper alone makes it: width x `(1 - pressure + pressure x along)`. Only for a version 0 file, and only when the brush's width follows the pressure (a pressure on size route). Teardrop Ink and Basic 01 (0.6) then come out as thin as Procreate's pictures. Version 1 files that carry a full 1 (Smudge brush, Dry Ink 1) came out pinched at the ends with it, where Procreate's are cones, so they leave it out.

**Read and not copied:**

- **The pictures that stop early** (Teardrop Ink at 22% of the stroke, Barely There 29%, Basic 01 45%, Fuzzy ink 75%) end in a blunt round cap at full width. Cut at the same place, our start and width match (see the same-cut sheet); the rest of Procreate's stroke is simply not in the picture. The spec's formulas do not explain the cut (no end taper reaches that far, and Velvet int, with the same taper settings as Basic 01, runs the whole stroke), so it reads as how the picture was made, and a real stroke does not stop. Nothing was changed to copy it.
- **Version 0 end tapers do not show in the pictures** (the 6B Pencil, Inking Pen and Dry Ink v2 end blunt where the end taper says to a point). Dropping the end thinning for version 0 matched all three better, but the end taper is drawn after the pen lifts and the picture is the live stroke, so it is kept: a real stroke does taper.
- **The borrowed start length for version 0 stays.** Reading the start as the file says (0.016 is 8 pixels) made Basic 01 and Barely There begin closer and the 6B Pencil, Velvet int, Dry Ink v2 and the Inking Pens wider along the whole line than Procreate draws them.
- **Classic is `length x 512 px`, Pressure is `length x 0.08334 s` in the spec; kept at 530 pixels for both.** 530 was fitted to the pictures (mean error .099, against .108 at 1.2 times); 512 is 3% less, and a time window needs the stroke's timing, which the dab engine does not take. The size floor of 0.1 px is below the engine's smallest dab (0.5 px), so it is not reachable.
- **Not matched:** the soft fade-in at the start of the Inking Pen, Inking Pen 1 and Dry Ink (Procreate's first visible mark is 40 to 60 pixels in, over a long soft ramp), and Velvet int's sharp point. Under a gritty paper the fade is specks, where Procreate's is smooth.

Goldens moved on purpose (`UPDATE_BRUSH_GOLDENS=1 cargo test -p fl-import --test brushes`): `pro-thumb-taper` and `pro-taper-fade-grey` in `cases.json.gz` (the fade now `opacity ^ 2.5`, with the `fade` power), and in `lab.json.gz` the taper fields (`shape`, `fade`, `pressure`, `opacity`) and notes of the Procreate files, plus the dynamics of Detailing brush (Essential Illustration Pack) and two Maru brushes (opacity control left out, no room).

### Pixelated edges and Hatching (2 Dec 2026)

**Stair-stepped edges came from the dab engine, not the lab.** Procreate's 327 wide pictures and ours are enlarged the same way in the sheets. A hard
round tip at a spacing of 1% (every Procreate pen: Coloring, Base color, Lineart, Detailing) had no see-through pixel left on its edge: each dab's
one pixel ramp was added to the pixel again for every dab laid over it (`have + add x (1 - have)`), so the ramp piled up to all or nothing. The same tip at a
spacing of 25% was smooth, so it depended on the spacing. The stroke now keeps the widest coverage on that ramp instead of adding to it (`touch`'s `edge`,
`Sampler.hardEdge`, in `native/crates/fl-dab/`). Only a smooth round or square tip with a hard edge, no grain and no dual tip is touched; the
middle of the line still builds up with flow, a soft tip, a picture tip and a crisp (pixel art) edge are as they were. Frameling's own smooth brushes moved
(the 120 brush-hash check: 48 of 120 hashes, 37 smooth and 11 crisp). The crisp ones only moved where their width follows the pen (the new step rule puts the dabs a little differently); their pixels are still all or nothing.

**Hatching and the other wide stamps.** Measured off Procreate's pictures, Bullseye's stamps are 1.06 times the average of the two neighbouring widths apart, steady
at 1.06, 1.064, 1.056, where counting from the width of the earlier dab alone (what the engine did) gives 1.18, 1.1, 0.95. Hatching is the same (1.07, 1.07,
1.11). So the engine now puts the next dab a spacing of the average width of the two dabs away (`DabPath.walk`, worked out along the stretch so it stays
causal), and with that the factor on a newer file's wide spacing is 1.38 for both Bullseye and Hatching, a little under the square root of two. 1.35 is
taken (`WIDE_FACTOR`): Hatching's fourth cluster in Procreate's picture sits at about x 939, a few pixels past the last point of the stroke the lab draws, so
1.38 would drop it where 1.35 keeps it. Stamp positions on the 1060 wide picture (Procreate, ours): Bullseye 115, 345, 610, 855 and 119, 341, 597, 838;
Hatching 116, 380, 674, 939 and 119, 374, 664, 921. The close spacing and stitch rules are as they were.

**Not matched, and why.** Which way each Hatching cluster turns: Procreate turns every stamp at random (`shapeRandomise` on, `shapeScatter` 0.998), so the picture
holds four draws of a random number that no reading of the file reproduces. The distribution is the same (a whole turn at random); the draws differ. Halftone
Halo, C04 and the Meadow stitches are different from Procreate's pictures for other reasons (the stamp's own picture, the size, the grain) and were not touched.

Goldens moved on purpose: `native/goldens/dab/cases.json.gz` and `native/goldens/pixelrest2/*.json.gz` (the edge and the step rule), written by
the TypeScript golden writer (`NATIVE_GOLDENS=1`, gone with the TypeScript; the goldens are frozen now); native holds the new pixels.

### Grain: where the picture lies, the Height blends, flip before lift (2 Dec 2026)

Judged on the exact thumbnail stroke (`procreate-lab/web/sheets/procreate-grain/`, Procreate, before, final).

**Moving grain is laid through each dab, in Procreate's own numbers** (`Grain.place`, `placeTilePx`, `DabStroke.placeFor`; the same in `native/crates/fl-dab`).
A file's grain picture with `textureApplication` 0 is no longer a paper under the page. One repeat of the picture is `362 x textureScale` pixels across when
`textureZoom` is 1 (fixed to the page), and `2.83 x textureScale x the dab's width` when it is 0 (it grows and shrinks with the dab), mixed between as the
spec's span is. Read off Pixel Perfect's 64 pixel patterns: Texture B's X marks sit 7.0 pixels apart in a 327 wide picture, which is 362 x 0.3085 / 16, and
the formula gives 7.0. The picture rolls with the stroke by `textureMovement` (0 stamped in every dab, 1 stays put on the page), starts somewhere new each
stroke with `textureOffsetJitter`, is read with no smoothing when `textureFilter` is off and with a mip level and bilinear when it is on. `textureRotation`
turns it by `-rotation x (45 degrees + the dab's angle)` (Procreate's dab angle counts a quarter turn of its own), while the roll still moves it by the plain
distance, so a turned picture that rolls smears into slanted streaks: that is Texture Colour's hatching. Texturized grain (application 1) is as it was, a paper
under the page.
- Texture Colour: a pale grey streak before, slanted dark hatching now (leaning the same way, denser than Procreate's). Texture A: stripes, the same
  width as Procreate's. Texture B: Procreate's X marks come out, a little merged, because the phase of a 1.7 pixel pattern in a 327 wide picture cannot be
  matched (the grain's origin on Procreate's canvas is unknown). Texture Wild Colour Scatter: the right lattice and size but far too dense: Procreate's dabs
  do not pile up the way ours do at that spacing. **Still wrong.**
- The sign of the turn is from Texture Colour's streaks (the other way round leans the wrong way); the `+45 degrees` is read from the same streaks (about 22 degrees off
  upright). Other brushes with a turn have not been checked.

**The paper of a 327 wide file is on the 1060 canvas** (TypeScript only: native already did this), the way the brush size is. Lace brush's rosettes were 3.2 times
too small and now match Procreate's.

**Height blends (`grainBlendMode` 27 and 28) are `Grain.rise`** (`riseCut`): `saturate(12 x depth x paint - grey)`, and the linear one. A solid middle stays solid
and only a thin edge shows the picture. A01 Drafter was a grey wash and is now Procreate's solid black with a grainy edge; Color Spray gets its dense black core
(its edge fade is still grey where Procreate's is speckled); Mono Liner and E1 Eraser were already solid.

**Flip first, then brightness and contrast** (both importers): the flip is baked into the picture before the lift, so `Grain.invert` is no longer set by a file.

**Tried and not kept:** reading tips with no gamma (the spec says there is none): Graphite ink became a solid blob and Velvet int fatter, so the 2.2 stays. Making
the charcoal stand-in paper thin the paint like a multiply: 6B Pencil went grey and open.

**Charcoal named papers** (Charcoal-Corse and anything named `corse` or `coarse`: 6B Pencil, 6B Pencil - Sketch, Gouache - Dry Round, Pastel Stick, Texture Brush): the
stand-in takes 0.7 of the depth (was 0.9) and is drawn at 0.6 of its size. 6B Pencil's middle was 80% covered and is 99%, as Procreate's is (98%), with a grainy
edge. Pastel Stick and Texture Brush are still speckled where Procreate is soft or pale grey (Texture Brush is now darker, further from Procreate's pale grey).
6B Pencil is still too thin-tailed: Procreate starts blunt (taper, not grain).

**Not done:** Dappled Metal Brush and C05 Pattern Stippler (blend modes 8 and 7, and a speckled second brush), Barely There and Basic 01 (texturized with
contrast 1), the other blend numbers. Frameling's own grainy brushes: the 120 brush-hash check is unchanged.

Goldens moved on purpose (`UPDATE_BRUSH_GOLDENS=1 cargo test -p fl-import --test brushes`): `pro-grain-file`, `pro-grain-file-big` (place, no invert flag),
`pro-paper-0`, `pro-paper-with-dynamics`, `pro-shape-unknown` (the charcoal stand-in) in `cases.json.gz`; in `lab.json.gz` the Pixel Perfect textures,
YumyumHime and the TOMB stipplers (place, rise) and every charcoal brush.

### Wide stamps, Square Target, and what was checked and not (2 Dec 2026)

Sheets: `procreate-lab/web/sheets/procreate-stamps/` (Procreate, before, final).

- **Halftone Halo is the stamp Procreate draws 4096 pixels across** (`maxSize` 16, `previewSize` 1: `lerp(0, 16, 1) x 256`), so its picture shows only
  the middle of the dot pattern, the zoomed in dots the user saw. The TypeScript importer held every size to 300 and drew the whole tip as a
  speck of dots; native measured how far apart the dots sit (a size of about 3600) and was 14% short. Both now take the size from the file's numbers
  for a stamp (`PATTERN_MAX`, 2000 pixels, the middle 49% of the tip at the widest a brush may be), and the dots land where Procreate's do. In the TypeScript
  `clean_dab` takes a `widest` for the Procreate reader (`WIDE_SIZE_MAX`); Frameling's own sliders and the Electron app's saved brushes stay at 300, so
  there the brush is clamped when it is applied. Native holds it (`SIZE_RANGE` 2000). The cropped tip is still the 254 pixel picture a tip holds,
  so the dots' edges are softer than Procreate's.
- **Square Target: a newer file's stamps at a spacing of a tenth to half sit 1.5 times further apart** (`CLOSE_WIDE_FACTOR`), where 0.5 and up keep 1.35.
  The spec's step rule (a half pixel and a hundredth of the width on each step) is 1.49 at 0.144. It thins Procreate's frames out nearer to
  the picture, but Procreate's are still fewer and thicker. Only Square Target and the single tap stamps D01 and D02 moved in the whole lab.
- **Hatching's turn is not a sign.** Its `shapeAngle` is 0; it turns every stamp at random (`shapeScatter` 0.998, `shapeRandomise` on), from a
  table Procreate keeps, so no reading of the file puts the four clusters at the angles of Procreate's picture. Flipping the sign of the fixed angle
  changes no pixel of Hatching. **The fixed angle's sign** (the spec: positive is anticlockwise, as is read now) was drawn both ways over every brush with
  a fixed angle in the lab (21 brushes changed): none has a lopsided tip at a visible angle, so the pictures cannot tell. It stays as the spec says.
- **The dual brush's size.** The spec's rule (one size slider for both, each brush between its own `minSize` and `maxSize`, `paintSize` never read) gives
  Graphite ink 0.69, The Eraser 0.57, Dappled Metal 1.61 times the first brush, and 1.0 for the Meadow 3D stitches (whose second brush is a copy of the
  first). It agrees with native for Dappled Metal, whose second brush's own picture of a stroke gives 1.46. It does **not** hold laid as a mask on Graphite
  ink and The Eraser: Graphite ink's cloud comes out 85 pixels across at the middle where Procreate's picture is 99 (97 with no dual at all), and
  The Eraser's second tip at 0.57 would leave a stroke of 60 where Procreate's is 84. So the two keep leaving the dual brush out and nothing was changed in the
  dual reading; the way the two are combined (Colour burn for all three) is what would settle it.

### Blend modes: how a dual brush and a grain combine (3 Dec 2026)

Judged on the exact thumbnail stroke (`procreate-lab/web/sheets/procreate-blends/`: Procreate, before, final). Both importers and both engines
(`native/crates/fl-dab/src/pblend.rs`: `blend_channel`).

**Procreate's blend modes on one number.** `blend_channel(mode, base, blend)` is the usual formula for each of Procreate's numbers (1 Multiply, 2 Screen, 3 Add,
4 Lighten, 5 Exclusion, 6 Difference, 7 Subtract, 8 Linear burn, 9 Colour dodge, 10 Colour burn, 11 Overlay, 12 Hard light, 17 Soft light, 18 Behind, 19 Darken,
20 Hard mix, 21 Vivid light, 22 Linear light, 23 Pin light, 24 Lighter, 25 Darker, 26 Divide). The colour modes (13 to 16) have nothing to do on one number and act
as Normal. Heights (27, 28) are the grain's `rise`. The spec gives no formulas, only the numbers, so these are the standard ones; Colour burn is the W3C one (a base of
1 stays 1, a blend of 0 takes everything else away). Tested in `fl-dab`.

**A dual brush is blended with the first brush's paint, as Procreate does it.** `dual.laid.blend` is the file's `dualBlendMode` (2 to 26, not 3: Add loads as Normal;
left out, the default, is 1: the old cap, paint held to what the second stroke holds). Procreate works the first brush's paint out on its own and then blends the result
with the second brush's stroke. Here, for a stroke-wide second brush, each tile of the stroke carries a second half holding the paint before the blend, so the blend can
rise as the second stroke grows over a pixel the first has finished with. Colour burn leaves solid paint alone (a pixel that has built up to full stays full) and takes
faint paint away where the second stroke is thin: that is a crisp edge on The Eraser (the second brush's own edge shows through the first's soft one, as Procreate's does) and
leaves Graphite ink's body as it was. The "each dab" kind of second brush (Dappled Metal's splatter, native only) blends per dab, which gives the solid core
with a speckled fringe.

**The dual brush's size: the spec's rule does not match Procreate's pictures.** Spec section 10 (and `procreate-rev-engineer-dual-brush`): both brushes are drawn from one
slider, each between its own smallest and biggest size held to the cap its spacing gives, and the second brush's `paintSize` is not read. That part is right (the old reading
of `paintSize` was the 8x to 158x bug). But with the real blend laid, the rule gives Graphite ink's second brush 0.79 and The Eraser's 0.58 of the first's width and the strokes
come out narrower than Procreate's: the width of the middle (rows holding 96% of the ink) is 93 and 83 against Procreate's 100 and 97, and The Eraser has 49,800 of ink against
Procreate's 55,800 (sheet 6). A second tip as big as the first's (the same picture box) gives 101 and 93 wide and 27,600 and 55,800 of ink: the Eraser's ink is within 0.1% of Procreate's. So
**a second brush with no stroke picture of its own is drawn the same size as the first** (its picture box against the first's, whatever is drawn in it); a second brush with its own
picture (Dappled Metal's) is still measured off that, which was matched by eye and the spec's rule did not beat. What would settle it properly is still two saves of one dual brush
with only the second brush's size moved. Both measures are in `procreate-lab/h/width.py`.

**The Electron importer's Eraser was never 236 px thick.** The lab drew a 327 wide picture on a 327 wide canvas with sizes meant for the 1060 canvas (`DRAW1060=1` in
`h/sheet-ref.cjs` draws it right): the TypeScript Eraser is 95 wide against Procreate's 97, so there was nothing to fix. What the Eraser lacked was the crisp edge.

**A grain blend by number** (`Grain.rise` is a number, 2 to 26) mixes the dab's paint toward its blend with the picture by the depth. C05 Pattern Stippler (Subtract, 7) was a grey
mass of soft dots and now has Procreate's crisp black dots (denser than Procreate's: its size and pressure fade are not matched). The other brushes with a blend of 10, 11 or 20
(Gouache - Dry Round, Rough Liner, Gouache - Dry Brush Flat, Dry Brush - Flat Paint Round and others) use a stand-in paper because their picture is not in the file, so the number
changes nothing visible there (sheet 4); they are left as they were. Dappled Metal's grain blend (Linear burn, 8) has no picture in the file, so it is not used.

**Not done.** The brush's own `blendMode` for the whole stroke (Sketch brush's 24, Lighter colour) stays as it was: Frameling's brush blend list has no Lighter colour, Linear burn,
Hard mix, Vivid, Linear or Pin light, so those still come in as Normal with a note. Wet Edges, Burnt Edges, Bleed and the six Glaze and Blending modes (spec sections 3 and 4) are not
built: no brush in the lab shows them as the thing that is wrong. Dappled Metal's main size is too wide (it comes in at the 300 limit, and Procreate's picture is clearly narrower: the measured width includes the
second brush's band) and Graphite ink is thinner and sparser than Procreate's. The Electron engine has no "each dab" second brush, so Dappled Metal is still a grey cloud there.

Goldens moved on purpose (`UPDATE_BRUSH_GOLDENS=1 cargo test -p fl-import --test brushes`): the four synthetic `pro-dual-*` cases whose note now says how the size and blend came, in `lab.json.gz`
cats-basics (Graphite ink's dual brush is laid now), The Triumvirate (The Eraser's, and Dappled Metal's blend) and STIPPLE BEAST (C05's `rise: 7`). Frameling's own brushes: the 120 brush-hash check is unchanged.

### Taper and pressure again: no borrowed start, and a power on the pen's opacity (3 Dec 2026)

Judged on the exact thumbnail stroke (`procreate-lab/web/sheets/procreate-dynamics/`: Procreate, before, final), native first, the TypeScript importer in step.

**A classic (version 0) taper with a start of nothing has no start taper.** Frameling used to lend the end length to the start ("one length at both ends"), which gave
every such brush a long thin tail where Procreate's pictures start blunt. The 6B Pencil (start 0, end 1) is the clear case: Procreate's picture starts as a blunt
cap about a fifth as wide as the line, ours drew 500 pixels of sharpening point. The size the importer measures off the picture had been made bigger to make up for
the lent taper (6B Pencil 220, formula 158); with no borrowing it measures 139. Velvet int and Basic 01 (start 0.016) now start like Procreate's pictures too. The
spec's reading is the plain one (`taperFromStart = acc / (start x 512)`, and a start of 0 does nothing), and the lab agrees.

**A version 0 end taper is not in the picture, so it is not measured and the lab draws the pen still down.** Procreate's 6B Pencil, Inking Pen and Dry Ink v2
end blunt where their end tapers say to a point: a classic taper's end is worked out when the pen lifts, and the picture is the live stroke. The importer no longer
divides the measured width by an end taper for these files (`taperVersion` 1 files, whose end does show, still do), and the lab's draw (`h/sheet-ref.cjs`,
`procreate_lab`'s `live`) leaves the end taper off for version 0. The brush still carries its end taper, so a real stroke tapers when you lift, as in Procreate.

**`power` on a pen control (new, optional, TS and native).** A route may carry `power` (more than 1, up to 4; left out is 1). The push `1 - amount x (1 - source)` is raised to it.
Procreate raises its opacity controls (pressure, speed, tilt on opacity or flow) to 2.5 after combining them (`pow(scaled, 2.5)` in `opacityForPressure`), so a light touch is
much lighter than the straight line says. The importer sets it on those routes, at **2**, not 2.5: Procreate's glaze mode keeps the strongest dab on a pixel, where
Frameling's flow adds dabs up, so the plain power thins the 6B Pencil's whole body (sheet: 2.5 too sparse in the middle, 1.4 too dense at the ends, 2 is the best of the
three). The random opacity jitter and the "transfer" route are left alone. 6B Pencil Sketch and Background gain Procreate's faint, thin ends; 6B Pencil's ends go speckled.
The 120 brush-hash check of Frameling's own brushes is unchanged (no route of theirs has a power).

**Read and not changed (no lab brush shows them as what is wrong):**

- **Falloff, tilt and the 34 curves:** no brush in the lab has a falloff, and the lab's pen has no tilt, so there is no picture to judge them by. The curves that exist
  (Velvet int's size curve) were already read.
- **The `minOpacity` floor before the power** (`lerp(min, max, raw)`): Background (min 0.13) came out too pale at its ends with it, so it is not used.
- **Wet Mix (Dilution, Charge, Attack, Wet Pull, Smudge Pull, Grade) and Smudge:** Dry Ink v2 is the only lab brush with a Dilution (0.49) and its picture has a soft, faint
  start. Worked through, the spec's mixture (`(1 - dilution x p)^2.4 + charge`) is strongest at a light touch and weakest at a firm one, which is the opposite of that fade,
  and on a blank canvas a wet-mix dab only lays its mixture as flow, which a run of overlapping dabs saturates. So wet mix does not explain it, nothing was changed
  for it, and `dynamicsMix` still comes in as Frameling's `wet`. What would settle it: a Procreate picture of a wet-mix brush drawn over paint already on the canvas.
- **Inking Pen's soft fade-in** (about 45 pixels at each end, faint, the line as wide as in the middle): not matched. Taking the finger taper's start (0.0965, 49 pixels)
  gives a pointed tip where Procreate's is a wide soft one, and under a gritty paper any start fade is specks. Ours now starts as a blunt cap at the right width instead of
  a long point.


Goldens moved on purpose (`UPDATE_BRUSH_GOLDENS=1 cargo test -p fl-import --test brushes`, all Procreate readings): `fixtures|procreate/Seed.brush` (power on its pressure on opacity), the synthetic
`pro-pencil-taper-old`, `pro-taper-dropped-fade`, `pro-dynamics`, `pro-dynamics-many`, `pro-paper-with-dynamics`, `pro-paper-blank-dynamics`, and in `lab.json.gz` the user's Procreate files
(taper starts and sizes of 6B Pencil, Dry Ink v2, Inking Pens, Velvet int, Basic 01, Barely There; power on opacity routes). The 120 brush-hash check of Frameling's own brushes is unchanged
(`procreate-lab/h/own-check.cjs`, main against this branch: same).

### Smooth edges, finer tips, stacked tapers (3 Dec 2026)

Sheets are in the lab (`web/sheets/procreate-edges/`, Procreate | before | final). All drawn along Procreate's exact thumbnail stroke with `DRAW1060=1` (a 327 wide picture is
drawn on the 1060 wide canvas the importer's sizes are in and shrunk, as Procreate does it), no `SIZE=formula`, so the row is the importer's own size.

**The pixelated look, in three parts.**

- **A hard smooth tip now has a real anti-aliased edge** (`sampler_for` and `Tip::Hard` in `native/crates/fl-dab/src/path.rs`). The old edge was a 0.75 pixel
  smoothstep inside the outline, so the edge sat 0.4 px in and each row of an almost flat edge went from solid to nothing within two or three pixels: a stair of grey
  steps. It is now the share of the pixel the shape covers: `0.5 + (r - d) / (|gx| + |gy|)`, where `d` is the distance from the middle and `g` the direction the outline runs
  (a straight edge on the grid is a pixel wide, a diagonal one a pixel and a half, as an exact box coverage is). The outline is where half is covered, so the tip is the size it says.
  Round, square, turned and flattened tips go through it; the keep-the-widest rule for overlapping dabs (`touch`'s `edge`) is as it was. Soft tips (hardness under 1 with a wider fall),
  crisp (pixel art) edges and tips under 2 px across are untouched.
- **Frameling's own brushes.** `own-check.cjs`: 40 of the 120 hashes move, all of them smooth edges on hard tips; every crisp hash is the same as before
  (`brand/ab/procreate-edges/own-*`).
- **A picture tip keeps up to 512 pixels across, not 256** (`MAX_SOFT_STAMP`, TS and native). A 2048 pixel tip of Graphite ink drawn 600 px across was a soft smudge at 256
  and shows its scratches at 512; at the sizes the lab draws (under 160) the dab takes a halved copy of the tip anyway, so those pictures hardly move. A saved
  tip is up to 512 by 512 cells (packed, so a sparse tip is still small). An older Frameling will not read a tip over 256, which a saved brush made before
  December 2026 never has.
- **Not the cause: the lab.** A 327 wide picture drawn on a 327 canvas has a one pixel edge where Procreate's is drawn big and shrunk (a three pixel ramp), so the lab's
  `DRAW1060=1` is the fair way to look.

**The 6B Pencil and the other grain brushes are still speckled where Procreate is soft**: its paper is one of Procreate's own pictures that is not in the file, so
the stand-in is a hard pixel speckle. That needs the picture, not a reading.

**Two taper tails drawn together (`taper.stack`).** Both tapers of Base color and Coloring brush are 530 pixels (`...TaperLength` 1) on a stroke 800 long, and Procreate's picture is
57% of full width at the widest: the start ramp times the end ramp. The importer's measure already assumed that (235 for Base color, against the spec's 243), but the engine
shared a short line between its two tapers (the end taper thinned only the last `end x total / (end + start)`), so it drew 78% and every pen was a third too wide in the middle.
A taper now carries an optional `stack: true` that thins the whole of the last stretch on top of the start taper. The importer sets it for a newer (version 1) file with both
lengths; Frameling's own tapers and older files keep the sharing rule (a quick flick stays a line). `cleanTaper`/`clean_taper` and `sameTaper` carry it. Base color and Coloring brush
now sit on Procreate's outline to within a few pixels (sheet `5-pens-final.png`); Detailing and Dry Ink were already within a few.

Goldens moved on purpose: `native/goldens/dab/cases.json.gz`, `pixel/scenes.json.gz`, `pixelrest/translate.json.gz`, `pixelrest2/blur.json.gz` and `clone.json.gz` (the new edge), written by
the TypeScript golden writer (`NATIVE_GOLDENS=1`, gone with the TypeScript; the goldens are frozen now); and in `native/goldens/brushes`,
`UPDATE_BRUSH_GOLDENS=1 cargo test -p fl-import --test brushes` (the tips over 256: Plain Stitch, the cats-basics and Maru brushes, Halftone Halo and others; the `stack` flag on the taper brushes). (Since 3 Dec 2026 the
two readers agree and `goldens/brushes` can be regenerated from TypeScript again: see "The two Procreate readers level again".)

**Seen and left.** Graphite ink is still about a quarter narrower than Procreate's cloud (106 against about 135; the spec's size gives 127) and its flecks are smaller than Procreate's chunky ones; Velvet int
is a tenth too wide. Ink Bleed 1 draws round beads inside the line (its picture is a ragged bleed): not from the edge, they are there with the edge rule off. The pictures
that Procreate cuts short (Barely There, Basic 01, Teardrop Ink, Fuzzy ink) and the soft fade-in of the Inking Pens are as written above. Lineart is solid black in Procreate's picture
and fades grey at both ends here (not looked into further).


### What is still off after pass 2: leftovers (3 Dec 2026)

Judged on the exact thumbnail stroke (`procreate-lab/web/sheets/procreate-leftovers/`, sheets 1 to 7; the measured numbers and the ranked causes are in `brand/ab/procreate-leftovers/difference-analysis.md`).

**The lab drew every brush at the wrong flow and the wrong speed.** `h/sheet-ref.cjs` passed a flow of 1 to every dab, so the importer's own `flow` (the build-up that makes Airbrush a soft bell) never showed in any sheet, and it
drew the stroke at the true speed of the preview, 0.98 on the speed scale, where Procreate's preview pen runs at about 0.3 (the spec raises the preview size by 0.3 x `dynamicsSpeedSize` to make up for it). Both are fixed in the
lab. Airbrush's "hard middle" was the first; the Dry Brush family, The HB Pencil, Dappled Metal and Sketch Pencil coming out as thin or faint lines was the second. The sheets in the earlier sections above were made with the old pen.

**Lineart goes solid to its ends.** A tip stamped 8 or more times at each step (Lineart: 16) builds a light touch up to solid in a few steps, so the pressure on opacity is dropped there (`MANY_STAMPS`; Sketch brush, 5 stamps, keeps it).
**Airbrush is wider.** A soft round tip fades out, so the picture reads narrower than the tip: it takes the file's own size (127 where the picture said 97). **Velvet int** is a tenth narrower: a picture that reads at most 15% wider
than the file's numbers is taken for haze and sits on the numbers (`WIDE_READ` in `fl-import/src/brushes/procreate.rs`). **Ink Bleed 1, Ink Bleed 1 1 and Rough Sketch** draw an even line: a random strength for each dab comes as flow, so
closely spaced dabs build up evenly instead of showing as round beads. **Inking Pens** start tapered in: an older file (taper version 0) whose pen has no start taper still shows the finger's start in Procreate's picture. Procreate's start is
a soft fade rather than the point ours makes. **The charcoal paper** (6B Pencil, Texture Brush) is drawn finer (0.4, was 0.6), so the speckle is as fine as Procreate's. **Soft tips** (a tip picture from a file, and the pictures that crop a stamp drawn far
bigger than the page) are kept at up to 1024 pixels across, was 512 (`MAX_SOFT_STAMP`, both engines): Halftone Halo's edge was a blur 43% wider than Procreate's and is now level with it.

Same in both engines (`native/crates/fl-import`, `fl-dab`); `goldens/brushes` rewritten with `UPDATE_BRUSH_GOLDENS=1 cargo test -p fl-import --test brushes`. Frameling's own brushes are untouched (`h/own-check.cjs`, byte for byte).

**Tried and left.** Graphite ink (a bigger size widens the cloud but not its chunky flecks or its fatter middle: the importer keeps the picture's size, 106; Procreate's cloud reads about 135); the four pictures Procreate cuts short (Barely There, Basic 01,
Teardrop Ink, Fuzzy ink: all four have a small max size with 9 to 12 stamps a step and jitter, and stop 22 to 76% along; a stamp budget does not fit, the cut points need Procreate's own render); the Inking Pens' soft ends; Texture Brush (Procreate's light cloud needs its own
paper); the 6B Pencil's dense core (ours is solid where Procreate shows pin holes) and its shoulders (Procreate's width follows the pressure more steeply than a straight line). Hatching's last two groups differ in angle because each dab turns by a random
amount in Procreate and in ours (`shapeRandomise`, `shapeFlipXJitter` and `shapeFlipYJitter` are on): the random sequence is not reproducible.

### Ink2, a finer charcoal, whole grain pictures, and a steeper pressure curve (3 Dec 2026)

Measured with the lab's `h/lo-axes.py` over 126 brushes (ours divided by Procreate's, medians before to after): fine detail 0.71 to 0.89 (brushes within 15%: 18 to 33), width at the start 1.00 to 0.93 and at the end 1.01 to 0.95 (within 15%: 66 to 77 and 57 to 76), edge band 0.94 to 0.93 (within 15%: 33 to 40), width in the middle and darkness level.

- **Ink2** (`Brush-Preset-Ink2.jpg`: Ink Bleed 1, Ink Bleed 1 1, Rough Sketch) is drawn in `stand_in.rs` (`ink2`): a solid core with a fringe of pixel specks, black and grey, thinning to the rim. It is sampled as it is (`sharp`) so the specks stay pixels, and drawn 12% bigger than measured (`grow`) because the sparse fringe shows less than its outline. The native copy is `ink2` in `stand_in.rs`.
- **Charcoal paper** (6B Pencil, Pastel Stick, Texture Brush) is finer (scale 0.25, the finest a smooth paper goes), mostly high ground with a thin tail of pits, and takes 0.75 of its depth (1 left a fifth of the core open). The Brick tip's edge is softer (ramp 0.4, rough 1.5). The 6B Pencil's core is 95% covered with pin holes (Procreate's 97%); it still dithers black and white where Procreate's grain is smooth grey.
- **Grain pictures are kept whole.** A file's own paper picture used to be shrunk to 256 across and blown up 2 to 5 times (the Albaharu textures), which is the blur in the user's "lower resolution". It is now kept up to 1024 across (`MAX_FILE_TEXTURE_SIDE`; `TEXTURE_SIDES` gained 512 and 1024), the tile reads and scaling (`repeatInto`, `scaled`, `scaleTile`, the place stride in `stroke`) take the tile's own side, and a picture kept big but read a pixel at a time is brought back to 256. A saved brush with such a grain is up to 1 MB of picture. Its price is memory for a baked tile of about 1000 pixels a side.
- **Pressure on size** with no curve in the file now takes a power curve of 1.5 (`PRESSURE_SIZE_POWER`, `powerCurve`), as the pen's opacity controls take a power. 1.25 and 1.5 were run over the whole set; 1.5 had the most brushes within 15% at both shoulders.
- Not done: the six missing papers (Badspray, Textured Ink, Clay, Brick, Bonobo, Grunge) and the other built-in tips (Mess, Acrylic-Dab-6, Chinese-Ink and so on). The Fluffs (Badspray) are limited by their tip's resolution, not by the paper; Dirty Old Sponge and Soft Round Blender are limited by their tips and size, not by the paper.

### Paper picture size, a setting (3 Dec 2026)

How much of a file's paper picture is kept is now a setting: 512 or 1024 across, 1024 the usual (native: Preferences > Performance > Paper picture size, command `brush.grainSize`; both engines take it as `set_file_texture_side` / `setFileTextureSide`, which is 1024 until set, so every golden is as it was). It applies when brushes are brought in; a brush you already have keeps the picture it came with. 2048 is left out on purpose: a grain picture drawn at scale 8 is repeated into a tile that is 8 times its side, so 2048 would be a 16384 across tile in memory.

### The paper's start, a softer charcoal, more built in tips, and what the wet mix pictures say (3 Dec 2026)

Measured against Procreate's own picture of each stroke, drawn along the same thumbnail stroke (the lab's `h/t2-*` scripts; sheets in `web/sheets/procreate-tips2/`).

- **A brush's own paper is the right size.** See "How big the paper is": 26 brushes match at the importer's scale to within 1% in both engines, and Procreate's tile starts at the picture's bottom edge, which is why Sweater and Fancy Flower looked bigger. The lab can draw it that way (`PAPER_ORIGIN=1`). Nothing in the importer moved.
- **6B Pencil's dust is soft grey.** A `fine` paper (see Papers) reads a 2 by 2 patch per pixel. Medians over the 126 brushes: detail 0.885 and spread 0.944 are unchanged to three places; the brushes that use the charcoal paper (6B Pencil, 6B Pencil Sketch, Pastel Stick, Texture Brush) moved: 6B Pencil detail 2.14 to 1.03, spread 1.52 to 1.03, mean 0.89 to 0.99.
- **Tips drawn as recipes** (`stand_in.rs`, held to each other by drawing the lab set in both): Mess (a tuft of fine bristles), Flat Brush 2 and Flat Marker (rows of hairs, each its own strength and length, with a few bare lines), Chinese Ink (a fuzzy hairy edge), Paint Dab 2 (a torn solid), Acrylic Dab 6 (a sponge: a blot with holes) and Oval (a torn edge, only under a soft paper: the line art pens that name it stay a clean round). A bristle tip leaves the random turn off (`streaks`): Procreate's files ask for it (`shapeRandomise`) but its pictures show the streaks lying along the line, and turned at random each dab they fill in. Left alone because the pictures do not settle them: Scribble (The HB Pencil), Charcoal Macro, Distressed Stamp, Orbs and Medium. Soft Round Blender's tip is not what holds it back (its size comes out at 13 pixels off a picture of sparse specks), and the oil brushes' solid black is hidden under their paper stand-ins, which is a paper and wet mix matter.
- **Wet mix: what the references settle, and what they do not.** The Handbook and the published readers of these files agree on the keys: Dilution `dynamicsMix`, Charge `dynamicsLoad`, Attack `dynamicsPressureMix`, Pull `dynamicsWetAccumulation` (older files `dynamicsSmudgeAccumulation`), Grade `dynamicsMixSoftening`, Wetness Jitter `dynamicsWetnessJitter`; and ProCraft (an open Procreate-compatible engine) treats the wet mix as off unless Dilution is above zero. So the importer now names the other settings a brush sets, as not used, but only when it has Dilution. What no reference gives is the arithmetic, and Procreate's pictures are drawn on a blank page, so they show none of the smearing. One thing the pictures do show: Dilution is not a plain thinning of the paint. With every dab's flow multiplied by (1 - Dilution)^2.4 (Attack as the floor), the two Dilution 1 blenders vanish where Procreate shows paint, and Gouache Wet (0.8) goes see-through where Procreate's is solid (sheet 5). The board spec's formulas (Dilution power 2.4, Charge `cbrt(L/33)`, Pull power 0.125, the three step kernel) were therefore not built: they need a Procreate picture of a wet brush over existing paint, which needs the iPad. The four strokes Procreate cuts short (Barely There, Basic 01, Teardrop Ink, Fuzzy ink) have Charge 0.5 like many that are not cut, no Dilution, and the shared `shapeCount` of 0.5 to 0.7, so Charge does not explain them either.

### Opacity read straight, dry brushes solid, more papers drawn (3 Dec 2026)

Measured against Procreate's own picture of each stroke (the lab's `h/t3-*` scripts; sheets in `web/sheets/procreate-tips3/`). For every brush the lab compares, along the stroke in 14 slices, the width and the mean darkness inside the line. Over the 117 brushes that have a stroke to compare, the median darkness error went from 0.105 to 0.082 (mean 0.145 to 0.112) and the error in the four end slices from 0.172 to 0.113 (mean 0.211 to 0.165). Seven axes over all 126 (ours / Procreate, median, before then after): width at the start 0.94 to 1.00, middle 1.00 to 1.00, end 0.96 to 1.02, darkness 0.99 to 0.99, spread 0.94 to 0.93, edge 0.93 to 0.96, detail 0.89 to 0.89 (the median brush was never one of these; the median absolute log error of darkness went from 0.10 to 0.07).

- **Pressure on opacity is a straight line.** It was squared (`OPACITY_POWER` 2); 26 pens with the pressure fully on opacity (the flowers and patterns, the Paint Brush pair, Broken, Sketch brush, Background) sit at about 0.55 of their middle strength at the ends of Procreate's picture, where a square gave 0.16 (Circle Paint Brush ended pale grey, Procreate's is dark). Now `CEILING_POWER` 1. Under a gritty paper the control is still a flow and still squared (6B Pencil is as it was).
- **Speed on opacity is left out** unless a gritty paper holds it. The Dry Brush family (0.44) went grey in the middle where Procreate's pictures are solid (Flat Paint Messy, black in Procreate, was grey with a dark blob at the start).
- **A transfer control on a densely stamped tip is a ceiling.** Between 0.12% and 1% spacing the stamps pile up so far that a flow saturates; Streaky Marker, Pattern Stippler and Gouache Dry Brush Flat show the pressure as strength along the line in Procreate. Spacing 0 (none set: Base color, Pressure Round, Coloring) and sparse tips stay as flow.
- **A named paper that is drawn here follows the brush's blend with it.** Color burn (10) and Hard mix (20) are what keep Procreate's dry brushes solid between their streaks; the picture-in-file path already did this, the drawn stand-ins did not. Gouache Dry Brush Flat's mean 0.82 to 1.00, Rough Liner's edge band 10 times too wide to 0.23.
- **Two more papers.** Dry Acrylic Wash (Messy Flat Oil) holds back a quarter of the paint, so the line is black with bare streaks instead of grey mottle (mean 0.75 to 0.98); Grunge (Dry Brush Flat Paint Messy) is the charcoal recipe, so its edge is ragged all round and its middle solid.
- **Bristle tips fray more.** Mess (hair length spread 0.6 to 0.9, tip 160 long) and Flat Brush 2 (0.55 to 0.9, tip 140 long): the ends break into streaks of different lengths.

Tried and left out: letting a taper fade the opacity when its size is 0 (it drew a cone ending on Dirty Old Sponge and moved nothing else), a glaze (`dynamicsGlazedFlow`) choosing flow or ceiling (seven brushes better, two worse, no clean rule), a root curve under the opacity (0.6: worse overall).

Still off: Gouache Wet (feathered, bristly ends; Procreate's Dilution lightens its ends and it is not modelled), Circle Paint Brush and Triangle Paint Brush (ends still pale where Procreate's are dark and streaky), Dry Brush Pen (the middle is about 95% where Procreate's is 83%, and the tips are longer needles), Dirty Old Sponge (shredded streaky ends: the sponge tip is a round blob), Dry Brush Flat Paint Hatcher (Procreate's hairs are far wider), Background (its soft faded ends are now a harder end). Goldens moved: `native/goldens/brushes/cases.json.gz` (the synthetic pen-control files: no square on opacity, no speed on opacity) and `lab.json.gz` (57 of the user's lab brushes); Frameling's own brushes are unchanged (the 120 starter hashes from the lab's `h/own-check.cjs` are identical before and after).

### The two Procreate readers level again (3 Dec 2026)

The native reader had moved on from the TypeScript on some things and the TypeScript on others, so the goldens from the TypeScript (the TypeScript golden writer (`NATIVE_GOLDENS=1`, gone with the TypeScript; the goldens are frozen now)) no longer held the Rust. They now do, on all 150 sample files and the 25 of the lab: `cargo test -p fl-import --test brushes` passes against what the TypeScript writes. Each difference was judged against Procreate's own picture (sheets in the lab's `web/sheets/native-batch6/`), and the better reading went into the other reader.

- **Native had it right, so the TypeScript took it:** a stroke that fills Procreate's picture gives its height as the least the brush can be, with the note (Flat Paint Speckles, the Maru brush that filled the picture); a pattern tip drawn bigger than the page is sized by how far apart its marks sit against how far apart they sit in Procreate's picture (`patternSize`, `rowPeriod`), with its spacing counted in the part of the tip that shows (Halftone Halo's dots now sit 1.45 steps apart, nearer Procreate's); the dual brush, laid only where the second brush's own stroke goes, its width measured off the second brush's own picture of a stroke (`Sub01/QuickLook/Thumbnail.png`), a splatter tip drawn for the built in Gouache-Splatter and laid afresh through each dab (`laid.each`, in the TypeScript engine too, held now by `fl-dab/tests/each_dual.rs`), the opacity controls and a faint paper left out under a speckled second brush (Dappled Metal), and the second tip that cannot be read costing only the dual brush.
- **The TypeScript had it right, so native took it:** a 440 by 276 picture (the 2015 files: Sequins, Plain Stitch) is not counted up to 1060 wide. Counted up, Sequins came 137 pixels across and Plain Stitch 93, two and a half times Procreate's own picture of them; as they were, 57 and 39 sit on it. Only a picture shaped like the preview canvas (wider than three times its height) is scaled. A second brush that cannot be read now costs only the dual brush in native too (it ended the whole brush before).

Goldens moved: `native/goldens/brushes/cases.json.gz` only (the two 2015 sample files, and the synthetic `fills` and `tiny` pictures, which are not shaped like the preview canvas); none of the user's lab brushes changed.

### Frameling's own stamps at 128 across (3 Dec 2026)

The stamp pictures Frameling makes of its own vector stamps (Leaves, Falling leaves, Paw prints, Dashed line, a star, and any vector stamp brush turned into a pixel brush) are 128 cells across, not 32 (`STAMP_SIDE`, `stampPicture`; native `translate::STAMP_SIDE`), so they stay crisp drawn big. At the usual size the stamp looks the same; a drawing already made keeps the picture it was drawn with. Goldens moved: the pixel starters (now `native/data/starters/pixel.json`) and `native/goldens/pixelrest/translate.json.gz`. Before and after, at the own size and five times bigger: `brand/ab/native-batch6/`.

### Plain Stitch a seventh smaller (4 Dec 2026)

The user said Sequins and Plain Stitch still looked far too large in the native app after the 440 wide fix. Measured against Procreate's own picture, drawn at one pixel to one (the 2015 picture is 440 wide, and the size is the picture's own pixels: Plain Stitch's whole tip is 62.5 px in it, and the size settings in the file allow at most 126 px at 1060 wide, so a stitch counted up to 93 px could not be Procreate's), Sequins already sits on it (a sequin is 59 px across in Procreate's picture, 57 drawn) and the TypeScript and native engines draw it identically. Plain Stitch was the one that was off: the middle column of its picture read 9 px thick where the stitch is 7, because its picture is a scribble and most columns cut a stitch on a steep slant, so it came 39 across and drew stitches 36 px long against Procreate's 30 (half the strongest paint). The quarter-way column, for that 440 wide picture only (the other slanted brushes, Flat Oil and Meadow's stitches, keep the middle one: the quarter-way one moved them by up to 6 times), gives 34, which draws 31 px long against 30. The two readers take the same rule (`SCRIBBLE_RANK`).

### Ends that come apart, and paint that stays paint (4 Dec 2026)

The user's notes on the tips 3 look, checked with an overlay and difference sheet per brush (red where Procreate has more
ink, blue where ours has more; sheets in the lab's `web/sheets/procreate-tips4/`):

- **A taper that only fades now fades.** A taper of size 0 with an opacity used to be dropped ("Procreate's picture shows
  none"). The pictures of Messy Flat Oil, Flat Oil and Dirty Old Sponge say otherwise: they start late and come apart toward
  their ends without thinning. Eleven lab brushes moved closer to Procreate, none further.
- **Dry Acrylic Wash rides along with the dab.** Messy Flat Oil's stand in paper stayed put under the page, which mottled the
  middle grey ("too charcoaly, not painty"). Carried by each dab, a hundred dabs over a spot fill it in solid, as Procreate's is.
- **A grain that rides along thins the flow in a taper fade, to the fourth power** (`MOVING_FADE_POWER`). Every dab carries the
  same grain, so only far less paint per dab lets the ends break up along the bristles.
- **Opacity as flow under a plain stand in paper.** A brush that builds up dab by dab (not glazed, no modulated transfer) under a
  paper Frameling draws by name takes its pen opacity as flow, so a light touch lays less paint in each dab and the ends come
  apart along the tip's bristles. Triangle and Circle Paint Brush and Dry Brush Flat Paint Round are dark with soft streaky
  ends now, not a long grey ramp. A soft tip with no paper keeps opacity (Round Sketch Brush is grey at its ends in Procreate).

Still off: Dirty Old Sponge is a long line where Procreate's is a short smeared dab (its tip, Acrylic Dab 6, and its paper are
built in and not in the file; Charge 6% may be what ends it), Gouache Wet has no wet fringe, and Dry Brush Pen is solid where
Procreate's is a clumped grey (it is glazed, which Frameling does not model).

### Dirty Old Sponge and Messy Flat Oil, round two (4 Dec 2026)

The user, after tips 4: "Dirty old sponge is still wildly different, as is the right hand side of the messy flat oil." Both
share one taper (`pencilTaper` start 0.19, end 0.09, size 0, opacity 1, pressure 1, version 0) and a pressure on size of 9%.
Judged on overlay and difference sheets and on the ink profile along the stroke (the lab's `h/diff-sheet.py`, and the column
ink of Procreate's picture against ours). The lab draws a classic taper with its end off, since Procreate's picture of a size
tapered pen never shows it. A **fade only** taper is the exception: the pictures of these brushes dissolve at the right end
exactly as at the left, so the lab now draws the end for them (a real stroke always tapers its end when the pen lifted).

- **The taper's pressure counts only as far as the pressure moves the size.** The taper lets the pressure down along its length,
  and with a whole 1 that thinned both brushes to a wedge at the start. Their pressure moves the size by 9%, and Procreate's
  pictures keep nearly the full width to the very first ragged edge. A fade only taper (size 0) now takes `pressure x the
  route's amount`; a pen whose size follows the pressure fully (amount 1) is as it was.
- **A classic taper that only fades is read at least 220 pixels long at the start and 260 at the end.** The fade is light until
  near the tip (the 2.5 power), so the ramp in Procreate's picture is longer than 100 and 50 pixels say. Swept on the Sponge
  (start by end, pixels, profile error against Procreate's picture): 102 by 49 gave 24800, 130 by 130 18300, 200 by 250 9100,
  250 by 300 8000, 250 by 450 14800. All seven Maru oils with this taper came closer (Sponge 24800 to 14100, Messy Flat Oil 17600
  to 10500, Round Oil 6200 to 3700). It is a minimum, not a scale: Background (530) and the Lofi paint brushes (end 4 widths)
  have long tapers already, and doubling those moved them further away, so a taper that is long enough is left alone. Only
  classic (version 0) tapers: a newer one is stacked and measured as it was.
- **Artery Clay, the Sponge's paper, is drawn and laid through each dab.** The importer had no paper for it ("a clay stand in did
  not help" last time, because it was drawn as a page paper that stays put). Procreate's picture of the Sponge is black and
  empty with fine hairline streaks along the stroke at both ends, which is what a picture carried by the dab at half speed
  (`textureMovement` 0.504) leaves in the dabs' wake: the same placing as a grain picture in the file (`place`, its scale, zoom,
  movement and turn), a cutting (not thinning) paper, and the fade to the fourth power. The paper itself is the charcoal recipe
  at depth 1, since the real picture is not in the file. Scratchy Liner Pen names the same paper, stays put (movement 1) and
  changed by 0.000 in the lab.

Lab numbers (mean ink difference against Procreate's picture, before to after): Dirty Old Sponge 0.303 to 0.183, Round Oil Dry
Brush 0.212 to 0.158, Simple Oil Blender 0.386 to 0.345, Round Oil 0.183 to 0.145, Soft Round Blender 0.574 to 0.556, Messy Flat
Oil 0.172 to 0.165. Flat Oil went from 0.368 to 0.394: it is far too heavy (ink 1.5 times Procreate's) with a smooth start, and
the old wedge hid some of that; it was not flagged and is the next place to look. The other 130 lab brushes are unchanged, and
Frameling's own brushes hash the same (`h/own-check.cjs`, 120 of 120).

Tried and put back: a gritty (cutting) stand in for Dry Acrylic Wash at three sizes, a page fixed one, and the same fibre paper at
0.6 depth. Each scored worse than the fibre paper (mean ink difference 0.19 to 0.27 against 0.165): a barer middle, and
none broke the ends into blotches.

Still off: **Messy Flat Oil's ends.** Procreate's bristles end in ragged blotches, each at its own place; ours fade in smooth
grey streaks. The bristle tip (Brush Preset Flat Brush 2) is not in the file, and Frameling's flat brush has every bristle at the
same strength, so they all fade together. A tip with a strength per bristle, or a coarse grain with a hard cut at the tips only,
is what is missing. **Dirty Old Sponge** is closer in length and streak but greyer at its ends than Procreate's two-tone
dissolve, and its edge is a little too smooth. Goldens moved: `native/goldens/brushes/cases.json.gz` and `lab.json.gz`.

### Dirty Old Sponge and Messy Flat Oil, round three: organic, not smooth (4 Dec 2026)

The user, on the tips 5 look: "Still quite a difference, as theirs looks more organic and disorganised and ours looks much more
artificial and smooth/homogeneous." Shape and length were close; the texture was not. Procreate's picture of both is two-tone,
black or bare, with torn edges, bristles that stop at different places and blotches and gaps that vary along the stroke. Ours
was grey, with every bristle fading together and a fine even speckle for an edge.

The lab now draws with the native importer and engine (`cargo run --release -p fl-import --example procreate_ref`, driven by
`go-native.sh` in the lab; it matches the last TypeScript render pixel for pixel on 115 of 137 lab brushes and within 0.003 on
135; the two that differ, YumyumHime and Dappled Metal Brush, differ in the native engine's grain placement, not in anything
here). Frameling's own brushes: `cargo run --release -p fl-dab --example starters_hash -- native/data/starters/pixel.json`
hashes the same before and after (120 of 120), and `fl-dab` is untouched.

- **Dry Acrylic Wash and Artery Clay are now a level the paint has to rise above** (Procreate's Height blend, `rise: "height"`),
  not a thinning. Where the paint is faint (the ends of a stroke, the soft rim of a tip) the paper cuts it hard, so the result is
  black or bare, never a grey ramp; where it is full the stroke stays solid. This is what turned both pictures two-tone.
- **Their papers are drawn to tear, not speckle.** Dry Acrylic Wash is dashes and hairlines lying along the stroke with blotches
  over them, spread so a good part of the sheet lets paint through. Artery Clay is lumps drawn out along the stroke with almost no
  fine tooth (the charcoal stand in it had was what speckled the edge evenly), at a twelfth of the depth the file asks for,
  because the Height blend multiplies the depth by twelve. The papers are fixed under the page for Dry Acrylic Wash (a paper
  that rides along with each dab made every dab cut the same way and left clean tapers).
- **The flat brush stand in has weak bristles.** A few rows (5 in 100) are kept at half strength so the paper cuts them into the
  dotted lines Procreate's picture has, and the share of bare rows went from 7 to 3 in 100 (Procreate has two thin dotted lines,
  not three or four white ones).

Lab numbers (mean ink difference against Procreate's picture, before to after): Messy Flat Oil 0.165 to 0.162, Dirty Old Sponge
0.203 to 0.222 (a two-tone picture misses by more when an edge lands a pixel off, so the score is worse where the look is
better: judged on the sheets in `brand/ab/procreate-tips6/`). Moved by more than 0.01 elsewhere: Gouache Dry Brush Flat 0.235 to
0.228 (it names the same Dry Acrylic Wash paper and came out darker and closer), Scratchy Liner Pen 0.128 to 0.140 (the Clay
paper again; the edge is a different tear, the stroke the same). The other 133 lab brushes are unchanged.

Still off: the Sponge's solid part is a long even band where Procreate's is a blob, widest in the middle and narrower at the
ends, and its right end comes to points where Procreate's is a few thin streaks. Messy Flat Oil is a few pixels narrower than
Procreate's and runs a little long at the left end. The papers are still made up, since the real pictures are not in the file.
