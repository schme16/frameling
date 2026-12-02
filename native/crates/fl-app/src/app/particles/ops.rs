//! Changes to particle emitters (`src/particles/ops.ts`): adding one from a preset, and changing the selected ones. Each is one undo step
//! through the store with the names today's give them (held to `native/goldens/particles/ops.json.gz`).

use crate::app::draw::edit::{active_drawing, active_layer, edit_active_drawing, EditCx, EditOpts, EditResult};
use fl_doc::doc::{find_layer, uid};
use fl_doc::jv::{f, list, num, s, truthy};
use fl_doc::path;
use fl_doc::store::{Store, UiPatch, UpdateOpts};
use fl_doc::tl::edit::add_vector_layer;
use fl_doc::tl::Cx;
use fl_particles::model::{new_particles, preset_by_id, PARTICLE_PRESETS};
use serde_json::{json, Value};

/// Where a new emitter goes: its own layer (the usual), or the layer you are on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Where {
    NewLayer,
    ThisLayer,
}

impl Where {
    /// The remembered answer of `particles.where`.
    pub fn of(answer: &str) -> Where {
        if answer == "this-layer" { Where::ThisLayer } else { Where::NewLayer }
    }
}

/// The drawing on show on the active layer: its id and its shapes.
fn here(store: &Store) -> Option<(String, Vec<Value>)> {
    let ui = store.ui();
    let d = active_drawing(store.doc(), ui.active_layer_id.as_deref(), ui.frame).filter(|d| s(d, "kind") == Some("vector"))?;
    let d = &*d;
    Some((s(d, "id")?.to_string(), list(d, "shapes").to_vec()))
}

fn locked(store: &Store) -> bool {
    let ui = store.ui();
    let (li, _) = active_layer(store.doc(), ui.active_layer_id.as_deref());
    li.is_some_and(|i| list(store.doc(), "layers")[i].get("locked").and_then(Value::as_bool) == Some(true))
}

/// `selectedParticles`: the selected emitters on the active drawing.
pub fn selected_particles(store: &Store) -> Vec<Value> {
    let sel = &store.ui().selection;
    here(store).map(|(_, shapes)| shapes.into_iter().filter(|v| s(v, "type") == Some("particles") && sel.iter().any(|i| Some(i.as_str()) == s(v, "id"))).collect()).unwrap_or_default()
}

/// `updateParticles`: changes the selected emitters (or the one with this id). Says why when it cannot.
pub fn update_particles(store: &mut Store, label: &str, coalesce: Option<String>, only: Option<&str>, change: impl Fn(&mut Value)) -> Result<(), &'static str> {
    let Some((did, _)) = here(store) else { return Ok(()) };
    let ids: Vec<String> = match only {
        Some(id) => vec![id.to_string()],
        None => selected_particles(store).iter().filter_map(|v| s(v, "id").map(String::from)).collect(),
    };
    if ids.is_empty() {
        return Ok(());
    }
    if locked(store) {
        return Err(EditResult::Locked.hint().unwrap_or("This layer is locked."));
    }
    store.update(
        label,
        |d| {
            if let Some(Value::Array(shapes)) = d.at(&path!["drawings", &did, "shapes"]) {
                for sh in shapes.iter_mut() {
                    if s(sh, "type") == Some("particles") && ids.iter().any(|i| Some(i.as_str()) == s(sh, "id")) {
                        change(sh);
                    }
                }
            }
        },
        UpdateOpts { coalesce, ..Default::default() },
    );
    Ok(())
}

/// `presetSpot`: where a preset starts on the stage: rain and snow just above the top, the rest in the middle.
pub fn preset_spot(preset_id: &str, width: f64, height: f64) -> (f64, f64) {
    match preset_id {
        "rain" | "snow" => (width / 2.0, -20.0),
        "smoke" => (width / 2.0, height * 0.75),
        "confetti" => (width / 2.0, height * 0.85),
        _ => (width / 2.0, height / 2.0),
    }
}

/// `shuffleSeed`: a different seed: the same settings, a new random spread. `seed` is the new number (1 to 999999).
pub fn shuffle_seed(store: &mut Store, seed: f64) -> Result<(), &'static str> {
    update_particles(store, "Shuffle particles", None, None, move |sh| sh["seed"] = num(seed))
}

/// A random seed for a new emitter (1 to 99999) or a shuffle (1 to 999999), from the clock.
pub fn fresh_seed(up_to: f64) -> f64 {
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos() as u64 ^ d.as_secs().wrapping_mul(2654435761));
    1.0 + (n as f64 % up_to).floor()
}

