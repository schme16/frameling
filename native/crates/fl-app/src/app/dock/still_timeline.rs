//! A still picture has no timeline in the way: when the open drawing is (or turns into) a still picture, the Timeline panel is put away
//! and the canvas gets its room; when the drawing gets animation, or an animated drawing comes to the front, it comes back where it was.
//! Only a change does anything, so a timeline opened by hand on a still picture stays open, and one closed by hand on an animated
//! drawing stays closed. Whether it was put away here is kept in the preferences, so it still comes back after a restart.

use super::model::{Place, Zone};
use super::state::DockModel;

pub const PANEL: &str = "timeline";

#[derive(Default)]
pub struct StillTimeline {
    /// Was the open drawing animated last time we looked (None before the first look).
    seen: Option<bool>,
    /// The zone the timeline was in when it was put away, to bring it back there.
    from: Option<Zone>,
}

impl StillTimeline {
    /// Follows the open drawing. `put_away` is the remembered "it was put away here"; true when it changed (to be saved).
    pub fn follow(&mut self, animated: bool, m: &mut DockModel, put_away: &mut bool) -> bool {
        if self.seen == Some(animated) {
            return false;
        }
        self.seen = Some(animated);
        if !animated {
            if !m.is_visible(PANEL) || m.panel(PANEL).is_none() {
                return false;
            }
            self.from = match m.place_of(PANEL) {
                Some(Place::Zone { zone, .. }) => Some(zone),
                _ => None,
            };
            m.hide_panel(PANEL);
            let changed = !*put_away;
            *put_away = true;
            return changed;
        }
        if !*put_away {
            return false;
        }
        *put_away = false;
        if !m.is_visible(PANEL) {
            match self.from.take() {
                Some(zone) if zone != m.home_of(PANEL) => m.move_panel(PANEL, zone, None),
                _ => m.show_panel(PANEL),
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::dock::state::PanelMeta;

    fn model() -> DockModel {
        let reg = crate::app::shell::data::load_registry();
        let metas: Vec<PanelMeta> = reg.all_panels().iter().map(|p| PanelMeta::from_def(p)).collect();
        let mut m = DockModel::new(metas, crate::app::dock::model::IdGen::fixed(0));
        m.reset_dock();
        m
    }

    #[test]
    fn a_still_picture_puts_the_timeline_away_and_animation_brings_it_back() {
        let mut m = model();
        assert!(m.is_visible(PANEL));
        let (mut t, mut away) = (StillTimeline::default(), false);
        assert!(t.follow(false, &mut m, &mut away));
        assert!(!m.is_visible(PANEL) && away);
        assert!(t.follow(true, &mut m, &mut away));
        assert!(m.is_visible(PANEL) && !away);
        assert_eq!(m.zone_of(PANEL), Some(Zone::Bottom));
    }

    #[test]
    fn only_a_change_does_anything_so_a_hand_opened_timeline_stays() {
        let mut m = model();
        let (mut t, mut away) = (StillTimeline::default(), false);
        t.follow(false, &mut m, &mut away);
        m.show_panel(PANEL);
        assert!(!t.follow(false, &mut m, &mut away));
        assert!(m.is_visible(PANEL));
    }

    #[test]
    fn a_timeline_closed_by_hand_is_not_brought_back() {
        let mut m = model();
        m.hide_panel(PANEL);
        let (mut t, mut away) = (StillTimeline::default(), false);
        assert!(!t.follow(true, &mut m, &mut away));
        assert!(!m.is_visible(PANEL));
    }

    #[test]
    fn after_a_restart_an_animated_drawing_brings_back_what_was_put_away() {
        let mut m = model();
        m.hide_panel(PANEL);
        let (mut t, mut away) = (StillTimeline::default(), true);
        assert!(t.follow(true, &mut m, &mut away));
        assert!(m.is_visible(PANEL) && !away);
    }
}
