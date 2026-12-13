# stamp-tip state (board task 27, branch wip/stamp-tip)

Worktree /mnt/109313D2109313D2/projects/frameling-wt/stamp-tip. Builds, tests and timing only on the media server
(wt-stamp-tip = baseline source, wt-stamp-tip-new = the change, target-stamp-tip (release), target-stamp-tip-test (tests),
scripts and binaries in ~/frameling-build/st-scripts, runs in ~/frameling-build/st-out). Nothing committed (the gh hook blocks agents).

Done:
1. fl-geom `stamp_live.rs` `LiveStamps`: a stamp line grown a point at a time. Settled stamps are kept, only the few at the end are
   worked out again. Equal to `tip_shapes::stamp_list` bit for bit (tests/stamp_live.rs). Lines past the 3,000 stamp cap (stamps spread
   over the whole line, so every one moves as it grows) keep their look: all stamps are made again each frame, but from the kept smoothed
   line and without the document/JSON round trip.
2. fl-geom `tip_shapes.rs`: per-stamp body is `StampSpec::stamp`; `at()` is a binary search (it was a linear scan per stamp); `capped_sites`
   (nib, along, edged, bristle spine) no longer cuts the whole line at the small step first; `tip_ribbon.rs` works the "flat pressure"
   check once per line, not once per site (it cloned every point per site).
3. fl-render `build.rs` `LiveStampFlat` + `stamp_ops`: the finished line's own fills (exact, tested op for op), settled ones kept per view.
   See-through single-ring stamps come as the one joined fill (the finished line joins them): same region, edge pixels only.
4. fl-app: `Live::Line` carries `stamps` (draw/live.rs), `VectorStroke::live_lines` takes stamp tips (draw/stroke.rs), canvas/compose.rs
   lays them. Mirror drawing works (one LiveStamps per reflection).

Left (reasons in the report): tooth (effect on the whole line's picture), clean line, bristle (not capped: 14 hairs x 1 px steps, seconds
a frame at 5,000 points), along and edged (tiles stretch to the whole line's length, so every tile moves as it grows).
The look of no committed line changes.

Measured (GTX 1080, Xvfb, 1400x900, 5,000 point scribble, release, alternated before/after under the timing lock; chart stamp-tip-before-after.png,
runs/ and analysis.txt): live picture at 4-5k points, default stamp 109.9 -> 6.3 ms (6 runs each), spacing-3 stamp 110.5 -> 6.3 (6), mirror
both ways 417.7 -> 23.5 (3), nib 71 -> 56, along (repeat) 68 -> 46, edged 100 -> 76 (3 each). cargo test --workspace --no-fail-fast
-- --test-threads=1: 2633 passed, 0 failed, exit 0. Server target dirs and worktrees removed.
