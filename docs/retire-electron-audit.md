# Retiring the Electron app: what stands in the way

A read-only audit. Nothing here has been deleted or changed. It lists everything in the repo that depends on the Electron and TypeScript
app, what the native app still reads from it, and what to do with each part when Electron goes. Counts are from `development` at the time of
writing.

## The short version

Native doesn't read TypeScript while it runs. What it reads is **files the TypeScript writes**, and those are checked in. So the Electron app
could be deleted today without breaking a build of the native one. What would break is the **ability to change anything**:

1. **Every list the shell shows is made by TypeScript.** Commands, menus, help words, panels, tools, remembered-answer questions, themes, icons,
   preference tables, the 21 example drawings and the quests are written into `native/goldens/` by the `*.gen.test.ts` files and embedded in the
   program (`app/shell/data.rs`, `files/templates.rs`, `quests/`). There is no native-side place to add a command or write a help topic, so
   until each of these is promoted to a plain data file in `native/`, a new command or topic still has to be registered in TypeScript to reach
   the native app.
2. **The native CI and its tests read folders outside `native/`:** `test/fixtures`, `test/lipsync/fixtures`, `plugins/examples`, `public/help`,
   `build/icons`, and one test that reads every `.css` file under `src/`.
3. **The release goes out through `build.yml`**, which makes the draft release, runs the Electron tests and builds the Electron installers.
   `native.yml` is only a guest in it, and the version lives in two places.
4. **The first-run carry-over from Electron's data folder** covers settings, remembered answers, the dock, quests, recent files, kept copies and
   Yours templates. It does not cover plugins, scripts, versions or time-lapse. People who still have Electron installed need it, so it stays
   for as long as anyone upgrades.

## Part by part

**Keep as data** means leave the files where they are and stop regenerating them. **Move** means into `native/`. **Freeze** means the checked-in
copy becomes the truth and the generator goes. **Delete** is for after all of the above.

### Golden generators and goldens

| What | What native reads | Recommendation |
|---|---|---|
| `test/native/*.gen.test.ts` (66 files) and their helper `*Cases.ts` files | Nothing at build or run time. They only run with `NATIVE_GOLDENS=1` and write into `native/goldens/`. | **Freeze.** Run each once more, commit the result, then delete the generator. A golden stops being a check against today's TypeScript and becomes a recorded answer. Keep a note in each Rust test that says what it was recorded from. |
| `native/goldens/` (1,675 files, 61 MB, all checked in) | Tests, and the embedded data below. | **Keep.** Split it in two: `goldens/` for checks only, and a new `native/data/` for the files the program embeds (see the next table). |
| `render.gen`, `text.gen`, `save.gen` and `scripts/native/render-goldens.cjs`, `text-goldens.cjs`, `header-widths.cjs` (they draw in real Electron under xvfb) | Pictures and measured widths from Chromium. | **Freeze first.** These are the only ones that cannot be rebuilt once Electron is gone: Chromium's text measuring and canvas pixels are the reference. Check them in before anything else is deleted. |
| `test/native/saved-by-rust.test.ts`, `save-roundtrip.test.ts`, `store-saved-by-rust.test.ts` | They open files the Rust writer made, with today's TypeScript loader. | **Keep until the last Electron app is gone**, then freeze as a set of `.frameling` files the Rust reader must keep opening. They are the proof that Electron can open what native saves. |
| `test/native/mascot-assets.test.ts` | Checks that native's copies of Quill's files match `src/` and `public/`. | **Delete** once the copies are the master (next table). |

### Data the shell is built from

