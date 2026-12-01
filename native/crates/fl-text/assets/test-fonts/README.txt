Two small colour fonts for the tests and the Electron | native pictures of colour text (COLR and CPAL tables), from Skia's test
resources (BSD 3-clause, Google): emoji-colr.ttf is "Emoji COLR" (version 0: layers of flat colour; U+2662 and U+1F600) and
colr-v1-test-glyphs.ttf is "COLRv1 Static Test Glyphs" (version 1: gradients, transforms and mixing; U+F0100 and up).
FRAMELING_FONT_FILES=<path>:<path> makes the native app (and the tests that ask) know them by their own family names.