/// `applyPreset`: applies a preset's settings to the selected emitters, keeping where they are.
pub fn apply_preset(store: &mut Store, preset_id: &str) -> Result<(), &'static str> {
    let Some(p) = preset_by_id(Some(preset_id)) else { return Ok(()) };
    let values = (p.values)();
    update_particles(store, &format!("Particles: {}", p.label), None, None, move |sh| {
        let keep: Vec<(&str, Option<Value>)> = ["id", "group", "transform", "seed", "width", "height"].iter().map(|k| (*k, sh.get(*k).cloned())).collect();
        let same_emitter = sh.get("emitter") == values.get("emitter");
        let Some(o) = sh.as_object_mut() else { return };
        for (k, v) in &values {
            o.insert(k.clone(), v.clone());
        }
        for (k, v) in keep {
            match v {
                Some(v) => {
                    o.insert(k.to_string(), v);
                }
                None => {
                    o.shift_remove(k);
                }
            }
        }
        if !same_emitter {
            o.insert("width".into(), values.get("width").cloned().unwrap_or(num(0.0)));
            o.insert("height".into(), values.get("height").cloned().unwrap_or(num(0.0)));
        }
        if values.get("sprite").and_then(Value::as_str) != Some("symbol") {
            o.shift_remove("symbolId");
        }
        for k in ["prewarm", "wobble", "colorBy"] {
            if !values.contains_key(k) {
                o.shift_remove(k);
            }
        }
    })
}

/// Whether adding an emitter has a question to ask: only when you are on a vector layer is there a choice of where it goes.
pub fn asks_where(store: &Store) -> bool {
    find_layer(store.doc(), store.ui().active_layer_id.as_deref()).is_some_and(|l| s(l, "kind") == Some("vector"))
}

/// `addParticles`: adds an emitter from a preset where `place` says, and selects it. `at` is where on the stage (the preset's usual spot
/// when None). Returns the new emitter's id, or why it could not be added.
pub fn add_particles(store: &mut Store, choices: &fl_doc::choices::Choices, preset_id: &str, at: Option<(f64, f64)>, seed: f64, place: Where) -> Result<String, &'static str> {
    let preset = preset_by_id(Some(preset_id)).unwrap_or(&PARTICLE_PRESETS[0]);
    let (w, h) = (f(store.doc(), "width"), f(store.doc(), "height"));
    let spot = at.unwrap_or_else(|| preset_spot(preset.id, w, h));
    let shape = new_particles(&uid("pt"), preset.id, spot, Some((w, h)), seed);
    let id = s(&shape, "id").unwrap_or("").to_string();
    let label = format!("Add {}", preset.label.to_lowercase());
    let active = find_layer(store.doc(), store.ui().active_layer_id.as_deref()).cloned();
    let on_this = place == Where::ThisLayer && active.as_ref().is_some_and(|l| s(l, "kind") == Some("vector") && !truthy(l.get("locked")) && truthy(l.get("visible")));
    if on_this {
        let mut tracing = None;
        let mut cx = EditCx { choices, tracing: &mut tracing, answers: None };
        let shape2 = shape.clone();
        let r = edit_active_drawing(store, &mut cx, &label, EditOpts::default(), move |d, t| {
            d.append(&path!["drawings", &t.drawing_id, "shapes"], shape2);
        });
        if r == EditResult::Ok {
            store.set_ui(UiPatch { selection: Some(vec![id.clone()]), ..Default::default() });
            return Ok(id);
        }
        return Err(r.hint().unwrap_or("Particles can't go on this layer."));
    }
    let frame = store.ui().frame;
    let active_id = active.as_ref().and_then(|l| s(l, "id")).map(String::from);
    let folder = active.as_ref().and_then(|l| s(l, "folder")).map(String::from);
    let mut layer_id = String::new();
    let cx = Cx::default();
    store.update(&label, |d| {
        layer_id = add_vector_layer(d, &cx, active_id.as_deref(), Some(preset.label));
        if let Some(fo) = &folder {
            let at = list(d.doc(), "layers").iter().position(|l| s(l, "id") == Some(layer_id.as_str()));
            if let Some(i) = at {
                d.set(&path!["layers", i], "folder", Value::String(fo.clone()));
            }
        }
        let did = uid("v");
        let drawing = json!({"id": did, "kind": "vector", "shapes": [shape]});
        d.put_key(&path!["drawings"], &did, Some(drawing));
        let length = f(d.doc(), "length");
        let cel = json!({"id": uid("c"), "start": num(frame), "length": num((length - frame).max(1.0)), "drawingId": did});
        if let Some(i) = list(d.doc(), "layers").iter().position(|l| s(l, "id") == Some(layer_id.as_str())) {
            d.append(&path!["layers", i, "cels"], cel);
        }
    }, UpdateOpts::default());
    store.set_ui(UiPatch { active_layer_id: Some(Some(layer_id)), selection: Some(vec![id.clone()]), ..Default::default() });
    Ok(id)
}

