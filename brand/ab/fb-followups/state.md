# fb-followups state: done, staged, waiting for the lead to commit

A and B pictures (before = the server's development build, after = wip/fb-followups), dark and light:
- colour-follow-eyedropper-{dark,light}.png: the eyedropper picks green into colour A; before the picked red square stayed red, after it takes it.
- colour-follow-palette-{dark,light}.png: a click in the Palette panel; same.
- fresh-start-{dark,light}.png: a fresh launch, black A, white B, Tool options panel closed.
- starting-colours-pref-{dark,light}.png: Preferences search finds Starting colours.
X (swap) already recoloured picked shapes in the Colours panel; now it is one undo step and the Palette panel's swap does it too (no picture: looks the same).

Decisions: Tool options panel starts away (panels.json startsAway); a saved layout that still matches the app's own arrangement (draw/animate/pixel, nothing moved, nothing floating) is closed once (pref toolOptionsTidied); anything arranged by hand is left. Starting pair: pref startColours (blackWhite | classic), applied at launch when no colours are remembered, on Shift+D and on "forget what is remembered". The store's own initial_ui is unchanged (frozen golden).
Tests: full suite on the server, exit 0, 2653 passed. Help goldens blessed (help/parse and help/search only).
Script: native/scripts/colour-follow-ab.sh.
