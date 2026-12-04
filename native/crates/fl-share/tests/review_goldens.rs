//! What a reviewer can say, and what the sharer does with it, held to today's (`test/native/share.gen.test.ts`): cleaning words and
//! names, the closed list, the comments file, the inbox and Keep, drift, and what of the drawing a reviewer is sent.

use fl_format::patch::{Op, Patch, Seg};
use fl_share::review::clean::{clean_chat_text, clean_review_text, clean_reviewer_name, without_links_and_mentions};
use fl_share::review::comments::{read_comments, write_comments};
use fl_share::review::drift::{drift_of, structure_sig};
use fl_share::review::for_reviewer::{for_reviewer, reviewer_patches};
use fl_share::review::inbox::{Inbox, keep_into};
use fl_share::review::wire::{FromReviewer, ReviewItem, read_from_reviewer};
use serde_json::{Value, json};
use std::io::Read;
use std::path::PathBuf;

fn read(name: &str) -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/share").join(name);
    let bytes = std::fs::read(&p).expect("the goldens exist (see the generator)");
    let mut text = String::new();
    if name.ends_with(".gz") {
        flate2::read::GzDecoder::new(&bytes[..]).read_to_string(&mut text).unwrap();
    } else {
        text = String::from_utf8(bytes).unwrap();
    }
    serde_json::from_str(&text).unwrap()
}

/// Numbers compared as numbers (the TS side writes 5, a Rust f64 is 5.0).
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64() || (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() < 1e-9,
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
        _ => a == b,
    }
}

fn str_or_null(o: Option<String>) -> Value {
    o.map(Value::String).unwrap_or(Value::Null)
}

#[test]
fn words_and_names_are_cleaned_as_today_s_are() {
    let g = read("clean.json.gz");
    let mut bad = Vec::new();
    for c in g["review"].as_array().unwrap() {
        let (t, max) = (c["text"].as_str().unwrap(), c["max"].as_u64().unwrap() as usize);
        let got = str_or_null(clean_review_text(t, max));
        if got != c["out"] {
            bad.push(format!("review {t:?} max {max}: want {} got {got}", c["out"]));
        }
    }
    for c in g["chat"].as_array().unwrap() {
        let t = c["text"].as_str().unwrap();
        let got = str_or_null(clean_chat_text(t, 24));
        if got != c["out"] {
            bad.push(format!("chat {t:?}: want {} got {got}", c["out"]));
        }
    }
    for c in g["without"].as_array().unwrap() {
        let t = c["text"].as_str().unwrap();
        let got = without_links_and_mentions(t);
        if c["out"].as_str() != Some(&got) {
            bad.push(format!("without {t:?}: want {} got {got:?}", c["out"]));
        }
    }
    for c in g["names"].as_array().unwrap() {
        let t = c["text"].as_str();
        if c["out"].as_str() != Some(&clean_reviewer_name(t, "Reviewer")) || c["custom"].as_str() != Some(&clean_reviewer_name(t, "A reviewer")) {
            bad.push(format!("name {t:?}: want {} got {}", c["out"], clean_reviewer_name(t, "Reviewer")));
        }
    }
    assert!(bad.is_empty(), "{} differ:\n{}", bad.len(), bad.iter().take(15).cloned().collect::<Vec<_>>().join("\n"));
}

fn as_json(m: Option<FromReviewer>) -> Value {
    match m {
        None => Value::Null,
        Some(FromReviewer::Join { name, gid }) => json!({"t": "join", "name": name, "gid": gid}),
        Some(FromReviewer::Hello) => json!({"t": "hello"}),
        Some(FromReviewer::Done) => json!({"t": "done"}),
        Some(FromReviewer::Point { n, x, y, off }) => {
            let mut v = json!({"t": "point", "n": n, "x": x, "y": y});
            if off {
                v["off"] = json!(true);
            }
            v
        }
        Some(FromReviewer::Item(i)) => i.to_json(),
    }
}

