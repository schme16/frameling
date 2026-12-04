//! A brush written back as saved data (what `cleanDab` gives and `JSON.stringify` writes): the other half of `DabBrush::clean`.
//! Brush files read from other programs (`fl-import`) come out through here, so the brush in hand and the brushes kept in the
//! library are the very same JSON the TypeScript keeps.

use crate::packed::pack_bytes;
use crate::spec::{DabBrush, TipShape};
use crate::stamp::PixelStamp;
use crate::texture::{Dual, Grain, LaidShape, LaidTip, TexturePicture};
use serde_json::{Map, Value, json};

/// A number the way JSON spells it: whole numbers without a point.
fn n(v: f64) -> Value {
    if v.fract() == 0.0 && v.abs() < 1e15 { json!(v as i64) } else { json!(v) }
}

/// A brush picture as saved: a soft tip's cells packed in a string, any other tip's as a plain list.
pub fn stamp_value(s: &PixelStamp) -> Value {
    let mut o = Map::new();
    o.insert("w".into(), json!(s.w));
    o.insert("h".into(), json!(s.h));
    o.insert("colours".into(), json!(s.colours));
    if s.soft && s.cells.iter().all(|c| *c <= 255) {
        let bytes: Vec<u8> = s.cells.iter().map(|c| *c as u8).collect();
        o.insert("cells".into(), Value::String(pack_bytes(&bytes)));
    } else {
        o.insert("cells".into(), json!(s.cells));
    }
    o.insert("keep".into(), json!(s.keep));
    if s.soft {
        o.insert("soft".into(), json!(true));
    }
    Value::Object(o)
}

fn texture_value(t: &TexturePicture) -> Value {
    json!({ "side": t.side, "data": t.data })
}

fn grain_value(g: &Grain) -> Value {
    let mut o = Map::new();
    if let Some(p) = g.paper {
        o.insert("paper".into(), json!(p.name()));
    }
    if let Some(p) = &g.picture {
        o.insert("picture".into(), texture_value(p));
        if g.invert {
            o.insert("invert".into(), json!(true));
        }
    }
    o.insert("depth".into(), n(g.depth));
    o.insert("scale".into(), n(g.scale));
    o.insert("moving".into(), json!(g.moving));
    if g.smooth {
        o.insert("smooth".into(), json!(true));
    }
    if g.thin {
        o.insert("thin".into(), json!(true));
    }
    if g.fine {
        o.insert("fine".into(), json!(true));
    }
    if let Some(r) = g.rise {
        o.insert("rise".into(), match r { crate::texture::Rise::Height => json!("height"), crate::texture::Rise::Linear => json!("linear"), crate::texture::Rise::Mode(m) => json!(m) });
    }
    if let Some(pl) = &g.place {
        let mut po = Map::new();
        po.insert("scale".into(), n(pl.scale));
        po.insert("zoom".into(), n(pl.zoom));
        po.insert("drift".into(), n(pl.drift));
        po.insert("crisp".into(), json!(pl.crisp));
        po.insert("jitter".into(), json!(pl.jitter));
        if pl.turn != 0.0 {
            po.insert("turn".into(), n(pl.turn));
        }
        o.insert("place".into(), Value::Object(po));
    }
    if let Some(h) = g.hold {
        o.insert("hold".into(), n(h));
    }
    Value::Object(o)
}

fn laid_value(l: &LaidTip) -> Value {
    let mut o = Map::new();
    o.insert("tip".into(), json!(match l.tip { LaidShape::Round => "round", LaidShape::Square => "square", LaidShape::Picture => "picture" }));
    if l.tip == LaidShape::Picture
        && let Some(p) = &l.picture
    {
        o.insert("picture".into(), stamp_value(p));
    }
    for (k, v) in [("size", l.size), ("hardness", l.hardness), ("roundness", l.roundness), ("spacing", l.spacing), ("scatter", l.scatter), ("angleJitter", l.angle_jitter)] {
        o.insert(k.into(), n(v));
    }
    o.insert("follow".into(), json!(l.follow));
    if l.each {
        o.insert("each".into(), json!(true));
    }
    if l.blend != 1 {
        o.insert("blend".into(), json!(l.blend));
    }
    Value::Object(o)
}

