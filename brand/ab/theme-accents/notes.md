# Theme accents, and the drop-down boxes

Files here: `themes-dark.png`, `themes-light.png` (every theme, before | after, in a small app view: a picked tab, a pressed
button, a link, a focus ring, and an open drop-down with its lit row), `select-audit-dark.png`, `select-audit-light.png` (all 45
drop-downs, before | after, closed and open).

## The rule for the chosen colour and the accent

The **chosen colour** (picked tabs, tools and switches, always with dark words on it) is the house gold only where gold belongs
to the theme: the two Frameling defaults (Midnight Sketchbook, Paper & Honey), the extra-contrast pair (Lantern Night,
Sunbeam), and the themes whose own palette is that yellow (Strawberry seeds, Batwing, Retro Groove, Gumdrop Night). Every other
theme takes its chosen colour from its own palette. The **accent** (links, the lit row in a drop-down list) is a second colour
from the same palette in every theme, never the same hue as the other default theme's, and it is the colour the drop-down list
lights its row in, so it has to hold 3:1 against the list's fill and read with white or dark words on it. Gold stays for the two
defaults so Frameling still looks like Frameling the first time you open it; everywhere else a gold tab on, say, a pond, was the
house talking over the theme. The keyboard focus ring follows the chosen colour where that changed.

## Per theme (old > new, hex)

| Theme | Accent | Chosen | Why |
|---|---|---|---|
| Midnight Sketchbook (dark) | #9b7bff, kept | #ffc94a, kept | Plum night: violet is its own colour. Gold is the house default. Paper & Honey no longer shares its purple. |
| Moonlit Pond (dark) | #6cc3f2 > #5f95f0 | #ffc94a > #8fcdf5 | Blues all the way: moon-pale blue for chosen, deeper pond blue for the accent. |
| Hot Cocoa (dark) | #ff9e6d > #e58f55 | #ffc94a > #f3d9b1 | Marshmallow cream for chosen (dark brown words), caramel for the accent. |
| Lantern Night (dark) | #c2b0ff > #5fe3ff | #ffd24d, kept | Lamp yellow is the theme; a bright cyan beside it is the easiest pair to tell apart, which suits extra contrast. |
| Paper & Honey (light) | #6f4de6 > #b04f22 | #ffc94a, kept | Honey is gold; clay rust is its warm companion on paper, and no longer purple like the dark default. |
| Studio White (light) | #5b45d6 > #2457d6 | #ffc94a > #8db4ff | A clean neutral room: one cobalt, pale for chosen, full for the accent and the focus ring. |
| Strawberry Milk (light) | #c02f6c, kept | #ffc94a > #f59ab9 | Milk pink for chosen with the berry accent it already had; the ring is berry too. |
| Sunbeam (light) | #4a2fc4 > #0b4cc2 | #ffc21a, kept | Sun gold with a deep sky blue (Lantern Night's pair in the day); 4.6:1 against the gold. |
| Strawberry (light) | #c92c4b, kept | #ffd23f, kept | Strawberry red with its yellow seeds and leaf-green ring: already its own. |
| Strawberry Night (dark) | #ff7d97, kept | #ffd23f, kept | Same family, seeds stay yellow. |
| Glacier Grid (dark) | #7fe0dc, kept | #22c3d6, kept | Icy teal pair, already from its own palette. |
| Ice Camo (light) | #0d7a8c, kept | #22c3d6, kept | Same. |
| Lilac Static (dark) | #b9a3f0, kept | #c9b8e8, kept | A lilac theme, so the accent is lilac. |
| Lavender Hum (light) | #6a4fc4, kept | #bba6ea, kept | Same, deeper for the day. |
| Gumdrop Night (dark) | #66d9ef, kept | #e6db74, kept | Monokai's own lemon and sky blue. |
| Gumdrop Day (light) | #1a7f97, kept | #fd971f, kept | Monokai's tangerine and a deeper teal. |
| Batwing (dark) | #e0893f, kept | #ffc66d, kept | Darcula's lamp yellow and pumpkin orange. |
| Bat Nap (light) | #0033b3, kept | #ffc66d > #a9c4f7 | The daytime editor is white and inky blue, so chosen is a selection blue, not lamp yellow. |
| Mocha Puppy (dark) | #89b4fa, kept | #cba6f7, kept | Catppuccin mauve and blue. |
| Latte Kitten (light) | #1e66f5, kept | #cba6f7, kept | Same. |
| Retro Groove Night (dark) | #83a598, kept | #fabd2f, kept | Gruvbox yellow and aqua. |
| Retro Groove Day (light) | #076678, kept | #fabd2f, kept | Gruvbox yellow and teal. |
| Puppy Socks (dark) | #5bcefa, kept | #f5a9b8, kept | Trans blue and pink. |
| Kitty Socks (light) | #c2366e, kept | #5bcefa, kept | Same, flipped for the day. |

Eight themes changed their accent or chosen colour (Moonlit Pond, Hot Cocoa, Lantern Night, Paper & Honey, Studio White,
Strawberry Milk, Sunbeam, Bat Nap). Where the chosen colour changed, the chosen words changed with it (all under #323232 in every
channel, 7:1 or better, as the theme tests demand). The 24 accents are all different from each other, and a test now says so.
Every existing contrast check still passes (`test/ui/themes.test.ts`, 49 tests).

## Drop-downs in today's app

Before: 9 of the 45 boxes were plain grey square browser boxes (Capture view size in Preferences, the Scripts panel's two, the
Tileset one, the Clip and Flow "Plays", "Repeat" and "Then go to" ones), the rest were rounded but with different padding (0 to 6px high, 6 to 8px wide), words
that rode high in the box (up to 12px high in the Text, Font swap and Symbol ones, where the height was fixed with no vertical
padding), a 4px extra gap before the words but 5px after the arrow, and two fills (`raised` and `panel-2`).

Now, one rule in `src/renderer/theme.css`: the closed box is rounded, `panel-2` fill, `line` border (stronger on hover, the focus
colour on keyboard focus), the chevron fixed 10px from the end (the same distance the words start from the start, `--sel-px`), words
centred top to bottom, height following the box's own font size so small drop-downs in tight rows stay small. It carries an id's
weight on purpose, so no component's own select rule can leave one plain. The open list is rounded too, with rounded rows whose
words start where the closed box's do. A box too narrow for its words cuts the words under the arrow and never pushes the
arrow out.

`scripts/e2e/select-audit.cjs` now measures every closed box from its picture (corner, gap above and below the words, gap before
the words and after the arrow) and prints how many are styled and centred. Before: 36 of 45 round, many off the middle by
2 to 12px. After: **45 of 45 in dark and 45 of 45 in light**. The Tileset place also now answers the layer question that sat over it.
