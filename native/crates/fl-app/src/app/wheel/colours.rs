//! The colour wheel: the tool wheel's sibling for colours. Hold Shift and the backtick key (or the pen button set to "Open the colour
//! wheel") and a ring of colour swatches opens round the pointer. Flick toward one and let go to make it colour A; tap the key to leave
//! the ring open and click one. It is the same ring (`ring.rs`), the same motion and the same picture (`paint.rs`) as the tool wheel;
//! only the places are different, and these are what this file works out (pure, tested): which colours go on the ring, which place
//! holds the colour in hand, and what a pick does.
//!
//! Twelve places, so the colours that fit are the recent ones first (up to six, newest at the top, going round clockwise), then the
//! drawing's own: its swatches, and on a pixel layer its palette first. Anything left over goes to the older recent colours. A colour
//! that turns up twice shows once.

use egui::Color32;
use fl_doc::colour::parse_hex;
use serde_json::Value;

use super::ring::SLOTS;

/// How many of the recent colours come before the drawing's own when there are more than the ring holds.
pub const RECENT_FIRST: usize = 6;

/// The four bytes a colour is, for telling two spellings of one colour apart (`#F80` and `#ff8800`).
fn bytes(hex: &str) -> Option<[u8; 4]> {
    parse_hex(hex)
}

/// Two colours are the same one.
pub fn same(a: &str, b: &str) -> bool {
    match (bytes(a), bytes(b)) {
        (Some(x), Some(y)) => x == y,
        _ => a.trim().eq_ignore_ascii_case(b.trim()),
    }
}

/// The colours that go on the ring, in order: at most twelve, none twice, none that can't be drawn.
pub fn choose(recent: &[String], document: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let add = |out: &mut Vec<String>, c: &String| {
        if out.len() < SLOTS && bytes(c).is_some() && !out.iter().any(|o| same(o, c)) {
            out.push(c.clone());
        }
    };
    for c in recent.iter().take(RECENT_FIRST) {
        add(&mut out, c);
    }
    for c in document {
        add(&mut out, c);
    }
    for c in recent.iter().skip(RECENT_FIRST) {
        add(&mut out, c);
    }
    out
}

/// The drawing's own colours: its swatches, and on a pixel layer its palette ahead of them.
pub fn document_colours(doc: &Value, pixel: bool) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if pixel {
        out.extend(crate::app::draw::pixel::edit::doc_palette(doc).colors);
    }
    if let Some(list) = doc.get("swatches").and_then(Value::as_array) {
        out.extend(list.iter().filter_map(|s| s.get("color").and_then(Value::as_str)).map(str::to_string));
    }
    out
}

/// The colours you have set on places yourself, from the top, clockwise (`colour-wheel.json`). A pinned colour keeps its place however
/// the recent colours change; every other place is filled in by `choose`.
/// Where colour A sits unless you move it: the top.
pub const A_AT: usize = 0;
/// Where colour B sits unless you move it: the bottom.
pub const B_AT: usize = SLOTS / 2;

#[derive(Clone, PartialEq, Debug)]
pub struct Pins {
    pub slots: Vec<Option<String>>,
    /// The place that always shows colour A, and the one that always shows colour B (`None`: not on the ring). Set in Preferences.
    pub a_at: Option<usize>,
    pub b_at: Option<usize>,
}

impl Default for Pins {
    fn default() -> Pins {
        Pins { slots: vec![None; SLOTS], a_at: Some(A_AT), b_at: Some(B_AT) }
    }
}

impl Pins {
    /// Reads what was kept, forgivingly: a missing or damaged file is no pins, a short list is filled out, a long one cut, and anything
    /// that is not a colour is no pin.
    pub fn from_json(v: &Value) -> Pins {
        let mut slots: Vec<Option<String>> = v.get("pins").and_then(Value::as_array).map(|a| a.iter().take(SLOTS).map(|x| x.as_str().filter(|c| bytes(c).is_some()).map(str::to_owned)).collect()).unwrap_or_default();
        slots.resize(SLOTS, None);
        // Missing means where they start out; null means off the ring.
        let at = |k: &str, d: usize| match v.get(k) {
            None => Some(d),
            Some(Value::Null) => None,
            Some(x) => x.as_u64().map(|n| n as usize).filter(|n| *n < SLOTS).or(Some(d)),
        };
        let mut p = Pins { slots, a_at: at("aAt", A_AT), b_at: at("bAt", B_AT) };
        if p.a_at.is_some() && p.a_at == p.b_at {
            p.b_at = None;
        }
        p
    }

