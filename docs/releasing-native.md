# Releasing the native app

The native app (the Rust one in `native/`) is built, tested and packed by GitHub Actions, beside the Electron app and never in place of
it. Until the native one matches the Electron one, Electron stays the product and these builds are a preview.

## What runs when

- **A pull request into `main`** (`.github/workflows/native.yml`): `cargo test --workspace`, then a release build and the installers
  for Linux, Windows and macOS. Each system's files are attached to the run as artifacts named `native-<system>`. Today's Electron
  build (`build.yml`) runs on the same pull request as before.
- **A merge to `main`** (`build.yml`): the Electron draft release is made as always. If the repository variable
  `FRAMELING_NATIVE_IN_RELEASE` is `true`, `build.yml` also runs `native.yml` and adds the native installers to that same draft, with a
  checksums file and a line in the notes. A native failure never holds the Electron draft back. Nothing is public until you publish the
  draft by hand.

## The two switches

Both are repository variables (Settings > Secrets and variables > Actions > Variables), off until you set them to `true`.

| Variable | What it does |
| --- | --- |
| `FRAMELING_NATIVE_IN_RELEASE` | The native installers go on the draft release as extra files. |
| `FRAMELING_NATIVE_UPDATES` | The native builds made by the workflow carry the updater (`FRAMELING_UPDATES=1` at build time). Without it the app never looks for updates, whatever the Preferences say. |

## The files

`<version>` is `version` in `native/Cargo.toml`, without a `v`. Raise it for a build that should count as new: the updater offers a
release only when its version is higher than the running app's, and reads the version from these names, not from the release's tag.

| File | What it is |
| --- | --- |
| `frameling-native-<version>-linux-x86_64.AppImage` | One file you make executable and run. The help pictures are inside it. |
| `frameling-native-<version>-linux-x86_64.tar.gz` | The program, `help/`, the licence, an icon and a launcher in a folder. |
| `frameling-native-<version>-windows-x86_64-setup.exe` | The installer. Per person, so no administrator and the updater can replace the program. |
| `frameling-native-<version>-windows-x86_64.zip` | The program, `help/` and the licence in a folder. The updater unpacks this one. |
| `frameling-native-<version>-macos-universal.dmg` | A disk image to drag `Frameling.app` out of. One build for Apple silicon and Intel, macOS 11 or later. |
| `frameling-native-<version>-macos-universal.zip` | `Frameling.app`, zipped. The updater unpacks this one. |
| `frameling-native-<version>-SHA256SUMS.txt` | A checksum for each file above, as `sha256sum` writes them. |

The updater looks for exactly these names (`app/release/update.rs`, with a test that keeps the scripts and the code agreeing), so change
them in both places together. The fonts are inside the program; the help pictures and clips sit beside it (`help/` next to the program, or
`../share/frameling/help` in an AppImage, or `Contents/Resources/help` in the Mac app).

The packing is in `native/packaging/` (`linux.sh`, `windows.sh` with `windows.nsi`, `macos.sh`, `make-icons.py`), and each script runs by
hand on its own system. The Linux one runs here: `cargo build --release -p fl-app` in `native/`, then
`native/packaging/linux.sh 0.1.0 out/`.

## What needs you

- **Windows signing** (optional): the same secrets Electron's Windows build uses, `WIN_CSC_LINK` (the certificate as base64, or an https
  address to fetch it from) and `WIN_CSC_KEY_PASSWORD`. Set, the program and the installer are signed; unset, they are not, and Windows
  shows its "unknown publisher" warning.
- **macOS signing** (optional): the Mac app is signed ad hoc, so the first open needs right-click > Open. For a real signature you would
  import a Developer ID certificate into the runner's keychain and set the repository variable `FRAMELING_MAC_SIGN_IDENTITY`; notarising
  needs an Apple ID and an app-specific password as secrets, and a `notarytool` step, which is not written yet.
- **Beta reports**: the key is never in a workflow. `FRAMELING_INGEST_KEY` (and `FRAMELING_INGEST_URL`) come only from the environment of
  a build you make yourself: `npm run install-local-native` builds an ordinary copy with no key and, when the key is in your
  environment, a beta copy with it.

## How the app updates itself

Off unless the build says so (`FRAMELING_UPDATES=1`, or a copy pointed at a test server by hand with `FRAMELING_UPDATE_URL`). A little
after it starts, and twice a day, it asks GitHub for the recent releases and takes the newest published one that has a native build newer
than itself (a draft or a pre-release is never offered). At a calm moment a small card says what is new and asks **Update now**,
**Not right now** or **Skip this one** (remembered in the Preferences file, so each version is asked about once). **Help > Check for
updates** asks again by hand and ignores a skip.

On yes it downloads the file for this system, checks its size against GitHub's and its sha256 against the checksums file, and only then
swaps it in: an AppImage or a tarball's program is renamed over the old one; on Windows the running `.exe` is renamed to `.exe.old`
first (deleted at the next start); on a Mac the new `Frameling.app` replaces the old one. The `help/` folder beside the program is
replaced too. Then **Restart now** goes through the same unsaved-changes question as closing, so work is saved first or kept in
Recover unsaved work. If the program isn't somewhere it can write beside itself (an install owned by someone else), or the release has no
build or checksums for this system, it only offers the release page.

The checksum catches a damaged or cut-short download, not a release tampered with by someone who can write to the repository (the checksums
sit beside the files). The builds are not signed yet.

## Crashes

When Frameling starts it leaves a small `running.json` in its settings folder, and takes it away when it quits properly. Finding it on
the next start means the last run ended badly, and a card in the corner says so, offers the work the autosave kept, and (in a build
that can send reports, with reports switched on) offers the crash notes: how it stopped, how long it ran, the most memory it used, and
whether the computer restarted. A bug in the window's own thread also saves the open drawing as it falls over, so the copy offered is
from that moment, not from the last autosave. The notes never hold the drawing, a name, a path or anything typed, and nothing is sent
unless you press Send after reading every word (`app/release/report.rs`, `window.rs`).
