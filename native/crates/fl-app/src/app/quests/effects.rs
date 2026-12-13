//! What a step does to the app for the person: its own set-up when it begins (`enter`), and what "Show me how" does (`show`). The ones that only
//! change what the window shows (the tool in hand, the frame, a panel, the colours) are here; the ones that edit the drawing are in `runtime.rs`.

/// One small change to the app.
#[derive(Clone, Debug, PartialEq)]
pub enum Eff {
    Tool(&'static str),
    Frame(f64),
    /// The last frame of the drawing.
    LastFrame,
    OnionOn,
    Panel(&'static str),
    /// Colours A and B, with A on.
    Colours(&'static str, &'static str),
    /// Colour A is the box that changes.
    WellA,
    /// Start from a colour that shows on white paper, when A is white, none or the usual dark ink.
    VisibleA,
    PickLayer(&'static str),
    PickCamera,
    ShadeLighter(bool),
    NextGap,
    Mirror(&'static str),
    /// The frame the bouncing ball squashes on.
    SquashFrame,
    /// Load the Bouncing ball example.
    LoadBouncingBall,
    /// Draw a hand-drawn looking ball on this frame, slid along by this much.
    DrawBall(f64),
    /// Slide everything on this drawing along a little.
    Nudge(f64),
    // The ones that change the pixels, the way the pixel tools do (`demos.rs`).
    PixelRing,
    PixelBlob,
    PixelBack,
    PixelTweak,
    PixelShade,
    /// A wave right across the tile that lines up with itself where it wraps.
    TileWave,
    /// Click the paint bucket in the middle of the first closed outline (or the page).
    Bucket,
    /// Open the tile you paint with (the first one when none is picked) on the canvas, ready to draw.
    TileOpen,
    /// Pick the tile you paint with (the first one when none is picked), so the brush has something.
    TilePick,
    /// A row of the picked tile along the bottom of the map.
    TileStamp,
    /// Press a command of the app's own.
    Command(&'static str),
    /// The export window, with this format picked.
    OpenExport(&'static str),
    /// The New drawing sheet, on its examples (unless the example is open already).
    OpenExamples,
    /// The playhead goes along the first few frames, a step at a time.
    Scrub,
    /// Start counting the frames the preview plays from nothing, and count a good watch of them at once.
    PreviewReset,
    PreviewWatch,
    // The look of a layer.
    GlowSize,
    LightAdd,
    GlowFlicker,
}

const PENCIL: Eff = Eff::Colours("#ff6f91", "#ffc94a");

/// A step's own set-up, before the app takes its snapshot of how things stand.
pub fn enter(quest: &str, step: &str) -> Vec<Eff> {
    match (quest, step) {
        ("first-animation", "draw") => vec![Eff::Tool("brush")],
        ("first-animation", "change") | ("pixel-pal", "change") => vec![Eff::OnionOn],
        ("fill-it-in", "shape") => vec![Eff::Tool("brush")],
        ("fill-it-in", "fill") => vec![Eff::WellA, Eff::VisibleA],
        ("pixel-pal", "draw") => vec![Eff::Tool("brush")],
        ("pixel-pal", "preview") => vec![Eff::Panel("preview"), Eff::PreviewReset],
        ("bouncing-ball", "open") => vec![Eff::OpenExamples],
        ("shade-and-shine", "outline") => vec![Eff::Tool("pencil"), Eff::Colours("#1d1b26", "#4f9a45")],
        ("shade-and-shine", "fill") => vec![Eff::Tool("fill"), Eff::Colours("#4f9a45", "#1d1b26")],
        ("shade-and-shine", "edge") => vec![Eff::Colours("#1d1b26", "#4f9a45")],
        ("shade-and-shine", "shade") => vec![Eff::Tool("shade"), Eff::ShadeLighter(false)],
        ("shade-and-shine", "shine") => vec![Eff::ShadeLighter(true)],
        ("tiles", "make") => vec![Eff::Panel("tileset")],
        ("tiles", "stamp") => vec![Eff::TilePick],
        ("first-tween", "draw") => vec![Eff::Tool("brush"), Eff::Frame(0.0)],
        ("first-tween", "tween") => vec![Eff::Frame(0.0)],
        ("first-tween", "ease") => vec![Eff::Panel("symbol-props"), Eff::Frame(0.0)],
        ("bones-and-pose", "add") => vec![Eff::Panel("rig")],
        ("bones-and-pose", "pose") => vec![Eff::Tool("pose")],
        ("make-it-glow", "glow") => vec![Eff::PickLayer("Lantern"), Eff::Panel("effects")],
        ("make-it-glow", "blend") => vec![Eff::PickLayer("Light")],
        ("make-it-glow", "flicker") => vec![Eff::PickLayer("Lantern"), Eff::Frame(0.0)],
        ("particle-party", "add") => vec![Eff::Panel("particles"), Eff::Frame(0.0)],
        ("say-it-with-text", "type") => vec![Eff::Tool("text"), Eff::Frame(0.0)],
        ("say-it-with-text", "animate") => vec![Eff::Tool("select"), Eff::Panel("text")],
        ("say-it-with-text", "play") => vec![Eff::Frame(0.0)],
        ("camera-move", "add") => vec![Eff::Panel("camera")],
        ("camera-move", "move") => vec![Eff::PickCamera, Eff::LastFrame, Eff::Tool("camera")],
        ("camera-move", "glide") => vec![Eff::PickCamera, Eff::Frame(0.0)],
        ("camera-move", "play") => vec![Eff::Frame(0.0)],
        ("one-tiny-picture", "draw") | ("board-by-board", "one") | ("cast-on-a-sheet", "hero") => vec![Eff::Tool("pencil"), PENCIL],
        ("turn-the-page", "turn") => vec![Eff::Tool("brush")],
        // Every step of Go live is on the Streaming page, so it is brought up and the ring goes round the next thing.
        ("go-live", _) => vec![Eff::Command("streamdoor.settings")],
        _ => Vec::new(),
    }
}

/// "Show me how" for the steps whose way is something the app does itself, not a command.
pub fn show(quest: &str, step: &str) -> Vec<Eff> {
    match (quest, step) {
        ("first-animation", "draw") | ("fill-it-in", "shape") => vec![Eff::DrawBall(0.0)],
        ("first-tween", "draw") => vec![Eff::DrawBall(-120.0)],
        ("first-animation", "change") => vec![Eff::Nudge(70.0)],
        ("bouncing-ball", "open") => vec![Eff::LoadBouncingBall],
        ("bouncing-ball", "scrub") => vec![Eff::Scrub],
        ("bouncing-ball", "squash") => vec![Eff::SquashFrame],
        ("fill-it-in", "fill") | ("pixel-pal", "fill") | ("shade-and-shine", "fill") => vec![Eff::Bucket],
        ("fill-it-in", "gap") => vec![Eff::NextGap],
        ("pixel-pal", "draw") | ("one-tiny-picture", "draw") | ("board-by-board", "one") | ("cast-on-a-sheet", "hero") => vec![Eff::PixelRing],
        ("pixel-pal", "change") => vec![Eff::PixelTweak],
        // At real size, playing, and counted as watched.
        ("pixel-pal", "preview") => vec![Eff::Panel("preview"), Eff::PreviewWatch],
        ("shade-and-shine", "mirror") => vec![Eff::Mirror("h")],
        ("shade-and-shine", "outline") => vec![Eff::PixelBlob],
        ("shade-and-shine", "shade") => vec![Eff::PixelShade],
        ("shade-and-shine", "edge") => vec![Eff::Command("pixel.outline")],
        ("one-tiny-picture", "back") => vec![Eff::PixelBack],
        ("tiles", "make") => vec![Eff::Command("tiles.new")],
        ("tiles", "open") => vec![Eff::TileOpen, Eff::Tool("pencil")],
        ("tiles", "stamp") => vec![Eff::TileStamp],
        ("tiles", "edge") => vec![Eff::TileWave],
        ("make-it-glow", "size") => vec![Eff::GlowSize],
        ("make-it-glow", "blend") => vec![Eff::LightAdd],
        ("make-it-glow", "flicker") => vec![Eff::GlowFlicker],
        ("share-it", "gif") => vec![Eff::OpenExport("gif")],
        ("one-tiny-picture", "export") => vec![Eff::OpenExport("png")],
        ("board-by-board", "sheet") | ("cast-on-a-sheet", "sheet") => vec![Eff::OpenExport("sheet")],
        ("camera-move", "look") => Vec::new(),
        _ => Vec::new(),
    }
}

/// What the panels are called in a step's words, and the Properties section each one is. A step that names one of them needs it in view.
const PANEL_WORDS: &[(&str, &str)] = &[
    ("Tool options", "tool-options"),
    ("Colours panel", "colors"),
    ("Palette", "palette"),
    ("Particles panel", "particles"),
    ("Effects panel", "effects"),
    ("Camera panel", "camera"),
    ("Rig panel", "rig"),
    ("Tileset panel", "tileset"),
    ("Symbol and motion panel", "symbol-props"),
    ("Text panel", "text"),
    ("Repeat panel", "repeat"),
];

/// The panels a step's words send you to (what it says, why, and its hint), in the order they are first named, each once.
pub fn panels_in(texts: &[&str]) -> Vec<&'static str> {
    let all = texts.join("\n");
    let mut found: Vec<(usize, &'static str)> = PANEL_WORDS.iter().filter_map(|(word, id)| all.find(word).map(|at| (at, *id))).collect();
    found.sort();
    found.dedup_by_key(|(_, id)| *id);
    found.into_iter().map(|(_, id)| id).collect()
}

#[cfg(test)]
mod panel_tests {
    use super::panels_in;

    #[test]
    fn the_panels_a_step_names_come_in_the_order_it_says_them() {
        assert_eq!(panels_in(&["The bucket pours the fill colour: the solid box in the Colours panel.", "", "The Tool options panel is on the right."]), vec!["colors", "tool-options"]);
        assert_eq!(panels_in(&["Draw in the Particles panel, then the Effects panel.", "Particles panel again"]), vec!["particles", "effects"]);
    }

    #[test]
    fn a_step_that_names_no_panel_asks_for_none() {
        assert!(panels_in(&["Draw a closed shape.", "", ""]).is_empty());
    }

    #[test]
    fn the_top_of_the_palette_is_the_palette_panel() {
        assert_eq!(panels_in(&["Press X to swap A and B. Watch the two big squares at the top of the Palette trade places."]), vec!["palette"]);
    }
}
