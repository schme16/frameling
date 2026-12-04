# Drawing engine bake-off

_Written while the Electron app was current. The names of its files, scripts and commands below are as of then (git history at `36ea6fc3`)._

Which engine should draw Frameling's native canvas? The user's brief: the best one, not the one closest to today's
Chromium Canvas2D; the picture may change where it improves. Every engine drew the same scenes, built from one scene
description (`common/`), on this machine's RTX 4080 SUPER (Vulkan) and its CPU, release builds. Raw numbers are in
`results/`, comparison sheets in `brand/ab/engine-bakeoff/`.

## The two real contenders

**Vello on screen, vello_cpu for exports, tests and headless.** Pure Rust, the same wgpu (30) as eframe 0.37, so it
draws straight into a texture egui shows. vello_cpu shares its scene types and matches it within 0.1 to 0.5 of 255.
Fastest by a distance: 27 ms for 5,000 strokes at 4K from scratch, 5.4 ms with the scene kept and only the view moved.
Best hairlines against an 8x supersampled truth.

**Skia on Graphite.** Chromium's own engine, so the closest to today's look. The only engine with no seams between
shapes that share an edge (Graphite and Ganesh with 4x MSAA), proper gradient dithering, half-float linear-light colour,
and blur built in. 38 ms from scratch, 18 ms with the scene kept. Costs: its own Vulkan device beside egui's wgpu
(the wgpu backend is a private experimental feature), a C++ source build (the prebuilt binary for this feature set was
missing) with a 2 GB build folder, untried on Windows and macOS.

The rest: vello_hybrid is on wgpu 29 (clashes with eframe) and slower; femtovg draws mesh warps wrongly and is about 4x
slower than Vello; tiny-skia and cairo are single-threaded CPU engines at about 700 ms a frame; Skia Ganesh without MSAA
is slow. Dropped early: raqote, vger, blend2d bindings, lyon (a tessellator), skia-wgpu (the one to watch), forma,
Pathfinder.

## Timings: 5,000 strokes at 4K, median / p95 ms

GPU engines time encode, submit and a full queue wait. 40 runs.

| Engine | Full frame | Pan | Pan, scene kept | One stroke added |
|---|---|---|---|---|
| vello (GPU) | 26.9 / 27.5 | 26.6 / 27.5 | 5.4 / 5.6 | 0.5 / 0.6 |
| vello MSAA16 | 24.9 / 25.4 | 24.8 / 26.2 | 5.7 / 6.1 | 0.5 / 0.5 |
| skia Graphite | 37.7 / 38.5 | 35.5 / 37.7 | 18.4 / 20.7 | 0.1 / 0.1 |
| vello_cpu, 8 threads | 43.2 / 46.9 | 42.7 / 44.5 | n/a | 0.4 / 0.4 |
| vello_cpu f32 | 45.5 / 47.7 | 42.7 / 45.8 | n/a | 3.3 / 4.3 |
| vello_cpu, 1 thread | 124.7 / 126.9 | 114.9 / 125.0 | n/a | 1.5 / 1.7 |
| femtovg | 108.4 / 131.3 | 122.7 / 135.9 | n/a | not built |
| vello_hybrid | 115.8 / 118.2 | 110.7 / 119.3 | n/a | not built |
| Chromium Canvas2D (today, on the card) | 129.2 / 142.7 | 113.0 / 130.6 | n/a | not measurable |
| skia Ganesh | 296.7 / 304.7 | 274.6 / 316.2 | 255.8 / 290.7 | 0.2 / 0.2 |
| skia Ganesh 4x MSAA | 190.2 / 231.3 | 206.2 / 231.5 | 10.9 / 16.2 | 0.1 / 0.1 |
| skia CPU 8-bit | 540.3 / 579.0 | 477.0 / 535.0 | 467.3 / 548.2 | 0.1 / 0.1 |
| skia CPU half-float linear | 629.4 / 638.5 | 573.6 / 645.7 | 568.2 / 624.7 | 0.1 / 0.1 |
| tiny-skia | 684.7 / 711.3 | 898.2 / 1083.9 | n/a | 0.3 / 0.3 |
| cairo | 714.3 / 722.0 | 660.8 / 729.8 | n/a | 0.1 / 0.2 |

