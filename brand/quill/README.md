# brand/quill (historical)

This is the generator Quill was first drawn with: ascii part grids (`quill-frames.mjs`, `quill-icons.mjs`) composed
into poses by `build.mjs`. **It is no longer the source.** The mascot now lives in `brand/mascot/mascot.frameling`
and `brand/mascot/mascot-icon.frameling`, edited in Frameling and built with `npm run build:mascot` (see the main
README, "Editing the mascot").

`build.mjs` no longer writes into the app. It writes its sheet to `b/quill.png` + `b/quill.json` and its icon grids
to `icons/`, which is what a one-time converter (since removed) made the first `mascot.frameling` from. The old `test/io/mascot-source.test.ts` (git history at `36ea6fc3`)
checked the `.frameling` files still built to exactly these pictures, but only while they were unedited. Today
`npm run build:mascot -- check` is the check that matters: it says how the built files differ from the committed ones.
