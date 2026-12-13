//! Copy or move the picked layer to another artboard in one step (`layers.copyToArtboard`, `layers.moveToArtboard`). With one other
//! artboard it just goes there; with more, a sheet asks which.

use std::rc::Rc;

use fl_doc::boards::active_id;
use fl_doc::choices::{ChoiceDef, ChoiceOption};
use fl_doc::jv::{f, has, list, s_or_empty};
use fl_doc::tl::edit::why_not_to_artboard;
use serde_json::Value;

use std::cell::RefCell;

use fl_doc::store::Store;

use super::Hub;

type Sto = Rc<RefCell<Store>>;

/// The artboards a layer could go to from the open one: every other one that isn't a variation, as (id, name, size).
pub fn targets(doc: &Value) -> Vec<(String, String, String)> {
    let open = active_id(doc);
    list(doc, "artboards")
        .iter()
        .filter(|a| s_or_empty(a, "id") != open && !has(a, "variationOf"))
        .map(|a| {
            let c = a.get("content").cloned().unwrap_or(Value::Null);
            (s_or_empty(a, "id").to_string(), s_or_empty(a, "name").to_string(), format!("{} x {}", f(&c, "width"), f(&c, "height")))
        })
        .collect()
}

/// Whether the command can run at all: a layer is picked and there's somewhere for it to go.
pub fn can(doc: &Value, layer: Option<&str>) -> bool {
    layer.is_some() && !targets(doc).is_empty() && list(doc, "editing").is_empty() && !has(doc, "sharedLayers")
}

/// Does it now, or asks where first.
pub fn send(store: &Sto, hub: &Rc<Hub>, moving: bool) {
    let (doc, layer) = match store.try_borrow() {
        Ok(s) => (s.doc().clone(), s.ui().active_layer_id.clone()),
        Err(_) => return,
    };
    let Some(layer) = layer else { return hub.warn("Pick a layer first.") };
    let all = targets(&doc);
    // Inside a symbol, or one stack for every board: say so before anything else.
    if !list(&doc, "editing").is_empty() || has(&doc, "sharedLayers") {
        return hub.warn(why_not_to_artboard(&doc, &layer, "", moving).unwrap_or_default());
    }
    if all.is_empty() {
        return hub.warn("There's no other artboard to send it to. Add one with Layers and artboards > Artboards > New artboard.");
    }
    // Refused everywhere (the last layer can't move, say): the reason, rather than a question with no good answer.
    let refusals: Vec<&str> = all.iter().filter_map(|(id, _, _)| why_not_to_artboard(&doc, &layer, id, moving)).collect();
    if refusals.len() == all.len() {
        return hub.warn(refusals[0]);
    }
    if all.len() == 1 {
        return go(store, hub, &layer, &all[0].0, moving);
    }
    let name = fl_doc::doc::layers(&doc).iter().find(|l| s_or_empty(l, "id") == layer).map(|l| s_or_empty(l, "name").to_string()).unwrap_or_default();
    let options = all.iter().map(|(id, n, size)| ChoiceOption { detail: Some(size.clone()), once: Some(true), ..ChoiceOption::new(id, n) }).collect();
    let (title, question) = if moving { ("Move to artboard", format!("Move \"{name}\" to which artboard?")) } else { ("Copy to artboard", format!("Copy \"{name}\" to which artboard?")) };
    let mut def = ChoiceDef::new(if moving { "layers.moveToArtboard" } else { "layers.copyToArtboard" }, title, &question, options, &all[0].0, "Layers");
    def.must_ask = Some(true);
    let (st, h) = (store.clone(), hub.clone());
    hub.asks.put_question(&def, Box::new(move |a| {
        if let Some(a) = a {
            go(&st, &h, &layer, &a.value, moving);
        }
    }));
}

fn go(store: &Sto, hub: &Rc<Hub>, layer: &str, board: &str, moving: bool) {
    let Ok(mut s) = store.try_borrow_mut() else { return };
    drop_on(&mut s, hub, layer, board, moving);
}

/// Sends the layer to `board` now (a pick from the sheet, or a layer dropped on the Artboards panel), and says what happened.
pub fn drop_on(s: &mut Store, hub: &Rc<Hub>, layer: &str, board: &str, moving: bool) {
    let doc = s.doc().clone();
    if let Some(why) = why_not_to_artboard(&doc, layer, board, moving) {
        return hub.warn(why);
    }
    let o = hub.run(s, |ops| ops.layer_to_artboard(Some(layer), board, moving));
    if o.ok {
        let lname = fl_doc::doc::layers(&doc).iter().find(|l| s_or_empty(l, "id") == layer).map(|l| s_or_empty(l, "name").to_string()).unwrap_or_default();
        let bname = targets(&doc).into_iter().find(|(id, _, _)| id == board).map(|(_, n, _)| n).unwrap_or_default();
        hub.say(&format!("{} \"{lname}\" to {bname}. It's on top of that artboard's layers.", if moving { "Moved" } else { "Copied" }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_targets_are_the_other_plain_artboards() {
        let doc = json!({"activeArtboard": "A", "layers": [{"id": "l"}], "artboards": [
            {"id": "A", "name": "Idle"},
            {"id": "B", "name": "Run", "content": {"width": 64, "height": 32}},
            {"id": "V", "name": "Run square", "variationOf": "B"}
        ]});
        assert_eq!(targets(&doc), vec![("B".to_string(), "Run".to_string(), "64 x 32".to_string())]);
        assert!(can(&doc, Some("l")));
        assert!(!can(&doc, None));
        assert!(!can(&json!({"layers": [{"id": "l"}]}), Some("l")), "one artboard: nowhere to go");
        let mut shared = doc.clone();
        shared["sharedLayers"] = json!(true);
        assert!(!can(&shared, Some("l")));
    }
}
