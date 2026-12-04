//! What there is to do in his room. Everything in it (the cushion, the window, the desk, the bowl, a drawing on the wall, your sprite on
//! the floor, your pointer) says what he could do with it, how much he'd like to, and where to go for it. The brain only reads that list,
//! so a new toy or a new room prop needs nothing changed in how he thinks: it just says what it offers.
//!
//! Pure functions over plain data. [`WorldSnapshot`] is everything the brain is told about the world for one decision.

use super::drives::Drives;
use super::personality::Personality;
use super::potter::Spot;
use super::sky::Weather;
use super::visitor::VisitorKind;
use super::Fuss;

/// How long after you last changed the drawing he still counts you as drawing, in milliseconds.
pub const DRAWING_MS: f64 = 12_000.0;
/// How long he stays proud of a save or an export, in milliseconds.
pub const FINISHED_MS: f64 = 6000.0;
/// How long a scratch, a colour or a drawing from you is still news, in milliseconds.
pub const FUSS_MS: f64 = 4000.0;

/// Which of his appetites a doing is about, for settling them and for how a personality weighs it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Sleep,
    Rest,
    Look,
    Play,
    Snack,
    Create,
    Social,
    Stroll,
}

/// Who wins when two things want him. A higher one cuts across a lower one at once; the same one waits its turn.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Priority {
    /// Whatever he fancies.
    Ambient = 0,
    /// Something just happened that he'd notice (you are drawing, you saved, you hit Undo a lot).
    Reactive = 1,
    /// You touched him.
    Tactile = 2,
    /// Another part of Frameling is calling him away. Handled by the house, never by the brain.
    #[allow(dead_code)]
    Door = 3,
}

/// The things in his room that offer something.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum RoomObject {
    Cushion,
    Window,
    /// The pool of sun on his floor.
    Sunbeam,
    Desk,
    Bowl,
    /// One of your drawings on his wall, by its place there.
    WallFrame(usize),
    /// Your sprite on his floor, by its id.
    Toy(String),
    /// A prop of his room, by its id (`props.rs`).
    Prop(String),
    /// Where your pointer is, in his room.
    Cursor,
    /// Nothing in particular: the room itself.
    Floor,
}

/// What he could do. Each is one thing he sets off to do and finishes.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum ActionId {
    Nap,
    /// A nap in the pool of sun from his window.
    SunNap,
    DeepSleep,
    Wake,
    Rest,
    /// A wander to one of the waypoints along the room.
    Stroll(u8),
    LookOut,
    /// Something has come to his window: a bird, a butterfly, a leaf.
    WatchVisitor(VisitorKind),
    LookAtFrame(String),
    Snack,
    Admire,
    DeskDoodle,
    DeskCoWork,
    PlayToy(String),
    Hop,
    WatchCursor,
    ShowOff,
    UndoSympathy,
    Celebrate,
    Fussed(Fuss),
    Greet,
    /// A wave across the room, to say hello.
    CheckIn,
    /// You flung a toy: he goes after it and bats it back. The room drives where he goes; this is what his mind is doing meanwhile.
    ChaseToy(String),
    /// You tossed him a colour: he hops over to catch it.
    CatchTreat,
    /// He launches his paper plane across the room and goes after it.
    LaunchPaperPlane,
    /// A little water for the sprout.
    WaterSprout,
    /// Warm paws round the mug on his desk.
    WarmPawsAtMug,
    /// A flick through the sketchbooks.
    FlipSketchbook,
    /// A good look at his little easel.
    AdmireMiniEasel,
    /// He sits beside the hourglass and works quietly for as long as you do (a focus sprint).
    FocusAtDesk,
}