#[test]
fn the_closed_list_reads_what_arrives_as_today_s_does() {
    let g = read("wire.json.gz");
    let now = g["now"].as_f64().unwrap();
    let mut bad = Vec::new();
    for c in g["cases"].as_array().unwrap() {
        let got = as_json(read_from_reviewer(&c["raw"], now));
        if !same(&got, &c["out"]) {
            bad.push(format!("{}: want {} got {got}", c["raw"], c["out"]));
        }
    }
    assert!(bad.is_empty(), "{} differ:\n{}", bad.len(), bad.iter().take(12).cloned().collect::<Vec<_>>().join("\n"));
}

#[test]
fn the_comments_file_writes_and_reads_as_today_s_does() {
    let g = read("comments.json.gz");
    let now = g["now"].as_f64().unwrap();
    // What today's writes reads back here, and what this writes reads back the same.
    let ours = |text: &str| {
        read_comments(text, now).map(|f| json!({"from": f.from, "items": f.items.iter().map(ReviewItem::to_json).collect::<Vec<_>>()})).unwrap_or(Value::Null)
    };
    for c in g["cases"].as_array().unwrap() {
        let text = c["text"].as_str().unwrap();
        let got = ours(text);
        assert!(same(&got, &c["out"]), "{text:.60}: want {} got {got}", c["out"]);
    }
    let theirs = read_comments(g["written"].as_str().unwrap(), now).unwrap();
    let rewritten = write_comments(&theirs.from, &theirs.items, now);
    assert_eq!(read_comments(&rewritten, now).unwrap(), theirs);
    let (a, b): (Value, Value) = (serde_json::from_str(g["written"].as_str().unwrap()).unwrap(), serde_json::from_str(&rewritten).unwrap());
    assert!(same(&a, &b), "the same file");
}

fn item_of(v: &Value) -> ReviewItem {
    match read_from_reviewer(v, 1_700_000_000_000.0) {
        Some(FromReviewer::Item(i)) => i,
        other => panic!("not an item: {other:?}"),
    }
}

