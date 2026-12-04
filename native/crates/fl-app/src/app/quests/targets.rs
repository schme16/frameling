//! Where the things a step points at are on screen, so the ring can go round them. Parts of the window say where they are as they draw
//! (`note`); a step asks for them by the names the Electron app's selectors have (`.cv-root`, `[data-command="tools.brush"]`, ...).

use egui::{Context, Id, Rect};
use std::collections::HashMap;

#[derive(Clone, Default)]
struct Seen {
    frame: u64,
    now: HashMap<String, Rect>,
    last: HashMap<String, Rect>,
}

fn sync(frame: u64, s: &mut Seen) {
    if s.frame != frame {
        if frame > s.frame + 1 {
            s.last.clear();
        } else {
            s.last = std::mem::take(&mut s.now);
        }
        s.now.clear();
        s.frame = frame;
    }
}

/// A part of the window says where it is this frame (`canvas`, `cmd:tools.brush`, `panel:effects`, `menubar`).
pub fn note(ctx: &Context, key: &str, rect: Rect) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| {
        let s = d.get_temp_mut_or_default::<Seen>(Id::NULL);
        sync(frame, s);
        s.now.insert(key.to_string(), rect);
    });
}

/// Where it was, this frame or the one before.
pub fn find(ctx: &Context, key: &str) -> Option<Rect> {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| {
        let s = d.get_temp_mut_or_default::<Seen>(Id::NULL);
        sync(frame, s);
        s.now.get(key).or_else(|| s.last.get(key)).copied()
    })
}

/// A step points at a tool in the left rail: the rail scrolls to show it, the next time it draws that tool (once, so the person can still
/// scroll away). The tool is named by its id ("brush").
pub fn want_tool_in_view(ctx: &Context, sels: &[String]) {
    let tool = sels.iter().filter_map(|s| key_for_selector(s)).find_map(|k| k.strip_prefix("cmd:tools.").map(str::to_string));
    ctx.data_mut(|d| {
        match tool {
            Some(t) => {
                d.insert_temp(Id::unique("rail-scroll-to-tool"), t);
            }
            None => {
                d.remove_temp::<String>(Id::unique("rail-scroll-to-tool"));
            }
        }
    });
}

/// The rail draws this tool: true once when a step asked for it to be in view.
pub fn take_tool_in_view(ctx: &Context, tools: &[String]) -> bool {
    ctx.data_mut(|d| {
        let want = d.get_temp::<String>(Id::unique("rail-scroll-to-tool"));
        match want {
            Some(w) if tools.contains(&w) => {
                d.remove_temp::<String>(Id::unique("rail-scroll-to-tool"));
                true
            }
            _ => false,
        }
    })
}

/// The name a part of the window notes itself under for an Electron selector, when the native window has such a place.
pub fn key_for_selector(sel: &str) -> Option<String> {
    let panel = |id: &str| Some(format!("panel:{id}"));
    // The Done button on the banner over the canvas is the command's own button.
    let sel = sel.strip_prefix(".tz-banner ").unwrap_or(sel);
    if let Some(rest) = sel.strip_prefix("[data-command=\"") {
        return rest.strip_suffix("\"]").map(|c| format!("cmd:{c}"));
    }
    // The timeline's buttons, whether they sit in its header or in the menu the header folds into.
    let tl = |label: &str| sel.contains(&format!("[aria-label^=\"{label}\"]")) || sel.contains(&format!("[aria-label=\"{label}\"]"));
    if tl("Copy this drawing") {
        return Some("cmd:timeline.duplicateKey".into());
    }
    if tl("See the frames around") {
        return Some("cmd:timeline.toggleOnion".into());
    }
    if tl("How long to hold this drawing") {
        return Some("cmd:timeline.hold2".into());
    }
    // The Streaming page's rows (Go live): the page's own names for them.
    let prefs = |row: &str| Some(format!("prefs:{row}"));
    match sel {
        "[data-testid=\"audience.switch\"]" => return prefs("streaming.audience"),
        "[data-testid=\"streamdoor.firebotSetup\"]" => return prefs("door.firebot"),
        "[data-testid=\"streamdoor.prefs\"]" => return prefs("door.address"),
        "[data-testid=\"twitch.connect\"]" | "[data-testid=\"twitch.connectBox\"]" => return prefs("twitch.connect"),
        "[data-testid=\"streamoverlay.copy\"]" | "[data-testid=\"streamoverlay.prefs\"]" => return prefs("overlay.address"),
        "[data-testid=\"streamoverlay.test\"]" => return prefs("overlay.test"),
        _ => {}
    }
    match sel {
        ".cv-root" => Some("canvas".into()),
        ".tl-header .tl-play" => Some("cmd:timeline.play".into()),
        ".tl-ruler" | ".tl-tween" | ".tl-marker[title^=\"contact\"]" => panel("timeline"),
        ".ui-menubar [data-top]" => Some("menubar".into()),
        ".pt-wrap" | ".pt-head" | ".pt-preset" | ".pt-shuffle" => panel("particles"),
        ".fx-panel" | ".fx-stack" | ".fx-blend-btn" => panel("effects"),
        ".rg-panel" => panel("rig"),
        ".cam-panel" | ".cam-depths" => panel("camera"),
        ".tx-add" | ".tx-panel" => panel("text"),
        ".tz-panel" | ".tz-tile.is-chosen" | ".tz-tile" | ".tz-empty button" => panel("tileset"),
        ".px-preview" => panel("preview"),
        ".sy-props" | ".sy-props .sy-select" => panel("symbol-props"),
        ".ab-list" => panel("artboards"),
        ".fl-fill-seg" => panel("tool-options"),
        _ => None,
    }
}

/// The places a step with a rule of its own points at, in the order to try them (`target` functions in the quests' library): the example card
/// in the New drawing sheet, a format card in the export window (with the File menu's own Export as the next best), the Play all button.
pub fn rule_keys(quest: &str, step: &str) -> Vec<String> {
    let keys: &[&str] = match (quest, step) {
        ("bouncing-ball", "open") => &["example:bouncing-ball"],
        ("share-it", "gif") => &["format:gif"],
        ("one-tiny-picture", "export") => &["format:png", "cmd:file.export", "menubar"],
        ("board-by-board", "play") => &["cmd:artboards.playAll", "panel:artboards"],
        ("board-by-board", "sheet") | ("cast-on-a-sheet", "sheet") => &["format:sheet", "cmd:file.export", "menubar"],
        _ => &[],
    };
    keys.iter().map(|k| k.to_string()).collect()
}

/// Where the first of these keys is on screen.
pub fn resolve_keys(ctx: &Context, keys: &[String]) -> Option<Rect> {
    keys.iter().find_map(|k| find(ctx, k))
}

/// Where a step points: the first of its places that is on screen.
pub fn resolve(ctx: &Context, sels: &[String]) -> Option<Rect> {
    sels.iter().filter_map(|s| key_for_selector(s)).find_map(|k| find(ctx, &k))
}
