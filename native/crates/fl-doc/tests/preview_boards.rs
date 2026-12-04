//! What the Preview plays on several boards, held to today's TypeScript (`test/native/pixelrest3.gen.test.ts` writes
//! `native/goldens/pixelrest3/preview-boards.json.gz`).

use fl_doc::boards::active_id;
use fl_doc::boards::preview::*;
use serde_json::Value;
use std::io::Read;

fn golden() -> Value {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/pixelrest3/preview-boards.json.gz");
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(&path).unwrap()).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn pin_of(v: &Value) -> PreviewPin {
    PreviewPin { doc_id: v["docId"].as_str().unwrap().to_string(), id: v["id"].as_str().map(String::from) }
}

#[test]
fn the_boards_the_preview_plays_are_todays() {
    let g = golden();
    for case in g["docs"].as_array().unwrap() {
        let doc = &case["doc"];
        assert_eq!(preview_kind(doc).word(), case["kind"].as_str().unwrap());
        let slots = board_slots(doc);
        let want = case["slots"].as_array().unwrap();
        assert_eq!(slots.len(), want.len());
        for (s, w) in slots.iter().zip(want) {
            assert_eq!((s.id.as_str(), s.name.as_str(), s.start, s.length), (w["id"].as_str().unwrap(), w["name"].as_str().unwrap(), w["start"].as_f64().unwrap(), w["length"].as_f64().unwrap()));
        }
        assert_eq!(slots_length(&slots), case["total"].as_f64().unwrap());
        for a in case["at"].as_array().unwrap() {
            let (i, local) = slot_at(&slots, a["frame"].as_f64().unwrap());
            assert_eq!((i as f64, local), (a["index"].as_f64().unwrap(), a["local"].as_f64().unwrap()), "frame {}", a["frame"]);
        }
        assert_eq!(active_id(doc), case["open"].as_str().unwrap());
        let (w, h) = boards_box(doc);
        assert_eq!((w, h), (case["box"]["w"].as_f64().unwrap(), case["box"]["h"].as_f64().unwrap()));
        for p in case["picks"].as_array().unwrap() {
            let pin = pin_of(&p["pin"]);
            assert_eq!(pinned_board(doc, &pin).as_deref(), p["pinned"].as_str(), "pinned {pin:?}");
            let after = pick_sprite(doc, &pin, case["open"].as_str().unwrap(), p["pick"].as_str().unwrap());
            assert_eq!(after, pin_of(&p["after"]), "picking {} with {pin:?}", p["pick"]);
        }
    }
    for f in g["fits"].as_array().unwrap() {
        let n = |k: &str| f[k].as_f64().unwrap();
        assert_eq!(quill_fits(n("scale"), n("aw"), n("ah"), n("sw"), n("sh")), f["fits"].as_bool().unwrap(), "{f}");
    }
}

#[test]
fn a_button_in_the_strip_says_its_number() {
    assert_eq!(strip_label(PreviewKind::Boards, "Frame 12", 3), "12");
    assert_eq!(strip_label(PreviewKind::Boards, "Run 7  ", 3), "7");
    assert_eq!(strip_label(PreviewKind::Boards, "Idle", 0), "1");
    assert_eq!(strip_label(PreviewKind::Sprites, "Goblin", 1), "Goblin");
}
