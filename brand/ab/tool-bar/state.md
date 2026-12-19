# tool-bar state

Branch wip/tool-bar (worktree frameling-wt/tool-bar), based on development 2bb0d539 (Colour A/B merged in). Everything is staged, not
committed (the gh-account hook blocks agents).

Done: survey.md, bar_fit.rs (overflow sums + tests), bar_plan.rs (one list per tool), bar.rs / bar_more.rs (items, More dropdown),
20 help topics reworded, help pictures tool-bar and tool-options re-shot, help goldens (parse, search) regenerated from the Rust side,
before/after sheets in this folder (`<group>-<theme>-bar.png`, `<group>-<theme>-narrow-more-open.png`; scripts tb-shots.sh, compose.sh).

Not done / for the lead:
- Tool options panel is kept as is (optional bigger view). The user decides whether to retire it.
- Help pictures line-style, pixel-shapes, fill-pixel, tool-bar-adjacent topics still show the old right-dock panel crop (they were
  already out of date against the current dock layout); not re-shot.
- More shows the tool's whole option list (the panel body), so options already in the bar appear again there.
- Shots were taken before the final merge with development and before a small width-estimate tweak; the bar looks the same.
