//! The canvas's commands: what a person can ask of the view, the playhead and the ghosts, as data for the palette, the menus and the
//! shortcuts (ids, labels, keys and words as in `src/canvas/commands.ts`, `turnCommands.ts` and `src/timeline/commands.ts`).
//!
//! A command only says what it is. Running one puts its `Act` on a queue the canvas empties each frame, so a command can be run from
//! anywhere (the palette, a menu, a key) without the canvas being borrowed at the time.

use super::compose::ViewSettings;
use super::turn::{is_turned, Turn};
use fl_doc::keys::{match_event, KeyEvent, Overrides};
use fl_doc::registry::{Command, Registry};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// What a command does, for the canvas to carry out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Open, ZoomIn, ZoomOut, Fit, Zoom100, Center, Flip, TurnLeft, TurnRight, ResetTurn, Play, PrevFrame, NextFrame, PrevKey, NextKey, FirstFrame, LastFrame, ToggleLoop, TogglePingPong, ToggleOnion, OnionKeysOnly, OnionAcrossClips, EmptyGhost, LightTable, LightTableDrawing, ClearLightTable,
    /// Zoom so each art pixel is 1, 2, 4, 8, 16 or 32 screen pixels (keys 1 to 6 on a pixel layer): the index into `ART_ZOOM_PRESETS`.
    PixelZoom(u8),
    /// Look through the camera, or back at the whole stage (`camera.lookThrough`).
    LookThrough,
    /// Look through the camera while playing (`camera.whilePlaying`).
    CameraWhilePlaying,
}

