<!-- The brief given to every build agent. Paste or point to it when starting one. -->
# Frameling: shared brief for build agents

Frameling is a desktop app for drawing and animating 2D art, vector and pixel alike, written in Rust (eframe/egui, wgpu) in
`native/`, a Cargo workspace. It lives at /mnt/109313D2109313D2/projects/frameling, branch `development`. `native/README.md`
says which crate holds what; docs/ has the format, testing and feature notes. The Electron app it replaced is gone (retired
4 Dec 2026); its last state is in git history at `36ea6fc3` if you need to see how something used to work.

## Priorities (the user's words)
"Performance is a priority, but the highest priority is ease of use and how delightful it is to use." Plain words in
the UI, with the industry term second. Every feature: a command (with keys where sensible) in the command palette,
a menu entry where it fits, and a help topic written super friendly, clear and to the point, with a picture or short
H.264 clip in `native/help/` in both themes (`<name>-dark` and `<name>-light`, made by `native/help-media/shoot.py`).
Where a new behaviour has two reasonable answers, use the "ask the first time, then remember" choices (a remembered-answer
question in `native/data/registry/choices.json`) or a preference, rather than guessing silently.

## Where things are
- `native/crates/fl-app`: the app itself, one folder per feature under `src/app/` (shell, dock, canvas, timeline, help,
  prefs, quests, mascot, plugins, release...). The other crates are the engine: `fl-doc` (document, registry, keys, undo),
  `fl-format` (the .frameling file), `fl-render`, `fl-dab` (brushes), `fl-import`, `fl-export`, and so on.
- `native/data/`: what the app is built from, as plain files embedded at build time. Commands, panels, tools and
  remembered-answer questions in `data/registry/*.json`; one Markdown file a help topic in `data/help/<id>.md`; themes,
  menus and icons in `data/shell/`; quests in `data/quests/`; the example drawings in `data/templates/`. **Adding a command
  or a help topic is editing these files.**
- `native/goldens/`: recorded answers the tests compare against (once written by the TypeScript app, now frozen).
- `native/help/`: the help pictures and clips. `native/fixtures/`: sample files the tests read.
- `native/scripts/`: capture and measuring scripts. `native/help-media/`: the help picture shooter.

## Working rules
- Work in your OWN git worktree so parallel agents don't collide:
  `cd /mnt/109313D2109313D2/projects/frameling && git worktree add ../frameling-wt/<name> -b wip/<name> development`.
  Do all work there. Never touch `development` or the main checkout.
- Commit to your `wip/<name>` branch as you reach working milestones (plain messages, NO Co-Authored-By or any Claude
  attribution lines, don't change git user config). Never push, never run gh auth. A hook blocks `git commit` unless the
  right GitHub account is active: if it blocks you, leave the work staged, say so in your report, and the coordinator commits it.
- Before your final commit: `cd native && cargo test --workspace` all passing. It includes the help audit (every command
  has a topic, every topic a picture, no broken links, nothing over 500 words) and the shortcut-clash check, in
  `fl-app/src/app/help/audit.rs`. Add tests for your logic (pure functions where possible).
- Format changes: keep files backward compatible (old documents still open). New fields optional with defaults, the
  read and validate code and its tests updated. `docs/format.md` is the reference.
- Keep shared files (the registry JSON, menus, help) edits small and additive, since other agents edit them in parallel.
- Where something needs the user's eye, make an A/B: a comparison PNG (and an H.264 mp4 if motion matters) in
  `brand/ab/<topic>/` with a one-line note of what A and B are. Don't block on it.
- Run every screenshot, recording and harness inside xvfb, never on the user's desktop:
  `xvfb-run -a -s "-screen 0 1600x1000x24" <command>`. If a harness fails under xvfb, fix the harness rather than using
  the live display.
- Every run of the app (shots, clips, harnesses, manual checks) sets `FRAMELING_CONFIG_DIR` to a throwaway folder of your
  own, so nothing lands in the user's real `~/.config/frameling`. Never wrap cargo in `timeout`: a kill mid-build corrupts
  the incremental cache.
- Never switch the gh account.
- Videos must be H.264 (libx264, yuv420p, even dimensions).
- Clean up only your OWN runs. Never `pkill Xvfb` or anything else that sweeps by name: other agents are working on this
  machine at the same time. Kill the pids you started.
- No em dashes in user-facing text. Rust comments plain and short.
- Final report (short): branch name, commits, what works, tests count, A/B files, anything not done or risky.
