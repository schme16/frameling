//! What you have made, kept so his room can show it (`src/quillpet/made.ts`). The room only ever shows work you actually drew in and
//! saved: a template, an example or a file you opened and left alone never gets in. It is a small picture drawn once, at the moment
//! you save (never a live render), so the room costs a few small images and nothing else. Nothing goes away because time passed: a very
//! big pile only rolls the oldest off past a storage ceiling. The pure parts are tested here without a window.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// How many he keeps at most: a storage ceiling, not a rule about time. Each picture is a few KB.
pub const MAX_MADE: usize = 120;
/// How many drawings hang on his wall at once.
pub const WALL_SLOTS: usize = 3;
/// The longest side of the picture he keeps, in pixels.
pub const MADE_SIZE: f64 = 96.0;
/// A pixel document up to this many pixels on its long side is a sprite (a toy); a bigger one is a picture for the wall.
pub const SPRITE_MAX: f64 = 256.0;
/// A picture bigger than this isn't kept.
pub const MADE_MAX_BYTES: usize = 30_000;
/// How far along the room each frame hangs (0 is the left wall, 1 the right). Clear of the window.
pub const WALL_X: [f32; 3] = [0.62, 0.9, 0.14];
/// How far along the room the toy lies: just right of his bed, so he can reach it from the middle.
pub const TOY_X: f32 = 0.34;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MadeKind {
    Drawing,
    Sprite,
}

/// One thing of yours in his room.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Made {
    /// The document's own id, so saving the same drawing again updates it rather than adding a second.
    pub id: String,
    pub name: String,
    pub kind: MadeKind,
    /// A small PNG as a `data:` URL.
    pub picture: String,
    /// When you last saved it, in milliseconds since 1970.
    pub made_at: f64,
}

/// A sprite is pixel art at sprite size. Everything else you draw goes on the wall.
pub fn kind_of(doc: &Value) -> MadeKind {
    let w = fl_doc::jv::f(doc, "width");
    let h = fl_doc::jv::f(doc, "height");
    if fl_doc::boards::way::is_pixel_doc(doc) && w.max(h) <= SPRITE_MAX {
        MadeKind::Sprite
    } else {
        MadeKind::Drawing
    }
}

/// Newest first.
fn sorted(mut list: Vec<Made>) -> Vec<Made> {
    list.sort_by(|a, b| b.made_at.partial_cmp(&a.made_at).unwrap_or(std::cmp::Ordering::Equal));
    list
}

/// Reads what is saved, throwing away anything that does not look right. Nothing saved, or not readable, is an empty room.
pub fn read(text: &str) -> Vec<Made> {
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(text) else { return Vec::new() };
    let mut out = Vec::new();
    for m in &items {
        let (Some(id), Some(picture)) = (m.get("id").and_then(Value::as_str), m.get("picture").and_then(Value::as_str)) else { continue };
        if !picture.starts_with("data:image/") {
            continue;
        }
        out.push(Made {
            id: id.to_string(),
            name: m.get("name").and_then(Value::as_str).filter(|n| !n.is_empty()).unwrap_or("A drawing").to_string(),
            kind: if m.get("kind").and_then(Value::as_str) == Some("sprite") { MadeKind::Sprite } else { MadeKind::Drawing },
            picture: picture.to_string(),
            made_at: m.get("madeAt").and_then(Value::as_f64).filter(|n| n.is_finite()).unwrap_or(0.0),
        });
    }
    let mut out = sorted(out);
    out.truncate(MAX_MADE);
    out
}

/// Adds a new thing, or updates the one with the same id (saving a drawing again freshens its picture). Newest first.
pub fn add(list: &[Made], item: Made) -> Vec<Made> {
    let mut all: Vec<Made> = list.iter().filter(|m| m.id != item.id).cloned().collect();
    all.insert(0, item);
    let mut all = sorted(all);
    all.truncate(MAX_MADE);
    all
}

/// The drawings on the wall: your newest few.
pub fn wall_of(list: &[Made]) -> Vec<&Made> {
    list.iter().filter(|m| m.kind == MadeKind::Drawing).take(WALL_SLOTS).collect()
}

