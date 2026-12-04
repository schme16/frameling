//! The paper as a thing about the sheet, not about each tool (`src/dry/sheet.ts`). The sheet has one paper (set once, kept between
//! sessions), and every tool that catches on paper uses it. A pixel brush may keep a paper of its own, which wins over the sheet's for
//! that brush only. Pure functions, so which tools show the Paper group and what happens when two papers disagree can be tested without
//! drawing anything.

use crate::dry::paper_info;
use fl_dab::paper::PaperKind;

/// The tool ids the group is shown for.
pub const DRY_TOOL: &str = "charcoal";
pub const PIXEL_BRUSH: &str = "pixel-brush";
pub const BRUSH_TOOL: &str = "brush";

/// What the group needs to know about the tool you are on.
#[derive(Clone, Copy, Debug, Default)]
pub struct PaperFacts<'a> {
    pub tool: &'a str,
    /// The pixel brush's grain is on.
    pub grain_on: bool,
    /// The brush's tip, when it is a chalk or charcoal one: its kind, and whether it catches on paper.
    pub tip_kind: Option<&'a str>,
    pub tip_dry: bool,
}

/// Whether a tool carries the Paper group. `On` shows it open, `Off` shows just its switch (the tool can catch on paper but is not at
/// the moment), `None` leaves it out because the tool never touches paper.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaperGroupMode {
    On,
    Off,
    None,
}

pub fn paper_group_mode(f: &PaperFacts) -> PaperGroupMode {
    if f.tool == DRY_TOOL {
        return PaperGroupMode::On;
    }
    if f.tool == PIXEL_BRUSH {
        return if f.grain_on { PaperGroupMode::On } else { PaperGroupMode::Off };
    }
    if f.tool == BRUSH_TOOL && matches!(f.tip_kind, Some("chalk") | Some("charcoal")) {
        return if f.tip_dry { PaperGroupMode::On } else { PaperGroupMode::Off };
    }
    PaperGroupMode::None
}

/// Which tools can ever carry the group.
pub const PAPER_TOOLS: [&str; 3] = [DRY_TOOL, PIXEL_BRUSH, BRUSH_TOOL];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Sheet,
    Brush,
}

/// Which paper a stroke lands on, and whose it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaperNow {
    pub paper: PaperKind,
    pub source: Source,
    /// The brush has its own paper and it is not the sheet's, so the two disagree.
    pub differs: bool,
}

pub fn paper_now(sheet: PaperKind, own: Option<PaperKind>) -> PaperNow {
    match own {
        None => PaperNow { paper: sheet, source: Source::Sheet, differs: false },
        Some(p) => PaperNow { paper: p, source: Source::Brush, differs: p != sheet },
    }
}

/// The paper a stroke is made on: the brush's own when it has one, else the sheet's.
pub fn effective_paper(sheet: PaperKind, own: Option<PaperKind>) -> PaperKind {
    own.unwrap_or(sheet)
}

/// The two papers a chip click can change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaperState {
    pub sheet: PaperKind,
    pub own: Option<PaperKind>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Where {
    Sheet,
    Brush,
}

/// What picking a paper in the group does. A brush on the sheet's paper changes the sheet, since that is the one shared setting. A
/// brush with its own paper is a real question (the brush you are looking at, or the whole sheet), and `at` is the answer.
pub fn pick_paper(now: PaperState, picked: PaperKind, at: Where) -> PaperState {
    if now.own.is_none() {
        return PaperState { sheet: picked, own: None };
    }
    // Changing the sheet takes the brush along with it, so what you picked is what you get.
    match at {
        Where::Sheet => PaperState { sheet: picked, own: None },
        Where::Brush => PaperState { sheet: now.sheet, own: Some(picked) },
    }
}

/// True when picking a paper with this state is a question: the brush has its own paper and the pick is a different one.
pub fn pick_needs_answer(now: PaperState, picked: PaperKind) -> bool {
    now.own.is_some_and(|o| picked != o)
}

/// Keeps the brush on the paper it is on now, so a later change of sheet leaves it alone.
pub fn pin_brush(now: PaperState) -> PaperState {
    PaperState { sheet: now.sheet, own: Some(now.own.unwrap_or(now.sheet)) }
}

/// Puts the brush back on the sheet's paper.
pub fn unpin_brush(now: PaperState) -> PaperState {
    PaperState { sheet: now.sheet, own: None }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SavedAnswer {
    Sheet,
    Keep,
}

/// Using a saved dry brush that was kept on one paper while the sheet is on another. `Sheet` moves the sheet to the brush's paper (so
/// the brush looks as it was saved); `Keep` leaves the sheet where it is. A brush saved with no paper never moves the sheet.
pub fn sheet_after_using(sheet: PaperKind, saved: Option<PaperKind>, answer: SavedAnswer) -> PaperKind {
    match (saved, answer) {
        (Some(p), SavedAnswer::Sheet) => p,
        _ => sheet,
    }
}

/// True when using a saved dry brush would move the sheet, so there is something to ask.
pub fn saved_paper_differs(sheet: PaperKind, saved: Option<PaperKind>) -> bool {
    saved.is_some_and(|p| p != sheet)
}

/// The line under the paper choice that says which paper this is, in plain words.
pub fn paper_said(now: &PaperNow, sheet: PaperKind) -> String {
    if now.source == Source::Sheet {
        return "This is the sheet\u{2019}s paper. Every tool that catches on paper uses it.".into();
    }
    if now.differs {
        format!("This brush keeps its own paper. Your sheet is on {}.", paper_info(sheet).label)
    } else {
        "This brush keeps its own paper, which is the same as your sheet\u{2019}s for now.".into()
    }
}