impl ActionId {
    pub fn kind(&self) -> Kind {
        match self {
            ActionId::Nap | ActionId::SunNap | ActionId::DeepSleep => Kind::Sleep,
            ActionId::Wake | ActionId::Rest => Kind::Rest,
            ActionId::Stroll(_) => Kind::Stroll,
            ActionId::LookOut | ActionId::WatchVisitor(_) | ActionId::LookAtFrame(_) | ActionId::WatchCursor => Kind::Look,
            ActionId::Snack => Kind::Snack,
            ActionId::Admire | ActionId::DeskDoodle | ActionId::DeskCoWork => Kind::Create,
            ActionId::PlayToy(_) | ActionId::Hop | ActionId::ChaseToy(_) => Kind::Play,
            ActionId::CatchTreat => Kind::Snack,
            ActionId::LaunchPaperPlane => Kind::Play,
            ActionId::WaterSprout => Kind::Look,
            ActionId::WarmPawsAtMug => Kind::Rest,
            ActionId::FlipSketchbook | ActionId::AdmireMiniEasel | ActionId::FocusAtDesk => Kind::Create,
            ActionId::ShowOff | ActionId::UndoSympathy | ActionId::Celebrate | ActionId::Fussed(_) | ActionId::Greet | ActionId::CheckIn => Kind::Social,
        }
    }

    /// True for the two sleeps.
    #[cfg(test)]
    pub fn is_sleep(&self) -> bool {
        self.kind() == Kind::Sleep
    }
}

/// The little picture in his thought bubble (`thought.rs`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThoughtIcon {
    Sprite,
    Colour,
    Pencil,
    Moon,
    Heart,
    Question,
    Exclaim,
    #[allow(dead_code)]
    Gift,
    Bird,
    Butterfly,
    Leaf,
    Sun,
}

impl ThoughtIcon {
    /// What he thinks of when he sees a visitor.
    pub fn of_visitor(k: VisitorKind) -> ThoughtIcon {
        match k {
            VisitorKind::Bird => ThoughtIcon::Bird,
            VisitorKind::Butterfly => ThoughtIcon::Butterfly,
            VisitorKind::Leaf => ThoughtIcon::Leaf,
        }
    }
}

/// One thing he could do, as the object that offers it describes it.
#[derive(Clone, PartialEq, Debug)]
pub struct ActionOffer {
    pub id: ActionId,
    pub object: RoomObject,
    /// Where along his room it happens, 0 (left wall) to 1 (right).
    pub target_x: f32,
    /// How high: 0 on the floor, 0.22 at the desk top, 0.45 on the windowsill.
    pub target_y: f32,
    /// How much he'd like it, before anything else is weighed: 0 to 2.
    pub utility: f32,
    pub priority: Priority,
    /// He sticks at it at least this long unless something higher cuts in, in milliseconds.
    pub min_ms: f32,
    pub max_ms: f32,
    pub thought: Option<ThoughtIcon>,
}

/// An item in his room that has a place along it: one of your drawings on his wall, or your sprite on his floor.
#[derive(Clone, PartialEq, Debug)]
pub struct RoomItem {
    pub id: String,
    pub x: f32,
}

/// A scratch, a colour or a drawing you gave him, and how long ago.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct FussSeen {
    pub kind: Fuss,
    /// A number that is different for each one, so the same one is never taken twice.
    pub serial: u64,
    pub age_ms: f64,
}

/// What the brain works out for itself each tick about what is news and what it has dealt with already.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct News {
    pub fuss: Option<Fuss>,
    pub finished: bool,
    pub greet: bool,
    pub undo: bool,
    /// A toy was flung and he hasn't gone after it yet.
    pub toss: bool,
    /// A treat was tossed and he hasn't gone after it yet.
    pub treat: bool,
    /// Something is at his window and he hasn't looked yet.
    pub visitor: Option<VisitorKind>,
}

