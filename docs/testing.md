# Testing

Everything runs from `native/`, and anything that opens a window runs on a hidden X display, never on the desktop
someone is working at:

```bash
xvfb-run -a -s "-screen 0 1600x1000x24" <command>
```

Every run of the app (shots, clips, harnesses, a check by hand) sets `FRAMELING_CONFIG_DIR` to a throwaway folder, so
nothing lands in the real `~/.config/frameling`. Never wrap cargo in `timeout`: a kill mid-build corrupts the incremental
cache.

## The tests

```bash
cd native
cargo test --workspace                       # everything (CI runs exactly this on Windows, macOS and Linux)
cargo test -p fl-app audit -- --nocapture    # the help audit, with the list of topics over 400 words
cargo test -p fl-dab                         # one crate
```

What holds the app together, so a change can't quietly break it:

- **The help audit and the shortcut-clash check** (`crates/fl-app/src/app/help/audit.rs`), over the whole registry the
  app runs with (`native/data/registry` plus what `extras.rs` adds). No two commands share a key in the same place in any
  shortcut set, every command has a name and a help topic, every topic a picture or clip in `native/help` in both
  themes, every file there is used, every `help:` link (and `#heading`) goes somewhere, every shortcut a topic names is
  real, and no topic is over 500 words.
- **Widget ids used twice** (`crates/fl-app/src/app/dock/idcheck.rs`). In a debug build egui paints a red box and a fire line over
  a widget whose id another one already used in the frame, which looks like a broken overlay. `idcheck::clashes` reads those
  warnings back out of a frame's shapes, so a test that draws a panel in each of its states (the Symbol and motion panel has one)
  fails on a doubled id. A source scan in the same file fails when a file writes the same `Id::unique("words")` for two widgets.
- **The goldens** (`native/goldens/`): recorded answers each crate's tests compare against, first written by the
  TypeScript app the native one replaced, so the two behaved the same. They are frozen now: when a behaviour changes on
  purpose, change the golden by hand (or from the Rust side) in the same commit and say why.
- **The data the app is built from** (`native/data/`) is read by the tests too, so a command, menu or help topic that
  doesn't parse fails `cargo test`, not the app.
- **Fixtures** (`native/fixtures/`): real files (`.frameling`, GIF, APNG, brush files, imports, a voice recording for
  lip sync) the readers are tested on.
- **The release names** (`release/update/tests.rs`): the packaging scripts and the release job write exactly the file
  names the updater looks for.

## Re-recording goldens

Adding or removing a command, a help topic, a menu item or a preferences row changes a few goldens on purpose (they list the registry:
`help/parse`, `help/search`, `keys/commands`, `keys/sequences`, `prefs/rows`, `prefs/search`, `prefs/palette`, `shell/palette`, and the
recorded menu situations in `data/shell/menus.json`). Instead of editing them by hand, regenerate them from the code. After a merge that
conflicts on them, take either side's file, then run:

```bash
cd native
FL_BLESS=1 cargo test -p fl-app bless_ -- --test-threads=1   # help, prefs, shell palette and menus
FL_BLESS=1 cargo test -p fl-doc --test keys bless_keys       # keys
git diff --stat goldens ../native/data/shell/menus.json      # check it is only what you added
```

Each bless test keeps what the TypeScript recorded and changes only what the registry says now: new commands are added to the end of the
keys list and are on in the palette goldens unless they have an `enabled` test of their own. Without `FL_BLESS` the bless tests do nothing.
The code is in `fl-app/src/app/bless.rs` and the `bless_*` tests next to the tests they feed.

## Pictures, clips and measuring

| Script | What it does |
|---|---|
| `native/help-media/shoot.py` | Every help topic's picture or clip, both themes, into `native/help/` (`--only a,b`, `--list`). |
| `native/scripts/capture.sh <steps.sh>` | Screenshots of the app on a hidden display, driven by a steps file. |
| `native/scripts/dock-shots.sh NAME` | Pictures of the dock in a given layout. |
| `native/scripts/keys-test.sh` | Types real keys at the window with xdotool and checks which commands ran. |
| `native/scripts/command-coverage.sh` | Fails if a command has no handler or a panel is still a stand-in. |
| `native/scripts/draw-measure.sh`, `pen-measure.sh`, `move-measure.sh`, `effects-measure.sh` | Frame times for drawing, the pen path, moving strokes and effects. |
| `native/scripts/font-godot-check.sh [out.png]` | Opens a Frameling bitmap font in real Godot 4 (`GODOT=`), checks every letter, the advances and kerning against the .fnt, and draws words with it. |
| `native/scripts/perf-docs.py` | Makes the heavy documents the performance runs open. |
| `native/scripts/*-clip.sh`, `*-shots.sh` | One-off clips and shots made for board looks; read the header before reusing one. |

Board videos are H.264 (libx264, yuv420p, even dimensions).

## CI

`.github/workflows/build.yml` runs `cargo test --workspace` and builds the installers on every pull request into `main`,
and after a merge into `main` also leaves a draft release. See [releasing-native.md](releasing-native.md).

## Before 4 Dec 2026

The Electron app's harnesses (vitest, the a11y run, the export checks against real Godot, Photoshop and Illustrator,
the side-by-side A/B shooters) went with it. They are in git history at `36ea6fc3` (`scripts/`, `test/`,
`docs/testing.md`); their pictures are in `brand/ab/`.
