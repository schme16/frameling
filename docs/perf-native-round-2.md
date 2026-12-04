# Performance review, native round two

4 Dec 2026. Board task `perf-extreme-review`. Round two builds three of round one's proposals (section 5 of
`perf-native-round-1.md`): P1, P2 and P9. Same machine and same rules as round one: a busy 12-core Ryzen (load average 2.5 to 9
while measuring), release build, the card through Vulkan, a hidden Xvfb display and a throwaway settings folder. Every claim is
an interleaved before and after (before, after, before, after...), 3 to 4 pairs, the same minute. "Before" is the binary built from
the tree before any change, kept as a copy; "after" is the tree with all three changes.

## P1. The timeline rows no longer open every drawing

On opening `vec-stress` (40 layers x 240 keys, 9,600 drawings) three row builders in `timeline/tracks.rs` (`instance_lists`,
`trim_lists`, `pose_holders`) opened every packed drawing to see whether it held a symbol copy, a trim or a pose. Nearly none do.

What changed:

- A packed drawing's stub now carries one more optional field, `$f`: three bits (may hold symbol copies, may hold trims, may hold a
  pose), written when the drawing is packed (`fl-format/src/packed.rs`, `Facts`). A bit is set when the drawing might have the
  thing and clear only when it surely has not, so a reader that sees a clear bit skips the drawing and one that sees a set bit opens
  it exactly as before.
- A stub without `$f` (made by an older build, or by a test) is still a stub: `is_stub` accepts three or four fields, and a reader
  that finds no facts opens the drawing as it always did. Stubs live in memory only and never reach a file, so no file format
  changes; the document on disk is the same bytes as before.
- The three builders read the facts first. `trim_lists` still opens every drawing of a layer that has a trim somewhere (a plain
  line on one key shows its row there too), but a layer with no trim opens none. `pose_holders` gives the same `{"pose": null}`
  holder an opened drawing without a pose would give.

| | before | after |
|---|---|---|
| `vec-stress` timeline rows for all 40 layers, one after another (4 pairs) | 268.3 / 269.3 / 270.9 / 273.9 ms (median 270.1) | 8.6 / 8.7 / 8.7 / 8.9 ms (median 8.7) |
| the panel's whole refresh, as the app runs it (with P2's side by side layers) (4 pairs) | 283.3 / 282.0 / 282.2 / 284.1 ms (median 282.7) | 3.2 / 3.2 / 3.3 / 3.5 ms (median 3.25) |
| in the app, the worst `dock.show` frame on opening (3 pairs) | 302.8 / 304.4 / 304.5 ms | 18.5 / 18.2 / 18.4 ms |
| in the app, the document's first picture after the window is up (3 pairs) | 305 / 306 / 306 ms | 16 / 16 / 16 ms |
| in the app, `--perf` "working out the whole drawing once" (3 pairs) | 289.6 / 294.7 / 293.1 ms | 6.4 / 4.2 / 3.6 ms |

The target was about 5 ms. The rows alone, one layer after another, take 8.7 ms; with the layers worked out side by side (P2) the
refresh is 3.3 ms. The 18 ms that is left in the first frame is not the timeline's rows; I did not look further into it.

Tests:

- `fl-format` `a_stub_carries_what_its_drawing_may_hold`: the bits agree with the drawing for plain lines, trimmed lines, trimmed
  path outlines, symbol copies and poses, and with the drawing the stub opens to.
- `fl-format` `a_stub_without_facts_is_still_a_stub`: an old stub reads, opens and counts as before; a stub with some other fourth
  field is not a stub.
- `fl-app` `packed_drawings_give_the_same_tracks_with_or_without_facts`: every document of the timeline goldens is packed whole,
  with and without facts, and every layer's rows come out identical to the open document's. I checked it bites: switching off
  any one of the three bits makes it fail.
- `fl-app` `rows_do_not_open_drawings_that_hold_nothing_for_them`: a layer with no symbol copy, trim or pose opens none of its
  drawings; one drawing with a pose opens just that one.

## P2. Open a frame's drawings across cores

**Outcome (coordinator, 4 Dec 2026): part 1 is dropped, part 2 kept.** The frame warm-up gained about 0.6 ms a frame in the app but made the engine's slowest frames about 1 ms slower, and a steady scrub matters more than its mean. `warm_drawings` and `packed::warm` are removed; the timeline's side by side layers stay.

Two parts.

1. `fl-render/src/build.rs` `warm_drawings`, called at the start of `build_scene_leaving` (so every scene build): the packed
   drawings that the visible layers show at the frame are opened side by side with rayon (`packed::warm`) before the scene is
   built. It only fills the packed cache with what the build would have put there. It does nothing for fewer than 3 misses, skips
   hidden and camera layers, and skips the lot when the drawings together would be more than half the cache (they would push each
   other out before they were read).
