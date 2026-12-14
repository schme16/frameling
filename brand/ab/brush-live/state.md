# brush-live state (board tasks bristle-live and stamp-lift, branch wip/brush-live)

Worktree /mnt/109313D2109313D2/projects/frameling-wt/brush-live. Builds, tests and timing only on the media server:
source in ~/frameling-build/wt-brush-live-base, target dir ~/frameling-build/target-brush-live, scripts and the two binaries
(frameling-before = development at 97c0da59, frameling-after) in ~/frameling-build/bl-scripts, runs in ~/frameling-build/bl-out.
Nothing committed (the gh hook blocks agents).

Done (bristle-live):
1. fl-geom `stamp_live.rs`: the settled-places bookkeeping is now `Tracked<T>` (shared by stamps and bristles); `LiveStamps` is a wrapper, same output
   (its bit-for-bit tests still pass).
2. fl-geom `tip_ribbon.rs`: `bristle_shapes` is rebuilt from `BristleCfg` + `Hair` (a hair walked a point at a time), the same code the live line
   uses, so they cannot drift. `Spine::at` split into `locate` + `blend`.
3. fl-geom `bristle_live.rs`: `LiveBristles`, hairs as `Piece`s (polyline lengths). Settled pieces are given out once (`fresh`), the last stretch is
   worked out again (`tail`). Tests (tests/bristle_live.rs): every segment of every hair equals the finished line's, at every length.
4. fl-render `build.rs`: `LiveBristleFlat` + `bristle_ops`: each piece stroked once (round caps and joins, as the finished hairs), kept in sealed
   blocks of fills per colour and width; see-through lines are layers of full strength fills. Test in tests/live_stroke.rs against the finished picture.
5. fl-app: `LiveLine.bristles`, `VectorStroke::live_lines` takes bristle tips (draw/stroke.rs), canvas/compose.rs lays them.

Difference from the finished line (one): the finished line has at most 1,200 spine sites, so a line longer than 1,200 steps (1,200 px at size 8 or less,
size * 0.12 px apart above that) has them spread further apart. The live line keeps them one step apart, so past that length it follows the smoothed
line a little closer. Up to that length: exactly equal.

Not done (stamp-lift): tried seeding the page's caches at the lift from the live stamps (the tip-parts cache in fl-doc `pose.rs` with the stamps' JSON made as
they settle, plus a per-fill outline cache and a `kept_fill` path in the page builder). In the app it made the lift slower, not faster, so it was taken
out again (no trace of it is left in the code):
  default stamp lift 83.7 ms before, 105 ms with it (3 runs each); stamp spacing 3 lift 84.4 before, 96.9 with it.
Where the lift's page redraw goes (release, 5,000 point stamp line, `stamp_lift_costs` in fl-render/tests/live_stroke.rs, --ignored --nocapture):
  laying the stamps out ~11 %, turning them to JSON (`to_value`) ~38 %, the rest (hashing the line, deserialising the line, deep-copying the parts into the
  expanded drawing, weighing them for the caches, then the builder reading 2,880 fills from JSON) ~50 %. The live picture already has the stamps laid out, so
  handing those over only saves the 11 %; the JSON and the copies are what cost. A real fix has to keep the stamps out of JSON on the way to the page
  (a typed list of parts in the page cache, or the page's ops for the line kept by view and handed over at the lift).
Bristle lift: the finished bristle line is made again as the page at the lift, about 2.0 to 2.3 s for the 5,000 point scribble (unchanged, and now the
longest frame). It cannot be handed over from the live line past the finished line's 1,200 site cap (the two spines differ there).