#[test]
fn the_inbox_and_keep_do_what_today_s_do() {
    let now = 1_700_000_000_000.0;
    let g = read("inbox.json.gz");
    let good = |n: &str| -> Value {
        match n {
            "n1" => json!({"t": "note", "id": "n1", "x": 10, "y": 20, "text": "Fix the eye", "frame": 3, "sig": "sig"}),
            "n2" => json!({"t": "note", "id": "n2", "x": 1, "y": 2, "text": "Page note"}),
            "r1" => json!({"t": "reply", "id": "r1", "to": "n1", "text": "And the mouth"}),
            "t1" => json!({"t": "tick", "id": "t1", "to": "n1", "done": true}),
            "m1" => json!({"t": "mark", "mark": {"id": "m1", "kind": "arrow", "pts": [1, 2, 3, 4]}}),
            "m2" => json!({"t": "mark", "mark": {"id": "m2", "kind": "text", "pts": [1, 2], "text": "here", "pin": "frame", "frame": 40}}),
            "r9" => json!({"t": "reply", "id": "r9", "to": "n1", "text": "not yours"}),
            "t2" => json!({"t": "tick", "id": "t2", "to": "n1", "done": false}),
            _ => unreachable!(),
        }
    };
    for s in g["scenes"].as_array().unwrap() {
        let (name, quiet) = (s["name"].as_str().unwrap(), s["quiet"].as_bool().unwrap());
        let mut inbox = Inbox::new();
        let adds: [(usize, &str, &str, f64, bool); 10] = [
            (0, "Sam", "n1", 1.0, false),
            (0, "Sam", "n2", 2.0, true),
            (0, "Sam", "r1", 3.0, false),
            (0, "Sam", "t1", 4.0, false),
            (1, "Alex", "r9", 5.0, false),
            (1, "Alex", "n1", 6.0, false),
            (0, "Sam", "n1", 7.0, false),
            (0, "Sam", "m1", 8.0, false),
            (0, "Sam", "m2", 9.0, false),
            (0, "Sam", "t2", 10.0, false),
        ];
        let acks: Vec<Value> = adds.iter().map(|(seat, who, n, at, drift)| str_or_null(inbox.add(*seat, who, item_of(&good(n)), now + at, *drift))).collect();
        assert!(same(&Value::Array(acks), &s["acks"]), "{name} {quiet}: acks");
        let mut doc = match name {
            "plain" => json!({"length": 24, "layers": [{"id": "L1"}, {"id": "L2"}]}),
            "boards" => json!({"length": 10, "layers": [{"id": "L1"}], "artboards": [{"id": "b1", "name": "A"}, {"id": "b2", "name": "B", "content": {}}], "activeArtboard": "b1"}),
            _ => json!({"length": 5, "layers": [], "notes": [{"id": "mine", "x": 1, "y": 1, "text": "own"}], "marks": []}),
        };
        let wrote = keep_into(&mut doc, inbox.entries(), quiet);
        let again = keep_into(&mut doc, inbox.entries(), quiet);
        let other = keep_into(&mut doc, inbox.entries(), !quiet);
        assert_eq!((wrote as u64, again as u64, other as u64), (s["wrote"].as_u64().unwrap(), s["again"].as_u64().unwrap(), s["other"].as_u64().unwrap()), "{name} {quiet}: counts");
        assert!(same(&doc, &s["doc"]), "{name} {quiet}: doc\nwant {}\n got {doc}", s["doc"]);
        assert_eq!((inbox.unread() as u64, inbox.waiting() as u64), (s["unread"].as_u64().unwrap(), s["waiting"].as_u64().unwrap()));
        let want = s["entries"].as_array().unwrap();
        assert_eq!(want.len(), inbox.entries().len());
        for (w, e) in want.iter().zip(inbox.entries()) {
            assert_eq!(w["key"].as_str().unwrap(), e.key);
            assert_eq!(w["by"].as_str().unwrap(), e.by);
            assert_eq!(w["drift"].as_bool().unwrap(), e.drift);
            assert!(same(&w["item"], &e.item.to_json()), "{} vs {}", w["item"], e.item.to_json());
        }
    }
}

fn patch_of(v: &Value) -> Patch {
    let op = match v["op"].as_str().unwrap() {
        "add" => Op::Add,
        "remove" => Op::Remove,
        _ => Op::Replace,
    };
    let path = v["path"].as_array().unwrap().iter().map(|s| if let Some(i) = s.as_i64() { Seg::Index(i) } else { Seg::Key(s.as_str().unwrap().to_string()) }).collect();
    Patch { op, path, value: v.get("value").cloned() }
}

#[test]
fn drift_and_the_drawing_a_reviewer_gets_are_today_s() {
    let g = read("reviewer-view.json");
    for s in g["sigs"].as_array().unwrap() {
        let doc = &s["doc"];
        assert_eq!(s["sig"].as_str().unwrap(), structure_sig(doc));
        let first = g["sigs"][0]["sig"].as_str().unwrap();
        let tries = [None, Some(""), Some(first), Some("zz")];
        let want: Vec<bool> = s["drift"].as_array().unwrap().iter().map(|b| b.as_bool().unwrap()).collect();
        let got: Vec<bool> = tries.iter().map(|t| drift_of(*t, doc)).collect();
        assert_eq!(want, got);
    }
    assert_eq!(for_reviewer(&g["doc"]), g["sent"]);
    for p in g["patches"].as_array().unwrap() {
        let list: Vec<Patch> = p["patches"].as_array().unwrap().iter().map(patch_of).collect();
        let got = reviewer_patches(&list).map(|l| Value::Array(l.iter().map(Patch::to_value).collect())).unwrap_or(Value::String("whole".into()));
        let want = if p["out"] == Value::String("whole".into()) { p["out"].clone() } else { p["out"].clone() };
        assert!(same(&got, &want), "{} want {want} got {got}", p["patches"]);
    }
}
