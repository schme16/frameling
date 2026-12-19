//! Changes to text shapes that are not typing: the options (font, size, weight, look), the animations, putting words on a curve and
//! taking them off, Convert to shapes and Swap fonts (`src/text/ops.ts`, `commands.ts`, `onPathOps.ts`, `FontSwapDialog.tsx`). Each is one
//! undo step through the store, with the same names today's give them. They work on the drawing the active layer is showing now.

use super::edit::active_drawing;
use fl_doc::doc::uid;
use fl_doc::jv::{list, s};
use fl_doc::path;
use fl_doc::store::{Store, UiPatch, UpdateOpts};
use fl_text::anim::{new_animator, Kind};
use fl_text::on_path::default_start;
use serde_json::{json, Value};

const LOCKED: &str = "This layer is locked. Unlock it in the timeline first.";

/// The drawing on show on the active layer: its id and its shapes.
fn here(store: &Store) -> Option<(String, Vec<Value>)> {
    let ui = store.ui();
    let d = active_drawing(store.doc(), ui.active_layer_id.as_deref(), ui.frame).filter(|d| s(d, "kind") == Some("vector"))?;
    let d = &*d;
    Some((s(d, "id")?.to_string(), list(d, "shapes").to_vec()))
}

fn locked(store: &Store) -> bool {
    let ui = store.ui();
    let (li, _) = super::edit::active_layer(store.doc(), ui.active_layer_id.as_deref());
    li.is_some_and(|i| list(store.doc(), "layers")[i].get("locked").and_then(Value::as_bool) == Some(true))
}

/// The selected text shapes on the active drawing.
pub fn selected_texts(store: &Store) -> Vec<Value> {
    let sel = &store.ui().selection;
    here(store).map(|(_, shapes)| shapes.into_iter().filter(|v| s(v, "type") == Some("text") && sel.iter().any(|i| Some(i.as_str()) == s(v, "id"))).collect()).unwrap_or_default()
}

/// `updateTexts`: changes the selected texts (or the ones with these ids). Says why when it cannot.
pub fn update_texts(store: &mut Store, label: &str, coalesce: Option<String>, only: Option<&str>, f: impl Fn(&mut Value)) -> Result<(), &'static str> {
    let Some((did, _)) = here(store) else { return Ok(()) };
    if locked(store) {
        return Err(LOCKED);
    }
    let ids: Vec<String> = match only {
        Some(id) => vec![id.to_string()],
        None => selected_texts(store).iter().filter_map(|v| s(v, "id").map(String::from)).collect(),
    };
    if ids.is_empty() {
        return Ok(());
    }
    store.update(
        label,
        |d| {
            if let Some(Value::Array(shapes)) = d.at(&path!["drawings", &did, "shapes"]) {
                for sh in shapes.iter_mut() {
                    if s(sh, "type") == Some("text") && ids.iter().any(|i| Some(i.as_str()) == s(sh, "id")) {
                        f(sh);
                    }
                }
            }
        },
        UpdateOpts { coalesce, ..Default::default() },
    );
    Ok(())
}

/// Changes the look (font, size, weight, italic) of the selected texts. When some letters of the one being typed into are highlighted, only
/// those change.
pub fn change_look(store: &mut Store, label: &str, coalesce: Option<String>, look: &fl_text::parts::Look) -> Result<(), &'static str> {
    update_texts(store, label, coalesce, None, |t| {
        let range = super::text_look::highlighted(s(t, "id"));
        fl_text::parts::change(t, range, look);
    })
}

/// The active drawing's shapes with the selected texts in a look, for the canvas to show while it is only being tried. None when no text is
/// selected.
pub fn tried(store: &Store, look: &fl_text::parts::Look) -> Option<(String, Vec<Value>)> {
    let (did, mut shapes) = here(store)?;
    let sel = &store.ui().selection;
    let mut any = false;
    for t in shapes.iter_mut().filter(|v| s(v, "type") == Some("text") && sel.iter().any(|i| Some(i.as_str()) == s(v, "id"))) {
        let range = super::text_look::highlighted(s(t, "id"));
        fl_text::parts::change(t, range, look);
        any = true;
    }
    any.then_some((did, shapes))
}

// ---------------------------------------------------------------- animations

pub fn add_animator(store: &mut Store, kind: Kind, only: Option<&str>) -> Result<(), &'static str> {
    let a = new_animator(kind, &uid("ta"));
    update_texts(store, &format!("Animate text: {}", kind.id()), None, only, move |sh| {
        let mut list: Vec<Value> = sh.get("animators").and_then(Value::as_array).cloned().unwrap_or_default();
        list.push(a.clone());
        sh["animators"] = Value::Array(list);
    })
}

pub fn update_animator(store: &mut Store, text_id: &str, anim_id: &str, label: &str, f: impl Fn(&mut Value)) -> Result<(), &'static str> {
    let aid = anim_id.to_string();
    update_texts(store, label, Some(format!("ta-{anim_id}-{label}")), Some(text_id), move |sh| {
        if let Some(a) = sh.get_mut("animators").and_then(Value::as_array_mut).and_then(|l| l.iter_mut().find(|a| s(a, "id") == Some(aid.as_str()))) {
            f(a);
        }
    })
}