/// Everything he's told about the world for one decision.
#[derive(Clone, Debug)]
pub struct WorldSnapshot {
    /// The hour of the day, 0 to 24, as it is where you are.
    pub hour: f32,
    /// Where he stands along his room, 0 to 1.
    pub x: f32,
    /// Milliseconds since you last changed the drawing. Infinity when you haven't, this run, or when the drawing was only opened.
    pub since_edit_ms: f64,
    /// Milliseconds since anything moved in Frameling.
    pub since_input_ms: f64,
    /// Strokes in the last few seconds.
    pub stroke_tempo: u32,
    /// You have undone a lot just now: it isn't going well.
    pub undo_struggling: bool,
    /// The last save or export, if there was one: a number for it, and how long ago.
    pub finished: Option<(u64, f64)>,
    pub fuss: Option<FussSeen>,
    /// Back after a break and it's the first moments.
    pub greeting: bool,
    pub has_colours: bool,
    /// Your drawings on his wall, in order.
    pub wall: Vec<RoomItem>,
    /// Your sprite on his floor, if you have one.
    pub toys: Vec<RoomItem>,
    /// Where your pointer is along his room, when it's over it.
    pub cursor_x: Option<f32>,
    /// He knows at least one trick.
    pub tricks_known: bool,
    /// He keeps you company at his desk while you draw. A choice.
    pub coworks: bool,
    /// You're drawing in pixels, so he thinks of sprites rather than pencils.
    pub pixel_art: bool,
    /// The toy you flung last, by a number that is different for each fling, and which one it was.
    pub toss: Option<(u64, String)>,
    /// The treat you tossed last, by a number that is different for each one.
    pub treat: Option<u64>,
    /// How far across his room he can go, in pixels, so he knows how long a hop over there takes.
    pub span_px: f32,
    /// What the weather is outside his window.
    pub weather: Weather,
    /// The pool of sun on his floor: where along his room it is and how strong, when there is one.
    pub sunbeam: Option<(f32, f32)>,
    /// Whoever is at his window: a number for it, what it is and how many seconds it has left.
    pub visitor: Option<(u64, VisitorKind, f32)>,
    /// The lamp on his desk is on.
    pub lamp_on: bool,
    /// The props out in his room, which give him things to do (`props.rs`).
    pub props: Vec<super::props::PropId>,
    /// A focus sprint is on: he sits at his desk beside the hourglass until it is over (`focus.rs`).
    pub focus: bool,
    /// Filled in by the brain: he's in a deep sleep.
    pub asleep: bool,
    /// Filled in by the brain: what is news and not yet dealt with.
    pub news: News,
}

impl Default for WorldSnapshot {
    fn default() -> WorldSnapshot {
        WorldSnapshot {
            hour: 12.0,
            x: Spot::Middle.x(),
            since_edit_ms: f64::INFINITY,
            since_input_ms: 0.0,
            stroke_tempo: 0,
            undo_struggling: false,
            finished: None,
            fuss: None,
            greeting: false,
            has_colours: false,
            wall: Vec::new(),
            toys: Vec::new(),
            cursor_x: None,
            tricks_known: false,
            coworks: true,
            pixel_art: false,
            toss: None,
            treat: None,
            span_px: 240.0,
            weather: Weather::Clear,
            sunbeam: None,
            visitor: None,
            lamp_on: false,
            props: Vec::new(),
            focus: false,
            asleep: false,
            news: News::default(),
        }
    }
}

impl WorldSnapshot {
    /// You are in the middle of drawing.
    pub fn drawing(&self) -> bool {
        self.since_edit_ms < DRAWING_MS
    }
}

/// 0 up to 1 between two edges, eased.
pub fn smoothstep(lo: f64, hi: f64, x: f64) -> f32 {
    let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    (t * t * (3.0 - 2.0 * t)) as f32
}

/// How much a drive makes him want its doing: never nothing, and most of all when it's high.
fn want(drive: f32) -> f32 {
    0.2 + 0.9 * drive
}

/// Where he stands to look at something at `x`: just to the side of it towards the middle of the room, so he doesn't hide it.
pub fn stand_beside(x: f32) -> f32 {
    (if x > 0.5 { x - 0.18 } else { x + 0.18 }).clamp(0.0, 1.0)
}

/// The waypoints he strolls between.
pub const STROLL_X: [f32; 3] = [0.28, 0.52, 0.78];

fn offer(id: ActionId, object: RoomObject, target_x: f32, target_y: f32, utility: f32, priority: Priority, ms: (f32, f32), thought: Option<ThoughtIcon>) -> ActionOffer {
    ActionOffer { id, object, target_x, target_y, utility: utility.clamp(0.0, 4.0), priority, min_ms: ms.0, max_ms: ms.1, thought }
}

