Keep your drawings in **git** (the tool programmers use to keep every version of a project) and Frameling makes them behave like the rest of the project, not like a lump git can't read.

**Set a folder up**
1. Save your drawing somewhere inside the git folder.
2. Pick **File > Set this folder up for git**.

The first time you open or save a drawing in a git folder that isn't set up, Frameling offers to do it. It remembers your answer, and **Preferences > Behaviour** changes it.

**What you get**
- **`git diff` says what changed.** A drawing is shown as text, one thing to a line, so a new stroke is one new line.
- **A merge joins both people's work.** If you added a layer and a friend redrew frame 12, the joined drawing has both.
- **Small edits stay small.** One more stroke adds about 1 KB to the folder's history, where it used to add 16 KB.

**When two people change the same thing**
Frameling never leaves a broken file. Yours stays where it was, and theirs goes on a hidden layer just above it, named **(other version)**, with a note on the canvas saying what happened. Show the layer, keep what you want, delete the rest, then `git add` the drawing.

**What it changes**
One line in the folder's `.gitattributes`, and a few of the folder's own git settings, which point at this Frameling. Your drawings aren't touched, and the file on your disk is always exactly the one you saved.

**Good to know**
- Commit `.gitattributes`. Everyone else who works in the folder runs the command once too, because git keeps those settings on each computer.
- Straight after, git may list the drawings already in the folder as changed. Nothing in them is different: git is keeping them a new way. Commit them once.
- If Frameling moves (a new install somewhere else), it points the folder at itself the next time you open a drawing there, and says so.
- A painted frame still costs most of its picture each time it changes. Line drawings are where git saves the most.
- A joined drawing starts with no Undo steps.
- If your Undo steps are saved in the file, they go into git too, and anything you drew and took out can be found there. See [Saving and opening](help:saving-and-opening).
- Using Git LFS for drawings? Frameling leaves that set-up alone.
- Frameling keeps [versions](help:version-history) of its own as well, no git needed.