pub fn remove_animator(store: &mut Store, text_id: &str, anim_id: &str) -> Result<(), &'static str> {
    let aid = anim_id.to_string();
    update_texts(store, "Remove text animation", None, Some(text_id), move |sh| {
        let left: Vec<Value> = sh.get("animators").and_then(Value::as_array).map(|l| l.iter().filter(|a| s(a, "id") != Some(aid.as_str())).cloned().collect()).unwrap_or_default();
        if left.is_empty() {
            if let Some(o) = sh.as_object_mut() {
                o.remove("animators");
            }
        } else {
            sh["animators"] = Value::Array(left);
        }
    })
}

// ---------------------------------------------------------------- convert to shapes

/// `convertSelectedText`: the selected text as filled shapes, as it looks on this frame. The words say what happened.
pub fn convert_selected(store: &mut Store, kinds: &fl_doc::pose::Kinds) -> String {
    let texts = selected_texts(store);
    if texts.is_empty() {
        return "Select some text first.".into();
    }
    if locked(store) {
        return LOCKED.into();
    }
    let Some((did, _)) = here(store) else { return "Select some text first.".into() };
    let (frame, layer) = {
        let ui = store.ui();
        (ui.frame, fl_doc::doc::find_layer(store.doc(), ui.active_layer_id.as_deref()).cloned())
    };
    // What the text looks like on this frame: animated text as the poser shows it.
    let posed: Vec<Value> = layer
        .and_then(|l| fl_doc::pose::pose_at(kinds, store.doc(), &l, frame, 0).map(|p| list(&p, "shapes").to_vec()))
        .unwrap_or_default();
    let mut fills: Vec<(String, Vec<Value>)> = Vec::new();
    for t in &texts {
        let id = s(t, "id").unwrap_or("");
        let shown = posed.iter().find(|v| s(v, "id") == Some(id)).filter(|v| s(v, "type") == Some("text")).unwrap_or(t);
        let made = fl_text::convert::text_to_shapes(shown, &mut |p| uid(p));
        if !made.is_empty() {
            fills.push((id.to_string(), made));
        }
    }
    if fills.is_empty() {
        return "There was nothing to turn into shapes (the text is empty or hidden).".into();
    }
    let n = fills.len();
    let label = if n == 1 { "Convert text to shapes".to_string() } else { format!("Convert {n} texts to shapes") };
    let new_ids: Vec<String> = fills.iter().flat_map(|(_, f)| f.iter().filter_map(|x| s(x, "id").map(String::from))).collect();
    store.update(
        &label,
        |d| {
            if let Some(Value::Array(shapes)) = d.at(&path!["drawings", &did, "shapes"]) {
                // An outlined text becomes two shapes in its place: the outline under, the letters on top.
                let old = std::mem::take(shapes);
                for sh in old {
                    match fills.iter().find(|(id, _)| Some(id.as_str()) == s(&sh, "id")) {
                        Some((_, made)) => shapes.extend(made.iter().cloned()),
                        None => shapes.push(sh),
                    }
                }
            }
        },
        UpdateOpts::default(),
    );
    store.set_ui(UiPatch { selection: Some(new_ids), ..Default::default() });
    String::new()
}

// ---------------------------------------------------------------- on a curve

/// What is picked: words, and lines or shapes the words could run along.
pub fn picked_for_path(store: &Store) -> (Vec<Value>, Vec<Value>) {
    let sel = &store.ui().selection;
    let Some((_, shapes)) = here(store) else { return (Vec::new(), Vec::new()) };
    let picked: Vec<Value> = shapes.into_iter().filter(|v| sel.iter().any(|i| Some(i.as_str()) == s(v, "id"))).collect();
    let texts = picked.iter().filter(|v| s(v, "type") == Some("text")).cloned().collect();
    let curves = picked.iter().filter(|v| matches!(s(v, "type"), Some("stroke" | "path" | "fill")) && fl_doc::on_path::curve_of_shape(v).is_some()).cloned().collect();
    (texts, curves)
}

/// Why Put text on a curve cannot run now, in the words to show beside it.
pub fn why_no_text_on_path(store: &Store) -> Option<&'static str> {
    match picked_for_path(store).1.len() {
        0 => Some("Pick a line or shape for the words to run along first."),
        1 => None,
        _ => Some("Pick just one line or shape for the words to run along."),
    }
}

/// Why Take text off the curve cannot run now.
pub fn why_no_text_off_path(store: &Store) -> Option<&'static str> {
    if selected_texts(store).iter().any(|t| t.get("onPath").is_some_and(|p| p.is_object())) { None } else { Some("Select some words that run along a curve first.") }
}

fn round3(v: f64) -> f64 {
    fl_geom::js::round(v * 1000.0) / 1000.0
}

