//! What a quest is (`src/quests/types.ts`): plain data, the progress a person has made, and what the app tells the checks that isn't in the document.

use std::collections::BTreeMap;

/// Things the app knows that aren't in the document: read from the app by the host, scripted in the tests.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Probe {
    /// The paint bucket's "Close gaps" choice (none, small, medium, large).
    pub fill_gap: Option<String>,
    /// Is the export dialog on screen?
    pub export_open: bool,
    /// The format card chosen in the export dialog (`gif`, `mp4`...), or None when it isn't open.
    pub export_format: Option<String>,
    /// The pixel mirror setting: `off`, `h`, `v` or `both`.
    pub symmetry: String,
    /// How many frames the pixel preview has played.
    pub preview_frames: u32,
    /// A tile is open for drawing.
    pub editing_tile: bool,
    /// Tile mode is on.
    pub tile_mode: bool,
    /// The view is turned or flipped.
    pub turned: bool,
    /// The canvas is looking through the camera.
    pub looking_through: bool,
    /// The Go live checks.
    pub golive: GoLiveSnapshot,
}

impl Probe {
    pub fn new() -> Probe {
        Probe { symmetry: "off".into(), ..Probe::default() }
    }

    /// The part the engine watches for a change: what moves without the document moving.
    pub fn watched(&self) -> (Option<&str>, bool, Option<&str>) {
        (self.fill_gap.as_deref(), self.export_open, self.export_format.as_deref())
    }
}

/// The app as the Go live checks see it (`src/golive/logic.ts`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GoLiveSnapshot {
    pub audience_on: bool,
    pub setup_file_saved: bool,
    pub door_address_copied: bool,
    pub obs_connected: bool,
    pub stream_safe_on: bool,
    pub twitch_signed_in: bool,
    pub overlay_address_copied: bool,
    pub overlay_tested: bool,
}

/// Something that points at a control: a list of selectors in the Electron app (the first one on screen wins), or something it looks for
/// by a rule of its own. Natively they are the names of places on screen (see `ui::ring`).
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    None,
    Sel(Vec<String>),
    /// Found by a rule of its own (the example card, the format card).
    Rule,
}

/// "Show me how": a command to run, or something the app does itself.
#[derive(Clone, Debug, PartialEq)]
pub enum Show {
    None,
    Command(String),
    Custom,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StepDef {
    pub id: String,
    /// What the guide says, in plain words.
    pub say: String,
    /// An extra line saying why, shown quietly under the instruction.
    pub why: Option<String>,
    pub hint: Option<String>,
    /// Seconds of quiet before the hint (default 20).
    pub hint_after: Option<f64>,
    /// Help topic for "Tell me more".
    pub help: Option<String>,
    /// What you just did, for the Great work card.
    pub did: Option<String>,
    pub target: Target,
    pub show: Show,
    /// A step without a check is finished by its Next button.
    pub has_done: bool,
    pub has_enter: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Badge {
    pub id: String,
    pub name: String,
    /// Icon name from the icon set.
    pub icon: String,
    /// A theme colour token, e.g. `--grape`.
    pub color: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QuestDef {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub minutes: u32,
    pub icon: String,
    pub group: String,
    pub badge: Option<Badge>,
    pub requires: Vec<String>,
    /// Feature ids it needs. Turning one off puts the quest down politely.
    pub features: Vec<String>,
    /// The ask-once questions this quest is about.
    pub asks: Vec<String>,
    /// Said when the last step is done.
    pub finish: Option<String>,
    pub steps: Vec<StepDef>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Paused {
    pub id: String,
    pub step: usize,
}

/// How far a person has got, and what is going on now (`QuestProgress`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress {
    /// The quest being played right now.
    pub active: Option<String>,
    /// Index of the current step of the active quest.
    pub step: usize,
    /// Step ids done so far, per quest.
    pub done: BTreeMap<String, Vec<String>>,
    /// Quests finished, in order.
    pub completed: Vec<String>,
    /// Badge ids earned.
    pub badges: Vec<String>,
    /// A quest put down half way, so Resume has somewhere to go back to.
    pub paused: Option<Paused>,
    /// The quiet hint is showing.
    pub hint: bool,
}

impl Progress {
    /// As the tests compare it with what today's engine ends up with.
    #[cfg(test)]
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "active": self.active,
            "step": self.step,
            "done": self.done,
            "completed": self.completed,
            "badges": self.badges,
            "paused": self.paused.as_ref().map(|p| serde_json::json!({"id": p.id, "step": p.step})),
            "hint": self.hint,
        })
    }
}

/// What the engine tells the rest of the app.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Start { quest: String },
    Step { quest: String, step: String, index: usize, skipped: bool },
    Finish { quest: String, badge: Option<String> },
    Stop { quest: String },
}
