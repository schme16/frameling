//! Align, Space out, the Position and size boxes and the Repeat set held to what today's TypeScript does
//! (`native/goldens/edit2/scenes.json.gz`, written by `test/native/editops-scenes.gen.test.ts`): the document after every action, the
//! steps Undo and Redo hold, what is selected and what was said.

use super::cmds::{EdgeWay, EditCmd, NumChange, RepeatEdit};
use crate::app::draw::clip::ToolCmd;
use crate::app::draw::{Cx, Draw};
use fl_doc::choices::Choices;
use fl_doc::doc::set_uid_source;
use fl_doc::edit_ops::{AlignKind, AlignTo, Axis};
use fl_doc::owners::Owners;
use fl_doc::store::{Store, UiPatch};
use fl_pen::settings::PenSettings;
use serde_json::Value;
use std::io::Read;

fn scenes() -> Vec<Value> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../goldens/edit2/scenes.json.gz");
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e} (run NATIVE_GOLDENS=1 npx vitest run test/native/editops-scenes.gen.test.ts)", path.display()));
    let mut text = String::new();
    flate2::read::GzDecoder::new(&bytes[..]).read_to_string(&mut text).expect("the golden unzips");
    serde_json::from_str::<Value>(&text).expect("the golden is JSON")["scenes"].as_array().expect("scenes").clone()
}

fn close(got: &Value, want: &Value, at: &str) {
    match (got, want) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            assert!((a - b).abs() <= 1e-9 * 1f64.max(a.abs()).max(b.abs()), "{at}: got {a}, want {b}");
        }
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len(), "{at}: list length");
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                close(x, y, &format!("{at}[{i}]"));
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            let mut ka: Vec<_> = a.keys().collect();
            let mut kb: Vec<_> = b.keys().collect();
            ka.sort();
            kb.sort();
            assert_eq!(ka, kb, "{at}: keys");
            for k in a.keys() {
                close(&a[k], &b[k], &format!("{at}.{k}"));
            }
        }
        _ => assert_eq!(got, want, "{at}"),
    }
}

struct Run {
    store: Store,
    draw: Draw,
    choices: Choices,
    pen: PenSettings,
    says: Vec<String>,
}

impl Run {
    fn new(doc: &Value) -> Run {
        let (_, defs) = crate::app::shell::data::load_catalogue();
        let choices = Choices::new(Owners::new(), None);
        for d in defs {
            choices.register_choice(d);
        }
        let mut store = Store::new(doc.clone());
        store.clock = Box::new(|| 1_000_000.0);
        store.set_ui(UiPatch { active_layer_id: Some(Some("L1".into())), ..Default::default() });
        Run { store, draw: Draw::new(), choices, pen: PenSettings::default(), says: Vec::new() }
    }

    fn edit(&mut self, c: EditCmd) {
        self.draw.cmds.borrow_mut().push(ToolCmd::Edit(c));
        let mut cx = Cx { store: &mut self.store, choices: &self.choices, pen: &self.pen, zoom: 1.0, camera: false };
        self.draw.frame(&mut cx);
        self.says.append(&mut self.draw.says);
    }
}

fn num(a: &Value, k: &str) -> Option<f64> {
    a.get(k).and_then(Value::as_f64)
}

fn repeat_edit(a: &Value) -> RepeatEdit {
    let v = num(a, "value").unwrap_or(0.0);
    match a["edit"].as_str().unwrap() {
        "cols" => RepeatEdit::Num { key: "cols", value: v },
        "rows" => RepeatEdit::Num { key: "rows", value: v },
        "dx" => RepeatEdit::Num { key: "dx", value: v },
        "count" => RepeatEdit::Num { key: "count", value: v },
        "edge" => RepeatEdit::EdgeToEdge,
        "sweep" => RepeatEdit::Sweep(v),
        "turn" => RepeatEdit::Turn(v != 0.0),
        "centre" => RepeatEdit::Centre { x: num(a, "x").unwrap(), y: num(a, "y").unwrap() },
        "angle" => RepeatEdit::Angle(v),
        "point" => RepeatEdit::Point(v != 0.0),
        other => RepeatEdit::SwitchTo(other.trim_start_matches("switch-").to_string()),
    }
}

