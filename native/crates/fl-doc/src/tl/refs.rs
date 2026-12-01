//! A picked key's name on the timeline (`src/timeline/tracks.ts`): `c:layer:cel` for a drawing key, `e:layer:effect:frame` for an
//! effect's own key and `p:layer:row:cel` for one value on a drawing key.

use fl_geom::js::num_to_string;

pub type KeyRef = String;

pub fn cel_ref(layer_id: &str, cel_id: &str) -> KeyRef {
    format!("c:{layer_id}:{cel_id}")
}
pub fn fx_ref(layer_id: &str, effect_id: &str, frame: f64) -> KeyRef {
    format!("e:{layer_id}:{effect_id}:{}", num_to_string(frame))
}
pub fn prop_ref(layer_id: &str, prop_id: &str, cel_id: &str) -> KeyRef {
    format!("p:{layer_id}:{prop_id}:{cel_id}")
}

#[derive(Clone, Debug, PartialEq)]
pub enum ParsedRef {
    Cel { layer_id: String, cel_id: String },
    Fx { layer_id: String, effect_id: String, frame: f64 },
    Prop { layer_id: String, prop_id: String, cel_id: String },
}

pub fn parse_ref(r: &str) -> Option<ParsedRef> {
    let p: Vec<&str> = r.split(':').collect();
    match (p.first().copied(), p.len()) {
        (Some("c"), 3) => Some(ParsedRef::Cel { layer_id: p[1].into(), cel_id: p[2].into() }),
        (Some("e"), 4) => js_number(p[3]).filter(|n| n.is_finite()).map(|frame| ParsedRef::Fx { layer_id: p[1].into(), effect_id: p[2].into(), frame }),
        (Some("p"), 4) => Some(ParsedRef::Prop { layer_id: p[1].into(), prop_id: p[2].into(), cel_id: p[3].into() }),
        _ => None,
    }
}

/// `Number(text)`: blank is 0, otherwise the whole text has to be a number.
fn js_number(t: &str) -> Option<f64> {
    let t = t.trim();
    if t.is_empty() { Some(0.0) } else { t.parse::<f64>().ok() }
}
