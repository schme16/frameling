# Frameling

A friendly desktop tool for drawing and animating 2D art, made for vector and pixel art alike. Draw frame by frame or tween between poses, then export to video, GIFs, sprite sheets, Godot, and natively into Interactives.

It's a native desktop app for Windows, macOS and Linux, written in Rust (`native/`). The plan lives on
the project board (project `frameling`, doc `evaluation`). Developer docs are in [docs/](docs/README.md).

## What it does

- **Drawing**: vector layers (pressure brush, pencil, pen, shapes, paint bucket, gradients, keep separate or merge
  together) and pixel layers (pixel pencil, shade, dither, palettes and ramps, palette lock, mirror drawing,
  selections). Reference layers, guides, grids, perspective guides.
- **Animation**: a detailed timeline (keys, holds, tweens with easing, property rows, multi-key retime) or a clean
  one; onion skin, light table, play range, ping-pong. Symbols with their own timelines, classic and shape tweens,
  motion paths, one-click motions.
- **Rigging and camera**: bones with IK, pins, squash and stretch, bending meshes and a pose library; a camera layer
  with parallax depth.
- **Tiles**: animated tiles, tilemap layers, tile editing in place.
- **Effects**: blend modes, an effects stack with animated values, clip to below, masks, layer folders, text with text
  animators, particle emitters.
- **Sound**: sound clips on the timeline and lip sync from audio.
- **Artboards**: several named canvases in one document. **Clip flow**: which clip follows which, for games.
- **Export**: MP4, WebM, GIF, APNG, PNG and PNG sequences, sprite sheets with data for Godot, Unity, Phaser, PixiJS,
  CSS and JSON, SVG and animated SVG, Lottie, PDF, `.ai`, PSD, ProRes 4444, Godot bones scenes and a Godot importer
  add-on, and `.flplay` for Interactives (with a round trip back into Frameling).
- **Aseprite files** (`.aseprite`, `.ase`) open as a drawing or add to the open one: layers, groups, exact frame timing, linked cels, tags as clips, palettes, tilemaps as tiles, slices (`fl-import/src/aseprite`).
- **Pictures and sprite sheets** (PNG, animated GIF, sprite sheets) open as pixel art or add to the open drawing, cut by a grid, by the gaps or by a JSON (`fl-import/src/sprite`). **Slices** (named rectangles with a 9-patch middle and a pivot) go to Godot, Unity, Phaser, PixiJS, CSS and JSON with the sprite sheet export (`fl-export/src/slices.rs`).
- **Around it**: autosave, recovery and version history, templates (built in and your own), sandboxed plugins, quests
  and onboarding with Quill the mascot, in-app help with pictures and clips, themes and a theme editor, shortcut sets,
  workspaces.

## Get it