#[test]
fn the_placing_commands_make_the_same_steps_as_todays() {
    // The recorded answers predate `axes`: turned shapes stay upright here, as they were when these were recorded.
    fl_doc::shape_geom::remember_axes(false);
    let scenes = scenes();
    assert!(scenes.len() > 15);
    for sc in &scenes {
        let name = sc["name"].as_str().unwrap();
        let n = std::rc::Rc::new(std::cell::Cell::new(0u64));
        let c = n.clone();
        set_uid_source(Some(Box::new(move |p| {
            c.set(c.get() + 1);
            format!("{p}{}", c.get())
        })));
        let mut run = Run::new(&sc["doc"]);
        for (i, a) in sc["actions"].as_array().unwrap().iter().enumerate() {
            let at = format!("{name} action {i} ({})", a["do"]);
            run.says.clear();
            match a["do"].as_str().unwrap() {
                "select" => run.store.set_ui(UiPatch { selection: Some(a["ids"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect()), ..Default::default() }),
                "align" => run.edit(EditCmd::Align { kind: AlignKind::of(a["kind"].as_str().unwrap()).unwrap(), wanted: if a["to"] == "page" { AlignTo::Page } else { AlignTo::Selection } }),
                "spread" => run.edit(EditCmd::Spread { axis: if a["axis"] == "across" { Axis::Across } else { Axis::Down }, gap: num(a, "gap") }),
                "number" => {
                    let c = match a["what"].as_str().unwrap() {
                        "move" => NumChange::Move { x: num(a, "x"), y: num(a, "y") },
                        "size" => NumChange::Size { w: num(a, "w"), h: num(a, "h"), keep: a["keep"].as_bool().unwrap_or(false) },
                        "turn" => NumChange::Turn(num(a, "deg").unwrap()),
                        _ => NumChange::Slant(num(a, "deg").unwrap()),
                    };
                    run.edit(EditCmd::Number(c));
                }
                "repeat" => run.edit(match a["kind"].as_str().unwrap() {
                    "grid" => EditCmd::RepeatGrid,
                    "mirror" => EditCmd::RepeatMirror,
                    _ => EditCmd::RepeatRing { upright: Some(a["upright"].as_bool().unwrap_or(false)) },
                }),
                "repeatEdit" => run.edit(EditCmd::RepeatChange(repeat_edit(a))),
                "repeatOff" => run.edit(EditCmd::RepeatOff),
                "expand" => run.edit(EditCmd::RepeatExpand),
                "edge" => run.edit(EditCmd::Edge { way: match a["way"].as_str().unwrap() { "grow" => EdgeWay::Grow, "shrink" => EdgeWay::Shrink, _ => EdgeWay::Feather }, px: num(a, "px").unwrap() }),
                "undo" => {
                    run.store.undo();
                }
                "redo" => {
                    run.store.redo();
                }
                other => panic!("{at}: {other}"),
            }
            let want = &sc["after"][i];
            close(run.store.doc(), &want["doc"], &format!("{at}: document"));
            let (done, undone) = run.store.history_list();
            let labels = |v: &[fl_doc::store::HistoryStep]| -> Vec<String> { v.iter().map(|s| s.label.clone()).collect() };
            let strs = |k: &str| -> Vec<String> { want[k].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect() };
            assert_eq!(labels(&done), strs("done"), "{at}: steps done");
            assert_eq!(labels(&undone), strs("undone"), "{at}: steps undone");
            assert_eq!(run.store.ui().selection, strs("selection"), "{at}: selection");
            assert_eq!(run.says, strs("says"), "{at}: what it said");
        }
        set_uid_source(None);
    }
}
