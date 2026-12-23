# Frameling docs

Start with `../native/README.md` (which crate holds what) and `architecture.md`. Tasks, questions, looks and known gaps are on the project board (project `frameling`).

| Doc | What it is |
|---|---|
| [agent-brief.md](agent-brief.md) | The shared brief given to every build agent. |
| [architecture.md](architecture.md) | How the native app is put together: the data it is built from, the crates, the frame loop, and where to add a command or a help topic. |
| [format.md](format.md) | The `.frameling` document format, every type and field, how files are checked and repaired, compatibility rules, the `.flplay` package and the plugin manifest. |
| [git.md](git.md) | Frameling files in git: the steady save, the text view for `git diff`, how `git merge` joins two versions of a drawing and what happens when both changed the same thing. |
| [testing.md](testing.md) | The tests, the help audit and shortcut-clash check, the goldens, the capture and measuring scripts, and CI. |
| [pixel-brush.md](pixel-brush.md) | The pixel brush engine: what a brush is made of (tip, spacing, scatter, grain, dual tip, dynamics routes, colour, wet), the maths, the file shape, and where a brush file from Photoshop, Krita, GIMP or Procreate lands. Read before writing an importer. |
| [brush-import.md](brush-import.md) | Brush files from GIMP and Photoshop: which formats are read and from what, the rules every reader follows (untrusted input, `cleanDab`, say what was lost), the mapping, and what is doubtful. |
| [mascots.md](mascots.md) | What a mascot is, the clip contract every mascot must keep, how to add one, and how the choice works. |
| [colour-and-gpu.md](colour-and-gpu.md) | Why the colour profile is pinned to sRGB and what that costs on a wide screen, the harnesses' two engine modes (software, the real card), the silent fall back, and what was and wasn't checked in the framebuffer path. |
| [plugins.md](plugins.md) | The plugin API, the sandbox and the threat model. |
| [scripting.md](scripting.md) | Scripts: JavaScript run from a panel, on the plugin engine. One run is one Undo step, what a script can and can't reach, and who may run what. |
| [remote-door.md](remote-door.md) | The remote door: another program on this computer drives Frameling, off until switched on, behind a key. What it reaches, what it can't, and why. |
| [effects.md](effects.md) | Blend modes, effects, clipping, masks, folders, particles, text and the layered exports: design and how they're built. |
| [symbols-tweens.md](symbols-tweens.md) | Symbols, classic and shape tweens, camera and clip flow: design and how they're built. |
| [releasing-native.md](releasing-native.md) | The native app's CI, installers and file names, the two switches (installers on the release, the updater), what needs a certificate or secret, how it updates itself, and what a crash leaves. |
| [artboards.md](artboards.md) | Several named canvases in one document: format, behaviour and export. |
| [right-panel-research.md](right-panel-research.md) | Research behind the right side's Properties, rail and tabs. |
| [first-hour-review.md](first-hour-review.md) | A new person's first hour in the built app, what went wrong and what changed. |

Elsewhere: `README.md` (front page and commands), `native/README.md` (the crates), `native/plugins/examples/` (two
example plugins). `retire-electron-audit.md` is the plan the Electron app was retired by, kept as history.
