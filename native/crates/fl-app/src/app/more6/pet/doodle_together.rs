//! Doodle Together: a short, optional warm-up. He is given two words ("sleepy frog"), sits at his desk and draws his own wobbly version a
//! line at a time on a little card, for about a minute, while you draw whatever you like on your canvas. When the time is up, or you press
//! Done, there is a cosy card with his doodle beside a picture of your canvas, and you can hang both on his wall.
//!
//! There is no way to fail it: nothing is marked, a blank canvas is fine, Done works at any moment, and leaving it running just ends it.
//! The pure parts (the clock, the pencils, the pictures, what goes on the wall) are here and tested without a window.

use serde_json::{json, Value};

use super::doodle_recipes::{self as recipes, Line};
use super::made::{Made, MadeKind};
use super::memory::MemoryKind;

/// How long a doodle takes him, in seconds: between 45 and 60.
pub const DEFAULT_S: f64 = 52.0;
pub const MIN_S: f64 = 45.0;
pub const MAX_S: f64 = 60.0;

/// How long a doodle takes. `FRAMELING_PET_DOODLE_S` makes it that many seconds, for clips and checks.
pub fn length_s() -> f64 {
    std::env::var("FRAMELING_PET_DOODLE_S").ok().and_then(|v| v.parse::<f64>().ok()).filter(|n| n.is_finite() && *n >= 3.0 && *n <= 600.0).unwrap_or(DEFAULT_S)
}

/// A length for this one, picked by the roll (0 up to 1) from 45 to 60 seconds, unless a check has fixed it.
pub fn pick_length(roll: f64) -> f64 {
    if std::env::var("FRAMELING_PET_DOODLE_S").is_ok() {
        return length_s();
    }
    MIN_S + (MAX_S - MIN_S) * if roll.is_finite() { roll.clamp(0.0, 1.0) } else { 0.5 }
}

/// His pencils for a doodle: the dark one for outlines, then the last three colours he has been given (a few cheerful ones when he has
/// fewer).
pub fn pencils(colours: &[String]) -> [String; 4] {
    let fallback = ["#e5484d", "#3b82f6", "#22a559"];
    let mut have: Vec<String> = colours.iter().rev().filter(|c| c.starts_with('#') && (c.len() == 4 || c.len() == 7)).take(3).cloned().collect();
    have.reverse();
    while have.len() < 3 {
        have.push(fallback[have.len()].to_string());
    }
    ["#3b3354".into(), have[0].clone(), have[1].clone(), have[2].clone()]
}

/// How far through he is, 0 to 1, after this many seconds. A bad number is the start, never a crash.
pub fn progress(elapsed_s: f64, len_s: f64) -> f32 {
    if !elapsed_s.is_finite() || !len_s.is_finite() || len_s <= 0.0 {
        return 0.0;
    }
    (elapsed_s / len_s).clamp(0.0, 1.0) as f32
}

/// One doodle in progress.
#[derive(Clone, Debug)]
pub struct Session {
    pub recipe: usize,
    pub adjective: usize,
    pub len_s: f64,
    pub pencils: [String; 4],
    pub lines: Vec<Line>,
    /// When it began.
    pub started: std::time::Instant,
}

impl Session {
    pub fn new(recipe: usize, adjective: usize, seed: u32, len_s: f64, colours: &[String]) -> Session {
        Session { recipe, adjective, len_s, pencils: pencils(colours), lines: recipes::doodle(recipe, seed), started: std::time::Instant::now() }
    }

    /// The two words he was given.
    pub fn prompt(&self) -> String {
        recipes::prompt_words(self.recipe, self.adjective)
    }

    pub fn elapsed_s(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    pub fn progress(&self) -> f32 {
        progress(self.elapsed_s(), self.len_s)
    }

    pub fn over(&self) -> bool {
        self.elapsed_s() >= self.len_s
    }
}

/// How it came out: his picture, and yours when you drew something.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub prompt: String,
    /// When it ended, ms since 1970.
    pub at: f64,
    /// His doodle, as a small PNG data URL.
    pub his: String,
    /// A picture of your canvas, when you drew something while he did.
    pub mine: Option<String>,
}

/// His doodle as a drawing of its own: cream paper, his pencils.
pub fn doc_of(lines: &[Line], pencils: &[String; 4], name: &str) -> Value {
    use fl_doc::doc::{new_vector_layer, uid};
    use fl_doc::new_doc::{new_doc, NewDoc};
    let size = 400.0;
    let mut doc = new_doc(&NewDoc { name: Some(name.into()), width: Some(size), height: Some(size), length: Some(1.0), background: Some(Some("#fffdf6".into())), ..Default::default() });
    let mut layer = new_vector_layer("Quill\u{2019}s doodle");
    let id = uid("v");
    layer["cels"] = json!([{"id": uid("c"), "start": 0, "length": 1, "drawingId": id}]);
    doc["drawings"] = json!({ id.clone(): {"id": id, "kind": "vector", "shapes": recipes::shapes(lines, pencils, size as f64 / recipes::CARD as f64)} });
    doc["layers"] = json!([layer]);
    doc
}

/// A small picture of his finished doodle, as a PNG data URL, for the card and the wall.
pub fn picture(lines: &[Line], pencils: &[String; 4], name: &str, size: f64) -> Option<String> {
    let doc = doc_of(lines, pencils, name);
    let png = crate::app::files::saver::preview_png(&doc, &fl_format::load::Blobs::default(), 0.0, &[size], 60_000)?;
    Some(format!("data:image/png;base64,{}", crate::app::files::b64::encode(&png)))
}

