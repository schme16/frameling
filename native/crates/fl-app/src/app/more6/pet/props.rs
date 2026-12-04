//! The things that can be in his room, and how they come to be there. Nine props, each earned by something you did together: a day count,
//! a drawing saved, an export, an evening at the canvas, or how well you two know each other. Earning is one way only: once a prop is his
//! it stays his, whatever happens to the numbers that earned it (a drawing let go, a new day with no drawing). Nothing here is a score.
//!
//! Pure functions over plain data: what is earned, what is out in the room, and what each prop gives him to do (`offers`).

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::model::{stage_of, PetState};
use super::objects::{ActionId, ActionOffer, Priority, RoomObject, ThoughtIcon};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PropId {
    /// His own ball. Always here, and always out.
    EraserBall,
    PottedSprout,
    DeskLamp,
    PaperPlane,
    SketchbookStack,
    CosyRug,
    TeaMug,
    FairyLights,
    MiniEasel,
}

pub const PROPS: [PropId; 9] = [PropId::EraserBall, PropId::PottedSprout, PropId::DeskLamp, PropId::PaperPlane, PropId::SketchbookStack, PropId::CosyRug, PropId::TeaMug, PropId::FairyLights, PropId::MiniEasel];

impl PropId {
    pub fn name(self) -> &'static str {
        match self {
            PropId::EraserBall => "Eraser ball",
            PropId::PottedSprout => "Potted sprout",
            PropId::DeskLamp => "Desk lamp",
            PropId::PaperPlane => "Paper plane",
            PropId::SketchbookStack => "Sketchbooks",
            PropId::CosyRug => "Cosy rug",
            PropId::TeaMug => "Tea mug",
            PropId::FairyLights => "Fairy lights",
            PropId::MiniEasel => "Little easel",
        }
    }

    /// How it was earned, in plain words, for the list in his room.
    pub fn earned_by(self) -> &'static str {
        match self {
            PropId::EraserBall => "He came with it",
            PropId::PottedSprout => "Three days together",
            PropId::DeskLamp => "A drawing made in the evening",
            PropId::PaperPlane => "Your first export",
            PropId::SketchbookStack => "Five drawings saved",
            PropId::CosyRug => "Friends",
            PropId::TeaMug => "Good friends",
            PropId::FairyLights => "Best friends",
            PropId::MiniEasel => "Inseparable",
        }
    }

    /// A word for him to point at, in the tooltip over it.
    pub fn tip(self) -> &'static str {
        match self {
            PropId::EraserBall => "His eraser ball.",
            PropId::PottedSprout => "His little sprout. It grows a bit the longer you two know each other.",
            PropId::DeskLamp => "His desk lamp.",
            PropId::PaperPlane => "A paper plane he likes to launch across the room.",
            PropId::SketchbookStack => "A stack of sketchbooks. He flips through them now and then.",
            PropId::CosyRug => "A cosy rug.",
            PropId::TeaMug => "A mug of something warm for his paws.",
            PropId::FairyLights => "Fairy lights along the top of his room.",
            PropId::MiniEasel => "His own little easel.",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            PropId::EraserBall => "eraserBall",
            PropId::PottedSprout => "pottedSprout",
            PropId::DeskLamp => "deskLamp",
            PropId::PaperPlane => "paperPlane",
            PropId::SketchbookStack => "sketchbookStack",
            PropId::CosyRug => "cosyRug",
            PropId::TeaMug => "teaMug",
            PropId::FairyLights => "fairyLights",
            PropId::MiniEasel => "miniEasel",
        }
    }

    /// Where along the room it is, for the ones that stand on the floor or the desk. The rug, the lamp, the lights and the ball have their
    /// own places.
    pub fn x(self) -> f32 {
        match self {
            PropId::PottedSprout => 0.22,
            PropId::PaperPlane => 0.30,
            PropId::SketchbookStack => 0.39,
            PropId::MiniEasel => 0.50,
            PropId::CosyRug => 0.52,
            PropId::TeaMug => 0.72,
            _ => 0.5,
        }
    }

    /// A prop you can't take back out: his ball is his.
    pub fn always_out(self) -> bool {
        self == PropId::EraserBall
    }
}

/// What the unlocks are worked out from, besides the pet himself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MadeStats {
    /// Drawings of yours he has kept a picture of (saved, and drawn in by you).
    pub drawings: usize,
}

/// What you have done together that isn't a count or a stage. Only ever turned on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Milestones {
    /// You finished an export.
    #[serde(default)]
    pub exported: bool,
    /// You drew something in the evening.
    #[serde(default)]
    pub evening: bool,
    /// He had met you before the room got props, so the lamp that was already on his desk stays his.
    #[serde(default)]
    pub had_lamp: bool,
}

