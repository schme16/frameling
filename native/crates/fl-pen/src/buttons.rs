//! What a press with a pen means: the tip, the eraser end, or one of the two buttons on the barrel. From `src/tablet/buttons.ts`.
//!
//! The standard says the barrel button is bit 2 and a second one is bit 4, the eraser end is bit 32 and the tip is bit 1. The
//! native app's listeners give the buttons in those bits too (`app/pen/`), so a pen reads the same here as in the browser.

/// What a barrel button does while it is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarrelAction {
    None,
    Eyedropper,
    Pan,
    Eraser,
    Back,
    /// Opens the tool wheel round the pen while it is held (the app does this; a stroke is drawn as with nothing).
    ToolWheel,
    /// Opens the colour wheel round the pen while it is held (the app does this too).
    ColourWheel,
}

impl BarrelAction {
    /// The order the settings page lists them in.
    pub const ALL: [BarrelAction; 7] = [BarrelAction::Eyedropper, BarrelAction::Pan, BarrelAction::Eraser, BarrelAction::Back, BarrelAction::ToolWheel, BarrelAction::ColourWheel, BarrelAction::None];

    pub fn id(self) -> &'static str {
        match self {
            BarrelAction::None => "none",
            BarrelAction::Eyedropper => "eyedropper",
            BarrelAction::Pan => "pan",
            BarrelAction::Eraser => "eraser",
            BarrelAction::Back => "back",
            BarrelAction::ToolWheel => "wheel",
            BarrelAction::ColourWheel => "colourWheel",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            BarrelAction::Eyedropper => "Pick a colour",
            BarrelAction::Pan => "Move the page",
            BarrelAction::Eraser => "Erase",
            BarrelAction::Back => "Paint with colour B",
            BarrelAction::ToolWheel => "Open the tool wheel",
            BarrelAction::ColourWheel => "Open the colour wheel",
            BarrelAction::None => "Nothing",
        }
    }
    pub fn from_id(id: &str) -> Option<BarrelAction> {
        Self::ALL.into_iter().find(|a| a.id() == id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerType {
    Pen,
    Mouse,
    Touch,
}

impl PointerType {
    pub fn from_name(s: &str) -> PointerType {
        match s {
            "pen" => PointerType::Pen,
            "touch" => PointerType::Touch,
            _ => PointerType::Mouse,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            PointerType::Pen => "pen",
            PointerType::Mouse => "mouse",
            PointerType::Touch => "touch",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PressLike {
    pub pointer_type: PointerType,
    /// The button that changed (0 tip, 1 middle, 2 right or the first barrel button, 5 eraser).
    pub button: i32,
    /// Every button down now (1 tip, 2 first barrel button, 4 second barrel button, 32 eraser).
    pub buttons: u32,
}

/// How this system hands a pen's buttons over. Windows, macOS and the native listeners follow the standard; Chromium on Linux
/// sends the button nearest the tip as bit 4, which only the Electron app has to put right.
#[derive(Clone, Copy, Debug, Default)]
pub struct PenHost {
    pub swap_barrels: bool,
    /// The person said their two buttons come through the wrong way round, so flip whatever the system does.
    pub user_swap: bool,
}

impl PenHost {
    /// Which raw bit is the button nearest the tip: what this system does, flipped if the person said to.
    pub fn first_barrel_bit(&self) -> u32 {
        if self.swap_barrels != self.user_swap { 4 } else { 2 }
    }
}

/// The pen buttons' raw bits (2 and 4) that a press carries: the buttons held, plus the one that made the event.
pub fn barrel_bits(button: i32, buttons: u32) -> u32 {
    ((if button == 2 { 2 } else { 0 }) | (buttons & 2)) | ((if button == 1 { 4 } else { 0 }) | (buttons & 4))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct PenPress {
    /// The eraser end of the pen.
    pub eraser: bool,
    /// The barrel button nearest the tip (Wacom's "right click"), and the other one (the "middle click").
    pub barrel1: bool,
    pub barrel2: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PressExtra {
    /// The eraser end was worked out another way (see `tool.rs`) when no eraser bit came.
    pub eraser: bool,
    pub swap_barrels: Option<bool>,
}

/// Which parts of a pen are down. A barrel button held while the tip touches counts, as does one that made the press.
pub fn pen_press(e: &PressLike, extra: PressExtra, host: &PenHost) -> PenPress {
    if e.pointer_type != PointerType::Pen {
        return PenPress::default();
    }
    let bits = barrel_bits(e.button, e.buttons);
    let swap = extra.swap_barrels.unwrap_or(host.swap_barrels != host.user_swap);
    let first = if swap { 4 } else { 2 };
    PenPress { eraser: e.button == 5 || (e.buttons & 32) != 0 || extra.eraser, barrel1: bits & first != 0, barrel2: bits & (6 - first) != 0 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PenButtonSettings {
    pub eraser_end: bool,
    pub barrel1: BarrelAction,
    pub barrel2: BarrelAction,
}

/// What a pen press does: draw with the tool (or erase), pick a colour, pan, or paint with colour B.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PressMeaning {
    /// The button as the canvas should read it: 0 to draw, 1 to pan, 2 to paint with colour B.
    pub button: u8,
    /// Use the eraser for this press and go back to the tool afterwards.
    pub eraser: bool,
    /// Pick a colour instead of drawing.
    pub pick: bool,
}

pub fn meaning_of_press(e: &PressLike, s: &PenButtonSettings, eraser: bool, host: &PenHost) -> PressMeaning {
    let press = pen_press(e, PressExtra { eraser, swap_barrels: None }, host);
    let draw = PressMeaning { button: 0, eraser: false, pick: false };
    if press.eraser {
        return if s.eraser_end { PressMeaning { eraser: true, ..draw } } else { draw };
    }
    let action = if press.barrel1 {
        s.barrel1
    } else if press.barrel2 {
        s.barrel2
    } else {
        BarrelAction::None
    };
    match action {
        BarrelAction::Pan => PressMeaning { button: 1, ..draw },
        BarrelAction::Back => PressMeaning { button: 2, ..draw },
        BarrelAction::Eraser => PressMeaning { eraser: true, ..draw },
        BarrelAction::Eyedropper => PressMeaning { pick: true, ..draw },
        BarrelAction::None | BarrelAction::ToolWheel | BarrelAction::ColourWheel => draw,
    }
}