About 20 ms of Vello's 27 is encoding 1.5 million segments on the CPU; the card takes 4 to 7 ms. A per-frame 1 px
`getImageData` silently drops Chromium's canvas to software (358 ms), so the Canvas2D row is frame to frame with no
readback.

## Picture, mean difference from Canvas2D (0 to 255; under about 1.5 reads as the same picture)

| Engine | Seams | Freehand | Hairlines | Precision | Gradients | Blends | Layers | Clipping | Images | Mesh |
|---|---|---|---|---|---|---|---|---|---|---|
| tiny-skia | 0.27 | 1.12 | 0.99 | 0.43 | 0.31 | 0.45 | 0.42 | 2.13 | 0.07 | 0.12 |
| vello_cpu | 0.16 | 0.99 | 0.68 | 0.54 | 0.39 | 0.47 | 0.53 | 0.25 | 0.10 | 0.11 |
| vello GPU | 0.17 | 0.92 | 0.68 | **2.76** | 0.56 | 1.62 | 0.44 | 2.06 | 0.02 | 0.09 |
| skia Graphite | 0.32 | 1.47 | 1.06 | 0.41 | 0.21 | 0.29 | 0.41 | 2.01 | 0.20 | 0.21 |
| femtovg | 0.61 | 1.00 | 0.80 | 0.58 | 0.27 | 0.39 | 0.50 | 0.16 | 3.08 | **70** |
| cairo | 0.18 | 1.09 | 0.77 | 0.57 | 0.21 | 0.33 | 0.42 | 0.15 | 2.96 | 0.26 |

What the sheets show by eye:

- **Seams** (`seams-*.png`): pale lines where two shapes share an edge, in today's Canvas2D and in every engine except
  Skia Graphite and Skia Ganesh with 4x MSAA, which are clean. Vello's own MSAA16 does not remove them.
- **Far from the origin** (`precision-far.png`): Vello on the card draws nothing at 1e5, 1e6 and 1e7 from the origin
  (single-precision transforms on the GPU). Every CPU engine and Graphite draw them. Fix on Vello: apply the camera in
  double precision on the CPU so the card only sees view-sized numbers.
- **Gradient banding** (`gradients-banding.png`, contrast stretched 8x): Canvas2D and femtovg dither; Skia does with
  `set_dither(true)`; Vello and vello_cpu show steps.
- **Hairlines**: closest to the supersampled truth are vello (0.06), vello_cpu (0.08), hybrid (0.07), then cairo 0.29,
  femtovg 0.62, tiny-skia 0.94, Skia about 1.0.
- **Blend modes**: all 16 work in Vello, vello_cpu, Skia and femtovg.
- **`destination-in`**: Canvas2D clears the whole layer outside the shape; most engines only touch covered pixels. An
  adapter detail (a full-canvas layer).
- **Linear-light colour** (`colour-linear-light-*.png`): Skia's half-float linear surface is lighter and softer where
  strokes overlap, a different look rather than a fix. tiny-skia's option looks broken. Vello on the card is 8-bit only.

## What we'd build ourselves on Vello

A camera applied in double precision on the CPU; a dither pass; blended shapes as one-shape layers; Canvas2D's
full-canvas `destination-in`; dashes and caps from fl-geom (we have them); a seam fix where shapes share edges
(merging shared edges in fl-geom, or a coverage trick for fill regions); a GPU blur pass for effects; a kept scene for
pan and zoom; the cached texture plus the new stroke for drawing.

On Skia Graphite instead: a bridge between its Vulkan device and egui's wgpu (or Skia drawing the whole window), and a
C++ build on three platforms.

## Not measured

Windows and macOS; GPU timestamps; Vello inside a real eframe frame; the AMD iGPU and software adapters; skia-wgpu;
the double-precision camera on Vello as a pixel-exact fix; femtovg's mesh fault.

`stress-pan-pacing.mp4` shows the 5,000-stroke pan at each engine's measured pace (the frames all come from one engine;
only the pace differs).