fn dual_value(d: &Dual) -> Value {
    let mut o = Map::new();
    if let Some(p) = &d.picture {
        o.insert("picture".into(), texture_value(p));
        if d.invert {
            o.insert("invert".into(), json!(true));
        }
        o.insert("scale".into(), n(d.scale.unwrap_or(1.0)));
    }
    if let Some(l) = &d.laid {
        o.insert("laid".into(), laid_value(l));
    }
    o.insert("tip".into(), json!(if d.square { "square" } else { "round" }));
    o.insert("size".into(), n(d.size));
    o.insert("density".into(), n(d.density));
    o.insert("cut".into(), json!(d.cut));
    Value::Object(o)
}

impl DabBrush {
    /// The brush as it is saved (`cleanDab`'s result, written as JSON).
    pub fn to_value(&self) -> Value {
        let mut o = Map::new();
        o.insert("tip".into(), json!(match self.tip { TipShape::Round => "round", TipShape::Square => "square", TipShape::Picture => "picture" }));
        o.insert("picture".into(), self.picture.as_ref().map_or(Value::Null, |p| stamp_value(&p.stamp)));
        for (k, v) in [("size", self.size), ("hardness", self.hardness), ("angle", self.angle), ("roundness", self.roundness)] {
            o.insert(k.into(), n(v));
        }
        o.insert("follow".into(), json!(self.follow));
        for (k, v) in [("spacing", self.spacing), ("scatter", self.scatter), ("sizeJitter", self.size_jitter), ("angleJitter", self.angle_jitter), ("flow", self.flow), ("opacity", self.opacity)] {
            o.insert(k.into(), n(v));
        }
        o.insert("aliased".into(), json!(self.aliased));
        let routes: Vec<Value> = self
            .dynamics
            .iter()
            .map(|r| {
                let mut q = Map::new();
                q.insert("from".into(), json!(r.from.name()));
                q.insert("to".into(), json!(r.to.name()));
                q.insert("amount".into(), n(r.amount));
                q.insert("invert".into(), json!(r.invert));
                if r.power != 1.0 {
                    q.insert("power".into(), n(r.power));
                }
                if let Some(c) = &r.curve {
                    q.insert("curve".into(), Value::Array(c.points.iter().map(|p| json!([n(p[0]), n(p[1])])).collect()));
                }
                Value::Object(q)
            })
            .collect();
        o.insert("dynamics".into(), Value::Array(routes));
        o.insert("fadeLength".into(), n(self.fade_length));
        o.insert("grain".into(), self.grain.as_ref().map_or(Value::Null, grain_value));
        o.insert("dual".into(), self.dual.as_ref().map_or(Value::Null, dual_value));
        o.insert("wet".into(), n(self.wet));
        o.insert("blend".into(), json!(self.blend.name()));
        if let Some(t) = &self.taper {
            let mut q = Map::new();
            q.insert("start".into(), n(t.start));
            q.insert("end".into(), n(t.end));
            q.insert("size".into(), n(t.size));
            q.insert("opacity".into(), n(t.opacity));
            if let Some(s) = t.start_opacity {
                q.insert("startOpacity".into(), n(s));
            }
            if t.shape != 1.0 {
                q.insert("shape".into(), n(t.shape));
            }
            if t.fade != 1.0 {
                q.insert("fade".into(), n(t.fade));
            }
            if t.pressure != 0.0 {
                q.insert("pressure".into(), n(t.pressure));
            }
            if t.stack {
                q.insert("stack".into(), json!(true));
            }
            o.insert("taper".into(), Value::Object(q));
        }
        if self.sharp {
            o.insert("sharp".into(), json!(true));
        }
        Value::Object(o)
    }
}

/// A raw brush (as a brush file's reader builds it) read and written the way a saved brush is: `cleanDab`.
pub fn clean_value(raw: &Value) -> Value {
    DabBrush::clean(raw).to_value()
}