| What | Source today | What native reads | Recommendation |
|---|---|---|---|
| Registry catalogue (commands, panels, tools, help topics, remembered-answer questions) | `src/**` `registerCommand`, `registerHelp`, `registerChoice` | `goldens/registry/catalogue.json.gz`, embedded | **Move** to `native/data/`, and make it plain JSON (not gzip) so a diff reads. New commands are then added by hand, or from the Rust side. |
| Help topic words | 62 `src/**/help.bodies.ts` files | `goldens/registry/help-bodies.json.gz`, embedded; `help.gen` also holds the parse and search goldens | **Move.** One file per topic (Markdown) under `native/data/help/` reads best and keeps topics short. The TypeScript help audit (`test/ui/help-audit.test.ts`, `help-media.test.ts`, `help-words.test.ts`) needs a Rust version first: the over-400-words list, the missing-picture list and the link check. |
| Help pictures and clips | 856 files, 47 MB in `public/help`, made by `/help-media` and `scripts/docs/help-media.cjs` (Electron) | Read from disk at run time (`help/media.rs`: beside the program, then the repo's `public/help`). The packaging scripts and `install-local-native` copy the folder. | **Move** to `native/help/`, and change the four packaging scripts and the last fallback in `media.rs`. The pictures show the Electron UI, so they go stale as native's look drifts: a native `/help-media` harness is the real fix, and it can reuse `native/scripts/help-ab.sh`. Until then keep them. |
| Themes, menus, icons, preference tables | `src/ui/**`, `scripts/build-menu.mjs` | `goldens/shell/{themes,menus,icons}.json`, `goldens/prefs/tables.json` | **Move.** Same as the catalogue. `build-menu.mjs` goes with Electron. |
| Quill's lines, sheet and logo | `src/ui/mascot/lines.json`, `public/mascot/*` | Copied into `crates/fl-app/assets/` (bytes the same today) | **Move** the master to native and delete the copies check. `/quill` and `scripts/dialogue/*` (the round trip, `npm run dialogue:*`) point at `src/ui/mascot/lines.json`, so they need their path changed and nothing else. |
| Fonts (Nunito, Inter) | `node_modules/@fontsource-variable` | Copied into `assets/fonts/` by `assets/make-fonts.sh` | **Keep as is.** Already inside the program. |
| The 21 example drawings | `src/templates/*.ts` | `goldens/save/templates.json.gz` | **Freeze.** They are documents, so once the file is the truth, new examples are made by saving a drawing. |
| Quests (the tutorials) | `src/quests/*.ts` | `goldens/quests/{catalogue,scenes,engine,...}` | **Move.** The step texts and the checks are data already. The Electron selectors in `quests/targets.rs` can go once the steps name native places directly. |
| Remembered-answer definitions | `registerChoice` in `src/**/choices.ts` | The `choices` list inside the catalogue; the person's answers are `choices.json` in the settings folder | **Move** with the catalogue. `choices.json` itself is a user file and stays. |
| Plugin examples, script examples, feature lists | `plugins/examples/`, `src/scripts/`, `src/features` | `plugins/examples` read by the `fl-plugins` tests; `goldens/plugins/*.json` embedded | **Move** `plugins/examples/` into `native/` (100 KB). |
| Lip sync model and dictionary, stream overlay page | Already native-only | `crates/fl-lipsync/data`, `crates/fl-stream/data` | **Nothing to do.** |

### Tests and fixtures the native build reads

| What | Used by | Recommendation |
|---|---|---|
| `test/fixtures/` (876 KB: `.frameling`, gif, apng, import and brush samples) | `fl-import` and `fl-format` tests | **Move** to `native/fixtures/`. |
| `test/lipsync/fixtures/moon-slt.wav` | `fl-audio`, `fl-app` sound and lip sync tests | **Move** to `native/fixtures/`. |
| `src/**/*.css` | `shell/pointer.rs` test, "every cursor in the app has a shape" | **Delete the test**, or freeze the list of cursors it found. The one test in native that reads TypeScript's own source. |
| `build/icons`, `build/icon.svg`, `build/icon.png` | `native.yml` (Windows icon step) and `packaging/make-icons.py` | **Move** to `native/packaging/icons/`. Electron's `build/*.cjs`, `installer.nsh`, `linux/` and the `.cer` go with Electron. |
| The other ~990 vitest files (`test/**`) | Nothing in native | **Delete** with `src/`. Anything that holds a rule worth keeping (the shortcut-clash test, the help audit, the format tests) needs a Rust version before it goes: see "Before deleting" below. |

### Harnesses and scripts

| What | Recommendation |
|---|---|
| `scripts/shoot.cjs`, `scripts/a11y*.cjs`, `scripts/e2e/` (about 40 real-Electron checks), `scripts/perf/`, `scripts/ab/`, `scripts/docs/` (help media and the many `ab-*` shoot folders), `scripts/screen-shoot.cjs`, `scripts/ipc-stubs.cjs`, `scripts/linux-pen/`, `scripts/lipsync/`, `scripts/words/` | **Delete** with Electron. Two have a native job to hand over first: the **a11y** run (accessibility coverage) and the **export checks against real Godot, Photoshop and Illustrator** in `scripts/e2e/`. Native has `accesskit` on, but no audit of it yet. |
| `scripts/native/*` (A/B shooters, `render-goldens.cjs`, `text-goldens.cjs`, `header-widths.cjs`, `make-electron-fixture.cjs`) and about half of native's own 53 scripts, which start Electron for a side-by-side | **Freeze or delete.** They compare against Electron. Keep the pictures they made (`brand/ab/`), drop the scripts once the comparison is done. The Python and shell ones that only shoot native can stay. |
| `scripts/dialogue/`, `scripts/words/`, `scripts/mascot/`, `build-mascot.mjs` | **Move** the ones that edit Quill's lines or the Words box into `native/scripts/`, repointed at the new master files. |
| `scripts/install-local.mjs`, `install-plan.mjs`, `linux-integration.mjs`, `beta-check.mjs` | Electron's installer. **Delete.** `linux-integration.mjs` (desktop file, icon, mime type) is worth a read first: `install-local-native.mjs` may want its icon and `.desktop` steps. |
| `scripts/install-local-native.mjs`, `install-native-plan.mjs` | **Keep**, and rename `npm run install-local-native` to `install-local` once the Electron one is gone. |
| `scripts/gen-psnames.mjs`, `build-main.mjs`, `build-menu.mjs`, `dev.mjs`, `theme-motifs.mjs` | **Delete.** Electron's build steps. |

### Repo files and tooling

| What | Recommendation |
|---|---|
| `src/` (1,742 files, 16 MB), `public/plugin-host*.html`, `vite*.config.ts`, `vitest.config.ts`, `tsconfig.json`, `electron-builder.cjs`, `package.json` scripts, `package-lock.json`, `node_modules` | **Delete** at the end. A tiny `package.json` stays if the release scripts (`install-local-native`, the dialogue round trip) are still Node. |
| `godot/` (32 KB addon) | **Keep**, or move to `native/`: it is an export target, not Electron. |
| `plugins/` | **Move** into `native/` (see above). |
| `docs/` | See below. |
| `brand/` (685 MB, mostly A/B pictures) | **Keep** as the record of looks the user approved. Consider moving the pre-2026 material into a release asset, since it makes every clone large. |
| `.github/workflows/build.yml` | Electron tests, installers and the **draft release**. See "The release". |
| `.github/workflows/native.yml` | **Keep**, and make it the main workflow. |
| `pb-deps.json` | Board plumbing, unrelated. |

### docs/

| Doc | Recommendation |
|---|---|
| `format.md`, `artboards.md`, `symbols-tweens.md`, `effects.md`, `pixel-brush.md`, `brush-import.md`, `plugins.md`, `scripting.md`, `remote-door.md`, `mascots.md`, `colour-and-gpu.md` | **Keep.** They describe the product and the file format. Where they point at `src/...` paths, change those to the native crate and file. `format.md` is the one that matters most: old files must keep opening. |
| `architecture.md`, `testing.md` (2,194 lines, nearly all about Electron harnesses) | **Rewrite** for native. Cut `testing.md` to the cargo tests, the capture scripts and the goldens. |
| `agent-brief.md`, `docs/README.md`, `CLAUDE.md`, `README.md` | **Rewrite** (build commands, "Where things are", the display rule, the worktree rules). |
| `releasing-native.md` | **Keep**, and drop the "beside the Electron one" wording. |
| `right-panel-research.md`, `first-hour-review.md`, `interactives-clip-proposal.md` | **Keep as history**, or move to the board. |
| `docs/examples/remote-door.py` | **Keep.** It drives the remote door, which native has too. |

### The release

| What | Today | Recommendation |
|---|---|---|
| Draft release | `build.yml`'s `release` job collects the Electron files and, when the repository variable `FRAMELING_NATIVE_IN_RELEASE` is "true", the native ones as extras named `frameling-native-<version>-<platform>.<ext>`. | Move the `release` job into `native.yml`. It keeps the summary taken from the pull request, the checksums file and the draft. Then delete `build.yml`. |
| Version | `package.json` (0.0.1) for Electron, `native/Cargo.toml` (0.1.0) for native. | `native/Cargo.toml` only. |
| File names | `frameling-native-...` | Drop `native-` once Electron's files are gone, and change `app/release/update.rs` and its test (they must agree) in the same step. Until then keep it, or the updater stops finding its files. |
| The updater | Electron: `src/update/logic.ts`. Native: `app/release/update.rs`, off unless the build says `FRAMELING_UPDATES=1` (variable `FRAMELING_NATIVE_UPDATES`). | Retire Electron's by shipping one last Electron release that points people at the native one (the "update" card can say so), before the variable is turned on. |
| `npm run install-local` | Builds the Electron AppImage into `/mnt/109313D2109313D2/applications/frameling/` | Delete, and keep `install-local-native`. Update the CLAUDE.md line. |

### Carry-over from Electron's data folder

Native reads Electron's folder (`~/.config/Frameling`, `%APPDATA%\Frameling`, `~/Library/Application Support/Frameling`) once, on the first run.

| Carried over | How |
|---|---|
| Preferences, dock layout, remembered answers, quest progress | From Chromium's `Local Storage` (a LevelDB copy), by `shell/electron_import.rs` |
| Recent files | `files.json` |
| Autosave and kept copies | The same folders, read in place |
| Yours templates | `library/templates`, read in place |
| **Not carried over** | **Plugins** (`library/plugins`: native looks only in its own `plugins/`), versions and time-lapse (`library/versions`, `library/timelapse`: native has no reader), and the pen settings (Electron keeps them in Chromium's local storage as `frameling.pen.v1`; native reads its own `pen.json`, and the import doesn't copy them) |

Recommendation: **keep the carry-over for good** (it is small and costs nothing when there is no Electron folder), and **add plugins** before
retiring, since they are the one thing a person would notice missing. Its test fixture is already inside native
(`crates/fl-app/tests/fixtures/electron-userdata`), so it does not depend on `src/`.

## Before deleting anything: an order that never leaves a gap

1. **Freeze the Electron-only goldens** (`render`, `text`, `save`, the header widths). They cannot be remade afterwards.
2. **Promote the shell data to `native/data/`** (catalogue, help words, menus, themes, icons, quests, templates), as plain files with the
   Rust code reading them. Check that `cargo test` gives the same results, then stop running the generators.
3. **Move the fixtures, icons and plugin examples** into `native/`, and point the tests and `native.yml` at them.
4. **Add the Rust versions of the rules TypeScript tests hold**: the shortcut-clash test, the help audit, the every-icon and every-command
   checks. Without them a new command can clash with a key and nothing says so.
5. **Carry plugins over**, and ship a last Electron release that points at the native one.
6. **Move the release job** into `native.yml`, rename the files, switch the updater on.
7. Then delete `src/`, `test/`, `scripts/` (the Electron ones), `vite*`, `electron-builder.cjs`, `build.yml` and the rest, and rewrite
   `CLAUDE.md`, `README.md` and `docs/`.

Steps 2 and 4 are the work; the rest is moving files.
