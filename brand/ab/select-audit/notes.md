# Drop-down audit: before (old list) | after (themed list)

`select-audit-dark.png` and `select-audit-light.png`: one row per drop-down, 45 of them over 26 places (every file with a `<select>`
but the Stream board, which is its own page and has no theme.css, and four places that couldn't be reached, see the end). Left pair:
closed, before then after. Right pair: open, before then after. Made by `scripts/e2e/select-audit.cjs` and
`scripts/e2e/select-audit-sheet.py` (see docs/testing.md).

## Found and fixed

1. **Escape in an open list closed the dialog or panel behind it too.** The themed list is part of the page, so the key also reached the
   Modal, the dock popups and the canvas (which deselects). One capture-phase rule in `src/ui/selectFit.ts` keeps Escape for the list while one is open.
2. **The arrows, Enter and letters in an open list drove the app.** The key lands on an answer (OPTION), which the shortcut code didn't
   count as a place where you type, so Down nudged the picked shape and Enter ran commands, and the list never moved (seen in the Text
   panel and Scripts). `isTypingTarget` (src/ui/keyboard.ts) and the canvas's `isTyping` now include OPTION and OPTGROUP.
3. **A closed drop-down opened its list on an arrow key** instead of stepping through its answers. It steps again (and fires one change per step).
4. **Tab out of an open list** closed it without taking the lit answer and left the keyboard on the box. It takes the lit answer and goes to the next control in one Tab, as before.
5. **Plain (unstyled) drop-downs came out rounded, see-through and 6px taller** (Preferences > Streaming, Scripts, Clip, Flow, Tileset). They keep the old
   square grey box, one line high, in both themes.
6. **Narrow boxes broke their rows.** The fitted minimum width beat `width: 100%`, `max-width` and `min-width: 0`, so a drop-down in a narrow
   column pushed past its field (Symbol and motion overlapped Draw inside; Save as template's Licence grew a sideways scroll; Rig's bone pickers ignored their 55% cap), and a
   rule that said `min-width: 0` dropped the fitted width altogether (the Flow checks changed size with the answer picked). Those rules now say what they mean next to the fitted
   width (rig, tpl-save, sy-select, dab-select, tiles, flow, scripts, Behaviour's 220px cap).
7. **Words longer than the box ran under the arrow, or wrapped to a second line** (Frame order in the picture import went two lines tall). They stay on one
   line and are cut at the arrow, as the old box did.
8. **The arrow sat 4px too far out in plain boxes.** It now sits the same distance in whatever padding the box has (`--pad-end`).
9. **The list opened on whichever side had more room**, so a box in the middle of the window opened upwards. It opens below and goes up only when it has to.
10. **The list was only as wide as the box**, wrapping group headings such as "Comes with Frameling (looks the same everywhere)" in the font pickers. It is as wide as its longest answer, never narrower than the box.

## Still different

- The open list is drawn in the page, so it has no focus ring on the box while open, and a tooltip can show over it (the Text panel's Order list).
- Plain boxes are within 1px of the old ones (the width is measured from the words).
- The disabled look of a plain box is an opacity of 0.6, not the browser's own grey.

## Not shot

Particles (the symbol picker needs a document with symbols and a particle picked), the Lip sync panel (Mouth layer needs two mouths), a plugin's shape
settings (needs a placed plugin shape; the markup is the same as the plugin panel and export dialog, both shot), the pixel brush's Colour changes
(hidden behind a fold this run couldn't open), Tileset's picture is dimmed by a dialog the setup opens (its numbers are compared and match). The Stream board's
drop-downs are on its own page, which never loaded theme.css, so they are unchanged.