    pub fn to_json(&self) -> Value {
        serde_json::json!({ "pins": self.slots, "aAt": self.a_at, "bAt": self.b_at })
    }

    /// Moves colour A's place (`b` false) or colour B's. Onto the other one's place, the two swap.
    pub fn set_at(&mut self, b: bool, at: Option<usize>) {
        let at = at.filter(|n| *n < SLOTS);
        let (mine, other) = if b { (self.b_at, self.a_at) } else { (self.a_at, self.b_at) };
        let other = if at.is_some() && at == other { mine } else { other };
        if b {
            (self.b_at, self.a_at) = (at, other);
        } else {
            (self.a_at, self.b_at) = (at, other);
        }
    }

    /// 'A' or 'B' for a place that always shows that colour.
    pub fn locked(&self, slot: usize) -> Option<char> {
        if self.a_at == Some(slot) {
            Some('A')
        } else if self.b_at == Some(slot) {
            Some('B')
        } else {
            None
        }
    }

    /// Pins `colour` on place `slot`. A colour is pinned once: one already pinned elsewhere moves. `false` when there is no such place or
    /// it was already there.
    pub fn put(&mut self, slot: usize, colour: &str) -> bool {
        if slot >= SLOTS || bytes(colour).is_none() || self.slots[slot].as_deref().is_some_and(|c| same(c, colour)) {
            return false;
        }
        for s in self.slots.iter_mut() {
            if s.as_deref().is_some_and(|c| same(c, colour)) {
                *s = None;
            }
        }
        self.slots[slot] = Some(colour.to_lowercase());
        true
    }

    /// Takes the pin off place `slot`, which goes back to being filled in by itself. `false` when there was none.
    pub fn unpin(&mut self, slot: usize) -> bool {
        self.slots.get_mut(slot).and_then(Option::take).is_some()
    }

    pub fn any(&self) -> bool {
        self.slots.iter().any(Option::is_some)
    }
}

pub fn path() -> Option<std::path::PathBuf> {
    crate::app::shell::prefs::config_dir().map(|d| d.join("colour-wheel.json"))
}

pub fn load() -> Pins {
    path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str::<Value>(&s).ok()).map(|v| Pins::from_json(&v)).unwrap_or_default()
}

pub fn save(p: &Pins) {
    let Some(path) = path() else { return };
    crate::app::shell::prefs::write_atomic(&path, &serde_json::to_vec_pretty(&p.to_json()).unwrap_or_default());
}

/// The twelve places as they are drawn: the pinned colours where they were pinned, and the rest filled in, from the top, with `choose`'s
/// colours that are not pinned already.
/// Colour A's and colour B's places show them (B's is empty when B is none), and neither turns up again elsewhere.
pub fn layout(pins: &Pins, recent: &[String], document: &[String], a: &str, b: Option<&str>) -> Vec<Option<String>> {
    let pin_of = |s: usize| if pins.locked(s).is_some() { None } else { pins.slots.get(s).cloned().flatten() };
    let shown_ab = |c: &String| (pins.a_at.is_some() && same(c, a)) || (pins.b_at.is_some() && b.is_some_and(|b| same(c, b)));
    let taken = |c: &String| (0..SLOTS).filter_map(pin_of).any(|p| same(&p, c)) || shown_ab(c);
    let (recent, document): (Vec<String>, Vec<String>) = (recent.iter().filter(|c| !taken(c)).cloned().collect(), document.iter().filter(|c| !taken(c)).cloned().collect());
    let mut free = choose(&recent, &document).into_iter();
    (0..SLOTS)
        .map(|s| match pins.locked(s) {
            Some('A') => Some(a.to_string()).filter(|c| bytes(c).is_some()),
            Some(_) => b.map(str::to_string).filter(|c| bytes(c).is_some()),
            None => pin_of(s).or_else(|| free.next()),
        })
        .collect()
}

/// The place that holds colour `current`, if it is on the ring: it starts out chosen, so a let-go that never moved keeps it.
pub fn place_of(list: &[Option<String>], current: &str) -> Option<usize> {
    list.iter().position(|c| c.as_deref().is_some_and(|c| same(c, current)))
}

