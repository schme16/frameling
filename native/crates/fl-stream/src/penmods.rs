//! Every pen modifier the audience can set off (`src/penmods/catalogue.ts`), in one list. A modifier is not an edit to the drawing but
//! a setting with a timer: it lies over the pen for a while, and the strokes drawn while it is on come out a little different. Those
//! strokes are ordinary strokes, one undo step each, and they are yours and permanent. That is why every modifier reaches the drawing
//! as far as the gate is concerned, and why "Let the audience interrupt your drawing" has to be on.

use fl_pen::effect::PenEffect;
use fl_pen::settings::StabMode;

pub struct PenModDef {
    pub id: &'static str,
    pub label: &'static str,
    pub about: &'static str,
    /// The short line on the chip, so nobody wonders why the pen feels odd.
    pub feel: &'static str,
    /// How long it lasts against the streamer's "How long a dare lasts" choice (1 is as chosen).
    pub factor: f64,
    pub effect: PenEffect,
    pub keywords: &'static [&'static str],
}

/// One gate kind, so the cooldown is shared and two never start together.
pub const PEN_KIND: &str = "pen-modifier";
pub const PEN_COOLDOWN: f64 = 45_000.0;

fn fx(stabilizer: Option<f64>, stab_mode: Option<StabMode>, wobble: Option<f64>, size: Option<f64>) -> PenEffect {
    PenEffect { stabilizer, stab_mode, wobble, size }
}

pub fn pen_mods() -> Vec<PenModDef> {
    vec![
        PenModDef { id: "penmod.steady", label: "Steady hand", about: "The pen steadies itself a lot for a while, so your lines come out smooth and calm. A kind one.", feel: "Your lines come out extra smooth.", factor: 1.0, effect: fx(Some(40.0), Some(StabMode::String), None, None), keywords: &["steady", "smooth", "smoothing", "stabilizer", "stabiliser", "calm", "buff", "steady hand"] },
        PenModDef { id: "penmod.shaky", label: "Shaky hand", about: "A tremor in the pen for a while, so lines wobble as if you had had too much coffee. Only the strokes you draw while it is on.", feel: "Your lines wobble.", factor: 0.66, effect: fx(None, None, Some(1.0), None), keywords: &["shaky", "shake", "wobble", "wobbly", "tremor", "jitter", "coffee", "debuff", "shaky hand"] },
        PenModDef { id: "penmod.thin", label: "Thin brush", about: "Every line comes out about a third of the size, for a while. Your size setting is not changed.", feel: "Your lines come out thin.", factor: 1.0, effect: fx(None, None, None, Some(0.35)), keywords: &["thin", "small", "skinny", "tiny", "fine", "brush size", "smaller", "debuff"] },
        PenModDef { id: "penmod.fat", label: "Fat brush", about: "Every line comes out two and a half times the size, for a while. Your size setting is not changed.", feel: "Your lines come out fat.", factor: 1.0, effect: fx(None, None, None, Some(2.5)), keywords: &["fat", "thick", "big", "chunky", "huge", "brush size", "bigger", "marker", "debuff"] },
        PenModDef { id: "penmod.rope", label: "Long rope", about: "The pen trails a long way behind your hand, as if it were dragged on a rope. Curves come out big and swooping.", feel: "Your pen trails far behind your hand.", factor: 0.66, effect: fx(Some(100.0), Some(StabMode::String), None, None), keywords: &["rope", "lazy", "lag", "drag", "trail", "string", "lazy mouse", "swoop", "debuff"] },
    ]
}

pub fn pen_mod_by_id(id: &str) -> Option<PenModDef> {
    pen_mods().into_iter().find(|m| m.id == id)
}

/// `penmod.shaky` becomes `shaky`, for command ids.
pub fn short_id(id: &str) -> &str {
    id.strip_prefix("penmod.").unwrap_or(id)
}