/// The toy on the floor: your newest sprite, or none.
pub fn toy_of(list: &[Made]) -> Option<&Made> {
    list.iter().find(|m| m.kind == MadeKind::Sprite)
}

/// What a thing is called in his room, and its picture. Both can give a drawing away, so while stream-safe is on the name becomes a
/// plain stand-in ("My drawing 2") and the picture is left out. Display only: the kept thing is always the real one.
pub struct Shown<'a> {
    pub made: &'a Made,
    pub name: String,
    pub picture: Option<&'a str>,
}

pub fn shown<'a>(things: &[&'a Made], stream_safe: bool) -> Vec<Shown<'a>> {
    things
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let word = if m.kind == MadeKind::Sprite { "picture" } else { "drawing" };
            let name = if stream_safe { if things.len() > 1 { format!("My {word} {}", i + 1) } else { format!("My {word}") } } else { m.name.clone() };
            Shown { made: m, name, picture: if stream_safe { None } else { Some(m.picture.as_str()) } }
        })
        .collect()
}

/// What goes in his room, as the file keeps it.
pub fn write(list: &[Made]) -> String {
    serde_json::to_string(list).unwrap_or_else(|_| "[]".into())
}

fn file() -> Option<std::path::PathBuf> {
    crate::app::shell::prefs::config_dir().map(|d| d.join("quill-made.json"))
}

/// What is kept on this computer.
pub fn load() -> Vec<Made> {
    file().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| read(&t)).unwrap_or_default()
}

pub fn save(list: &[Made]) {
    if let Some(p) = file() {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = crate::app::files::disk::write_atomic(&p, write(list).as_bytes());
    }
}

/// The picture a save hands over: made on the worker, off the window's thread. None when the drawing is empty.
#[derive(Clone, Debug)]
pub struct MadePic {
    pub id: String,
    pub name: String,
    pub kind: MadeKind,
    pub png: Vec<u8>,
}

/// The little picture for his room from what a save wrote: the first frame with something on it, small. None for an empty drawing, or
/// when no picture can be made, which is never a reason a save fails.
pub fn picture_of(doc: &Value, blobs: &fl_format::load::Blobs, frame: f64) -> Option<MadePic> {
    let png = crate::app::files::saver::preview_png(doc, blobs, frame, &[MADE_SIZE], MADE_MAX_BYTES)?;
    if is_blank_png(&png) {
        return None;
    }
    let id = fl_doc::jv::s_or_empty(doc, "id").to_string();
    let name = Some(fl_doc::jv::s_or_empty(doc, "name").to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| "A drawing".into());
    Some(MadePic { id, name, kind: kind_of(doc), png })
}

