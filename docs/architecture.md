# How Frameling is put together

Frameling is a Rust program in `native/`, a Cargo workspace: eframe and egui draw the window, the panels and the menus,
and wgpu draws the canvas. `native/README.md` says, crate by crate and folder by folder, what lives where; this page is
the short map and the rules that keep it tidy. (The Electron app it replaced is in git history at `36ea6fc3`, with the
old version of this page.)

## Three layers

1. **The data the app is built from**, in `native/data/`, embedded at build time so the program needs nothing beside it
   but its help pictures:
   - `registry/commands.json`, `panels.json`, `tools.json`, `help.json`, `choices.json`: every command (its name,
     category, keys, description, help topic, the layers it works on), every panel and tool, every help topic's title,
     section and picture, and every question the app asks once and then remembers.
   - `help/<id>.md`: one Markdown file a help topic, listed by `crates/fl-app/build.rs`, so a new topic is a new file.
   - `shell/themes.json`, `menus.json`, `icons.json`, `prefs/tables.json`, `dock/`: the looks, the menu bar, the
     icons, the Preferences pages and the dock's rails.
   - `quests/`: the tutorials. `templates/`: the example drawings. `starters/`: the starter brushes and palettes.
     `plugins/`: the feature switches and the script examples. `timeline/effects.json`: the effect list.
2. **The engine crates**, which know nothing about windows: `fl-format` (the `.frameling` file and its types),
   `fl-doc` (the document while it's edited: the store with Undo, the registry, keys and shortcut sets, the timeline,
   symbols, rig, artboards, tiles), `fl-render` (the one renderer every view and export uses), `fl-dab` (the brush
   engine), `fl-pixel`, `fl-geom`, `fl-text`, `fl-particles`, `fl-import`, `fl-export`, `fl-media` (video in and out),
   `fl-audio`, `fl-lipsync`, `fl-pen` (tablets), `fl-plugins` (plugins and Scripts on QuickJS), `fl-share` and
   `fl-stream` (sharing and going live).
3. **The app**, `crates/fl-app`, one folder a feature under `src/app/`: `shell/` (themes, menus, the palette, keys,
   the command table), `dock/`, `canvas/`, `draw/`, `timeline/`, `help/`, `prefs/`, `quests/`, `mascot/`, `files/`,
   `plugins/`, `release/` (updates and crash notes), and the rest.

## A command, end to end

A command is a row in `data/registry/commands.json` (what it's called, where it's listed, its keys, its help topic)
and a handler in the command table (`shell/commands.rs` and the feature's own folder) that says what it does and when it
can run. The palette, the menus, the keyboard, Preferences > Keyboard and the help all read the same registry, so a
command added once shows up everywhere. Commands only the native app has are added in `extras.rs`.

To add a feature: the command row, its handler, a menu entry in `data/shell/menus.json` where it fits, a help topic
(`help.json` row and `help/<id>.md`) with a picture in `native/help/` in both themes, and, where a new behaviour has two
reasonable answers, a remembered-answer question in `choices.json` rather than a silent guess. `cargo test` checks the
keys don't clash and the help is complete (`help/audit.rs`).

## The document and Undo

The open document is `fl_doc`'s store. Every change goes through it as one step, so Undo and Redo, autosave, the
version history and the plugins all see the same thing. The file format is `docs/format.md`: new fields are optional
with defaults, so older files keep opening, and the version only goes up for a change an older build can't read.

## Settings and the first run

Settings, remembered answers, the dock layout, quests, recent files and plugins live in the settings folder
(`FRAMELING_CONFIG_DIR` overrides it, and every harness sets it). On the first run, the Electron app's data folder, if
there is one, is read once and carried over (`shell/electron_import.rs`).

## Releases

`.github/workflows/build.yml` tests and packs Windows, macOS and Linux, and leaves a draft release after a merge into
`main`. The updater, the switches and signing are in `docs/releasing-native.md`.
