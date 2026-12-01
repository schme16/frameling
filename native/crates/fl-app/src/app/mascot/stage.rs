//! Quill on screen: which frame of his clip shows now, whether he has dozed off, and who gets him when several places want him. The sums are in
//! `timing.rs` and `claims.rs`; this keeps their state between frames in the window's memory (`runtime.ts`, `claims.ts`).
//!
//! A Quill that has not been drawn for a moment starts his clip again from the top, so a dialog that is opened a second time waves again.

use super::claims::{Claims, claim_key};
use super::timing::{Beat, Pose, PoseOptions, Sheet, pose_at, wake_beats};
use egui::{Context, Id};
use std::collections::HashMap;
use std::time::Duration;

/// How long with no input before an idle Quill dozes off.
pub const SLEEP_AFTER: f64 = 60_000.0;
/// Not drawn for this long and his clip starts over.
const GAP: f64 = 300.0;

#[derive(Clone, Default)]
struct Mood {
    last_input: f64,
    still: bool,
    started: bool,
}

#[derive(Clone)]
struct Played {
    start: f64,
    last: f64,
    slept: bool,
    waking: Option<f64>,
}

#[derive(Clone, Default)]
struct Players(HashMap<u64, Played>);

fn now_ms(ctx: &Context) -> f64 {
    ctx.input(|i| i.time) * 1000.0
}

/// Any input wakes him. Called once a frame by the window.
pub fn note_input(ctx: &Context) {
    let now = now_ms(ctx);
    let moved = ctx.input(|i| i.pointer.is_moving() || i.pointer.any_down() || i.smooth_scroll_delta != egui::Vec2::ZERO || i.events.iter().any(|e| matches!(e, egui::Event::Key { .. } | egui::Event::Text(_))));
    ctx.data_mut(|d| {
        let m = d.get_temp_mut_or_default::<Mood>(Id::NULL);
        if moved || !m.started {
            m.last_input = now;
            m.started = true;
        }
    });
}

/// Less motion: every clip shows its first frame and stays there.
pub fn set_still(ctx: &Context, still: bool) {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Mood>(Id::NULL).still = still);
}

fn key_of(beats: &[Beat]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for b in beats {
        b.anim.hash(&mut h);
        b.hold.map(|x| x.to_bits()).hash(&mut h);
    }
    h.finish()
}

/// Where this script is now. Asks for the next frame to be drawn when the picture is about to change.
pub fn pose(ctx: &Context, sheet: &Sheet, beats: &[Beat]) -> Pose {
    let now = now_ms(ctx);
    let mood = ctx.data(|d| d.get_temp::<Mood>(Id::NULL)).unwrap_or_default();
    let sleepy = mood.started && now - mood.last_input >= SLEEP_AFTER;
    let resting = beats.iter().all(|b| b.anim == "idle");
    let key = key_of(beats);
    let (start, waking) = ctx.data_mut(|d| {
        let players = d.get_temp_mut_or_default::<Players>(Id::NULL);
        let p = players.0.entry(key).or_insert(Played { start: now, last: now, slept: sleepy, waking: None });
        if now - p.last > GAP {
            *p = Played { start: now, last: now, slept: sleepy, waking: None };
        } else if resting && p.slept != sleepy {
            // Dozing off starts the sleep from its first frame; waking plays the stretch before settling into idle.
            p.slept = sleepy;
            p.start = now;
            p.waking = if sleepy { None } else { wake_beats(sheet, mood.still).map(|_| now) };
        }
        p.last = now;
        (p.start, p.waking)
    });
    let opts = PoseOptions { sleepy, still: mood.still };
    let pose = match waking.and_then(|w| wake_beats(sheet, mood.still).map(|b| (b, w))) {
        Some((b, w)) => pose_at(sheet, &b, now - w, opts),
        None => pose_at(sheet, beats, now - start, opts),
    };
    if pose.next.is_finite() {
        ctx.request_repaint_after(Duration::from_millis(pose.next.max(16.0) as u64));
    } else if resting && !sleepy && mood.started {
        // Nothing moves, but he will doze off when it has been quiet long enough.
        ctx.request_repaint_after(Duration::from_millis((SLEEP_AFTER - (now - mood.last_input)).max(100.0) as u64 + 50));
    }
    pose
}

// ---------------------------------------------------------------- who has him

#[derive(Clone, Default)]
struct Hub {
    frame: u64,
    wants: Vec<(String, String)>,
    /// Who has him, as everyone is told.
    holder: Option<String>,
    /// Who has the highest claim, whatever the house is saying.
    raw: Option<String>,
    /// The frame the house last said it was holding him while he walks out of its door.
    house_held: Option<u64>,
}

