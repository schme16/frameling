# Moving 280 picked strokes on a 4,000-stroke page: native against today's app

A is today's Electron app (left in the clips), B is the native app (right). Same page (`native/scripts/move_perf.py` makes it: 280
strokes in a cluster, 3,720 more away from it, one thick stroke to take hold of), same pointer from xdotool (a box round the 280, then
a drag out and a drag back, 80 steps of about 17 ms each), each app alone on its own hidden 1400x900 display, one after the other. The
display is watched from outside at 60 frames a second (a picture counts when the page's pixels changed), and each app also reports
from inside. Clips are H.264, 60 frames a second steady, 2800x900: `move-<gpu>-<theme>-side-by-side.mp4`, with the last frame of each app
as a PNG.

"real" is the RTX 4080 SUPER (Electron with the card's switches, native on Vulkan's NVIDIA driver). "soft" is no card: Electron drawing on
the processor (no GPU process, what the screenshot harness does) and native on Mesa's llvmpipe. Both go through a virtual screen, whose
own way of showing a window is in every "pictures a second" number (see the last section).

## The answer

Was native slower? In the clip you watched, it had hitches today's app doesn't: the press took 39 ms, the first moved frame 16 to 40 ms
and the release was one 23 to 45 ms frame, so the drag froze for a moment at its start and its end. Its steady frames were not slower:
about 1 ms of work each, where today's app is held up by its own main thread (animation frames over 20 ms on about half of them) and puts
fewer pictures on the card-backed virtual screen (19 a second against native's 28). On the processor alone the two are level on cadence
(about 40 a second each). I can't say from the numbers why that earlier clip looked worse overall: it was recorded with both apps running
at once on a busy machine, which these runs avoid by recording one after the other.

Now: no frame of the move is over 14 ms on the card (was 39 ms, and 113 ms at worst), the press is 4 ms (was 39), the first moved
frame 7 (was 17), and the release is two frames of 12 and 14 where it was one of 23. On llvmpipe the worst frame is the page redrawn
after the move lands, 37 ms (the release frame was 45 ms with it inside), which is the processor doing Vello's work.

## What the native app's frames cost, by phase (its own `--stats`, ms, median over runs, best run in brackets)

| phase | before, card | after, card | before, llvmpipe | after, llvmpipe |
|---|---|---|---|---|
| drags measured | 6 | 6 | 10 | 10 |
| the press | 39.5 (34.0) | 4.3 (3.1) | 39.2 (34.1) | 5.0 (3.1) |
| the first moved frame (worst of four) | 16.6 (12.5) | 6.8 (4.0) | 40.7 (39.0) | 9.6 (7.2) |
| a steady frame (median) | 1.0 | 0.9 | 0.8 | 0.8 |
| the release frame | 22.9 (18.7) | 12.0 (10.1) | 44.6 (43.2) | 13.3 (10.8) |
| the frame after (the page drawn again) | 0.9 | 13.9 (11.2) | 0.9 | 37.4 (32.7) |
| the second frame after | 1.0 | 7.7 (6.6) | 0.8 | 8.7 (7.4) |
| the longest frame of all | 39.5 (34.0) | 13.9 (11.2) | 44.6 (43.2) | 37.4 (32.7) |

(Before, the page was drawn again inside the release frame; now it is the next frame, and the work ahead of the next press is spread
over the two after it. The frames count from the press to three frames after the release, in both columns.)

## What a person sees on the virtual screen (the display watched at 60 a second)

| app | gpu | runs | pictures a second | median gap ms | 95th percentile gap ms | longest gap ms | gaps over 20 ms | gaps over 50 ms |
|---|---|---|---|---|---|---|---|---|
| today (Electron) | card | 3 | 18.9 | 50.0 | 66.7 | 66.7 | 147 of 149 | 25 |
| native before | card | 3 | 28.5 | 33.3 | 33.4 | 33.4 | 168 of 243 | 8 |
| native after | card | 3 | 27.8 | 33.3 | 33.3 | 50.0 | 179 of 259 | 6 |
| today (Electron) | processor | 3 | 37.3 | 16.7 | 33.3 | 33.4 | 88 of 371 | 0 |
| native before | processor | 5 | 41.7 | 16.7 | 33.3 | 33.9 | 87 of 664 | 0 |
| native after | processor | 5 | 40.6 | 16.7 | 33.3 | 35.3 | 133 of 505 | 30 |

(Gaps are the times between one new picture and the next while the pointer moves; the script's own pause before it lets go is left
out. On the card, a "gap" over 20 ms is any picture that came a frame late on a 60 a second screen: the virtual screen's present holds
both apps to about 30 a second, so this table shows who keeps up with that, not the move's own cost; the gaps over 50 ms are the hitches.
The "native after, processor" 30 comes from runs where other agents' builds took the machine during the run, see below.)

The first moved picture appears about 350 ms after the pointer script starts in both apps (the script's own pauses are about 300 of that);
native before took 376 to 513 ms on the card, 359 on llvmpipe; after, 351 and 328.

## What today's app says from inside (animation-frame gaps in the page, during the drags)

| gpu | runs | median ms | 95th percentile ms | longest ms | over 20 ms |
|---|---|---|---|---|---|
| card | 3 | 33.3 (out), 16.7 (back) | 50.1 | 83.4 | 70 of 142 |
| processor | 3 | 16.7 | 33.4 | 50.0 | 52 of 196 |

(These two rows are the first run of each; the others are alike.)

On the card, the time from a pointer move to the next animation frame is 50 ms in the median and 70 at the 95th percentile.

## The card with no window (`native/crates/fl-render/examples/move-frames.rs`, RTX 4080 SUPER, ms)

| frame | ops | scene | draw and read back | together |
|---|---|---|---|---|
| the whole page | 4,001 | 1.61 | 4.75 | 6.36 |
| the page without the 280 (the first frame, now drawn ahead) | 3,721 | 1.56 | 4.28 | 5.84 |
| the 280 on a picture of their own (once, then slid) | 280 | 0.18 | 1.04 | 1.22 |
| the whole page again (after the move lands) | 4,001 | 1.45 | 4.42 | 5.87 |

With no screen in the way the card does a whole page in about 6 ms, so on a real desktop the move's frames are the 1 ms of work, plus
the 6 ms of the first and last frames, which are now in frames of their own.

## Conditions, and how far to trust them

- Machine: 24 processors shared with other agents' builds and tests. The one-minute load average before each run was 4 to 73
  (most under 30); each run waited for the processors to be under 35 percent busy for three checks running, and runs where the machine
  filled up during the run went again (up to six times) in the last batch. The raw runs, each with its load and busy figures, are in
  `data/`. Some runs still caught a busy spell: the table's "native after, processor" is the worst hit (its press, first-frame and
  release figures are the medians of ten drags; the best-of figures are the ones to read for a quiet machine).
- The native app at the card and at the processor ran on `NVIDIA GeForce RTX 4080 SUPER` and `llvmpipe (LLVM 20.1.2, 256 bits)`
  (printed with `--stats`). Without `VK_ICD_FILENAMES` wgpu finds the card by itself, so "soft" has to be asked for.
- The virtual screen is the limit on the "pictures a second" figures, not the apps' own work: native's steady frame is 1 ms and its
  cadence on the card is the same with vsync off (`FRAMELING_NO_VSYNC=1`). A real screen is not measured here: nothing on this machine
  can show the card's own output without the desktop.
- Electron in the page: events come in through the X test extension like a real pointer, but its animation frames are the browser's
  own, so they are a different thing from native's frame work; the picture gaps above are the like-for-like figure.
