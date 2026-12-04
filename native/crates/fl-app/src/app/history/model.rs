//! The History panel's logic, kept apart from the screen (`src/history/model.ts`): the rows, when they happened in plain words, and how
//! many steps a click goes across.

use fl_doc::store::HistoryStep;

/// Where a row stands: done and behind you, the one you are at, or undone (still there for Redo until you draw).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowState {
    Done,
    Current,
    Undone,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// The step id, or None for the first row, how the drawing was before any step.
    pub id: Option<u64>,
    pub label: String,
    /// When the step was made (milliseconds), absent for the start row.
    pub at: Option<f64>,
    pub state: RowState,
}

pub const START_LABEL: &str = "Start";

/// How far Go back 10 and Go forward 10 go.
pub const BIG_JUMP: i64 = 10;

/// The rows to show, newest first, with the start of the drawing at the bottom. `done` is oldest first; `undone` is in the order Redo
/// would put the steps back.
pub fn build_rows(done: &[HistoryStep], undone: &[HistoryStep]) -> Vec<Row> {
    let mut rows = Vec::with_capacity(done.len() + undone.len() + 1);
    for u in undone.iter().rev() {
        rows.push(Row { id: Some(u.id), label: u.label.clone(), at: Some(u.at), state: RowState::Undone });
    }
    for (i, d) in done.iter().enumerate().rev() {
        rows.push(Row { id: Some(d.id), label: d.label.clone(), at: Some(d.at), state: if i == done.len() - 1 { RowState::Current } else { RowState::Done } });
    }
    rows.push(Row { id: None, label: START_LABEL.into(), at: None, state: if done.is_empty() { RowState::Current } else { RowState::Done } });
    rows
}

/// How many steps a click on this row goes across: negative back, positive forward, 0 for the row you are at.
pub fn steps_from(rows: &[Row], id: Option<u64>) -> i64 {
    let current = rows.iter().position(|r| r.state == RowState::Current);
    let target = rows.iter().position(|r| r.id == id);
    match (current, target) {
        (Some(c), Some(t)) => c as i64 - t as i64,
        _ => 0,
    }
}

/// A short plain-words saying of what a click does ("Go back 3 steps").
pub fn jump_words(steps: i64) -> String {
    if steps == 0 {
        return "You are here".into();
    }
    let n = steps.abs();
    format!("Go {} {n} step{}", if steps < 0 { "back" } else { "forward" }, if n == 1 { "" } else { "s" })
}

/// "just now", "5 min ago", "2 h ago", or the time of day for older steps.
pub fn when_words(at: f64, now: f64) -> String {
    let s = ((now - at) / 1000.0).round().max(0.0) as i64;
    if s < 10 {
        return "just now".into();
    }
    if s < 60 {
        return format!("{s} s ago");
    }
    let m = (s as f64 / 60.0).round() as i64;
    if m < 60 {
        return format!("{m} min ago");
    }
    let h = m / 60;
    if h < 6 {
        return format!("{h} h ago");
    }
    clock_words(at)
}

/// The time of day, for example "14:05".
pub fn clock_words(at: f64) -> String {
    let ts = jiff::Timestamp::from_millisecond(at as i64).unwrap_or(jiff::Timestamp::UNIX_EPOCH);
    let z = ts.to_zoned(jiff::tz::TimeZone::system());
    format!("{:02}:{:02}", z.hour(), z.minute())
}

/// The id to jump to when going `by` steps from where you are (negative is back), staying inside the list. None when that goes nowhere.
/// The inner Option is the step id (None for the start).
pub fn target_by_offset(rows: &[Row], by: i64) -> Option<Option<u64>> {
    let current = rows.iter().position(|r| r.state == RowState::Current)? as i64;
    let at = (current - by).clamp(0, rows.len() as i64 - 1);
    if at == current {
        return None;
    }
    Some(rows[at as usize].id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(id: u64, label: &str) -> HistoryStep {
        HistoryStep { id, label: label.into(), at: id as f64 * 1000.0 }
    }

    fn rows(done: usize, undone: usize) -> Vec<Row> {
        let d: Vec<HistoryStep> = (1..=done as u64).map(|i| step(i, &format!("Step {i}"))).collect();
        let u: Vec<HistoryStep> = (done as u64 + 1..=(done + undone) as u64).map(|i| step(i, &format!("Step {i}"))).collect();
        build_rows(&d, &u)
    }

    #[test]
    fn rows_are_newest_first_with_the_start_at_the_bottom() {
        let r = rows(2, 2);
        let labels: Vec<&str> = r.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(labels, ["Step 4", "Step 3", "Step 2", "Step 1", "Start"]);
        let states: Vec<RowState> = r.iter().map(|r| r.state).collect();
        assert_eq!(states, [RowState::Undone, RowState::Undone, RowState::Current, RowState::Done, RowState::Done]);
    }

    #[test]
    fn an_empty_history_is_just_the_start_and_you_are_on_it() {
        let r = rows(0, 0);
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].id, r[0].state), (None, RowState::Current));
        assert_eq!(target_by_offset(&r, -3), None);
    }

    #[test]
    fn a_click_says_how_many_steps_it_goes() {
        let r = rows(3, 2);
        assert_eq!(steps_from(&r, Some(1)), -2);
        assert_eq!(steps_from(&r, None), -3);
        assert_eq!(steps_from(&r, Some(5)), 2);
        assert_eq!(steps_from(&r, Some(3)), 0);
        assert_eq!(jump_words(-1), "Go back 1 step");
        assert_eq!(jump_words(2), "Go forward 2 steps");
        assert_eq!(jump_words(0), "You are here");
    }

    #[test]
    fn going_by_ten_stays_inside_the_list() {
        let r = rows(3, 0);
        assert_eq!(target_by_offset(&r, -BIG_JUMP), Some(None), "fewer than ten steps goes to the start");
        assert_eq!(target_by_offset(&r, BIG_JUMP), None, "nothing to go forward to");
        let r = rows(2, 5);
        assert_eq!(target_by_offset(&r, BIG_JUMP), Some(Some(7)), "forward as far as there is");
        let r = rows(15, 0);
        assert_eq!(target_by_offset(&r, -BIG_JUMP), Some(Some(5)));
    }

    #[test]
    fn when_is_said_in_plain_words() {
        assert_eq!(when_words(0.0, 5_000.0), "just now");
        assert_eq!(when_words(0.0, 30_000.0), "30 s ago");
        assert_eq!(when_words(0.0, 5.0 * 60_000.0), "5 min ago");
        assert_eq!(when_words(0.0, 2.0 * 3_600_000.0), "2 h ago");
    }
}
