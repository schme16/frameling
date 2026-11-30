//! Time slicing for a slow redraw (`src/core/slice.ts`). Some pictures (paper tooth on a chalk or charcoal line, an effect
//! on one shape) cost tens of milliseconds each to work out, and a zoomed in view needs a new one of each for every view.
//! A redraw run through `run_sliced` builds new pictures only until its time is spent, then skips the rest and says it was
//! cut short. A run never skips its first build, so every run moves on.
//!
//! Progressive drawing: slices through the caches only work while the caches can hold every picture the view needs. A
//! progressive run does not rely on them: it draws the first few top-level units (a shape, or a whole pixel or tile
//! drawing) onto a canvas that is kept between runs, and the next run skips the units already on it and carries on.
//!
//! The TypeScript keeps this in module globals and reads `performance.now()`; here it is one `Slicer` that is given the
//! clock (milliseconds), so a test can hand it a made-up one.

/// What a unit of a progressive run is asked to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    /// Draw it.
    Draw,
    /// It is already on the canvas.
    Skip,
    /// Time is spent.
    Stop,
}

struct Progress {
    skip: f64,
    done: f64,
    /// Units drawn in this run (the first is always allowed).
    drawn: f64,
    deadline: f64,
    stopped: bool,
    nest: f64,
}

/// The slicing state.
pub struct Slicer {
    clock: Box<dyn FnMut() -> f64>,
    deadline: f64,
    built: f64,
    cut: bool,
    prog: Option<Progress>,
}

impl Slicer {
    /// A slicer reading time from `clock` (milliseconds).
    pub fn new(clock: Box<dyn FnMut() -> f64>) -> Slicer {
        Slicer { clock, deadline: 0.0, built: 0.0, cut: false, prog: None }
    }

    fn now(&mut self) -> f64 {
        (self.clock)()
    }

    /// `runSliced`: starts a run with `ms` to spend on new pictures. Call `may_build` for each one, then `end_sliced`,
    /// which says whether the run finished (false when it was cut short).
    pub fn begin_sliced(&mut self, ms: f64) {
        self.deadline = self.now() + ms;
        self.built = 0.0;
        self.cut = false;
    }

    /// The end of a sliced run: true when it finished, false when it was cut short.
    pub fn end_sliced(&mut self) -> bool {
        self.deadline = 0.0;
        !self.cut
    }

    /// `runSliced`: runs `draw` with `ms` to spend on new pictures. True when it finished, false when it was cut short.
    pub fn run_sliced(&mut self, ms: f64, draw: &mut dyn FnMut(&mut Slicer)) -> bool {
        self.begin_sliced(ms);
        draw(self);
        self.end_sliced()
    }

    /// `mayBuild`: asked before working out a picture that is not kept yet: true to go ahead (always, outside a sliced run).
    pub fn may_build(&mut self) -> bool {
        if self.deadline == 0.0 {
            return true;
        }
        if self.built > 0.0 && self.now() >= self.deadline {
            self.cut = true;
            return false;
        }
        self.built += 1.0;
        true
    }

    /// `slicing`: whether a sliced run is going now.
    pub fn slicing(&self) -> bool {
        self.deadline != 0.0
    }

    /// Starts a progressive run: skipping the first `from` units and stopping at the first unit that starts after `ms` is
    /// spent, though always doing at least one.
    pub fn begin_progressive(&mut self, ms: f64, from: f64) {
        let deadline = self.now() + ms;
        self.prog = Some(Progress { skip: from, done: from, drawn: 0.0, deadline, stopped: false, nest: 0.0 });
    }

    /// Ends a progressive run. `done` is how many units are on the canvas now (pass it as `from` next time), `complete` is
    /// whether the drawing ran to its end.
    pub fn end_progressive(&mut self) -> (f64, bool) {
        let p = self.prog.take();
        p.map_or((0.0, true), |p| (p.done, !p.stopped))
    }

    /// `runProgressive`: runs `draw` (a redraw that asks `unit_begin` before each top-level unit).
    pub fn run_progressive(&mut self, ms: f64, from: f64, draw: &mut dyn FnMut(&mut Slicer)) -> (f64, bool) {
        self.begin_progressive(ms, from);
        draw(self);
        self.end_progressive()
    }

    /// `unitBegin`: asked before each top-level unit: draw it, skip it (already on the canvas) or stop (time is spent).
    pub fn unit_begin(&mut self) -> Unit {
        let now = if self.prog.as_ref().is_some_and(|p| p.nest <= 0.0 && p.skip <= 0.0 && !p.stopped && p.drawn > 0.0) { Some(self.now()) } else { None };
        let Some(p) = self.prog.as_mut() else { return Unit::Draw };
        if p.nest > 0.0 {
            p.nest += 1.0;
            return Unit::Draw;
        }
        if p.skip > 0.0 {
            p.skip -= 1.0;
            return Unit::Skip;
        }
        if p.stopped || (p.drawn > 0.0 && now.is_some_and(|n| n >= p.deadline)) {
            p.stopped = true;
            return Unit::Stop;
        }
        p.nest = 1.0;
        p.drawn += 1.0;
        Unit::Draw
    }

    /// `unitEnd`: called when a unit that was drawn is finished.
    pub fn unit_end(&mut self) {
        let Some(p) = self.prog.as_mut() else { return };
        p.nest -= 1.0;
        if p.nest == 0.0 {
            p.done += 1.0;
        }
    }
}
