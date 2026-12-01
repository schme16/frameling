//! The join link for a live review: `frameling://review?code=river-lantern-copper-owl` (`src/share/link.ts`).
//!
//! A link arrives from outside and anybody can send one, so this only ever reads a code out of it: four of our own words, joined with
//! dashes, once. Nothing else in the link is used (no name, no path, no address), and a link is only ever a question put to the person
//! ("Join this review?"), never a join.

use crate::code::{ShareCode, format_code, parse_code};

pub const LINK_SCHEME: &str = "frameling";
pub const REVIEW_ACTION: &str = "review";
/// A real link is about 55 characters. Anything much longer is not one of ours.
pub const MAX_LINK_CHARS: usize = 200;

/// The link for a code.
pub fn review_link(code: &str) -> String {
    format!("{LINK_SCHEME}://{REVIEW_ACTION}?code={code}")
}

pub fn review_link_for(code: &ShareCode) -> String {
    review_link(&format_code(code))
}

/// Whether this text looks like a frameling:// link at all (so the join box knows to read it as one).
pub fn looks_like_link(text: &str) -> bool {
    let t = text.trim_start();
    t.len() >= 10 && t[..10].eq_ignore_ascii_case("frameling:")
}

/// The code a review link carries, as the four dashed words, or None for anything else: another action, another scheme, a name or
/// password or port in the address, a path, a second code, or words that are not ours.
pub fn code_from_link(link: &str) -> Option<String> {
    let text = link.trim();
    if text.is_empty() || text.chars().count() > MAX_LINK_CHARS {
        return None;
    }
    let u = url::Url::parse(text).ok()?;
    if u.scheme() != LINK_SCHEME {
        return None;
    }
    let host = u.host_str().unwrap_or("");
    let action = if !host.is_empty() { host.to_lowercase() } else { u.path().trim_start_matches('/').to_lowercase() };
    if action != REVIEW_ACTION {
        return None;
    }
    if !u.username().is_empty() || u.password().is_some() || u.port().is_some() {
        return None;
    }
    // `frameling://review?code=...` and `frameling://review/?code=...` are the same; a longer path is somebody making things up.
    if !host.is_empty() && !u.path().trim_end_matches('/').is_empty() {
        return None;
    }
    let all: Vec<String> = u.query_pairs().filter(|(k, _)| k == "code").map(|(_, v)| v.into_owned()).collect();
    if all.len() != 1 {
        return None;
    }
    let raw = all[0].to_lowercase();
    // Strict about the shape: only letters and single dashes.
    let ok = !raw.is_empty() && raw.split('-').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_lowercase()));
    if !ok {
        return None;
    }
    parse_code(&raw).ok().map(|c| format_code(&c))
}

/// The first review link in a list of command line arguments, as its code.
pub fn code_from_args(args: &[String]) -> Option<String> {
    args.iter().filter(|a| looks_like_link(a)).find_map(|a| code_from_link(a))
}

/// What somebody pasted into the join box: a review link or the four words, as text `parse_code` can read. A link that is not a good
/// one comes back empty, so the box says what is wrong.
pub fn code_from_paste(text: &str) -> String {
    if !looks_like_link(text) {
        return text.to_string();
    }
    code_from_link(text).unwrap_or_default()
}

/// What the Copy the link button puts on the clipboard. A message carries the words too, for chats that do not make links clickable.
pub fn text_to_copy(code: &str, message: bool) -> String {
    let link = review_link(code);
    if !message {
        return link;
    }
    format!("Come and look at my drawing in Frameling: {link}\nIf the link does not open, choose File > Join a live review in Frameling and type: {code}")
}

/// How long a link's question stays unanswerable after it appears, in ms.
pub const GUARD_MS: f64 = 900.0;

pub fn join_ready(shown_at: f64, now: f64) -> bool {
    now - shown_at >= GUARD_MS
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkVerdict {
    Ask,
    Yours,
    Busy,
}

/// What to do with a link that has arrived: your own review's code is `Yours`, a question already on screen is `Busy`.
pub fn link_verdict(code: &str, my_code: &str, asking: bool) -> LinkVerdict {
    if asking {
        LinkVerdict::Busy
    } else if !my_code.is_empty() && code == my_code {
        LinkVerdict::Yours
    } else {
        LinkVerdict::Ask
    }
}