/// `(what it does, id, label, category, default keys, description, help topic, keywords)`: the catalogue's own words.
pub const TABLE: &[(Act, &str, &str, &str, &[&str], &str, &str, &[&str])] = &[
    (Act::Open, "file.open", "Open...", "File", &["Mod+O"], "Open a drawing from your computer.", "saving-and-opening", &["load", "file"]),
    (Act::ZoomIn, "view.zoomIn", "Zoom in", "View", &["Mod+=", "Mod++"], "Get closer to your drawing.", "canvas-navigation", &[]),
    (Act::ZoomOut, "view.zoomOut", "Zoom out", "View", &["Mod+-"], "Step back to see more.", "canvas-navigation", &[]),
    (Act::Fit, "view.fit", "Fit to window", "View", &["Mod+0"], "Show the whole page, as big as fits.", "canvas-navigation", &["reset view", "whole", "screen"]),
    (Act::Zoom100, "view.zoom100", "Actual size (100%)", "View", &["Mod+1"], "One drawing pixel for each screen pixel.", "canvas-navigation", &["100%", "actual pixels", "one to one"]),
    (Act::Center, "view.center", "Centre the page", "View", &[], "Put the page in the middle of the window without changing the zoom.", "canvas-navigation", &["center", "middle", "lost"]),
    (Act::Flip, "view.flip", "Flip view", "View", &["Mod+Alt+H"], "Mirror the screen left to right, to spot a drawing that is off balance. Only the view: your drawing and exports stay as they are.", "turn-flip-view", &["mirror", "flip canvas", "horizontal", "check", "balance", "reverse", "flip horizontal"]),
    (Act::TurnLeft, "view.turnLeft", "Turn view left", "View", &["Alt+,"], "Turn the page a little anticlockwise (15 degrees), to reach a stroke comfortably. Only the view. To turn it to any angle, hold Alt and drag on the canvas.", "turn-flip-view", &["rotate", "rotate canvas", "turn canvas", "anticlockwise", "counterclockwise", "angle", "turn the page", "alt drag", "any angle"]),
    (Act::TurnRight, "view.turnRight", "Turn view right", "View", &["Alt+."], "Turn the page a little clockwise (15 degrees), to reach a stroke comfortably. Only the view. To turn it to any angle, hold Alt and drag on the canvas.", "turn-flip-view", &["rotate", "rotate canvas", "turn canvas", "clockwise", "angle", "turn the page", "alt drag", "any angle"]),
    (Act::ResetTurn, "view.resetTurn", "Reset view turn", "View", &["Mod+Shift+0"], "Put the page back straight and unflipped. The note at the top of the canvas has a button for it too.", "turn-flip-view", &["unflip", "straighten", "reset rotation", "upright", "reset flip", "straighten the page"]),
    (Act::Play, "timeline.play", "Play or pause", "Timeline", &["Enter"], "Watch your animation, or stop watching it.", "timeline-playing", &["preview", "run"]),
    (Act::PrevFrame, "timeline.prevFrame", "Previous frame", "Timeline", &[","], "Step back one frame.", "timeline-playing", &[]),
    (Act::NextFrame, "timeline.nextFrame", "Next frame", "Timeline", &["."], "Step forward one frame.", "timeline-playing", &[]),
    (Act::PrevKey, "timeline.prevKey", "Previous drawing (key)", "Timeline", &["<"], "Jump back to where the previous drawing starts on this layer. Shift+comma.", "timeline-frames", &["keyframe"]),
    (Act::NextKey, "timeline.nextKey", "Next drawing (key)", "Timeline", &[">"], "Jump forward to where the next drawing starts on this layer. Shift+full stop.", "timeline-frames", &["keyframe"]),
    (Act::FirstFrame, "timeline.firstFrame", "Go to the first frame", "Timeline", &["Home"], "Jump to the start (or the start of the chosen clip).", "timeline-playing", &[]),
    (Act::LastFrame, "timeline.lastFrame", "Go to the last frame", "Timeline", &["End"], "Jump to the end (or the end of the chosen clip).", "timeline-playing", &[]),
    (Act::ToggleLoop, "timeline.toggleLoop", "Loop playback", "Timeline", &[], "Start again from the beginning when playback reaches the end.", "timeline-playing", &[]),
    (Act::TogglePingPong, "timeline.togglePingPong", "Play back and forth", "Timeline", &[], "Play to the end, then backwards to the start, instead of jumping back. Great for breathing, swinging and floating.", "timeline-playing", &["ping pong", "pingpong", "bounce", "boomerang", "reverse", "back and forth", "yoyo"]),
    (Act::ToggleOnion, "timeline.toggleOnion", "See the frames around this one (onion skin)", "Timeline", &["Shift+O"], "Show faint ghosts of the frames before and after, to help you draw the next pose.", "timeline-onion", &["onion skin", "ghost", "see through", "tracing"]),
    (Act::OnionKeysOnly, "timeline.onionKeysOnly", "Onion skin shows only keys (skip held frames)", "Timeline", &[], "Count drawings instead of frames, so a drawing held on twos shows once, and you see the poses before and after.", "timeline-onion", &["onion skin", "keys only", "keyframes", "skip holds", "drawings only"]),
    (Act::OnionAcrossClips, "timeline.onionAcrossClips", "Onion skin carries on into the next clip", "Timeline", &[], "Normally the onion skin stops at the edge of the clip you are in, so you never draw a pose against a limb from another animation. Turn this on for one long scene made of clips back to back.", "timeline-onion", &["onion skin", "clips", "across", "cross", "edge", "next clip", "ghost", "neighbouring"]),
    (Act::EmptyGhost, "view.emptyGhost", "Ghost on empty frames", "View", &[], "On a frame with nothing drawn yet, show the last drawing faintly, so you can see where it went and draw over it.", "empty-frame-ghost", &["ghost", "faint", "empty frame", "disappeared", "vanished", "tracing", "lightbox"]),
    (Act::LightTable, "view.lightTable", "Put this frame on the light table", "View", &[], "Show this whole frame faintly on every frame, to trace over. It stays put while you move around, unlike the onion skin. Run it again to take it off.", "light-table", &["light table", "lightbox", "trace", "tracing", "reference", "picture", "pin frame", "see through"]),
    (Act::LightTableDrawing, "view.lightTableDrawing", "Put this layer's drawing on the light table", "View", &[], "Show just the active layer's drawing on this frame faintly on every frame, to trace over.", "light-table", &["light table", "lightbox", "trace", "one layer", "reference"]),
    (Act::ClearLightTable, "view.clearLightTable", "Clear the light table", "View", &[], "Take the pinned frame or drawing off the light table.", "light-table", &["light table", "lightbox", "unpin"]),
];