/// Everything he could do right now, from what is in the room and what he feels like. The list is never empty.
pub fn collect_offers(w: &WorldSnapshot, d: &Drives, p: &Personality) -> Vec<ActionOffer> {
    use ActionId as A;
    use Priority::*;
    use RoomObject as R;
    let idle = w.since_input_ms;
    let here = w.x;
    let mut out: Vec<ActionOffer> = Vec::new();

    // The cushion.
    let rested = 0.25 + 0.75 * smoothstep(5000.0, 40_000.0, idle);
    out.push(offer(A::Nap, R::Cushion, Spot::Bed.x(), 0.0, (0.15 + 0.95 * (1.0 - d.energy).powf(1.2)) * rested, Ambient, (9000.0, 20_000.0), Some(ThoughtIcon::Moon)));
    // Left alone a few minutes, a nap turns into a proper sleep, and it climbs past everything else on the way there.
    if idle > 100_000.0 {
        out.push(offer(A::DeepSleep, R::Cushion, Spot::Bed.x(), 0.0, 3.4 * smoothstep(100_000.0, 180_000.0, idle), Ambient, (30_000.0, 90_000.0), Some(ThoughtIcon::Moon)));
    }
    if w.asleep && idle < 1500.0 {
        out.push(offer(A::Wake, R::Cushion, here, 0.0, 3.0, Reactive, (1400.0, 1400.0), None));
    }

    // The pool of sun on his floor, when the sun comes in: a good place for a nap.
    if let Some((bx, strength)) = w.sunbeam {
        let drowsy = 0.35 + 1.0 * (1.0 - d.energy).powf(1.1);
        let settled = 0.35 + 0.65 * smoothstep(3000.0, 30_000.0, idle);
        out.push(offer(A::SunNap, R::Sunbeam, bx.clamp(0.0, 1.0), 0.0, drowsy * (0.55 + 0.45 * strength.clamp(0.0, 1.0)) * settled, Ambient, (10_000.0, 22_000.0), Some(ThoughtIcon::Sun)));
    }

    // The window, and whatever is at it.
    let weather_pull = if matches!(w.weather, Weather::Rain | Weather::Snow) { 1.35 } else { 1.0 };
    out.push(offer(A::LookOut, R::Window, Spot::Window.x(), 0.45, want(d.curiosity) * 0.9 * weather_pull, Ambient, (8000.0, 16_000.0), Some(ThoughtIcon::Question)));
    if let (Some(kind), Some((_, _, left))) = (w.news.visitor, w.visitor) {
        // He watches for a good part of its stay, and not past it.
        let ms = (left * 1000.0 * 0.85).clamp(2500.0, 16_000.0);
        out.push(offer(A::WatchVisitor(kind), R::Window, Spot::Window.x(), 0.45, 2.1, Reactive, (ms, ms), Some(ThoughtIcon::of_visitor(kind))));
    }

    // The desk: his own drawing, and drawing along with you.
    // The lamp being on makes it cosier to draw.
    let lamp = if w.lamp_on { 1.18 } else { 1.0 };
    out.push(offer(A::DeskDoodle, R::Desk, Spot::Desk.x(), 0.22, want(d.creativity) * 0.8 * lamp, Ambient, (8000.0, 16_000.0), Some(ThoughtIcon::Pencil)));
    if w.coworks && w.drawing() {
        // Strongest just after a stroke and fading as you stop, so he settles down at the desk and drifts off again when you do.
        let fresh = (1.0 - w.since_edit_ms / DRAWING_MS).clamp(0.0, 1.0).sqrt() as f32;
        let icon = if w.pixel_art { ThoughtIcon::Sprite } else { ThoughtIcon::Pencil };
        out.push(offer(A::DeskCoWork, R::Desk, Spot::Desk.x(), 0.22, 1.1 + 0.85 * fresh, Reactive, (12_000.0, 24_000.0), Some(icon)));
    }

    // The bowl and his pencils, once he has tasted a colour.
    if w.has_colours {
        out.push(offer(A::Snack, R::Bowl, Spot::Bowl.x(), 0.0, want(d.snackiness), Ambient, (5000.0, 9000.0), Some(ThoughtIcon::Colour)));
        out.push(offer(A::Admire, R::Floor, here, 0.0, 0.1 + 0.6 * want(d.creativity), Ambient, (6000.0, 10_000.0), Some(ThoughtIcon::Pencil)));
    }

    // Your drawings on his wall.
    for (i, f) in w.wall.iter().enumerate() {
        out.push(offer(A::LookAtFrame(f.id.clone()), R::WallFrame(i), stand_beside(f.x), 0.0, want(d.curiosity) * 0.8, Ambient, (6000.0, 10_000.0), Some(ThoughtIcon::Heart)));
    }
    // Your sprite on his floor.
    for t in &w.toys {
        out.push(offer(A::PlayToy(t.id.clone()), R::Toy(t.id.clone()), stand_beside(t.x), 0.0, want(d.playfulness) * (0.5 + 0.5 * d.energy) * 1.05 * if p.favourite_toy() == Some(t.id.as_str()) { 1.25 } else { 1.0 }, Ambient, (6000.0, 12_000.0), Some(ThoughtIcon::Sprite)));
    }
    // Your pointer in his room.
    if let Some(cx) = w.cursor_x {
        out.push(offer(A::WatchCursor, R::Cursor, cx.clamp(0.0, 1.0), 0.0, 0.45 + 0.7 * d.curiosity, Ambient, (2500.0, 6000.0), Some(ThoughtIcon::Exclaim)));
    }

    // What is out in his room: a sprout to water, a plane to launch, a mug, sketchbooks, an easel.
    out.extend(super::props::offers(&w.props, w.hour));
    // A focus sprint: he settles at his desk beside the hourglass and stays, drawing quietly, the whole time. Nothing cuts across it but
    // a touch, so he is easy to see keeping you company, and it never asks anything of you.
    if w.focus {
        out.push(offer(A::FocusAtDesk, R::Desk, Spot::Desk.x(), 0.22, 3.2, Reactive, (60_000.0, 60_000.0), Some(ThoughtIcon::Pencil)));
    }

    // Nothing in particular: a hop, a wander, a sit. These are why the list is never empty.
    out.push(offer(A::Hop, R::Floor, here, 0.0, want(d.playfulness) * 0.7 * (0.4 + 0.6 * d.energy), Ambient, (2500.0, 4000.0), None));
    for (i, x) in STROLL_X.iter().enumerate() {
        if (x - here).abs() > 0.06 {
            out.push(offer(A::Stroll(i as u8), R::Floor, *x, 0.0, 0.4 + 0.35 * d.curiosity, Ambient, (3000.0, 6000.0), None));
        }
    }
    out.push(offer(A::Rest, R::Floor, here, 0.0, 0.45, Ambient, (3000.0, 8000.0), None));
    // A wave hello, now and then, when he's been wanting company. Never while you are drawing: he doesn't nag.
    let in_flow = if w.drawing() { 0.25 } else { 1.0 };
    out.push(offer(A::CheckIn, R::Floor, here, 0.0, want(d.sociability) * 0.85 * in_flow, Ambient, (3500.0, 6000.0), Some(ThoughtIcon::Heart)));
    if w.tricks_known {
        out.push(offer(A::ShowOff, R::Floor, here, 0.0, 0.3 + 0.4 * d.sociability + 0.15 * d.playfulness + 0.2 * p.social_style.clamp(-1.0, 1.0), Ambient, (1500.0, 1500.0), Some(ThoughtIcon::Exclaim)));
    }

    // Things that just happened.
    if w.news.undo {
        out.push(offer(A::UndoSympathy, R::Floor, here, 0.0, 2.0, Reactive, (3500.0, 5000.0), Some(ThoughtIcon::Heart)));
    }
    if w.news.finished {
        out.push(offer(A::Celebrate, R::Floor, here, 0.0, 2.4, Reactive, (4000.0, 5000.0), Some(ThoughtIcon::Heart)));
    }
    if w.news.greet {
        out.push(offer(A::Greet, R::Floor, here, 0.0, 2.2, Reactive, (3500.0, 5000.0), Some(ThoughtIcon::Heart)));
    }
    if let Some(f) = w.news.fuss {
        out.push(offer(A::Fussed(f), R::Floor, here, 0.0, 2.6, Tactile, (3000.0, 4000.0), Some(ThoughtIcon::Heart)));
    }
    // You threw him something. Where he goes is the room's to say, since it flies; this just makes him up for it, and it ends when the toy
    // lies still. The long time is only a safety net.
    if let (true, Some((_, id))) = (w.news.toss, &w.toss) {
        out.push(offer(A::ChaseToy(id.clone()), R::Toy(id.clone()), here, 0.0, 2.8, Tactile, (90_000.0, 90_000.0), None));
    }
    if w.news.treat {
        out.push(offer(A::CatchTreat, R::Floor, here, 0.0, 3.6, Tactile, (30_000.0, 30_000.0), None));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> WorldSnapshot {
        WorldSnapshot { has_colours: true, wall: vec![RoomItem { id: "w1".into(), x: 0.62 }], toys: vec![RoomItem { id: "t1".into(), x: 0.34 }], tricks_known: true, ..Default::default() }
    }

    fn ids(o: &[ActionOffer]) -> Vec<ActionId> {
        o.iter().map(|x| x.id.clone()).collect()
    }

    #[test]
    fn the_list_is_never_empty_and_every_offer_is_inside_the_room() {
        let d = Drives::for_hour(12.0);
        let p = Personality::default();
        let bare = collect_offers(&WorldSnapshot::default(), &d, &p);
        assert!(bare.len() >= 5);
        for w in [WorldSnapshot::default(), world(), WorldSnapshot { since_input_ms: 400_000.0, ..world() }] {
            for o in collect_offers(&w, &d, &p) {
                assert!((0.0..=1.0).contains(&o.target_x) && (0.0..=1.0).contains(&o.target_y), "{:?}", o.id);
                assert!(o.utility.is_finite() && (0.0..=4.0).contains(&o.utility));
                assert!(o.min_ms <= o.max_ms && o.min_ms > 0.0);
            }
        }
    }

    #[test]
    fn what_is_in_the_room_is_what_he_is_offered() {
        let d = Drives::for_hour(12.0);
        let p = Personality::default();
        let a = ids(&collect_offers(&WorldSnapshot::default(), &d, &p));
        assert!(!a.contains(&ActionId::Snack) && !a.iter().any(|x| matches!(x, ActionId::PlayToy(_) | ActionId::LookAtFrame(_) | ActionId::ShowOff)));
        let b = ids(&collect_offers(&world(), &d, &p));
        assert!(b.contains(&ActionId::Snack) && b.contains(&ActionId::PlayToy("t1".into())) && b.contains(&ActionId::LookAtFrame("w1".into())) && b.contains(&ActionId::ShowOff));
        // A new toy is one more offer and nothing else changed.
        let mut w = world();
        w.toys.push(RoomItem { id: "t2".into(), x: 0.4 });
        assert_eq!(collect_offers(&w, &d, &p).len(), collect_offers(&world(), &d, &p).len() + 1);
        // The pointer.
        assert!(!a.contains(&ActionId::WatchCursor));
        assert!(ids(&collect_offers(&WorldSnapshot { cursor_x: Some(0.4), ..Default::default() }, &d, &p)).contains(&ActionId::WatchCursor));
    }

    #[test]
    fn drawing_brings_the_desk_up_and_a_choice_to_leave_him_be_takes_it_away() {
        let d = Drives::for_hour(12.0);
        let p = Personality::default();
        let at = |ms: f64, cow: bool| collect_offers(&WorldSnapshot { since_edit_ms: ms, coworks: cow, ..Default::default() }, &d, &p).into_iter().find(|o| o.id == ActionId::DeskCoWork);
        let fresh = at(100.0, true).expect("while you draw");
        assert_eq!(fresh.priority, Priority::Reactive);
        assert!(fresh.utility > 1.8, "{}", fresh.utility);
        assert!(at(11_000.0, true).unwrap().utility < fresh.utility);
        assert!(at(13_000.0, true).is_none(), "twelve seconds on, you have stopped");
        assert!(at(100.0, false).is_none(), "left alone when you ask");
    }

    #[test]
    fn a_long_quiet_lifts_the_deep_sleep_above_everything_else_and_only_then() {
        let d = Drives::for_hour(12.0);
        let p = Personality::default();
        let best = |idle: f64| {
            let o = collect_offers(&WorldSnapshot { since_input_ms: idle, ..world() }, &d, &p);
            let deep = o.iter().find(|x| x.id == ActionId::DeepSleep).map_or(0.0, |x| x.utility);
            let other = o.iter().filter(|x| x.id != ActionId::DeepSleep).map(|x| x.utility).fold(0.0, f32::max);
            (deep, other)
        };
        assert_eq!(best(60_000.0).0, 0.0);
        let (mut last, _) = best(100_001.0);
        for s in [120_000.0, 140_000.0, 160_000.0, 179_000.0] {
            let (deep, _) = best(s);
            assert!(deep > last, "it climbs smoothly: {deep} > {last} at {s}");
            last = deep;
        }
        let (deep, other) = best(181_000.0);
        assert!(deep > other + 1.0, "{deep} vs {other}");
    }

    #[test]
    fn news_makes_its_own_offers_at_the_right_priority() {
        let d = Drives::for_hour(12.0);
        let p = Personality::default();
        let with = |n: News| collect_offers(&WorldSnapshot { news: n, ..Default::default() }, &d, &p);
        let o = with(News { fuss: Some(Fuss::Stroked), finished: true, greet: true, undo: true, ..Default::default() });
        let pri = |id: ActionId| o.iter().find(|x| x.id == id).map(|x| x.priority);
        assert_eq!(pri(ActionId::Fussed(Fuss::Stroked)), Some(Priority::Tactile));
        assert_eq!(pri(ActionId::Celebrate), Some(Priority::Reactive));
        assert_eq!(pri(ActionId::UndoSympathy), Some(Priority::Reactive));
        assert_eq!(pri(ActionId::Greet), Some(Priority::Reactive));
        // A thrown toy and a tossed treat are answered like a touch.
        let toss = collect_offers(&WorldSnapshot { toss: Some((1, "eraser".into())), news: News { toss: true, treat: true, ..Default::default() }, ..Default::default() }, &d, &p);
        assert_eq!(toss.iter().find(|x| x.id == ActionId::ChaseToy("eraser".into())).map(|x| x.priority), Some(Priority::Tactile));
        assert_eq!(toss.iter().find(|x| x.id == ActionId::CatchTreat).map(|x| x.priority), Some(Priority::Tactile));
        assert!(!collect_offers(&WorldSnapshot { toss: Some((1, "eraser".into())), ..Default::default() }, &d, &p).iter().any(|x| matches!(x.id, ActionId::ChaseToy(_))), "only news is chased");
        assert!(with(News::default()).iter().all(|x| x.priority == Priority::Ambient));
        let wake = collect_offers(&WorldSnapshot { asleep: true, since_input_ms: 300.0, ..Default::default() }, &d, &p);
        assert!(wake.iter().any(|x| x.id == ActionId::Wake));
        assert!(!collect_offers(&WorldSnapshot { asleep: true, since_input_ms: 90_000.0, ..Default::default() }, &d, &p).iter().any(|x| x.id == ActionId::Wake));
    }

    #[test]
    fn priorities_rank_as_documented() {
        assert!(Priority::Ambient < Priority::Reactive && Priority::Reactive < Priority::Tactile && Priority::Tactile < Priority::Door);
        assert_eq!(smoothstep(0.0, 10.0, -1.0), 0.0);
        assert_eq!(smoothstep(0.0, 10.0, 99.0), 1.0);
        assert!((smoothstep(0.0, 10.0, 5.0) - 0.5).abs() < 1e-6);
    }
}
