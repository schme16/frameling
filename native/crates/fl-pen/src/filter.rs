//! What the canvas does to the pen's samples while a stroke is drawn: the stabilizer (the person's own, or a modifier's stronger
//! one) and, for a shaky hand, the tremor. One object per stroke. From `src/penmods/filter.ts`.

use crate::effect::{PenEffect, effective_tool_pen};
use crate::settings::ToolPen;
use crate::stabilizer::{Sample, Stabilizer};
use crate::wobble::Wobble;

#[derive(Clone, Debug)]
pub struct PenFilter {
    stab: Option<Stabilizer>,
    wob: Option<Wobble>,
}

impl PenFilter {
    /// `tp` is the person's own pen settings for the tool; a modifier in `fx` lies over them for this stroke only.
    pub fn new(tp: &ToolPen, zoom: f64, start: Sample, fx: Option<&PenEffect>, phases: [f64; 4]) -> PenFilter {
        let eff = effective_tool_pen(tp, fx);
        let stab = (eff.stabilizer > 0.0).then(|| {
            let mut s = Stabilizer::new(eff.stab_mode, eff.stabilizer, zoom);
            s.start(start);
            s
        });
        let wob = fx.and_then(|f| f.wobble).filter(|w| *w != 0.0).map(|amount| {
            let mut w = Wobble::new(amount, zoom, phases);
            w.push(start.x, start.y);
            w
        });
        PenFilter { stab, wob }
    }

    /// True when this filter changes anything. Nothing to do for the common case, so the canvas keeps no filter then.
    pub fn active(&self) -> bool {
        self.stab.is_some() || self.wob.is_some()
    }

    /// Where the brush goes for a new pointer sample.
    pub fn push(&mut self, p: Sample) -> Sample {
        let s = match &mut self.stab {
            Some(st) => st.push(p),
            None => p,
        };
        self.shake(s)
    }

    /// The end of a stroke: the steps the brush walks to catch up with where the pen lifted, and the last place itself.
    pub fn finish(&mut self, up: Sample) -> (Vec<Sample>, Sample) {
        let before: Vec<Sample> = match &mut self.stab {
            Some(st) => {
                let mut steps = st.finish(up);
                steps.pop();
                steps.into_iter().map(|s| self.shake_with(s)).collect()
            }
            None => Vec::new(),
        };
        let last = self.shake_with(up);
        (before, last)
    }

    fn shake(&mut self, p: Sample) -> Sample {
        self.shake_with(p)
    }

    fn shake_with(&mut self, p: Sample) -> Sample {
        match &mut self.wob {
            Some(w) => {
                let (x, y) = w.push(p.x, p.y);
                Sample { x, y, ..p }
            }
            None => p,
        }
    }
}
