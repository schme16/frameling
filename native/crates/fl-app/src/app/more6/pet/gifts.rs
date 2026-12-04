//! Quill making you a present (`src/quillpet/gifts.ts`, `choices.ts`).
//!
//! He decides when, not you: a present you asked for is a toy, and a toy gets boring. The rules he lives by are in `model.rs`
//! (`present_due`); this is the part that needs a clock and a little picture. Nothing here is generated: a present is your own drawing
//! redrawn with a wobbly hand (`crayon.rs`). Three promises, and the tests hold them: never while you are mid-stroke, never more than one
//! a day, and never a word about whether your drawing was any good.

use serde_json::Value;

use super::presents::{doc_for, Style};
use super::model::{source_thing, PetState, Present};
use super::THING_SIZE;

/// The choice about whether he makes them at all.
pub const PRESENTS_CHOICE: &str = "quill.presents";
/// Whether he gets up to things when you're out.
pub const LATELY_CHOICE: &str = "quill.lately";
/// Whether his room shows what you have made.
pub const YOURS_CHOICE: &str = "quill.yours";
/// Whether he keeps you company at his desk while you draw.
pub const COWORK_CHOICE: &str = "quill.cowork";
/// Whether his room makes its soft sounds.
pub const SOUNDS_CHOICE: &str = "quill.sounds";
/// Whether the sky outside his window is the real one.
pub const WEATHER_CHOICE: &str = "quill.weather";
/// Whether he keeps growing into his own kind of Quill from how you draw and play.
pub const PERSONALITY_CHOICE: &str = "quill.personality";

/// How long after your last mark counts as a quiet moment. He will not interrupt a drawing.
pub const QUIET: f64 = 12_000.0;
/// How often he looks up to see whether it's a good time. `FRAMELING_PET_LOOK_MS` shortens it, for clips and checks.
pub const LOOK_UP: f64 = 45_000.0;

pub fn look_up_ms() -> f64 {
    std::env::var("FRAMELING_PET_LOOK_MS").ok().and_then(|v| v.parse::<f64>().ok()).filter(|n| *n > 0.0).unwrap_or(LOOK_UP)
}

/// A quiet moment: you're not mid-stroke and nothing is playing.
pub fn quiet_now(since_last_edit: f64, playing: bool) -> bool {
    !playing && since_last_edit > QUIET
}