Every merge into `main` leaves a draft release, and every pull request into `main` builds the app for all three systems
(open the pull request's **Checks**, then **Build desktop apps**, and download it from **Artifacts**):

| System | File |
|---|---|
| Windows | `frameling-<version>-windows-x86_64-setup.exe` (installer, no administrator needed) or `...-windows-x86_64.zip` |
| macOS | `frameling-<version>-macos-universal.dmg` (Apple silicon and Intel) or `...-macos-universal.zip` |
| Linux | `frameling-<version>-linux-x86_64.AppImage` (make it executable, then run it) or `...-linux-x86_64.tar.gz` |

Windows is self-signed and macOS ad-hoc signed, so on Windows click **More info, Run anyway**, and on macOS right-click
the app and choose **Open** the first time (see Signing, below). Coming from the older Frameling? Your
preferences, remembered answers, quests, recent files, kept copies and plugins come across on the first start.

### Build it yourself

You need [Rust](https://rustup.rs) (stable) and this repository. On Linux, also the libraries listed in
`.github/workflows/build.yml` (ALSA, fontconfig, X11, xkbcommon, Wayland, udev). Then:

```bash
cd native
cargo run --release -p fl-app      # build and start it
```

The packaging scripts in `native/packaging/` (`linux.sh`, `windows.sh`, `macos.sh`) make the same installers CI makes;
[docs/releasing-native.md](docs/releasing-native.md) has the details.

## Changes

- **Files are now format version 3.** Every `.frameling` file saved by this build is version 3 (back and forth clip
  repeat counts changed meaning in version 2; pixel drawings keep only the painted part in version 3, so small
  pictures on big canvases take a fraction of the memory and file size). This build opens older files and upgrades
  them as it opens them, but earlier builds can't open a version 3 file: they say it was made with a newer Frameling.
  Keep a copy of anything you still need to open in an older build, and update every machine you share files with.
  Details in `docs/format.md`.
- **Aseprite files can be far bigger.** Only each cel's own bounds are kept, so the old 1 GB limit now counts what
  is held, not whole canvases.

## Work on it

```bash
cd native
cargo run -p fl-app                # the app, debug build
cargo test --workspace             # every test, the help audit and the shortcut-clash check included
cargo test -p fl-app audit -- --nocapture   # the help audit, with the long-topics list
```

`npm test` and `npm start` run the same two from the repository folder. Screenshots, clips and measuring scripts are in
`native/scripts/` and [docs/testing.md](docs/testing.md); they all run inside xvfb, never on the desktop you're working at.

### Install on this Linux machine

```bash
npm run install-local                 # count the version up by one, build the release and install it
npm run install-local -- --no-build   # install the last build without rebuilding
```

This puts the program, its help pictures, an icon and a launcher in `/mnt/109313D2109313D2/applications/frameling/`.
Set `FRAMELING_INSTALL_DIR` to install somewhere else.

If `FRAMELING_INGEST_KEY` is set in your environment, it builds a second copy as well, **Frameling Beta**: the same app with
the key compiled in, so it can send reports. The ordinary copy is always built without the key. The beta copy has its own
launcher and its own settings. With no key set, the beta copy is skipped with one line saying so. The key is read from the
environment only, and never printed or written to a file.

### Editing the mascot

Quill, the mascot, is drawn in Frameling itself. The source files are in `brand/mascot/`:

- `mascot.frameling`: every animation, drawn as the parts of him. Eleven pixel layers, 48 x 48 at 100 fps (one frame
  is 10 ms), in four folders: Body (Body, Feet), Head (Hood, Pencil quills, Ear, Face), Face (Cheeks, Eyes, Mouth) and
  Arms and extras (Arms, Extras: tears, stars, Zs). Every animation (idle, wave, talk, point, cheer, think, draw, sleep,
  oops, sad, wave-sad, dazed, wake) is an artboard of its own, so you open the one you are drawing and see only its
  timeline. The layers are one shared stack, so a part is still one layer across all of them, and each artboard keeps
  only its own drawings on it. The artboard's name is the animation's name; the clip across it says whether it loops.
  A pose is whatever the layers show at one moment, so a new face is a change to Eyes or Mouth only. The colours are
  the file's own palette, named, in ramps.
- `mascot-icon.frameling`: the app icon. The 32 px icon is on frame 0 (clip `icon32`, layer "32 px") and the
  hand-drawn 16 px one is on frame 1 (clip `icon16`, layer "16 px", pixel size 2). The 16 px art is used at 16 and
  48 px, the 32 px art everywhere else.

**Turning the file into the sheet the app plays** (`native/crates/fl-app/assets/mascot/mascot.png` and `mascot.json`) and
the app icons (`native/packaging/icons/` and `native/crates/fl-app/assets/logo.png`): save in Frameling, then run
`npm run build:mascot` (`fl-mascot`, in `native/crates/fl-mascot`). It writes only the files that changed and fails if a
clip the app asks for is missing. `npm run build:mascot -- check` says how the files on disk differ from what the source
builds, frame by frame, and `-- list` shows the layers and animations. See `docs/mascots.md`.

Watch for drawings that more than one animation shows: most of Body, Feet, Hood, Ear and the quills are drawn once and
reused, so a pixel drawn on one of those in one animation changes it in every animation that shows it.

How the file becomes the sheet: each artboard is an animation, walked in the order of the Artboards panel; visible pixel
layers in visible folders are flattened, bottom first, and vector layers are left out. Keep clip names as they are: the
app asks for animations by name. `brand/quill/` is the old generator the art was first made with, kept for history only.

### Editing Quill's words

Everything Quill says is in one file, `native/crates/fl-app/assets/mascot/lines.json`: the first-run hello, his reactions, the Strawberry
gushing, nodding off, goodbye and welcome back, the quest cheers and badge card, the welcome sheet, About, empty
states and his toasts. Each entry has the `text`, a `where` (when and where it shows) and the `vars` it uses. Words
in `{curly}` brackets are filled in by the app, so keep them. A list is several bubbles shown together, or a set the
app picks from (silly names, quest cheers). Quest step instructions are tutorial content and stay in
`native/data/quests/catalogue.json`; help topics and plain app messages (errors, saving) aren't in it either.

The easy way to edit them is the review page, `brand/dialogue/index.html`. Open it straight from disk:

```bash
xdg-open brand/dialogue/index.html
```

Each line has its screenshot in place and a box to change it. The same page lives on the board as the
`quill-dialogue` doc (`npm run dialogue:publish` puts the current build there). Whenever it opens it reads the live list
from the repo's `development` branch on GitHub (no key), so it is never a stale copy, and it saves your edits as you type:
in the browser, and on the board as the `quill-lines-draft` doc. **Put these in the app** raises a board task listing
each changed line (was, now, and the exact row that goes into `lines.json`). If the board can't be reached from the
page, the edits stay in the browser and the button copies the task text instead.

1. Edit the lines on the page. To merge from the board: `npm run dialogue:apply -- --board` (add `--check` first). To
   merge from a file: press **Download my changes** (or **Copy my changes** and paste into a file).
2. `npm run dialogue:apply ~/Downloads/quill-lines-2026-11-11.json` merges them into `lines.json` and prints what
   changed. It refuses the whole file, and writes nothing, if a line lost or gained a `{placeholder}` or names a line
   that doesn't exist. Add `--check` to see the changes without writing them.
3. `npm run dialogue:page` refreshes the page's built-in copy (the fallback). Its screenshots were taken from the
   Electron app and stay as they are until a native shooter retakes them.

Code reads the lines through `line(id, vars)` and `lines(id, vars)` in `native/crates/fl-app/src/app/mascot/lines.rs`, and
its tests check every id used exists and the placeholders match.

### Editing the app's other words

The questions the app asks once and remembers are in `native/data/registry/choices.json`, the quests in
`native/data/quests/catalogue.json`, the commands' names and descriptions in `native/data/registry/commands.json`. Edit
them there; keep any `{placeholder}` as it is.

## In-app help

Each topic is listed in `native/data/registry/help.json` (title, summary, section, picture) and its words are one Markdown
file, `native/data/help/<id>.md`. Every topic has a picture or a short clip in `native/help/`, twice, `<name>-dark` and
`<name>-light`, and the help shows the one for the mode the app is in. `cargo test` fails when a command has no topic, a
topic has no picture, a picture is missing or unused, a `help:` link goes nowhere, a topic names a shortcut no command
has, or a topic runs past 500 words (`native/crates/fl-app/src/app/help/audit.rs`).

The pictures and clips are captured from the app, inside a hidden X display, by `native/help-media/shoot.py`:

```bash
native/help-media/shoot.py                       # everything, both themes
native/help-media/shoot.py --only select,tour    # just those
```

## The Interactives package (.flplay)

**File > Export for Interactives** (or the **Interactives** card in the Export window) writes one `.flplay` file: the
playable form of the animation, which Interactives drops onto a page as a "Frameling animation" layer. It is a zip
(`application/vnd.frameling.playable+zip`), made by `fl-export`:

| File | What it is |
|---|---|
| `manifest.json` | Everything a player needs (below). |
| `atlas.png` | Every different picture once, trimmed and packed, with 1 px of padding and 1 px of edge bleed around each. |
| `source.frameling` | The editable document, unless *Include the editable drawing* was unticked. Players ignore it. |

`manifest.json` (format `frameling-playable`, version 1):

- `name`, `width`, `height`: the stage size in document pixels (what a layer starts at). `scale`: atlas pixels per
  document pixel (1/8 for 32 px art on a 256 stage exported at art size).
- `fps`, `frameCount`: frames run 0 to `frameCount - 1` at `fps`.
- `pixelArt`: draw with nearest-neighbour scaling. `background`: the colour baked into the frames, or `null` when
  they are see-through.
- `atlas`: `{image, width, height}`.
- `cells`: one per picture, `{x, y, w, h}` on the atlas and `{ox, oy}`, where its top left sits in the whole frame
  (atlas pixels; the whole frame is `width * scale` by `height * scale`).
- `frames`: the cell for each frame. A held drawing is the same cell several times, so it is stored once. A clip that
  plays backward, back and forth or a set number of times has its frames in play order added at the end (its `start`
  and `end` point there), and `documentFrames` says how many frames are the document's own.
- `clips`: `{name, start, end, loop, runs}`, frames inclusive and counted from the package's first frame. `runs`
  is the clip as `{cell, frames, ms}`, for players that step picture by picture. Names are unique.
- `markers`: `{name, frame}`, sorted by frame. Several can share a name (two footsteps).
- `layers`: `{name, kind, visible, opacity, pixelSize?}`, for information. Frames are already flattened. Reference
  layers are left out.
- `source`: `"source.frameling"` or `null`.
- `app` (`"Frameling"`) and `appVersion`: what wrote it.
- `flow` (optional): the clip flow by clip name, `{start, states: [{name, loop, frames}], transitions: [{from, to,
  on: "end" | "trigger", trigger?}]}`, when the document has one.

Changes stay additive: a new field is optional, and anything that would break an older player bumps `version`.
The same format is in [docs/format.md](docs/format.md), next to the `.frameling` format.

### Edit in Frameling (the round trip)

**File > Open Interactives file...** (or double-clicking a `.flplay`, which the installers register) opens the
`source.frameling` inside a package. Saving then writes the drawing back into the same `.flplay`, at the package's own
`scale` and see-through choice, with the source included again. The first save asks whether to
just update the package or also keep a `.frameling` (Preferences > Behaviour). **File > Update the Interactives file
when saving** turns it off for a drawing; the link is remembered per document id in the settings folder. The desktop side only writes to a package that was opened or picked
(`files:linkPlayable` keeps that list in `linked-playables.json` in the user data folder).

The installed app also answers `frameling://open?path=<absolute path to a .frameling or .flplay>` (registered by the
installers). For a one-click **Edit in Frameling** in Interactives, its editor
would need to:

1. Know the local path of the `.flplay` (the desktop Interactives editor has it; a browser editor would have to
   download the file first and use that path).
2. Open `frameling://open?path=` with the path URL-encoded (`window.open` or `shell.openExternal`).
3. Notice when the file changes (watch it, or a "Reload from Frameling" button) and load the new atlas.
4. Offer it only when `manifest.source` isn't `null`, since without the source there's nothing to edit.

## Plugins

Sandboxed add-ons that add commands, exports and panels: see [docs/plugins.md](docs/plugins.md) for the API, the
sandbox and the threat model. Examples are in `native/plugins/examples/`. Installed plugins live in `plugins/` in the
settings folder.

## Scripts

A few lines of JavaScript, run from a panel (**View > Panels > Scripts**, or `Ctrl+Shift+J`), on the same sandbox as plugins.
A saved script is a command: in the palette, in **Edit > Scripts**, and on a key if you like. One run is one step in Undo.
See [docs/scripting.md](docs/scripting.md).

## Templates

The built-in examples are documents in `native/data/templates/templates.json.gz`. Your templates are `.frameling` files
with a `template.json` beside the drawing (name, blurb, kind, tags, author, licence, card frame), kept in
`library/templates/` in the settings folder. Files dropped into that folder show up too.

## How it's put together

The crate map is [native/README.md](native/README.md). In short:

- `native/crates/fl-app/`: the app, one folder per feature under `src/app/` (shell, dock, canvas, timeline, help, prefs,
  quests, mascot, plugins, release and the rest).
- The engine crates: `fl-doc` (the document, registry, keys, undo), `fl-format` (the `.frameling` file), `fl-render`,
  `fl-dab` (brushes), `fl-pixel`, `fl-geom`, `fl-text`, `fl-particles`, `fl-import`, `fl-export`, `fl-media`, `fl-audio`,
  `fl-lipsync`, `fl-pen`, `fl-plugins`, `fl-share`, `fl-stream`.
- `native/data/`: the commands, help, menus, themes, icons, quests and examples the app is built from.
- `native/goldens/`: recorded answers the tests compare against. `native/fixtures/`: sample files for the tests.
- `native/help/`: help pictures and clips. `native/plugins/examples/`: example plugins. `native/packaging/`: installers
  and icons. `native/scripts/`, `native/help-media/`: capture and measuring scripts.
- `brand/`: mascot sources, A/B shots, the dialogue review page. `godot/`: the Godot importer add-on.
- `.github/workflows/build.yml`: the Windows, macOS and Linux builds and the draft release.

Branches: work happens on `development`, which reaches `main` through pull requests, and each pull request builds the apps.

## Signing (pilot)

Releases are signed the cheap way for now, like Godot's own builds:

- **Windows:** signed with Frameling's self-signed code-signing certificate (publisher "Frameling (self-signed)"). The
  build uses it when the repository secrets `WIN_CSC_LINK` (the .pfx, base64) and `WIN_CSC_KEY_PASSWORD` are set, and
  builds unsigned otherwise. The certificate's public half is `native/packaging/frameling-codesign.cer`; the private key and its
  password live outside the repo, with the maintainer. SmartScreen still warns ("More info", "Run anyway").
- **macOS:** ad-hoc signed by `native/packaging/macos.sh` (`codesign --sign -`), so Apple Silicon will run it
  once it's allowed (right-click, Open). Not notarised.
- **Linux:** the AppImage needs no signing.

The in-app help topic "Installing Frameling" walks people through the first-run prompts. Moving to paid certificates
later means setting `FRAMELING_MAC_SIGN_IDENTITY` and Apple's notarisation (see docs/releasing-native.md).

## Licence

Frameling is [MIT licensed](LICENSE): use it, change it, build on it, ship it, for free or for money. Keep the
copyright line and the permission notice with any substantial piece you take, and that is the whole of it.

The packages Frameling depends on keep their own licences, and so does anything it reads or writes: a file format
being readable is not a licence to copy somebody's code for reading it.

The Rust crates it uses are listed, with their licences, in `native/Cargo.lock`.
