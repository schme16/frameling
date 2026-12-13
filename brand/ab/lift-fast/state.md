# lift-fast state (board task 24, branch wip/lift-fast)

Worktree /mnt/109313D2109313D2/projects/frameling-wt/lift-fast. Builds, tests and timing only on the media server
(~/frameling-build/wt-lift-fast, target-lift-fast, scripts in ~/frameling-build/lf-scripts, results in ~/frameling-build/lf-out).
Nothing committed (the gh hook blocks agents); the lead commits.

Done:
1. Pen lift: a finished plain line (and each mirror reflection) hands its outline and its cut pieces to the renderer's cache under the
   shape's key (fl_render::seed_plain_stroke, called from draw/mod.rs commit_stroke), so redrawing the page does not work the
   outline out again. Test: fl-render tests/live_stroke.rs, fl-app draw/tests.rs.
2. The one-off 70 ms hitch: Quill's pet state is saved with write_atomic (fsync) on the frame thread whenever a stroke changes it
   (more6/pet/mod.rs save). On a busy disk that is tens of ms. Now queued to a writer thread (files/disk.rs write_atomic_later).
3. Mirror drawing is on the incremental path (one LiveLine per reflection), the held-tidy shape is kept between frames.
   Left: tip, tooth, clean line (reasons in the task note).

Measuring: run.sh BIN TAG N SCENARIO [FROM] under flock -x, analyze.py DIR [SCENARIO], chart.py summary.json out.png.
