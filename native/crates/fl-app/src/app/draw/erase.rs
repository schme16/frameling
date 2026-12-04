//! The vector eraser's drag (`src/tools/eraser.ts`): rubs out just the bit you drag over (a brush stroke can be cut in two or
//! nibbled at the end), or removes the whole lines and shapes it touches ("erase whole lines"). A merge layer always rubs out area.
//! The change shows as you drag and lands as one step when you let go.

use super::hit::HitIndex;
use super::shapes::{with_env, ItemCache, Shapes};
use fl_doc::shape_kinds::ShapeKinds;
use fl_geom::merge::{erase_area, erase_bits, sweep_geom, Item};
use serde_json::Value;
use std::collections::HashSet;

/// How the eraser treats lines and shapes on a layer that keeps them separate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EraserWay {
    Bit,
    Whole,
}

struct Area {
    shapes: Vec<Item>,
    changed: bool,
    bits: bool,
}

/// A rub-out in progress.
pub struct Gesture {
    pub layer_id: String,
    shapes: Option<Shapes>,
    /// The drawing's shapes as the document holds them.
    before: Vec<Value>,
    /// Shape ids touched so far, in the order they were (whole lines).
    removed: Vec<String>,
    removed_set: HashSet<String>,
    /// Where each rub-out last was (the pointer; its reflections too when mirror drawing is on).
    lasts: Vec<Option<(f64, f64)>>,
    area: Option<Area>,
    /// What each shape is hit on, for taking whole lines.
    hits: Option<HitIndex>,
    /// Nothing on this frame to erase: the gesture does nothing.
    pub idle: bool,
}

fn note_last(lasts: &mut Vec<Option<(f64, f64)>>, spot: usize, x: f64, y: f64) {
    if lasts.len() <= spot {
        lasts.resize(spot + 1, None);
    }
    lasts[spot] = Some((x, y));
}

/// What the gesture came to when the pen lifted.
pub enum Done {
    Nothing,
    /// The new list of shapes, and the step's label.
    Shapes(Vec<Value>, &'static str),
    /// Ids to take out, for the step "Erase lines".
    Lines(HashSet<String>),
}

/// The ids of shapes within `radius` of the point, symbols, emitters and text included.
fn shapes_touched(hits: &HitIndex, shapes: &[Value], doc: &Value, kinds: &ShapeKinds, x: f64, y: f64, radius: f64, skip: &HashSet<String>) -> Vec<String> {
    (0..shapes.len())
        .filter_map(|i| {
            let id = shapes[i].get("id").and_then(Value::as_str).unwrap_or("");
            (!skip.contains(id) && hits.hit(shapes, doc, kinds, i, x, y, radius)).then(|| id.to_string())
        })
        .collect()
}

impl Gesture {
    /// `shapes` is the active drawing's shapes (none when there is nothing to erase); `merge` is a merge layer; `lasts` is where
    /// Shift+click starts the walk from.
    pub fn start(layer_id: &str, shapes: Option<&[Value]>, merge: bool, way: EraserWay, lasts: Vec<Option<(f64, f64)>>, cache: &ItemCache, doc: &Value, kinds: &ShapeKinds) -> Gesture {
        let empty = shapes.is_none_or(|s| s.is_empty());
        let whole = !merge && way == EraserWay::Whole;
        // Taking whole lines only needs where each one is, so a shape of a kind the geometry cannot read (text, say) does not stop it.
        let read = if empty || whole { None } else { Shapes::read(shapes.unwrap(), cache) };
        let idle = empty || (read.is_none() && !whole);
        let area = read.as_ref().and_then(|r| if merge { Some(Area { shapes: r.items.clone(), changed: false, bits: false }) } else if way == EraserWay::Bit { Some(Area { shapes: r.items.clone(), changed: false, bits: true }) } else { None });
        let hits = (area.is_none() && !idle).then(|| HitIndex::new(doc, kinds, shapes.unwrap_or(&[])));
        Gesture { layer_id: layer_id.to_string(), shapes: read, hits, before: shapes.map(<[Value]>::to_vec).unwrap_or_default(), removed: Vec::new(), removed_set: HashSet::new(), lasts: if idle { Vec::new() } else { lasts }, area, idle }
    }

    /// Rubs out at the pointer. `reach` is half the eraser's size (more or less with the pen), never so small a thin line is hard to hit.
    /// Returns true when the drawing as shown changed.
    pub fn sweep(&mut self, spot: usize, x: f64, y: f64, reach: f64, doc: &Value, kinds: &ShapeKinds) -> bool {
        if self.idle {
            return false;
        }
        if let Some(a) = &mut self.area {
            // One capsule from the last spot to this one, so a fast flick still rubs out everything in between.
            let from = self.lasts.get(spot).copied().flatten().unwrap_or((x, y));
            let swept = sweep_geom(from, (x, y), reach);
            let (shapes, changed) = with_env(|env| if a.bits { erase_bits(&a.shapes, &swept, env) } else { erase_area(&a.shapes, &swept, env) });
            note_last(&mut self.lasts, spot, x, y);
            if changed {
                *a = Area { shapes, changed: true, bits: a.bits };
                return true;
            }
            return false;
        }
        // Walk from the last position so a fast flick can't jump over a line.
        let from = self.lasts.get(spot).copied().flatten().unwrap_or((x, y));
        let d = (x - from.0).hypot(y - from.1);
        let steps = 1f64.max((d / (reach / 2.0).max(0.5)).ceil()) as usize;
        let mut hit = false;
        for i in 1..=steps {
            let px = from.0 + (x - from.0) * i as f64 / steps as f64;
            let py = from.1 + (y - from.1) * i as f64 / steps as f64;
            let Some(hits) = &self.hits else { break };
            for id in shapes_touched(hits, &self.before, doc, kinds, px, py, reach, &self.removed_set) {
                self.removed_set.insert(id.clone());
                self.removed.push(id);
                hit = true;
            }
        }
        note_last(&mut self.lasts, spot, x, y);
        hit
    }

    /// The shapes as they show while the rub-out goes on (None until something changed).
    pub fn live_shapes(&self) -> Option<Vec<Value>> {
        if let Some(a) = &self.area {
            return self.shapes.as_ref().filter(|_| a.changed).map(|s| s.values(&a.shapes));
        }
        if self.removed.is_empty() {
            return None;
        }
        Some(self.before.iter().filter(|v| !self.removed_set.contains(v.get("id").and_then(Value::as_str).unwrap_or(""))).cloned().collect())
    }

    pub fn done(self, cache: &mut ItemCache) -> Done {
        if let Some(a) = &self.area {
            if a.changed {
                return Done::Shapes(self.shapes.as_ref().map(|s| s.settle(&a.shapes, cache)).unwrap_or_default(), if a.bits { "Erase part of a line" } else { "Erase" });
            }
        } else if !self.removed.is_empty() {
            return Done::Lines(self.removed_set);
        }
        Done::Nothing
    }
}