impl Milestones {
    pub fn is_blank(&self) -> bool {
        *self == Milestones::default()
    }
}

/// The hours that count as evening, for the lamp.
pub fn is_evening(hour: f32) -> bool {
    (17.0..23.0).contains(&hour)
}

/// Everything he has earned by now. A pure function of what you did, and never a shorter list than `pet.earned_props`: nothing is revoked.
pub fn unlocked_props(pet: &PetState, stats: &MadeStats) -> Vec<PropId> {
    let stage = stage_of(pet.closeness);
    let m = &pet.milestones;
    PROPS
        .into_iter()
        .filter(|p| {
            pet.earned_props.contains(p)
                || match p {
                    PropId::EraserBall => true,
                    PropId::PottedSprout => pet.days >= 3.0,
                    PropId::DeskLamp => m.evening || m.had_lamp,
                    PropId::PaperPlane => m.exported,
                    PropId::SketchbookStack => stats.drawings >= 5,
                    PropId::CosyRug => stage.at >= 30.0,
                    PropId::TeaMug => stage.at >= 120.0,
                    PropId::FairyLights => stage.at >= 350.0,
                    PropId::MiniEasel => stage.at >= 900.0,
                }
        })
        .collect()
}

/// What changed when the earned list caught up: the new state, and which props are new (for the little announcement).
pub struct Synced {
    pub pet: PetState,
    pub fresh: Vec<PropId>,
}

/// Brings his earned and placed lists up to date. Anything newly earned is put out in the room at once; anything he already had and you
/// took back in stays put away. The ball is always out.
pub fn sync(pet: &PetState, stats: &MadeStats) -> Synced {
    let mut next = pet.clone();
    let now = unlocked_props(&next, stats);
    let mut fresh = Vec::new();
    for p in now {
        if !next.earned_props.contains(&p) {
            next.earned_props.push(p);
            if !next.placed_props.contains(&p) {
                next.placed_props.push(p);
            }
            if p != PropId::EraserBall {
                fresh.push(p);
            }
        }
    }
    next.earned_props.sort_by_key(|p| PROPS.iter().position(|x| x == p));
    next.placed_props.sort_by_key(|p| PROPS.iter().position(|x| x == p));
    Synced { pet: next, fresh }
}

/// Puts one prop out or away. Only something he has earned can be put out, and the ball can't be put away.
pub fn toggle(pet: &PetState, p: PropId) -> PetState {
    let mut next = pet.clone();
    if !next.earned_props.contains(&p) || p.always_out() {
        return next;
    }
    if next.placed_props.contains(&p) {
        next.placed_props.retain(|x| *x != p);
    } else {
        next.placed_props.push(p);
        next.placed_props.sort_by_key(|x| PROPS.iter().position(|y| y == x));
    }
    next
}

/// Whether a prop is out in the room right now.
pub fn is_out(pet: &PetState, p: PropId) -> bool {
    p.always_out() || pet.placed_props.contains(&p)
}

/// A line of words for the toast when something new turns up: "A potted sprout and a cosy rug".
pub fn fresh_words(fresh: &[PropId]) -> String {
    let names: Vec<String> = fresh.iter().map(|p| p.name().to_lowercase()).collect();
    let (last, rest) = match names.split_last() {
        Some(x) => x,
        None => return String::new(),
    };
    let mut out = if rest.is_empty() { last.clone() } else { format!("{} and {}", rest.join(", "), last) };
    if let Some(c) = out.get_mut(0..1) {
        c.make_ascii_uppercase();
    }
    out
}

/// What each prop out in the room gives him to do. The brain reads this and nothing else, so a prop that offers nothing (the rug, the
/// lights, the lamp, the ball) needs no code here.
pub fn offers(placed: &[PropId], hour: f32) -> Vec<ActionOffer> {
    let mut out = Vec::new();
    let night = !(5.0..21.0).contains(&hour);
    for p in placed {
        let id = p.id().to_string();
        let o = |action: ActionId, x: f32, y: f32, utility: f32, ms: (f32, f32), icon: Option<ThoughtIcon>| ActionOffer { id: action, object: RoomObject::Prop(id.clone()), target_x: x, target_y: y, utility, priority: Priority::Ambient, min_ms: ms.0, max_ms: ms.1, thought: icon };
        match p {
            PropId::PottedSprout => out.push(o(ActionId::WaterSprout, super::objects::stand_beside(p.x()), 0.0, 0.62, (5000.0, 8000.0), Some(ThoughtIcon::Leaf))),
            PropId::PaperPlane => out.push(o(ActionId::LaunchPaperPlane, super::objects::stand_beside(0.3), 0.0, 0.6, (4500.0, 6000.0), Some(ThoughtIcon::Exclaim))),
            PropId::TeaMug => out.push(o(ActionId::WarmPawsAtMug, super::potter::Spot::Desk.x(), 0.22, if night { 0.95 } else { 0.55 }, (7000.0, 12_000.0), Some(ThoughtIcon::Heart))),
            PropId::SketchbookStack => out.push(o(ActionId::FlipSketchbook, super::objects::stand_beside(p.x()), 0.0, 0.58, (6000.0, 10_000.0), Some(ThoughtIcon::Pencil))),
            PropId::MiniEasel => out.push(o(ActionId::AdmireMiniEasel, super::objects::stand_beside(p.x()), 0.0, 0.58, (6000.0, 10_000.0), Some(ThoughtIcon::Heart))),
            _ => {}
        }
    }
    out
}

