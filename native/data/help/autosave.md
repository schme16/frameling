Every minute, if you have unsaved changes, Frameling tucks a copy of your work away in its own private folder.

It **never touches your own file**. It's only a safety net. The copy holds your recent undo steps too (the same amount a saved file can keep), so a restored drawing still has its history.

## Getting your work back

If Frameling closes unexpectedly (a power cut, a crash), the next time you start it the welcome sheet's first card
says **Your unsaved work from today at 22:50** (with your own time). If the welcome sheet is turned off, a message at
the bottom asks instead.

Press **Restore** and you're back where you were, **Undo** and the **History** panel included, so you can step back through the work you did before it closed. **Not now** leaves it in Recover unsaved work. The drawing comes back marked as unsaved, so press **Ctrl+S** to keep it.

Frameling only offers this when the safety copy is newer than your saved file.

## Changed your mind? Recover unsaved work

When you choose **Don't save**, Frameling doesn't throw the work away. It keeps a copy for **7 days**. To get it back, open **File > Recover unsaved work...** (or search for it in the command palette).

The list shows each kept drawing with a small picture, its name and when it was last changed. Press **Open** and it comes back as unsaved work, so **Save** asks where to put it. **Delete** removes a kept copy straight away. Copies older than 7 days are cleared out each time Frameling starts.

A copy left behind by a crash is kept in the same list, even if you press **Not now**.

## Good to know

- Saving the drawing clears its kept copies, because your file is up to date.
- There's one live safety copy at a time (the latest drawing you worked on). Kept copies are one per drawing, the newest.
- None of this ever touches your own file.