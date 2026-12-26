# Frameling files and git

A `.frameling` is a zip, and git treats a zip as one opaque lump: it can't show what changed in it, it stops at every
drawing two people touched, every save used to look like a change, and one new stroke costs nearly the whole file again
in the repository. Four things put that right. They are measured in the board doc `git-friendly-files`.

| | What it gives | Where |
|---|---|---|
| A save that changes nothing leaves the file the same | `git status` is quiet until you really change the drawing | [format.md](format.md), "A save that changes nothing leaves the file the same" |
| `frameling --git-text <file>` | `git diff`, `git log -p` and `git show` say what changed: a line for each layer, frame and shape | `fl-format/src/git/text.rs` |
| `frameling --git-merge <base> <ours> <theirs> [name]` | `git merge` joins two people's edits to one drawing | `fl-format/src/git/join.rs`, `plan.rs`, `keep.rs` |
| `frameling --git-clean`, `frameling --git-smudge` | git keeps a small edit small, and the file on disk stays the file you saved | `fl-format/src/git/store.rs` |

None of them opens a window (`fl-app/src/app/files/git_cli.rs`, called first thing in `main.rs`).

## Setting a folder up

**File > Set this folder up for git** (`file.gitSetUp`, `fl-app/src/app/files/git_setup.rs`) does it for the git folder
the open drawing is saved in: it writes the lines below into the folder's own git settings, pointing at the Frameling
that is running (the AppImage itself when it is one), and puts the `.gitattributes` line in. The help topic is
`frameling-and-git`.

- **It is offered once.** The first time a drawing is opened or saved in a git folder that isn't set up, the `git.setUp`
  question asks. A remembered yes sets up every such folder from then on and says so; a remembered no never asks again.
  Nothing is offered while a script drives the app (`--shot`, `--cmd-file`, a pen script), and `help-media/shoot.py`
  answers it up front.
- **A set-up that points at a Frameling that has gone is pointed at this one**, with a message. One that points at
  another Frameling that is still there is left alone.
- **`.gitattributes` is only added to.** A plain `*.frameling binary` line is replaced where it stood; a line that
  already names `diff=frameling` or `merge=frameling` is kept as the folder wrote it (so a folder can leave the filter
  out); a line that sends drawings through another filter (Git LFS) is left alone and the command says why it can't run.
- **Looking at a folder runs `git`**, so it happens on a thread of its own, when the drawing in front changes and after
  a save.
- **Undo steps kept in the file go into git with it.** The first save that keeps them in a git folder says so once, with
  **Change**; the folder remembers it was told (`frameling.saidundosteps` in its own git settings).

Straight after a set-up with the filter, git lists drawings that were committed before as changed: their contents are
the same, git is about to keep them unsqueezed. One commit settles it.

This repository's own line is `*.frameling diff=frameling -merge -text`: the diff view only. Its drawings are frozen
test answers, so a merge must never write one again, and the filter would have every checkout without the settings
(the build machines) reading them in git's form.

### By hand

```bash
git config diff.frameling.textconv '"/path/to/frameling" --git-text'
git config diff.frameling.cachetextconv true
git config merge.frameling.name 'Frameling drawings'
git config merge.frameling.driver '"/path/to/frameling" --git-merge %O %A %B %P'
git config filter.frameling.clean '"/path/to/frameling" --git-clean'
git config filter.frameling.smudge '"/path/to/frameling" --git-smudge'
echo '*.frameling diff=frameling merge=frameling filter=frameling -text' >> .gitattributes
```

The `.gitattributes` line is shared with everyone who clones; the `git config` lines are each person's own, because git
never runs a program a repository asks for without being told to.

## The text view

The manifest's name, file version and the Frameling that saved it (not the time: a time is not a change to the drawing),
then `doc.json` with a line for each part four levels down, so every layer, frame and shape has a line of its own, and a
symbol's layers and frames too. Lists of plain numbers (a line's points, a tile map's cells) stay on one line. No commas
at the ends of lines, so a new stroke is one new line and nothing else. Then each picture and sound by name, size and a
fingerprint (FNV-1a). The undo steps and the little picture are left out: they change with every save.

It is for reading. Nothing reads it back.

## The join

Both versions are opened the normal way (so an old file is brought up to date first, and pixels are compared as pixels),
joined, written, read back and written again. Whatever comes out has been through the normal reader.

What only one version changed is taken from that version. It is decided thing by thing, by id:

| Thing | How it is joined |
|---|---|
| The document's settings, a layer's, a frame's, a symbol's | Field by field. |
| Lists of things with ids (layers, frames, shapes, swatches, clips, markers, notes, sounds, tiles by `key`) | Thing by thing. What one side added goes in after the thing it followed there; where both added in the same place, ours comes first. The order is ours unless only theirs moved things. |
| A vector drawing | Shape by shape. A shape both changed is joined when they changed different things about it (one moved it, one recoloured it). |
| A pixel drawing | One thing, with its pixels. It is not joined dot by dot. |
| A tile map | Cell by cell, when it is the same size on both sides. |
| A sound, a reference picture | The bytes, from the side that changed them. |
| A thing one side deleted | Gone, unless the other side changed it (or, for a frame or a layer, drew on it): then it is kept. |

## When both changed the same thing

Nothing is lost and no conflict markers are ever written.

- **The same shape two ways, the same frame painted twice, the same tile map cell set twice:** ours stays in place. Theirs
  goes on a hidden layer just above, named after the layer with `(other version)`, on the same frames. For a vector
  drawing that layer holds only the shapes that clashed.
- **Two frames put in the same place on a layer:** ours stay as they were; the frames theirs added or moved go on the
  `(other version)` layer.
- **A drawing no frame shows (a tile's picture):** theirs goes on a hidden layer called `Other version`, a frame each.
- **A setting (a name, a colour, the speed), or the order of a list:** ours is kept.

Each of these leaves a note on the canvas (the Notes tool's kind, from "Frameling"), on the frame it happened on, and
a line on the terminal. The command then exits 1, so git calls the file conflicted until it is added: open it in
Frameling, show the other layer, keep what you want, delete that layer, save, `git add`.

Exit codes: 0 for a clean join, 1 when there is something to look at or the join could not be done (ours is then left as
it was), 2 for something wrong with the command.

## What git keeps

A `.frameling` is a zip whose words (the manifest, the document, the undo steps) are squeezed. Squeezed bytes change all
over when one stroke changes, so git has to keep nearly the whole document again for each small edit. With the filter,
what goes into git is the same zip with nothing squeezed (`--git-clean`): it changes only where the drawing did, and
git's own packing keeps the difference. What comes out at checkout is squeezed again exactly as Frameling saves it
(`--git-smudge`), so the file on disk is the file that was saved, byte for byte.

- Both forms are real `.frameling` files. Someone who clones without the filter set up gets the unsqueezed ones, which
  open as usual and are only bigger on disk.
- Nothing is left out: the little picture and any undo steps go in and come out.
- What is not a drawing is passed through untouched.
- A file from an older Frameling (another writer's squeezing) comes out squeezed our way the first time, and is steady
  from then on.
- Git hands a merge the form it keeps, so `--git-merge` writes its answer in the form ours came in.
- The zip's entries are in the order and with the time the file had (`stored_by_name` in `save.rs` is the one rule for
  what the writer squeezes, held to the writer by a test).

What it buys and costs (the release build, 24 Dec 2026, a machine busy with another build; medians of 7):

| | One more stroke kept as | `git add` | Checkout | First commit |
|---|---|---|---|---|
| The walk cycle, without | 16,530 bytes | | | |
| The walk cycle, with the filter | 1,019 bytes | | | |
| A long clip (1.3 MB), without | | 8 ms | 4 ms | 1.34 MB |
| A long clip, with the filter | | 99 ms | 59 ms | 1.35 MB |
| A painted file (2.7 MB), without | | 15 ms | 8 ms | 1.31 MB |
| A painted file, with the filter | | 39 ms | 17 ms | 1.31 MB |
| 40 layers x 240 keys (6.7 MB), without | | 32 ms | 19 ms | 6.69 MB |
| 40 layers x 240 keys, with the filter | | 153 ms | 247 ms | 6.74 MB |

A painted frame still costs most of its picture again: a PNG is squeezed inside itself, and the filter does not open
pictures. `--git-text` took 135 ms, 6 ms and 0.9 s on those three files, and a `--git-merge` 1.0 s, 1.8 s and 5.6 s (it
opens three files, joins them, and writes and reads the result to be sure of it).

## What a join does not carry

The undo steps kept in a file (they belong to one version's history) and theirs' little preview picture (ours is kept
until the next save).

## Tests

`fl-format/tests/git_join.rs` joins real files every way above and opens each result with nothing to mend.
`fl-format/tests/git_store.rs` takes every sample file into git's form and out again, byte for byte.
`fl-app/tests/git_files.rs` runs real `git diff`, `git merge` and the filter with the built program, in a folder with a
space in its name. The list planner has its own in `fl-format/src/git/plan.rs`.