/// `newOnPath`: a new on-path setting for a curve: the side and where the words begin worked out so they sit well.
pub fn new_on_path(curve: &fl_doc::on_path::Curve, source: &str, inside: bool) -> Value {
    json!({"source": source, "curve": curve.to_value(), "side": if inside { "inside" } else { "outside" }, "start": round3(default_start(curve, inside, false))})
}

/// `turnedOnPath`: the same words on the other side or the other way round; where they begin is worked out again so they stay in view.
pub fn turned_on_path(p: &Value, side: Option<bool>, flip: Option<bool>) -> Value {
    let inside = side.unwrap_or_else(|| s(p, "side") == Some("inside"));
    let flip = flip.unwrap_or_else(|| p.get("flip").and_then(Value::as_bool).unwrap_or(false));
    let curve = fl_doc::on_path::Curve::from_value(&p["curve"]);
    let mut out = p.clone();
    out["side"] = json!(if inside { "inside" } else { "outside" });
    out["start"] = json!(round3(default_start(&curve, inside, flip)));
    if flip {
        out["flip"] = json!(true);
    } else if let Some(o) = out.as_object_mut() {
        o.remove("flip");
    }
    out
}

/// Runs the picked words along the picked line. With no words picked it makes some. `inside` is the side, asked once for a closed shape.
pub fn put_on_curve(store: &mut Store, inside: bool) -> Result<(), &'static str> {
    if let Some(why) = why_no_text_on_path(store) {
        return Err(why);
    }
    if locked(store) {
        return Err(LOCKED);
    }
    let (texts, curves) = picked_for_path(store);
    let curve = &curves[0];
    let (Some(stage), Some((did, _))) = (fl_doc::on_path::curve_of_shape(curve), here(store)) else { return Ok(()) };
    let curve_id = s(curve, "id").unwrap_or("").to_string();
    let text_ids: Vec<String> = texts.iter().filter_map(|t| s(t, "id").map(String::from)).collect();
    let fresh = text_ids.is_empty();
    let d = super::text::defaults();
    let mut made: Option<Value> = None;
    if fresh {
        let len = fl_text::on_path::poly_of(&stage, false).length;
        let words = "Words on a curve";
        let size = (len / (words.chars().count() as f64 * 0.9)).min(d.size).max(10.0).round();
        made = Some(json!({"id": uid("tx"), "type": "text", "text": words, "font": d.font, "size": size, "weight": d.weight, "color": store.ui().color, "align": "left", "lineHeight": 1.2, "letterSpacing": 0, "opacity": 1, "transform": {"x": 0, "y": 0, "scaleX": 1, "scaleY": 1, "rotation": 0, "skew": 0}}));
    }
    let group = s(curve, "group").map(String::from).unwrap_or_else(|| uid("g"));
    let made_id = made.as_ref().and_then(|m| s(m, "id")).map(String::from);
    let mut ids = text_ids.clone();
    ids.extend(made_id.clone());
    ids.push(curve_id.clone());
    store.update(
        if fresh { "Add words on a curve" } else { "Put text on a curve" },
        |dr| {
            let Some(Value::Array(shapes)) = dr.at(&path!["drawings", &did, "shapes"]) else { return };
            if let Some(m) = made.take() {
                shapes.push(m);
            }
            for sh in shapes.iter_mut() {
                let id = s(sh, "id").unwrap_or("").to_string();
                if id == curve_id {
                    sh["group"] = json!(group);
                }
                if s(sh, "type") == Some("text") && (text_ids.contains(&id) || made_id.as_deref() == Some(id.as_str())) {
                    let mat = fl_doc::symbols::transform_matrix(&sh["transform"], (0.0, 0.0));
                    sh["onPath"] = new_on_path(&fl_doc::on_path::curve_in_text_space(&stage, &mat), &curve_id, inside);
                    sh["group"] = json!(group);
                    // Round a closed shape the words sit in the middle of the top (or bottom), so they are centred.
                    if stage.closed == Some(true) {
                        sh["align"] = json!("center");
                    }
                }
            }
        },
        UpdateOpts::default(),
    );
    store.set_ui(UiPatch { selection: Some(ids), ..Default::default() });
    Ok(())
}

/// Takes the picked words off their curve: they stay where they are, as a straight line of words again.
pub fn take_off_curve(store: &mut Store) -> Result<(), &'static str> {
    if let Some(why) = why_no_text_off_path(store) {
        return Err(why);
    }
    update_texts(store, "Take text off the curve", None, None, |sh| {
        if let Some(o) = sh.as_object_mut() {
            o.remove("onPath");
        }
    })
}

// ---------------------------------------------------------------- swap fonts

/// Applies a font swap to every drawing the stage and the symbols show, in one undo step. How many texts changed.
pub fn swap_apply(store: &mut Store, plan: &std::collections::HashMap<String, String>) -> usize {
    let targets = fl_text::swap::swap_targets(store.doc());
    let mut changed = 0;
    store.update("Swap fonts", |d| changed = fl_text::swap::apply_font_swap(d, plan, &targets), UpdateOpts::default());
    changed
}
