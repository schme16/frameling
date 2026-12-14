//! The drawing's shapes as the geometry code reads them (`Item`s: a typed shape with what it has worked out kept beside it) and back
//! as the plain values the document holds. A shape the geometry did not touch goes back as the very value it came from, so rubbing
//! out one line leaves every other line byte for byte as it was.

use fl_doc::doc::uid;
use fl_format::types::Shape;
use fl_geom::merge::{item, Item};
use fl_geom::outline::stroke_outline_whole;
use fl_geom::shape_util::{shape_id, Env};
use serde_json::Value;
use std::collections::HashMap;

use super::stroke::norm;

/// Items the geometry made, kept by id with the value they were written out as. A shape the geometry just made knows its exact
/// outline, and reading it back from the document would only give the simplified one, so rubbing it out again would differ by a
/// hair from today's (which keeps the very same object). Reading a shape whose value is still the one written finds its item here.
#[derive(Default)]
pub struct ItemCache(HashMap<String, (Value, Item)>);

impl ItemCache {
    const MAX: usize = 4096;

    fn find(&self, id: &str, v: &Value) -> Option<Item> {
        self.0.get(id).filter(|(old, _)| old == v).map(|(_, it)| it.clone())
    }

    fn keep(&mut self, id: &str, v: Value, it: Item) {
        if self.0.len() >= Self::MAX {
            self.0.clear();
        }
        self.0.insert(id.to_string(), (v, it));
    }
}

/// The shapes of a drawing as items, with the values they were read from.
pub struct Shapes {
    pub items: Vec<Item>,
    /// The shapes as the document holds them, by id, for putting the untouched ones back.
    originals: HashMap<String, (Value, Item)>,
}

impl Shapes {
    pub fn read(values: &[Value], cache: &ItemCache) -> Option<Shapes> {
        let mut items = Vec::with_capacity(values.len());
        let mut originals = HashMap::new();
        for v in values {
            let id = v.get("id").and_then(Value::as_str).unwrap_or("");
            let it = match cache.find(id, v) {
                Some(it) => it,
                None => item(serde_json::from_value::<Shape>(v.clone()).ok()?),
            };
            originals.insert(shape_id(&it.shape).to_string(), (v.clone(), it.clone()));
            items.push(it);
        }
        Some(Shapes { items, originals })
    }

    /// Items (from the geometry) as document values: the ones that are still the items they were read as keep their value.
    pub fn values(&self, items: &[Item]) -> Vec<Value> {
        items
            .iter()
            .map(|it| match self.originals.get(shape_id(&it.shape)) {
                Some((v, orig)) if std::rc::Rc::ptr_eq(orig, it) => v.clone(),
                // The geometry changed this shape (cut, joined, rubbed out), so it is not the one that was turned: its axes go.
                _ => fl_doc::shape_geom::without_axes(&norm(serde_json::to_value(&it.shape).expect("a shape is JSON"))),
            })
            .collect()
    }

    /// [`Shapes::values`] for a rub-out or merge that is landing in the document: the new items are remembered with their values.
    pub fn settle(&self, items: &[Item], cache: &mut ItemCache) -> Vec<Value> {
        let values = self.values(items);
        for (it, v) in items.iter().zip(&values) {
            if !matches!(self.originals.get(shape_id(&it.shape)), Some((_, orig)) if std::rc::Rc::ptr_eq(orig, it)) {
                cache.keep(shape_id(&it.shape), v.clone(), it.clone());
            }
        }
        values
    }
}

/// Runs the geometry with what it asks of the outside: a stroke's whole outline, and new ids.
pub fn with_env<R>(f: impl FnOnce(&mut Env) -> R) -> R {
    let outline = |s: &fl_format::types::StrokeShape| stroke_outline_whole(s);
    let mut make = |p: &str| uid(p);
    let mut env = Env { outline: &outline, uid: &mut make };
    f(&mut env)
}
