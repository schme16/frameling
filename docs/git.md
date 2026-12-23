# Frameling files and git

A `.frameling` is a zip, and git treats a zip as one opaque lump: it can't show what changed in it, it stops at every
drawing two people touched, and every save used to look like a change. Three things put that right. They are measured in
the board doc `git-friendly-files`.

| | What it gives | Where |
|---|---|---|
| A save that changes nothing leaves the file the same | `git status` is quiet until you really change the drawing | [format.md](format.md), "A save that changes nothing leaves the file the same" |
| `frameling --git-text <file>` | `git diff`, `git log -p` and `git show` say what changed: a line for each layer, frame and shape | `fl-format/src/git/text.rs` |
| `frameling --git-merge <base> <ours> <theirs> [name]` | `git merge` joins two people's edits to one drawing | `fl-format/src/git/join.rs`, `plan.rs`, `keep.rs` |

Neither command opens a window (`fl-app/src/app/files/git_cli.rs`, called first thing in `main.rs`).

## Setting a folder up by hand

```bash
git config diff.frameling.textconv '"/path/to/frameling" --git-text'
git config diff.frameling.cachetextconv true
git config merge.frameling.name 'Frameling drawings'
git config merge.frameling.driver '"/path/to/frameling" --git-merge %O %A %B %P'
echo '*.frameling diff=frameling merge=frameling' >> .gitattributes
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

## What a join does not carry

The undo steps kept in a file (they belong to one version's history) and theirs' little preview picture (ours is kept
until the next save).

## Tests

`fl-format/tests/git_join.rs` joins real files every way above and opens each result with nothing to mend.
`fl-app/tests/git_files.rs` runs real `git diff` and `git merge` with the built program, in a folder with a space in its
name. The list planner has its own in `fl-format/src/git/plan.rs`.
