//! Letters as small pieces with a matrix each, for formats that cannot draw text the canvas way (Lottie): `src/text/sprites.ts`.
//! A letter is its outline, made once per letter, font and size, with its left edge and baseline at 0,0.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use fl_doc::jv::f_or;
use fl_doc::symbols::Mat;
use fl_geom::jsmath::{cos, sin};
use fl_geom::matrix::multiply;
use serde_json::{json, Value};

use crate::anim::{active_animators, glyph_looks, is_animated};
use crate::convert::text_outlines;
use crate::draw::{posed_frame, prepared, text_matrix};

static CACHE: OnceLock<Mutex<HashMap<String, Arc<Vec<Value>>>>> = OnceLock::new();

/// One letter's outline with its left edge and baseline at 0,0.
pub fn glyph_outline(shape: &Value, ch: &str) -> Arc<Vec<Value>> {
    let spec = prepared(shape).style.spec();
    let key = format!("{}|{}", spec.cache_key(), ch);
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(p) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return p.clone();
    }
    let mut one = shape.clone();
    if let Some(o) = one.as_object_mut() {
        o.insert("text".into(), json!(ch));
        o.insert("align".into(), json!("left"));
        o.insert("letterSpacing".into(), json!(0));
        o.remove("animators");
        o.remove("onPath");
        o.insert("opacity".into(), json!(1));
        o.insert("transform".into(), json!({"x": 0, "y": 0, "scaleX": 1, "scaleY": 1, "rotation": 0, "skew": 0}));
    }
    let p = Arc::new(text_outlines(&one));
    let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
    if c.len() > 2000 {
        c.clear();
    }
    c.insert(key, p.clone());
    p
}

#[derive(Debug, Clone)]
pub struct GlyphSprite {
    pub ch: String,
    pub paths: Arc<Vec<Value>>,
    /// Letter space to stage.
    pub m: Mat,
    /// 0 when hidden on this frame.
    pub alpha: f64,
}

/// Every letter of a text shape (spaces left out) as it is on its posed frame.
pub fn glyph_sprites(shape: &Value) -> Vec<GlyphSprite> {
    let p = prepared(shape);
    let layout = &p.layout;
    let tm = text_matrix(shape);
    let opacity = f_or(shape, "opacity", 1.0);
    let looks = if is_animated(shape) { Some(glyph_looks(&active_animators(shape), layout, posed_frame(shape))) } else { None };
    let mut out = Vec::new();
    for (i, gl) in layout.glyphs.iter().enumerate() {
        if gl.letter < 0 {
            continue;
        }
        // A letter on a path is turned about its left baseline corner; a straight one only moves.
        let place: Mat = match gl.rot {
            None => [1.0, 0.0, 0.0, 1.0, gl.x, gl.y],
            Some(r) => [cos(r), sin(r), -sin(r), cos(r), gl.x, gl.y],
        };
        let mut m = multiply(&tm, &place);
        let mut alpha = opacity;
        if let Some(looks) = &looks {
            let l = &looks[i];
            let r = l.look.rotation * std::f64::consts::PI / 180.0;
            let c = cos(r) * l.look.scale;
            let sn = sin(r) * l.look.scale;
            m = multiply(&tm, &multiply(&[c, sn, -sn, c, l.cx + l.look.dx, l.cy + l.look.dy], &multiply(&[1.0, 0.0, 0.0, 1.0, -l.cx, -l.cy], &place)));
            alpha = opacity * l.look.opacity;
            if alpha <= 0.001 || l.look.scale == 0.0 {
                alpha = 0.0;
            }
        }
        out.push(GlyphSprite { ch: gl.ch.clone(), paths: glyph_outline(shape, &gl.ch), m, alpha: alpha.min(1.0) });
    }
    out
}
