//! Shortcut sets (`src/ui/keymapSets.ts`): the keys people already know from other tools, laid over Frameling's own
//! defaults. A set only lists the commands it changes. See `keys::set_base_keys` for how the rest is settled.

pub struct KeymapSet {
    pub id: &'static str,
    pub label: &'static str,
    /// One line under the picker.
    pub blurb: &'static str,
    /// Command id and its shortcuts in this set. An empty list takes the shortcut away.
    pub keys: &'static [(&'static str, &'static [&'static str])],
}

impl KeymapSet {
    /// The shortcuts this set gives a command, or `None` when the set leaves it alone.
    pub fn keys_for(&self, command_id: &str) -> Option<&'static [&'static str]> {
        self.keys.iter().find(|(id, _)| *id == command_id).map(|(_, k)| *k)
    }
}

pub const DEFAULT_KEYMAP_SET: &str = "frameling";

pub static KEYMAP_SETS: &[KeymapSet] = &[
    KeymapSet {
        id: "frameling",
        label: "Frameling",
        blurb: "Frameling's own keys. Good if you're new to animation tools.",
        keys: &[],
    },
    KeymapSet {
        id: "flash",
        label: "Familiar from Flash / Animate",
        blurb: "F5 adds a frame, F6 a key with a copy, F7 an empty key, and the tool letters you remember.",
        keys: &[
            ("timeline.insertFrame", &["F5", "="]),
            ("timeline.removeFrame", &["Shift+F5", "-"]),
            ("timeline.duplicateKey", &["F6"]),
            ("timeline.newKey", &["F7"]),
            ("timeline.clearKey", &["Shift+F6"]),
            ("tools.pencil", &["y"]),
            ("tools.line", &["n"]),
            ("tools.fill", &["k"]),
            ("tools.bone", &["m"]),
            ("select.lasso", &["l"]),
            ("symbols.edit", &["Mod+E"]),
            ("symbols.exit", &["Shift+F9"]),
            ("file.export", &["Mod+Alt+Shift+S"]),
            ("document.settings", &["Mod+J"]),
            ("view.fit", &["Mod+2", "Mod+0"]),
            ("view.rulers", &["Mod+Alt+Shift+R"]),
            ("edit.redo", &["Mod+Y", "Mod+Shift+Z"]),
            ("arrange.forward", &["Mod+ArrowUp", "Mod+]"]),
            ("arrange.backward", &["Mod+ArrowDown", "Mod+["]),
            ("arrange.front", &["Mod+Shift+ArrowUp", "Mod+Shift+]"]),
            ("arrange.back", &["Mod+Shift+ArrowDown", "Mod+Shift+["]),
        ],
    },
    KeymapSet {
        id: "pixel",
        label: "Aseprite keys",
        blurb: "The keys Aseprite artists know: B pencil, U rectangle, M and Q select, X swaps colours, + and - change the brush, [ and ] step the palette, 1 to 6 zoom, Tab hides the panels, Alt+N adds a frame, Alt+arrows step frames.",
        keys: &[
            ("tools.pencil", &["b"]),
            ("tools.brush", &["p"]),
            ("tools.rect", &["u", "r"]),
            ("tools.ellipse", &["Shift+U", "o"]),
            ("tools.polygon", &["Shift+D"]),
            ("tools.star", &["Shift+P"]),
            ("tools.pen", &["Shift+Alt+P"]),
            ("tools.shape-builder", &["Shift+Alt+N"]),
            ("tools.pixel-select", &["m", "v"]),
            ("select.lasso", &["q"]),
            ("tools.transform", &["Shift+Q"]),
            ("pixel.mirror", &["Shift+Alt+M"]),
            ("rig.mirrorPose", &["Mod+Alt+M"]),
            ("colors.swap", &["x"]),
            ("colors.toggleWell", &["Shift+X"]),
            ("colors.reset", &["Shift+Alt+D"]),
            ("pixel.previousColor", &["["]),
            ("pixel.nextColor", &["]"]),
            ("pixel.sizeUp", &["+", "="]),
            ("pixel.sizeDown", &["-"]),
            ("pixel.zoom1", &["1"]),
            ("pixel.zoom2", &["2"]),
            ("pixel.zoom3", &["3"]),
            ("pixel.zoom4", &["4"]),
            ("pixel.zoom5", &["5"]),
            ("pixel.zoom6", &["6"]),
            ("timeline.prevFrame", &["Alt+ArrowLeft", ","]),
            ("timeline.nextFrame", &["Alt+ArrowRight", "."]),
            ("timeline.duplicateKey", &["Alt+N", "Alt+D", "d"]),
            ("timeline.newKey", &["Alt+B", "n"]),
            ("timeline.insertFrame", &["Alt+M"]),
            ("timeline.removeFrame", &["Alt+C"]),
            ("timeline.toggleOnion", &["F3", "Shift+O"]),
            ("layers.addPixel", &["Shift+N"]),
            ("layers.duplicate", &["Mod+J"]),
            ("select.none", &["Mod+D", "Escape"]),
            ("edit.duplicate", &["Mod+Alt+D"]),
            ("pixel.flipH", &["Shift+H"]),
            ("pixel.flipV", &["Shift+V"]),
            ("tiles.flipX", &["Mod+Shift+H"]),
            ("tiles.flipY", &["Mod+Shift+V"]),
            ("view.pixelGrid", &["Mod+Shift+'"]),
            ("view.fit", &["Mod+0"]),
            ("view.hidePanels", &["Tab", "Mod+\\"]),
            ("document.settings", &["c", "Mod+Alt+C"]),
            ("file.exportAgain", &["Mod+Shift+X", "Mod+Shift+E"]),
        ],
    },
];

/// The set with this id, or the first (Frameling's own) when there is none.
pub fn keymap_set(id: Option<&str>) -> &'static KeymapSet {
    KEYMAP_SETS.iter().find(|s| Some(s.id) == id).unwrap_or(&KEYMAP_SETS[0])
}

pub fn is_keymap_set(id: &str) -> bool {
    KEYMAP_SETS.iter().any(|s| s.id == id)
}