/// What goes on the wall when you hang both: his doodle, and yours when there is one. Yours is made a moment later, so it hangs first
/// (the wall shows the newest).
pub fn for_the_wall(o: &Outcome) -> Vec<Made> {
    let stamp = format!("{:x}", o.at as u64);
    let mut out = vec![Made { id: format!("doodle-q-{stamp}"), name: format!("Quill's {}", o.prompt), kind: MadeKind::Drawing, picture: o.his.clone(), made_at: o.at }];
    if let Some(mine) = &o.mine {
        out.push(Made { id: format!("doodle-y-{stamp}"), name: format!("Your {}", o.prompt), kind: MadeKind::Drawing, picture: mine.clone(), made_at: o.at + 1.0 });
    }
    out
}

/// The moment he keeps of it.
pub fn memory_of(o: &Outcome) -> (MemoryKind, String) {
    (MemoryKind::DoodleTogether, o.prompt.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cols(n: usize) -> Vec<String> {
        ["#112233", "#445566", "#778899", "#aabbcc"].iter().take(n).map(|s| s.to_string()).collect()
    }

    #[test]
    fn it_takes_between_forty_five_and_sixty_seconds() {
        for r in [0.0, 0.3, 0.5, 1.0, -4.0, 9.0, f64::NAN] {
            let n = pick_length(r);
            assert!((MIN_S..=MAX_S).contains(&n), "{r}: {n}");
        }
        assert!(pick_length(0.0) < pick_length(1.0));
        assert!((MIN_S..=MAX_S).contains(&DEFAULT_S));
    }

    #[test]
    fn the_clock_only_goes_forward_and_never_past_the_end() {
        assert_eq!(progress(0.0, 50.0), 0.0);
        assert!((progress(25.0, 50.0) - 0.5).abs() < 1e-6);
        assert_eq!(progress(80.0, 50.0), 1.0);
        for bad in [f64::NAN, -3.0, f64::INFINITY] {
            assert!((0.0..=1.0).contains(&progress(bad, 50.0)));
        }
        assert_eq!(progress(5.0, 0.0), 0.0);
        let mut last = 0.0;
        for i in 0..=60 {
            let p = progress(i as f64, 50.0);
            assert!(p >= last);
            last = p;
        }
    }

    #[test]
    fn his_pencils_are_the_newest_colours_he_has_with_cheerful_ones_when_he_has_few() {
        let p = pencils(&cols(4));
        assert_eq!(&p[1..], &["#445566", "#778899", "#aabbcc"]);
        let two = pencils(&cols(2));
        assert_eq!(&two[1..3], &["#112233", "#445566"]);
        assert_eq!(two[3], "#22a559");
        assert_eq!(&pencils(&[])[1..], &["#e5484d", "#3b82f6", "#22a559"]);
        // Something that is not a colour is not used.
        let odd = pencils(&["red".to_string(), "#abc".to_string()]);
        assert_eq!(odd[1], "#abc");
        assert!(odd.iter().all(|c| c.starts_with('#')));
        assert_eq!(p[0], "#3b3354");
    }

    #[test]
    fn a_session_knows_its_words_and_has_a_whole_doodle_ready() {
        for recipe in 0..recipes::RECIPES.len() {
            let s = Session::new(recipe, recipe % recipes::ADJECTIVES.len(), 7, 50.0, &[]);
            assert!(s.prompt().contains(recipes::RECIPES[recipe].name));
            assert!(!s.lines.is_empty());
            assert!(s.progress() < 0.01 && !s.over());
        }
        let s = Session::new(0, 0, 1, 0.001, &[]);
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert!(s.over() && s.progress() == 1.0, "when the time is up it is over, and that is fine");
    }

    #[test]
    fn his_doodle_is_a_drawing_that_opens_and_draws_something() {
        use fl_doc::jv::{f, list, s_or_empty};
        for recipe in [0, 7, 14, 29] {
            let lines = recipes::doodle(recipe, 3);
            let doc = doc_of(&lines, &pencils(&[]), "Sleepy frog");
            assert_eq!((f(&doc, "width"), f(&doc, "height")), (400.0, 400.0));
            let layers = list(&doc, "layers");
            assert_eq!(layers.len(), 1);
            let did = s_or_empty(&list(&layers[0], "cels")[0], "drawingId");
            assert_eq!(list(&doc["drawings"][did], "shapes").len(), lines.len());
            let url = picture(&lines, &pencils(&[]), "Sleepy frog", 96.0).expect("a picture");
            assert!(url.starts_with("data:image/png;base64,") && url.len() > 200);
        }
    }

    #[test]
    fn hanging_both_gives_two_drawings_with_yours_newest_and_only_his_when_yours_is_blank() {
        let o = Outcome { prompt: "sleepy frog".into(), at: 1_800_000_000_000.0, his: "data:image/png;base64,AAAA".into(), mine: Some("data:image/png;base64,BBBB".into()) };
        let both = for_the_wall(&o);
        assert_eq!(both.len(), 2);
        assert_eq!((both[0].name.as_str(), both[1].name.as_str()), ("Quill's sleepy frog", "Your sleepy frog"));
        assert!(both[1].made_at > both[0].made_at);
        assert!(both.iter().all(|m| m.kind == MadeKind::Drawing && m.picture.starts_with("data:image/")));
        assert_ne!(both[0].id, both[1].id);
        let solo = for_the_wall(&Outcome { mine: None, ..o.clone() });
        assert_eq!(solo.len(), 1);
        // Hanging them goes through the same list as everything on his wall.
        let wall = super::super::made::add(&super::super::made::add(&[], both[0].clone()), both[1].clone());
        let shown = super::super::made::wall_of(&wall);
        assert_eq!(shown.len(), 2);
        assert_eq!(shown[0].name, "Your sleepy frog");
        assert_eq!(memory_of(&o), (MemoryKind::DoodleTogether, "sleepy frog".to_string()));
    }
}
