//! When a reviewer's name and words must stay off the screen (`src/livereview/cover.ts`, `src/audience/spoilers.ts`). While you stream,
//! anybody watching could read a name or a note that was never meant for them, so both stay covered until you press to read them.
//! "Streaming" is any of: Stream-safe is on, audience features are on, or OBS is really going out. Pure, so the rule is tested plainly.

use std::time::Duration;

/// The one answer to "What can your viewers see?" (`audience.view`): `capture` means only the capture window, so the drawing window is private.
pub const VIEW_CHOICE: &str = "audience.view";
/// How long a comment you pressed to read stays readable before it is covered again.
pub const REVEAL: Duration = Duration::from_millis(6000);
/// What a covered name shows instead: always the same, so even how long the name is stays private.
pub const COVERED_NAME: &str = "A reviewer";
/// The small print under covered comments.
pub const COVER_NOTE: &str = "Covered in case your viewers can see this window. Reading it puts it on screen.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StreamingNow {
    pub stream_safe: bool,
    pub audience_on: bool,
    pub obs_on_air: bool,
}

pub fn streaming_now(s: StreamingNow) -> bool {
    s.stream_safe || s.audience_on || s.obs_on_air
}

/// Cover unless you said your viewers see only the capture window. An unanswered question counts as the screen.
pub fn covers_for(answer: Option<&str>) -> bool {
    answer != Some("capture")
}

/// Whether a reviewer's name and words are covered right now.
pub fn cover_reviewers(s: StreamingNow, view_answer: Option<&str>) -> bool {
    streaming_now(s) && covers_for(view_answer)
}

/// Whether comments go straight into the drawing (no press, no step in Undo): you chose "as they come" and nothing is covered.
pub fn lands_at_once(chose_all: bool, covered: bool) -> bool {
    chose_all && !covered
}

/// What the card says in place of covered words.
pub fn covered_count(n: usize) -> String {
    if n == 1 { "1 new comment".into() } else { format!("{n} new comments") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(stream_safe: bool, audience_on: bool, obs_on_air: bool) -> StreamingNow {
        StreamingNow { stream_safe, audience_on, obs_on_air }
    }

    #[test]
    fn nothing_is_covered_when_not_streaming() {
        assert!(!cover_reviewers(on(false, false, false), None));
        assert!(!cover_reviewers(on(false, false, false), Some("screen")));
    }

    #[test]
    fn any_one_sign_of_streaming_covers() {
        for s in [on(true, false, false), on(false, true, false), on(false, false, true)] {
            assert!(cover_reviewers(s, None), "{s:?}");
            assert!(cover_reviewers(s, Some("screen")));
            assert!(cover_reviewers(s, Some("display")));
        }
    }

    #[test]
    fn viewers_who_see_only_the_capture_window_see_nothing_of_the_card() {
        assert!(!cover_reviewers(on(true, true, true), Some("capture")));
    }

    #[test]
    fn comments_land_by_themselves_only_when_chosen_and_uncovered() {
        assert!(lands_at_once(true, false));
        assert!(!lands_at_once(true, true));
        assert!(!lands_at_once(false, false));
    }

    #[test]
    fn counts_read_like_a_person() {
        assert_eq!(covered_count(1), "1 new comment");
        assert_eq!(covered_count(3), "3 new comments");
    }
}
