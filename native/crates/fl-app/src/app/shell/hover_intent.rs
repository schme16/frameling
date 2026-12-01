//! Hover intent for submenus: the "safe triangle" (`src/ui/hoverIntent.ts`).
//!
//! A submenu sits beside the row that opens it, so the way to it runs diagonally across the rows below. Treating every one of
//! those rows as "you hovered off" would slam the submenu shut while you are still on your way to it. `heading_to` answers the one
//! question that matters: is the pointer heading into that box? If it is, the menu waits (for `GRACE` ms, looking again every `STEP`).
//!
//! Held to `goldens/shell/menu-bits.json`.

pub type Pt = (f64, f64);

/// A box as left, top, right, bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Box4 {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

/// How long a submenu holds open while the pointer is still on its way, and how often that is looked at again.
pub const GRACE: f64 = 0.700;
pub const STEP: f64 = 0.090;

/// How much a box grows so a path aimed at its very corner still counts.
pub const PAD: f64 = 6.0;

fn cross(p: Pt, q: Pt) -> f64 {
    p.0 * q.1 - p.1 * q.0
}

/// True when the pointer moved from `prev` to `now` along a line that runs into `boxr`, approaching it from its left or its right.
pub fn heading_to(prev: Option<Pt>, now: Option<Pt>, boxr: Option<Box4>, pad: f64) -> bool {
    let (Some(prev), Some(now), Some(b)) = (prev, now, boxr) else { return false };
    let d = (now.0 - prev.0, now.1 - prev.1);
    if d.0.abs() < 0.01 && d.1.abs() < 0.01 {
        return false;
    }
    let top = b.top - pad;
    let bottom = b.bottom + pad;
    let edge = if now.0 <= b.left {
        b.left + pad
    } else if now.0 >= b.right {
        b.right - pad
    } else {
        return false;
    };
    // The wedge from the pointer to the two ends of the near edge.
    let a = (edge - now.0, top - now.1);
    let bb = (edge - now.0, bottom - now.1);
    let wedge = cross(a, bb);
    if wedge == 0.0 {
        return false;
    }
    cross(a, d) * wedge >= 0.0 && cross(d, bb) * wedge >= 0.0
}

/// What the menu is holding back while the pointer is on its way to the open submenu.
#[derive(Default, Debug)]
pub struct Intent {
    /// Where the pointer was and is.
    prev: Option<Pt>,
    now: Option<Pt>,
    /// The change asked for (the submenu to show, or none), the time it was first asked and when to give up waiting.
    pending: Option<(Option<String>, f64)>,
}

impl Intent {
    /// Note where the pointer is this frame (when it moved).
    pub fn moved(&mut self, p: Pt) {
        if self.now != Some(p) {
            self.prev = self.now;
            self.now = Some(p);
        }
    }

    /// Ask for the submenu to change to `want`, with `current` showing and its box at `sub_box`, at time `t` (seconds). Returns
    /// what to show now: the asked-for one at once, unless the pointer is heading into the open one, when `current` stays until the grace is up.
    pub fn ask(&mut self, current: Option<&str>, want: Option<&str>, sub_box: Option<Box4>, t: f64) -> Option<String> {
        if want == current {
            self.pending = None;
            return current.map(str::to_string);
        }
        let until = self.pending.as_ref().map_or(t + GRACE, |(_, until)| *until);
        if current.is_some() && t < until && heading_to(self.prev, self.now, sub_box, PAD) {
            self.pending = Some((want.map(str::to_string), until));
            return current.map(str::to_string);
        }
        self.pending = None;
        want.map(str::to_string)
    }

    /// The change being held back, if any (asked again each frame while the pointer is on its way).
    pub fn pending_want(&self) -> Option<Option<String>> {
        self.pending.as_ref().map(|(w, _)| w.clone())
    }

    /// Is a change being held back (so the frame should look again soon)?
    pub fn waiting(&self) -> bool {
        self.pending.is_some()
    }

    pub fn clear(&mut self) {
        self.pending = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn golden() -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../goldens/shell/menu-bits.json")).unwrap()).unwrap()
    }

    fn pt(v: &serde_json::Value) -> Option<Pt> {
        (!v.is_null()).then(|| (v["x"].as_f64().unwrap(), v["y"].as_f64().unwrap()))
    }

    #[test]
    fn the_safe_triangle_is_todays() {
        let g = golden();
        let cases = g["heading"].as_array().unwrap();
        let mut yes = 0;
        for c in cases {
            let b = &c["box"];
            let boxr = (!b.is_null()).then(|| Box4 { left: b["left"].as_f64().unwrap(), top: b["top"].as_f64().unwrap(), right: b["right"].as_f64().unwrap(), bottom: b["bottom"].as_f64().unwrap() });
            let pad = c["pad"].as_f64().unwrap_or(PAD);
            let out = heading_to(pt(&c["prev"]), pt(&c["now"]), boxr, pad);
            assert_eq!(out, c["out"].as_bool().unwrap(), "{c}");
            yes += out as usize;
        }
        assert!(yes > 500 && cases.len() > 4000);
        assert_eq!((g["grace"].as_f64().unwrap() / 1000.0, g["step"].as_f64().unwrap() / 1000.0), (GRACE, STEP));
    }

    #[test]
    fn a_submenu_waits_for_a_pointer_on_its_way_and_gives_up_after_the_grace() {
        let b = Box4 { left: 200.0, top: 100.0, right: 400.0, bottom: 300.0 };
        let mut i = Intent::default();
        // Heading right and slightly down towards the box.
        i.moved((100.0, 150.0));
        i.moved((120.0, 160.0));
        assert_eq!(i.ask(Some("More"), None, Some(b), 0.0).as_deref(), Some("More"));
        assert!(i.waiting());
        assert_eq!(i.ask(Some("More"), None, Some(b), 0.5).as_deref(), Some("More"));
        // Past the grace it closes anyway.
        assert_eq!(i.ask(Some("More"), None, Some(b), 0.8), None);
        assert!(!i.waiting());
        // Heading away, it closes at once.
        let mut j = Intent::default();
        j.moved((120.0, 160.0));
        j.moved((100.0, 150.0));
        assert_eq!(j.ask(Some("More"), None, Some(b), 0.0), None);
    }
}
