# stroke-lag state (board task bug-long-stroke-lag)

Branch wip/stroke-lag, worktree /mnt/109313D2109313D2/projects/frameling-wt/stroke-lag. The gh-account hook blocks committing here, so
the work is uncommitted in the worktree (the coordinator commits). Builds and measuring run on media-server, never on this PC.

Server: ~/frameling-build/wt-stroke-lag (rsync of the worktree, no git), target ~/frameling-build/target-stroke-lag, cargo under
`flock -s ~/frameling-build/time.lock`, timing under `flock -x` (~/frameling-build/run_measure.sh BIN TAG N, logs in
~/frameling-build/sl-out/). Baseline binary ~/frameling-build/sl-baseline-frameling (before any fix, with livetrace), the fixed one
~/frameling-build/sl-after2-frameling. Card GTX 1080, Xvfb 1600x1000 screen, app window 1400x900, small.frameling, Plain line 8 px.

Done (all built and tested on the server):
- FRAMELING_LIVE_TRACE=1 with --stats prints `livetrace: n= make= scene= draw= region=` per live picture; draw-measure.sh knobs.
- fl-geom outline.rs: Pass refactor + LiveOutline (exact incremental outline, Layout of the settled parts); tests/outline_live.rs (5).
- fl-render: plain_stroke_op, plain_stroke_op_grown + LiveFlat (settled sides cut into pieces once); tests/live_stroke.rs (2 + 1).
- fl-app: Live::Line / LiveLine (draw/live.rs, stroke.rs live_line), canvas build_live_line_scene, poll_hold early out, ink sharing,
  new test in draw/tests.rs.

Numbers (7 runs each, 5000-point line, per live picture build+draw ms): 100-250 pts 0.79 -> 0.54; 1000-1500 2.5 -> 0.75;
2000-3000 4.7 -> 1.0; 4000-5000 7.5-9.0 -> 1.3. Frame median over the whole stroke 6.2-6.9 -> 2.5-2.6 ms.
Pen lift (page redraw of the finished line) 4-5 ms -> 5-13 ms (the outline is no longer warm in the renderer's cache).

Left: whole-workspace test run result, final report. Charts and screenshots are in this folder.