2. The timeline's per-layer `layer_tracks` run on all the cores when there are 4 or more layers to work out
   (`tracks::tracks_of_layers`; `fl-app` now depends on `rayon`, already in the build). The cached, one-change-at-a-time path
   uses the same function, so a change to one layer still works out one layer.

| | before | after |
|---|---|---|
| `vec-stress` scrub in the engine, mean ms a frame, passes 1 / 2 / 3 (3 pairs, median of each) | 6.96 / 7.25 / 7.20 | 6.90 / 7.04 / 7.13 |
| the same, 95th percentile | 8.5 / 9.2 / 9.1 | 9.7 / 10.8 / 11.2 |
| `vec-stress` scrub in the app (`--perf`), whole-frame mean (3 pairs) | 10.15 / 10.25 / 10.19 ms | 9.56 / 9.54 / 9.45 ms |
| same, worst frame | 17.1 / 16.6 / 18.1 ms | 18.8 / 17.9 / 18.2 ms |

**This did not reach its target.** The proposal said scrubbing would drop from 7 to about 1.5 ms a frame in the engine. It does
not: opening the 40 drawings of a frame is about 0.8 ms of the 7 ms (round one's 11% share of the main thread), not the whole of
it, so opening them side by side can win 0.8 ms at the very most. Measured, the 40 small opens (about 20 microseconds each) spread
over the cores cost 0.53 ms a frame, which is a gain of 0.1 to 0.2 ms in the engine and 0.6 ms (6%) in the app. The other 6 ms of
each frame is the scene builder's own work (brush outlines, pose maths) and was not touched. The tails got a little worse in the
engine (95th percentile up by about 1 ms, probably the threads waking); in the app the worst frame is the same within noise. It
is a small, safe win and I left it in, but it is the user's call whether 0.6 ms in the app is worth the extra thread hand-off.
Bigger gains for scrubbing need the outline work in parallel or a cache that survives a pass along the clip (round one's P3).

Tests:

- `fl-format` `warming_opens_what_a_reader_would_and_nothing_else`: fewer than 3 misses open nothing; 8 stubs (one named twice)
  open once each and then read identically; open and plain values are left alone.
- `fl-render` `tests/warm_frames.rs`: the ops of a scene built from a packed document equal those from the open document at four
  frames, and after a build only the drawings the visible layers show at that frame are open (not a hidden layer's, not other
  frames').
- `fl-app` `layers_worked_out_side_by_side_match_one_after_another`: all of the goldens' layers (six times over, so they go to the
  threads), and a subset, come out identical and in order.

## P9. No redraw every frame while a question waits

The file side asked for a redraw on every frame whenever a save, copy or search was under way, including while only the "keep the
undo steps in the file?" question sat there waiting for a person: 40 redraws a second.

`fl-app/src/app/files/ctl.rs`: while a question is up and unanswered the file side asks to look again after 100 ms (`wake_for`),
and still every frame while anything is actually being made. The answers wake the window themselves: both questions' reply
closures now call `request_repaint()` once they have stored the answer, so a click is picked up on the next frame and a remembered
answer (which arrives at once) is not delayed.

| | before | after |
|---|---|---|
| redraws a second with the save question up on `small-hist`, 5 s, hidden display (3 pairs) | 202 / 202 / 202 in 5.0 s (40 a second) | 50 / 50 / 50 in 5.0 s (10 a second) |

Tests: `wake_for` for every combination (`the_window_looks_again_at_once_while_working_and_slowly_while_a_question_waits`), and
`a_waiting_question_does_not_keep_the_window_redrawing_and_its_answer_wakes_it`, which watches egui's repaint requests: at most
one immediate request in eight frames while the question waits, none for the question itself; the answer asks for a frame at once;
and the file is then written with its steps.

## Tests and goldens

`cargo test --workspace`: exit 0, 2,432 passed, 0 failed, 19 ignored (the ignored ones were ignored before). The help audit and
shortcut-clash check are in it. No golden moved.

## Repeat it

```bash
native/scripts/perf-corners.sh native/target/perf-r2/docs           # needs the engine example built first
cd native && cargo test -p fl-app --release --bin frameling where_the_time_goes_in_a_file -- --ignored --nocapture   # with FRAMELING_PERF_DOC=...vec-stress.frameling
native/target/release/examples/engine-perf scrub native/target/perf-r2/docs/vec-stress.frameling 3
# the app: --stats opens (dock.show and the document's first picture), --perf scrubs, and --stats --save-test OUT small-hist.frameling
# with no answer to save.history in choices.json leaves the question up, for the redraw count.
```