pub fn base36(mut n: u64) -> String {
    if n == 0 {
        return "0".into();
    }
    let mut out = Vec::new();
    while n > 0 {
        out.push(b"0123456789abcdefghijklmnopqrstuvwxyz"[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// What a present is made from: the seed that goes with a drawing and a moment, so it can be rebuilt from the note of it.
pub fn seed_for(at: f64, thing_id: &str) -> u32 {
    (at as u64 as u32) ^ ((thing_id.len() as u64 * 2_654_435_761) as u32)
}

/// Builds the present itself: the little picture, and the note of what it came from. `style` is which kind he makes and `sky` the colour
/// of the sky outside his window (for the postcard). None when there is nothing to work from or the picture can't be drawn.
pub fn make_present(pet: &PetState, at: f64, n: u32, style: Style, sky: &str) -> Option<Present> {
    let from = source_thing(pet)?;
    let source = from.source.clone()?;
    let seed = seed_for(at, &from.id);
    // The pencils he had are kept with it, so the rainbow and the stamp can be made again the same.
    let colours: Vec<String> = pet.colours.iter().rev().take(6).rev().cloned().collect();
    let sky = (style == Style::Postcard).then(|| sky.to_string());
    let doc = doc_for(style.id(), &source, &from.name, seed, &colours, sky.as_deref());
    let png = crate::app::files::saver::preview_png(&doc, &fl_format::load::Blobs::default(), 0.0, &[THING_SIZE], 30_000)?;
    let picture = format!("data:image/png;base64,{}", crate::app::files::b64::encode(&png));
    let colours = if matches!(style, Style::Rainbow | Style::Stamp) { colours } else { Vec::new() };
    Some(Present { id: format!("g{}{}", base36(at as u64), base36(n as u64)), kind: style.id().into(), name: from.name.clone(), picture, source, seed: seed as f64, made_at: at, opened: false, colours, sky })
}

/// The document a present opens as. Rebuilt from the recipe, so it is always the same present. A kind he doesn't know is a crayon one.
pub fn doc_of_present(p: &Present) -> Value {
    let style = Style::from_kind(&p.kind);
    doc_for(style.id(), &p.source, &style.title(&p.name), p.seed as u32, &p.colours, p.sky.as_deref())
}

#[cfg(test)]
mod tests {
    use super::super::model::PetThing;
    use super::*;
    use serde_json::json;

    fn stroke() -> Value {
        json!({"id": "s1", "type": "stroke", "points": (0..12).map(|i| json!({"x": 20 + i * 15, "y": 60 + (i % 3) * 8, "p": 0.6})).collect::<Vec<_>>(),
               "brush": {"size": 8, "thinning": 0, "smoothing": 0.3, "streamline": 0.5}, "color": "#204060", "opacity": 1})
    }

    fn pet() -> PetState {
        let src = json!({"width": 240, "height": 160, "background": "#ffffff", "shapes": [stroke()]});
        PetState { things: vec![PetThing { id: "t1".into(), name: "Sunset".into(), picture: "data:image/png;base64,AAAA".into(), given_at: 1.0, source: Some(src) }], ..Default::default() }
    }

    #[test]
    fn he_waits_for_a_quiet_moment() {
        assert!(quiet_now(QUIET + 1.0, false));
        assert!(!quiet_now(1000.0, false));
        assert!(!quiet_now(QUIET + 1.0, true));
    }

    #[test]
    fn a_present_is_a_little_picture_and_the_note_of_what_it_came_from() {
        let at = 1_700_000_000_000.0;
        let p = make_present(&pet(), at, 0, Style::Crayon, "#78a8e6").expect("a present");
        assert_eq!((p.kind.as_str(), p.name.as_str(), p.opened), ("crayon", "Sunset", false));
        assert!(p.picture.starts_with("data:image/png;base64,") && p.picture.len() > 100);
        assert_eq!(p.source, pet().things[0].source.clone().unwrap());
        assert_eq!(p.seed, seed_for(at, "t1") as f64);
        // The same present opens as the same drawing, every time, named for what it is.
        let (a, b) = (doc_of_present(&p), doc_of_present(&p));
        assert_eq!(a["name"], "Sunset in crayon");
        assert_eq!(a["layers"][0]["name"], b["layers"][0]["name"]);
        let shapes = |d: &Value| d["drawings"].as_object().unwrap().values().next().unwrap()["shapes"].clone();
        assert_eq!(shapes(&a), shapes(&b));
    }

    #[test]
    fn every_kind_is_a_present_that_opens_the_same_way_every_time() {
        let mut p = pet();
        p.colours = vec!["#e5484d".into(), "#3b82f6".into(), "#22a559".into()];
        for style in super::super::presents::STYLES {
            let made = make_present(&p, 1_700_000_000_000.0, 0, style, "#78a8e6").expect("a present");
            assert_eq!(made.kind, style.id());
            let (a, b) = (doc_of_present(&made), doc_of_present(&made));
            let shapes = |d: &Value| d["drawings"].as_object().unwrap().values().next().unwrap()["shapes"].clone();
            assert_eq!(shapes(&a), shapes(&b), "{}", style.id());
            assert!(a["name"].as_str().unwrap().starts_with("Sunset"));
            // It survives being written down and read back.
            let back: Present = serde_json::from_str(&serde_json::to_string(&made).unwrap()).unwrap();
            assert_eq!(shapes(&doc_of_present(&back)), shapes(&a), "{}", style.id());
        }
        // Only the styles that use them keep the pencils and the sky.
        let post = make_present(&p, 5.0, 0, Style::Postcard, "#78a8e6").unwrap();
        assert_eq!((post.sky.as_deref(), post.colours.len()), (Some("#78a8e6"), 0));
        let rain = make_present(&p, 5.0, 0, Style::Rainbow, "#78a8e6").unwrap();
        assert_eq!((rain.sky.as_deref(), rain.colours.len()), (None, 3));
    }

    #[test]
    fn an_old_present_with_a_kind_he_does_not_know_still_opens_as_crayon() {
        let mut made = make_present(&pet(), 1.0, 0, Style::Crayon, "").unwrap();
        made.kind = "from-the-future".into();
        assert_eq!(doc_of_present(&made)["name"], "Sunset in crayon");
        let old: Present = serde_json::from_str(r#"{"id":"g1","kind":"crayon","name":"Sunset","picture":"x","source":{"width":10,"height":10,"shapes":[]},"seed":3,"madeAt":1}"#).unwrap();
        assert!(old.colours.is_empty() && old.sky.is_none());
    }

    #[test]
    fn with_no_drawing_to_work_from_there_is_no_present() {
        let mut p = pet();
        p.things[0].source = None;
        assert!(make_present(&p, 1.0, 0, Style::Crayon, "").is_none());
        assert!(make_present(&PetState::default(), 1.0, 0, Style::Crayon, "").is_none());
    }

    #[test]
    fn ids_are_short_and_do_not_repeat_within_a_moment() {
        assert_eq!(base36(0), "0");
        assert_eq!(base36(35), "z");
        assert_eq!(base36(36), "10");
        let a = make_present(&pet(), 5.0, 0, Style::Crayon, "").unwrap();
        let b = make_present(&pet(), 5.0, 1, Style::Crayon, "").unwrap();
        assert_ne!(a.id, b.id);
    }
}