/// True when every pixel is clear: nothing has been drawn.
pub fn is_blank_png(png: &[u8]) -> bool {
    crate::app::files::pictures::decode_png(png).is_none_or(|img| img.pixels.iter().all(|p| p.a() == 0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn made(id: &str, kind: MadeKind, at: f64) -> Made {
        Made { id: id.into(), name: format!("name {id}"), kind, picture: "data:image/png;base64,AAAA".into(), made_at: at }
    }

    #[test]
    fn a_pixel_drawing_up_to_256_is_a_sprite_and_anything_else_is_for_the_wall() {
        let pixel = |w: f64, h: f64| json!({"width": w, "height": h, "layers": [{"id": "a", "kind": "pixel"}]});
        assert_eq!(kind_of(&pixel(64.0, 32.0)), MadeKind::Sprite);
        assert_eq!(kind_of(&pixel(256.0, 256.0)), MadeKind::Sprite);
        assert_eq!(kind_of(&pixel(257.0, 16.0)), MadeKind::Drawing);
        let vector = json!({"width": 64, "height": 64, "layers": [{"id": "a", "kind": "vector"}]});
        assert_eq!(kind_of(&vector), MadeKind::Drawing);
        let mixed = json!({"width": 64, "height": 64, "layers": [{"id": "a", "kind": "pixel"}, {"id": "b", "kind": "vector"}]});
        assert_eq!(kind_of(&mixed), MadeKind::Drawing);
    }

    #[test]
    fn saving_the_same_drawing_again_updates_it_and_the_newest_is_first() {
        let list = vec![made("b", MadeKind::Drawing, 20.0), made("a", MadeKind::Drawing, 10.0)];
        let next = add(&list, made("a", MadeKind::Drawing, 30.0));
        assert_eq!(next.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(next.len(), 2);
    }

    #[test]
    fn the_pile_stops_at_its_ceiling_and_the_oldest_roll_off() {
        let mut list = Vec::new();
        for i in 0..(MAX_MADE + 5) {
            list = add(&list, made(&format!("m{i}"), MadeKind::Drawing, i as f64));
        }
        assert_eq!(list.len(), MAX_MADE);
        assert_eq!(list[0].id, format!("m{}", MAX_MADE + 4));
        assert!(list.iter().all(|m| m.id != "m0"));
    }

    #[test]
    fn the_wall_has_your_newest_three_drawings_and_the_floor_your_newest_sprite() {
        let list = vec![
            made("s2", MadeKind::Sprite, 90.0),
            made("d4", MadeKind::Drawing, 80.0),
            made("d3", MadeKind::Drawing, 70.0),
            made("s1", MadeKind::Sprite, 60.0),
            made("d2", MadeKind::Drawing, 50.0),
            made("d1", MadeKind::Drawing, 40.0),
        ];
        assert_eq!(wall_of(&list).iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["d4", "d3", "d2"]);
        assert_eq!(toy_of(&list).map(|m| m.id.as_str()), Some("s2"));
        assert!(toy_of(&list[1..2]).is_none());
    }

    #[test]
    fn reading_throws_away_what_does_not_look_right() {
        let text = json!([
            {"id": "ok", "name": "Fox", "kind": "sprite", "picture": "data:image/png;base64,AA", "madeAt": 5},
            {"id": "no-picture", "name": "x", "kind": "drawing"},
            {"id": "wrong", "name": "x", "kind": "drawing", "picture": "http://elsewhere/x.png"},
            {"name": "no id", "picture": "data:image/png;base64,AA"},
            {"id": "plain", "picture": "data:image/png;base64,AA"}
        ])
        .to_string();
        let got = read(&text);
        assert_eq!(got.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["ok", "plain"]);
        assert_eq!(got[0].kind, MadeKind::Sprite);
        assert_eq!((got[1].name.as_str(), got[1].kind, got[1].made_at), ("A drawing", MadeKind::Drawing, 0.0));
        assert!(read("not json").is_empty() && read("{}").is_empty() && read("").is_empty());
    }

    #[test]
    fn what_is_written_reads_back_the_same() {
        let list = vec![made("b", MadeKind::Sprite, 20.0), made("a", MadeKind::Drawing, 10.0)];
        assert_eq!(read(&write(&list)), list);
        assert!(write(&list).contains("\"madeAt\":20"));
    }

    #[test]
    fn stream_safe_swaps_names_for_stand_ins_and_hides_the_pictures() {
        let a = made("a", MadeKind::Drawing, 2.0);
        let b = made("b", MadeKind::Drawing, 1.0);
        let list = [&a, &b];
        let open = shown(&list, false);
        assert_eq!((open[0].name.as_str(), open[0].picture.is_some()), ("name a", true));
        let safe = shown(&list, true);
        assert_eq!((safe[0].name.as_str(), safe[1].name.as_str()), ("My drawing 1", "My drawing 2"));
        assert!(safe.iter().all(|s| s.picture.is_none()));
        let toy = made("t", MadeKind::Sprite, 3.0);
        assert_eq!(shown(&[&toy], true)[0].name, "My picture");
    }

    #[test]
    fn an_empty_drawing_leaves_nothing_on_the_wall() {
        let clear = {
            let mut out = Vec::new();
            let mut enc = png::Encoder::new(&mut out, 2, 2);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(&[0u8; 16]).unwrap();
            out
        };
        assert!(is_blank_png(&clear));
        let ink = {
            let mut out = Vec::new();
            let mut enc = png::Encoder::new(&mut out, 1, 1);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(&[10, 20, 30, 255]).unwrap();
            out
        };
        assert!(!is_blank_png(&ink));
    }
}