/// The sprout grows a little with the days: how many leaves, and whether it has a flower.
pub fn sprout_growth(days: f64) -> (u8, bool) {
    let leaves = (2.0 + (days - 3.0).max(0.0) / 6.0).min(6.0) as u8;
    (leaves, days >= 21.0)
}

/// Reads the saved list, forgiving: a name that isn't a prop is left out.
pub fn lenient<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<PropId>, D::Error> {
    let v = Value::deserialize(d)?;
    let mut out: Vec<PropId> = Vec::new();
    if let Value::Array(a) = v {
        for x in a {
            if let Ok(p) = serde_json::from_value::<PropId>(x) {
                if !out.contains(&p) {
                    out.push(p);
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pet(days: f64, closeness: f64) -> PetState {
        PetState { days, closeness, ..Default::default() }
    }

    #[test]
    fn a_new_pet_has_his_ball_and_nothing_else() {
        let u = unlocked_props(&pet(0.0, 0.0), &MadeStats::default());
        assert_eq!(u, vec![PropId::EraserBall]);
    }

    #[test]
    fn each_prop_is_earned_by_its_own_thing() {
        let none = MadeStats::default();
        assert!(unlocked_props(&pet(3.0, 0.0), &none).contains(&PropId::PottedSprout));
        assert!(!unlocked_props(&pet(2.0, 0.0), &none).contains(&PropId::PottedSprout));
        let mut p = pet(0.0, 0.0);
        p.milestones.evening = true;
        assert!(unlocked_props(&p, &none).contains(&PropId::DeskLamp));
        let mut p = pet(0.0, 0.0);
        p.milestones.exported = true;
        assert!(unlocked_props(&p, &none).contains(&PropId::PaperPlane));
        assert!(unlocked_props(&pet(0.0, 0.0), &MadeStats { drawings: 5 }).contains(&PropId::SketchbookStack));
        assert!(!unlocked_props(&pet(0.0, 0.0), &MadeStats { drawings: 4 }).contains(&PropId::SketchbookStack));
        for (c, p) in [(30.0, PropId::CosyRug), (120.0, PropId::TeaMug), (350.0, PropId::FairyLights), (900.0, PropId::MiniEasel)] {
            assert!(unlocked_props(&pet(0.0, c), &none).contains(&p), "{p:?}");
            assert!(!unlocked_props(&pet(0.0, c - 1.0), &none).contains(&p), "{p:?}");
        }
        // Everything, at the top.
        let mut p = pet(40.0, 2000.0);
        p.milestones = Milestones { exported: true, evening: true, had_lamp: false };
        assert_eq!(unlocked_props(&p, &MadeStats { drawings: 9 }), PROPS.to_vec());
    }

    #[test]
    fn nothing_is_ever_taken_back() {
        let mut p = pet(10.0, 400.0);
        p.milestones.exported = true;
        let s = sync(&p, &MadeStats { drawings: 7 });
        let mut after = s.pet.clone();
        // Whatever earned them goes away: the drawings are let go, the numbers fall, the milestone is cleared.
        after.days = 0.0;
        after.closeness = 0.0;
        after.milestones = Milestones::default();
        let again = unlocked_props(&after, &MadeStats::default());
        for e in &s.pet.earned_props {
            assert!(again.contains(e), "{e:?} stays his");
        }
        // And asking again, with more, only ever adds.
        let more = sync(&after, &MadeStats { drawings: 99 });
        assert!(more.pet.earned_props.len() >= s.pet.earned_props.len());
    }

    #[test]
    fn what_he_earns_is_put_out_once_and_what_you_put_away_stays_away() {
        let p = pet(5.0, 130.0);
        let first = sync(&p, &MadeStats::default());
        assert!(first.fresh.contains(&PropId::PottedSprout) && first.fresh.contains(&PropId::CosyRug) && first.fresh.contains(&PropId::TeaMug));
        assert!(!first.fresh.contains(&PropId::EraserBall));
        for f in &first.fresh {
            assert!(first.pet.placed_props.contains(f));
        }
        let away = toggle(&first.pet, PropId::CosyRug);
        assert!(!is_out(&away, PropId::CosyRug));
        let again = sync(&away, &MadeStats::default());
        assert!(again.fresh.is_empty(), "nothing new, so nothing to announce");
        assert!(!is_out(&again.pet, PropId::CosyRug), "put away stays away");
        assert!(is_out(&toggle(&away, PropId::CosyRug), PropId::CosyRug));
        // He can't put out what he hasn't earned, and the ball stays.
        assert!(!toggle(&pet(0.0, 0.0), PropId::MiniEasel).placed_props.contains(&PropId::MiniEasel));
        assert!(is_out(&toggle(&first.pet, PropId::EraserBall), PropId::EraserBall));
    }

    #[test]
    fn the_five_that_give_him_something_to_do_each_say_so_and_only_while_out() {
        let all = PROPS.to_vec();
        let ids: Vec<ActionId> = offers(&all, 12.0).into_iter().map(|o| o.id).collect();
        for want in [ActionId::LaunchPaperPlane, ActionId::WaterSprout, ActionId::WarmPawsAtMug, ActionId::FlipSketchbook, ActionId::AdmireMiniEasel] {
            assert!(ids.contains(&want), "{want:?}");
        }
        assert_eq!(ids.len(), 5, "the rug, the lights, the lamp and the ball ask nothing of him");
        assert!(offers(&[PropId::EraserBall, PropId::CosyRug], 12.0).is_empty());
        let only = offers(&[PropId::TeaMug], 12.0);
        assert_eq!(only.len(), 1);
        for o in offers(&all, 3.0).into_iter().chain(offers(&all, 12.0)) {
            assert!((0.0..=1.0).contains(&o.target_x) && (0.0..=1.0).contains(&o.target_y));
            assert!(o.utility > 0.0 && o.utility <= 4.0 && o.min_ms > 0.0 && o.min_ms <= o.max_ms);
            assert_eq!(o.priority, Priority::Ambient);
        }
        // Warm paws are a nicer thing at night.
        let u = |h: f32| offers(&[PropId::TeaMug], h)[0].utility;
        assert!(u(22.0) > u(12.0));
    }

    #[test]
    fn the_lamp_that_was_already_there_stays_his() {
        let mut p = pet(20.0, 100.0);
        p.milestones.had_lamp = true;
        assert!(unlocked_props(&p, &MadeStats::default()).contains(&PropId::DeskLamp));
        assert!(is_evening(18.0) && !is_evening(12.0) && !is_evening(23.5));
    }

    #[test]
    fn a_damaged_list_keeps_what_makes_sense() {
        #[derive(Deserialize)]
        struct Holder {
            #[serde(default, deserialize_with = "lenient")]
            p: Vec<PropId>,
        }
        let h: Holder = serde_json::from_str(r#"{"p": ["teaMug", "dragon", 4, "teaMug", "cosyRug"]}"#).unwrap();
        assert_eq!(h.p, vec![PropId::TeaMug, PropId::CosyRug]);
        let h: Holder = serde_json::from_str(r#"{"p": "nope"}"#).unwrap();
        assert!(h.p.is_empty());
    }

    #[test]
    fn the_words_for_new_things_read_naturally_and_the_sprout_grows() {
        assert_eq!(fresh_words(&[PropId::CosyRug]), "Cosy rug");
        assert_eq!(fresh_words(&[PropId::PottedSprout, PropId::CosyRug, PropId::TeaMug]), "Potted sprout, cosy rug and tea mug");
        assert_eq!(fresh_words(&[]), "");
        assert_eq!(sprout_growth(3.0), (2, false));
        assert!(sprout_growth(40.0).1 && sprout_growth(40.0).0 <= 6);
        for p in PROPS {
            assert!(!p.name().contains('\u{2014}') && !p.earned_by().contains('\u{2014}') && !p.tip().contains('\u{2014}'));
            assert!((0.0..=1.0).contains(&p.x()));
        }
    }

    #[test]
    fn an_old_file_loads_with_nothing_earned_and_a_new_one_round_trips() {
        let old: PetState = serde_json::from_str(r#"{"metAt":1,"closeness":40,"days":9}"#).unwrap();
        assert!(old.earned_props.is_empty() && old.placed_props.is_empty() && old.milestones.is_blank());
        let s = sync(&old, &MadeStats::default());
        let back: PetState = serde_json::from_str(&serde_json::to_string(&s.pet).unwrap()).unwrap();
        assert_eq!(back, s.pet);
        assert!(!serde_json::to_string(&PetState::default()).unwrap().contains("earnedProps"));
    }
}