/// The smallest art pixel size on a pixel layer, in document pixels: what a zoom percentage is measured in. 0 when there is none.
pub fn art_pixel_now(doc: &serde_json::Value) -> f64 {
    let mut px = 0.0f64;
    for l in fl_doc::jv::list(doc, "layers") {
        if fl_doc::jv::s(l, "kind") == Some("pixel") {
            let ps = fl_doc::jv::f_or(l, "pixelSize", 1.0);
            px = if px > 0.0 { px.min(ps) } else { ps };
        }
    }
    px
}

use fl_pixel::px::ART_ZOOM_PRESETS;

/// The commands waiting to be carried out.
/// Held keys step through frames, zoom and turn; a command that flips something only runs once per press.
pub fn repeats(act: Act) -> bool {
    matches!(act, Act::PrevFrame | Act::NextFrame | Act::PrevKey | Act::NextKey | Act::ZoomIn | Act::ZoomOut | Act::TurnLeft | Act::TurnRight)
}

pub type Queue = Rc<RefCell<Vec<Act>>>;

/// The view's own state that menus read ticks from (the store has the rest).
#[derive(Default)]
pub struct Shared {
    pub turn: Cell<Turn>,
    pub settings: Cell<ViewSettings>,
}

/// The act a key event is, given the person's own shortcuts (a command's own list replaces its defaults).
pub fn act_for_event(ev: &KeyEvent, mac: bool, overrides: &Overrides) -> Option<Act> {
    let found = TABLE.iter().find_map(|(act, id, _, _, keys, ..)| {
        let own: Vec<&str> = match overrides.get(*id) {
            Some(list) => list.iter().map(String::as_str).collect(),
            None => keys.to_vec(),
        };
        own.iter().any(|k| match_event(ev, k, mac)).then_some(*act)
    });
    // Keys 1 to 6 are the pixel zooms (only where the drawing has a pixel layer, which the command checks).
    found.or_else(|| {
        (0..ART_ZOOM_PRESETS.len()).find_map(|i| {
            let id = format!("pixel.zoom{}", i + 1);
            let own: Vec<String> = match overrides.get(id.as_str()) {
                Some(list) => list.clone(),
                None => vec![(i + 1).to_string()],
            };
            own.iter().any(|k| match_event(ev, k, mac)).then_some(Act::PixelZoom(i as u8))
        })
    })
}

