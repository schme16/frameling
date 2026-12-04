//! How a clip chip is drawn in the clips lane (`src/timeline/clipLayout.ts`). A chip is never wider than its frames, so
//! neighbours never overlap. Short ones give up their name first, then their icon.

/// Room the name needs, with the way-it-plays icons.
pub const CHIP_FULL_W: f64 = 44.0;
/// Room one icon needs. Narrower than this is a plain coloured bar.
pub const CHIP_ICON_W: f64 = 22.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChipMode {
    Full,
    Icon,
    Bar,
}

impl ChipMode {
    pub fn name(self) -> &'static str {
        match self {
            ChipMode::Full => "full",
            ChipMode::Icon => "icon",
            ChipMode::Bar => "bar",
        }
    }
}

pub fn chip_mode(width: f64) -> ChipMode {
    if width >= CHIP_FULL_W {
        ChipMode::Full
    } else if width >= CHIP_ICON_W {
        ChipMode::Icon
    } else {
        ChipMode::Bar
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChipBox {
    pub left: f64,
    pub width: f64,
    pub mode: ChipMode,
    /// Width of each resize edge. 0 on a bar.
    pub edge: f64,
}

/// Where one clip's chip goes: exactly over its own frames, with a one pixel gap each side.
pub fn chip_box(start: f64, end: f64, cw: f64) -> ChipBox {
    let width = 2.0f64.max((end - start + 1.0) * cw - 2.0);
    let mode = chip_mode(width);
    ChipBox { left: start * cw + 1.0, width, mode, edge: match mode { ChipMode::Full => 6.0, ChipMode::Icon => 4.0, ChipMode::Bar => 0.0 } }
}