fn sync(frame: u64, h: &mut Hub) {
    if h.frame != frame {
        let mut claims = Claims::new();
        for (s, id) in &h.wants {
            claims.claim(s, id);
        }
        h.raw = claims.holder().map(str::to_string);
        // His house is a window of its own and can be on another screen: while he walks out of its door the others wait, so there are never
        // two of him. It only counts if the house said so on the frame before, so a window that closed lets go by itself.
        let held = h.house_held.is_some_and(|f| f + 1 >= frame);
        h.holder = if held { Some(claim_key("house", "")) } else { h.raw.clone() };
        h.wants.clear();
        h.frame = frame;
    }
}

/// The frame number that every window agrees on: the main window's. His house is a window of its own, drawn in the middle of the main
/// window's frame, and counting its own frames would wipe what the main window just asked for.
fn frame_nr(ctx: &Context) -> u64 {
    ctx.cumulative_frame_nr_for(egui::ViewportId::ROOT)
}

/// The house says it has him (or lets go) for this frame: the places that want him wait until it lets go.
pub fn hold_house(ctx: &Context, on: bool) {
    let frame = frame_nr(ctx);
    ctx.data_mut(|d| {
        let h = d.get_temp_mut_or_default::<Hub>(Id::NULL);
        sync(frame, h);
        h.house_held = on.then_some(frame);
    });
}

/// The key of whoever has the highest claim, as the house sees it (the house's own claim and everyone else's), or None when nobody asked.
pub fn raw_holder(ctx: &Context) -> Option<String> {
    let frame = frame_nr(ctx);
    ctx.data_mut(|d| {
        let h = d.get_temp_mut_or_default::<Hub>(Id::NULL);
        sync(frame, h);
        h.raw.clone()
    })
}

/// A place says it wants Quill this frame (and keeps saying it for as long as it is on screen).
pub fn want(ctx: &Context, surface: &str, id: &str) {
    let frame = frame_nr(ctx);
    ctx.data_mut(|d| {
        let h = d.get_temp_mut_or_default::<Hub>(Id::NULL);
        sync(frame, h);
        if !h.wants.iter().any(|(s, i)| s == surface && i == id) {
            h.wants.push((surface.to_string(), id.to_string()));
        }
    });
}

/// Does this place have him? Decided from who wanted him a moment ago, so a place that has only just asked is let through unless a higher one
/// is known to be there.
pub fn holds(ctx: &Context, surface: &str, id: &str) -> bool {
    let frame = frame_nr(ctx);
    ctx.data_mut(|d| {
        let h = d.get_temp_mut_or_default::<Hub>(Id::NULL);
        sync(frame, h);
        match &h.holder {
            None => true,
            Some(k) => *k == claim_key(surface, id),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pass(ctx: &Context, f: impl FnMut(&Context)) {
        let mut out = ctx.run_pass(egui::RawInput::default(), f);
        out.textures_delta.clear();
    }

    #[test]
    fn a_place_waits_while_his_house_holds_him_and_has_him_when_it_lets_go() {
        let ctx = Context::default();
        // The house holds him from the second frame to the fifth, as it does while he walks out of its door.
        let hold = [false, true, true, true, true, false, false, false];
        let mut seen = Vec::new();
        for h in hold {
            let mut got = true;
            pass(&ctx, |c| {
                want(c, "toast", "1");
                got = holds(c, "toast", "1");
                hold_house(c, h);
            });
            seen.push(got);
        }
        // He's held back one frame behind what the house said, and let go the same way.
        assert_eq!(seen, vec![true, true, false, false, false, false, true, true]);
    }

    #[test]
    fn the_house_lets_go_by_itself_when_its_window_goes_away() {
        let ctx = Context::default();
        pass(&ctx, |c| {
            want(c, "toast", "1");
            hold_house(c, true);
        });
        // Nothing says it any more (the window closed), so a few frames later the toast has him.
        let mut got = false;
        for _ in 0..3 {
            pass(&ctx, |c| {
                want(c, "toast", "1");
                got = holds(c, "toast", "1");
            });
        }
        assert!(got);
    }

    #[test]
    fn the_house_sees_who_has_the_highest_claim_whatever_it_is_saying() {
        let ctx = Context::default();
        let mut raws = Vec::new();
        for _ in 0..3 {
            pass(&ctx, |c| {
                want(c, "house", "");
                want(c, "quest", "bar");
                raws.push(raw_holder(c));
                hold_house(c, true);
            });
        }
        assert_eq!(raws.last().unwrap().as_deref(), Some("quest:bar"));
    }
}