/// What a pick does: the colour colour A becomes, or `None` when nothing changes (an empty place, or the colour A already is).
pub fn pick(list: &[Option<String>], slot: usize, current: &str) -> Option<String> {
    list.get(slot)?.as_ref().filter(|c| !same(c, current)).cloned()
}

/// The colour as egui draws it. `None` for something that is not a colour.
pub fn colour32(hex: &str) -> Option<Color32> {
    bytes(hex).map(|[r, g, b, a]| Color32::from_rgba_unmultiplied(r, g, b, a))
}

/// Its name on the ring: the hex code in capitals, with the opacity when it is see-through.
pub fn label(hex: &str) -> String {
    match bytes(hex) {
        Some([r, g, b, 255]) => format!("#{r:02X}{g:02X}{b:02X}"),
        Some([r, g, b, a]) => format!("#{r:02X}{g:02X}{b:02X} {}%", (a as f32 / 255.0 * 100.0).round()),
        None => hex.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::wheel::{ring::Done, Frame, Wheel};
    use crate::app::pen::sample::RawPen;
    use crate::app::wheel::places::{Kind, Prefs};
    use egui::{Pos2, Rect, Vec2};
    use serde_json::json;

    fn v(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn some(list: &[&str]) -> Vec<Option<String>> {
        list.iter().map(|s| Some(s.to_string())).collect()
    }

    #[test]
    fn pinned_colours_keep_their_places_and_the_rest_fill_in_round_them() {
        let mut pins = Pins { a_at: None, b_at: None, ..Pins::default() };
        assert!(pins.put(2, "#FF0000"));
        assert!(pins.put(5, "#0000ff"));
        let got = layout(&pins, &v(&["#111111", "#ff0000", "#222222"]), &v(&["#333333"]), "#000000", None);
        assert_eq!(got.len(), SLOTS);
        assert_eq!(got[2].as_deref(), Some("#ff0000"));
        assert_eq!(got[5].as_deref(), Some("#0000ff"));
        // The red that is also recent shows once, where it was pinned; the others fill the free places in order.
        assert_eq!((got[0].as_deref(), got[1].as_deref(), got[3].as_deref(), got[4].as_deref()), (Some("#111111"), Some("#222222"), Some("#333333"), None));
        assert_eq!(got.iter().flatten().filter(|c| same(c, "#ff0000")).count(), 1);
    }

    #[test]
    fn with_nothing_pinned_the_layout_is_what_choose_gives() {
        let (recent, doc) = (v(&["#111111", "#222222"]), v(&["#333333"]));
        let off = Pins { a_at: None, b_at: None, ..Pins::default() };
        let got: Vec<String> = layout(&off, &recent, &doc, "#000000", None).into_iter().flatten().collect();
        assert_eq!(got, choose(&recent, &doc));
    }

    /// Colour A sits at the top and colour B at the bottom, whatever is recent or pinned, and neither shows twice.
    #[test]
    fn colour_a_is_on_top_and_colour_b_at_the_bottom() {
        let mut pins = Pins::default();
        assert!(pins.put(0, "#abcdef"), "a pin can sit under A's place");
        let got = layout(&pins, &v(&["#111111", "#ff0000", "#00ff00"]), &v(&["#222222"]), "#FF0000", Some("#00ff00"));
        assert_eq!((got[A_AT].as_deref(), got[B_AT].as_deref()), (Some("#FF0000"), Some("#00ff00")));
        assert_eq!(got.iter().flatten().filter(|c| same(c, "#ff0000")).count(), 1, "A shows once");
        assert_eq!(got.iter().flatten().filter(|c| same(c, "#00ff00")).count(), 1, "B shows once");
        assert_eq!(got[1].as_deref(), Some("#111111"), "the rest fill in round them");
        assert_eq!((pins.locked(A_AT), pins.locked(B_AT), pins.locked(3)), (Some('A'), Some('B'), None));
        // B set to none: its place is empty.
        assert_eq!(layout(&pins, &[], &[], "#ff0000", None)[B_AT], None);
    }

    /// The two places can be moved; onto each other they swap, and either can be taken off the ring. They are kept with the pins.
    #[test]
    fn the_a_and_b_places_move_swap_and_are_kept() {
        let mut pins = Pins::default();
        pins.set_at(false, Some(3));
        assert_eq!((pins.a_at, pins.b_at), (Some(3), Some(B_AT)));
        pins.set_at(true, Some(3));
        assert_eq!((pins.a_at, pins.b_at), (Some(B_AT), Some(3)), "onto A's place, they swap");
        pins.set_at(false, None);
        assert_eq!((pins.a_at, pins.locked(B_AT)), (None, None));
        let back = Pins::from_json(&pins.to_json());
        assert_eq!(back, pins);
        let old = Pins::from_json(&serde_json::json!({"pins": []}));
        assert_eq!((old.a_at, old.b_at), (Some(A_AT), Some(B_AT)), "a file from before has them where they start");
        let clash = Pins::from_json(&serde_json::json!({"aAt": 2, "bAt": 2}));
        assert_eq!((clash.a_at, clash.b_at), (Some(2), None));
    }

    #[test]
    fn a_colour_is_pinned_once_and_a_pin_can_come_off() {
        let mut pins = Pins::default();
        assert!(pins.put(1, "#F80"));
        assert!(!pins.put(1, "#ff8800"), "already there");
        assert!(pins.put(4, "#ff8800"), "moves");
        assert_eq!((pins.slots[1].as_deref(), pins.slots[4].as_deref()), (None, Some("#ff8800")));
        assert!(!pins.put(40, "#ff8800") && !pins.put(0, "red"), "no such place, not a colour");
        assert!(pins.unpin(4));
        assert!(!pins.unpin(4), "already free");
        assert!(!pins.any());
    }

    #[test]
    fn pins_are_kept_as_a_list_and_read_back_forgivingly() {
        let mut pins = Pins::default();
        pins.put(3, "#abcdef");
        assert_eq!(Pins::from_json(&pins.to_json()), pins);
        assert_eq!(Pins::from_json(&json!({})), Pins::default(), "no file is no pins");
        assert_eq!(Pins::from_json(&json!({"pins": ["#123456", 7, "nonsense"]})).slots[..4], [Some("#123456".to_string()), None, None, None], "short and damaged");
        assert_eq!(Pins::from_json(&json!({"pins": vec!["#111111"; 30]})).slots.len(), SLOTS);
    }

    #[test]
    fn recent_colours_come_first_then_the_drawings_own() {
        let got = choose(&v(&["#111111", "#222222"]), &v(&["#333333", "#444444"]));
        assert_eq!(got, v(&["#111111", "#222222", "#333333", "#444444"]));
    }

    #[test]
    fn only_six_recent_come_before_the_drawings_and_older_ones_fill_what_is_left() {
        let recent: Vec<String> = (1..=8).map(|i| format!("#00000{i}")).collect();
        let doc = v(&["#aa0000", "#bb0000", "#cc0000"]);
        let got = choose(&recent, &doc);
        assert_eq!(got.len(), 11, "all of them fit");
        assert_eq!(&got[..6], &recent[..6]);
        assert_eq!(&got[6..9], &doc[..]);
        assert_eq!(&got[9..], &recent[6..]);
    }

    #[test]
    fn it_never_holds_more_than_the_ring() {
        let doc: Vec<String> = (0..40).map(|i| format!("#0000{i:02x}")).collect();
        let got = choose(&v(&["#ffffff"]), &doc);
        assert_eq!(got.len(), SLOTS);
        assert_eq!(got[0], "#ffffff", "the recent one is at the top");
        // With a long palette and a long recent list the recent ones keep their six.
        let recent: Vec<String> = (1..=8).map(|i| format!("#ff00{i:02x}")).collect();
        let got = choose(&recent, &doc);
        assert_eq!(&got[..6], &recent[..6]);
        assert_eq!(got.len(), SLOTS);
        assert!(!got.contains(&recent[7]), "the oldest recent ones give way to the drawing's colours");
    }

    #[test]
    fn a_colour_shows_once_however_it_is_spelled() {
        let got = choose(&v(&["#F80", "#ff8800"]), &v(&["#FF8800", "#112233"]));
        assert_eq!(got, v(&["#F80", "#112233"]));
        assert!(same("#ff8800", "#F80"));
        assert!(same("#ff8800ff", "#ff8800"));
        assert!(!same("#ff8800", "#ff8801"));
        assert!(!same("#ff880080", "#ff8800"), "see-through is another colour");
    }

    #[test]
    fn what_cannot_be_drawn_is_left_off() {
        assert_eq!(choose(&v(&["nonsense", "#123456"]), &v(&["", "#abcdef"])), v(&["#123456", "#abcdef"]));
        assert!(choose(&[], &[]).is_empty());
    }

    #[test]
    fn a_vector_layer_offers_the_swatches_and_a_pixel_layer_its_palette_first() {
        let doc = json!({"swatches": [{"id": "a", "name": "A", "color": "#ff0000"}, {"id": "b", "color": "#00ff00"}], "palette": {"name": "mine", "colors": ["#101010", "#202020"]}});
        assert_eq!(document_colours(&doc, false), v(&["#ff0000", "#00ff00"]));
        assert_eq!(document_colours(&doc, true), v(&["#101010", "#202020", "#ff0000", "#00ff00"]));
        // No swatches at all is fine.
        assert!(document_colours(&json!({}), false).is_empty());
    }

    #[test]
    fn the_colour_in_hand_is_found_on_the_ring_by_its_place() {
        let list = some(&["#111111", "#ff8800", "#333333"]);
        assert_eq!(place_of(&list, "#F80"), Some(1));
        assert_eq!(place_of(&list, "#abcdef"), None);
    }

    #[test]
    fn a_pick_gives_the_new_colour_and_does_nothing_for_the_one_in_hand_or_an_empty_place() {
        let list = some(&["#111111", "#ff8800"]);
        assert_eq!(pick(&list, 1, "#111111").as_deref(), Some("#ff8800"));
        assert_eq!(pick(&list, 1, "#ff8800"), None, "already colour A");
        assert_eq!(pick(&list, 1, "#F80"), None, "the same colour spelled another way");
        assert_eq!(pick(&list, 5, "#111111"), None, "nothing there");
    }

    #[test]
    fn colours_are_named_by_their_hex_and_drawn_as_egui_colours() {
        assert_eq!(label("#ff8800"), "#FF8800");
        assert_eq!(label("#f80"), "#FF8800");
        assert_eq!(label("#ff880080"), "#FF8800 50%");
        assert_eq!(colour32("#ff8800"), Some(Color32::from_rgb(255, 136, 0)));
        assert_eq!(colour32("#ff880000"), Some(Color32::from_rgba_unmultiplied(255, 136, 0, 0)));
        assert_eq!(colour32("blue"), None);
    }

    fn sample(x: f32, y: f32) -> RawPen {
        RawPen { pos: Some([x, y]), in_range: true, ..Default::default() }
    }

    fn frame<'a>(samples: &'a [RawPen], key: bool, now: f64, ok: &'a dyn Fn(Pos2) -> bool) -> Frame<'a> {
        Frame { samples, egui_pointer: None, key, escape: false, barrel_bit: 0, view: Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0)), open_ok: ok, kind: Kind::Vector, tool: "", now }
    }

    #[test]
    fn the_ring_picks_the_place_flicked_to_and_a_let_go_that_never_moved_keeps_the_colour_in_hand() {
        let ok = |_: Pos2| true;
        let mut w = Wheel::new(Prefs::default());
        // Flick right (the fourth place) and let go.
        w.update_slot(&frame(&[sample(500.0, 350.0)], true, 1.0, &ok), Some(1));
        w.update_slot(&frame(&[sample(560.0, 352.0)], true, 1.4, &ok), Some(1));
        assert_eq!(w.update_slot(&frame(&[sample(560.0, 352.0)], false, 1.5, &ok), Some(1)), Done::Picked(3));
        // Held without moving and let go: the place in hand is the pick, so nothing changes.
        let mut w = Wheel::new(Prefs::default());
        w.update_slot(&frame(&[sample(500.0, 350.0)], true, 1.0, &ok), Some(1));
        w.update_slot(&frame(&[sample(500.0, 350.0)], true, 1.8, &ok), Some(1));
        assert_eq!(w.update_slot(&frame(&[sample(500.0, 350.0)], false, 2.0, &ok), Some(1)), Done::Picked(1));
        // With no colour of the ring in hand, the same let-go picks nothing.
        let mut w = Wheel::new(Prefs::default());
        w.update_slot(&frame(&[sample(500.0, 350.0)], true, 1.0, &ok), None);
        w.update_slot(&frame(&[sample(500.0, 350.0)], true, 1.8, &ok), None);
        assert_eq!(w.update_slot(&frame(&[sample(500.0, 350.0)], false, 2.0, &ok), None), Done::Closed);
    }
}