/// Puts the commands in the registry. `queue` collects what they ask for; `shared` is where their ticks look.
pub fn register(reg: &Registry, queue: &Queue, shared: &Rc<Shared>) {
    for (act, id, label, category, keys, description, help, keywords) in TABLE {
        let mut c = Command::new(id, label, category);
        if !keys.is_empty() {
            c.keys = Some(keys.iter().map(|k| k.to_string()).collect());
        }
        c.description = Some(description.to_string());
        c.help = Some(help.to_string());
        if !keywords.is_empty() {
            c.keywords = Some(keywords.iter().map(|k| k.to_string()).collect());
        }
        let (q, act) = (queue.clone(), *act);
        c.run = Box::new(move || q.borrow_mut().push(act));
        let sh = shared.clone();
        match act {
            Act::Flip => c.checked = Some(Box::new(move |_| sh.turn.get().flip)),
            Act::EmptyGhost => c.checked = Some(Box::new(move |_| sh.settings.get().empty_ghost)),
            Act::Play => c.checked = Some(Box::new(|s| s.ui().playing)),
            Act::ToggleLoop => c.checked = Some(Box::new(|s| s.ui().loop_playback)),
            Act::TogglePingPong => c.checked = Some(Box::new(|s| s.ui().ping_pong == Some(true))),
            Act::ToggleOnion => c.checked = Some(Box::new(|s| s.ui().onion.enabled)),
            Act::OnionKeysOnly => c.checked = Some(Box::new(|s| s.ui().onion.keys_only == Some(true))),
            Act::OnionAcrossClips => c.checked = Some(Box::new(|s| s.ui().onion.across_clips == Some(true))),
            Act::LightTable => c.checked = Some(Box::new(|s| s.ui().light_table.is_some())),
            Act::ClearLightTable => c.enabled = Some(Box::new(|s| s.ui().light_table.is_some())),
            Act::ResetTurn => c.enabled = Some(Box::new(move |_| is_turned(&sh.turn.get()))),
            Act::LightTableDrawing => c.enabled = Some(Box::new(|s| s.ui().active_layer_id.is_some())),
            _ => {}
        }
        reg.register_command(c);
    }
    // Keys 1 to 6 zoom to a pixel size, on a document with a pixel layer (`src/pixel/habits.ts`).
    for (i, percent) in ART_ZOOM_PRESETS.iter().enumerate() {
        let mut c = Command::new(&format!("pixel.zoom{}", i + 1), &format!("Zoom {percent}%"), "Pixel");
        c.keys = Some(vec![(i + 1).to_string()]);
        c.description = Some(format!("Show each pixel of your sprite {} times as big on the screen.", percent / 100));
        c.help = Some("pixel-aseprite-habits".into());
        c.keywords = Some(vec!["zoom".into(), "magnify".into(), format!("{percent}%"), "pixel zoom".into()]);
        c.enabled = Some(Box::new(|s| art_pixel_now(s.doc()) > 0.0));
        let q = queue.clone();
        c.run = Box::new(move || q.borrow_mut().push(Act::PixelZoom(i as u8)));
        reg.register_command(c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::canvas::testutil::*;

    #[test]
    fn the_words_are_the_catalogues() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../goldens/registry/catalogue.json.gz");
        let mut text = String::new();
        std::io::Read::read_to_string(&mut flate2::read::GzDecoder::new(&std::fs::read(path).unwrap()[..]), &mut text).unwrap();
        let cat: serde_json::Value = serde_json::from_str(&text).unwrap();
        for (_, id, label, category, keys, description, help, keywords) in TABLE {
            let c = cat["commands"].as_array().unwrap().iter().find(|c| c["id"] == *id).unwrap_or_else(|| panic!("{id} is not in the catalogue"));
            let list = |k: &str| c[k].as_array().map(|a| a.iter().map(|s| s.as_str().unwrap().to_string()).collect::<Vec<_>>()).unwrap_or_default();
            assert_eq!(c["label"], *label, "{id}");
            assert_eq!(c["category"], *category, "{id}");
            assert_eq!(list("keys"), keys.iter().map(|s| s.to_string()).collect::<Vec<_>>(), "{id} keys");
            assert_eq!(c["description"].as_str().unwrap_or(""), *description, "{id}");
            assert_eq!(c["help"].as_str().unwrap_or(""), *help, "{id}");
            assert_eq!(list("keywords"), keywords.iter().map(|s| s.to_string()).collect::<Vec<_>>(), "{id} keywords");
        }
        let _ = n(&serde_json::Value::Null);
    }

    #[test]
    fn no_two_commands_share_a_key() {
        let mut seen: Vec<(&str, &str)> = Vec::new();
        for (_, id, _, _, keys, ..) in TABLE {
            for k in *keys {
                assert!(!seen.iter().any(|(_, s)| s == k), "{k} is on two commands ({id})");
                seen.push((id, k));
            }
        }
    }
}
