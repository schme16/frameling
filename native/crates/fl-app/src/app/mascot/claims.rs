//! Where Quill is (`src/ui/mascot/claims.ts`). There is one of him, so only one place draws him at a time: whoever holds the highest claim.
//!
//! Every place that wants him (a toast, a quest, the pen check, his own house) asks here instead of drawing him unconditionally. The ask is a
//! claim, kept for as long as the place is on screen. The house holds the lowest claim, so he leaves it the moment anything else wants him.

#![allow(dead_code)]

/// The places he can be, lowest claim first:
/// house (his own panel), ambient (a decoration that just sits there), empty (a "nothing here yet" note), panel (a note inside a panel or page
/// that stays open), dialog (a question or a message), quest (the lesson he's guiding, and its celebration), toast (a little message in the
/// corner), check (the pen check), onboarding (the first-run tour), hello (the welcome, the about box, his goodbye: nothing outranks these).
pub const SURFACES: [&str; 10] = ["house", "ambient", "empty", "panel", "dialog", "quest", "toast", "check", "onboarding", "hello"];

/// How much each place wants him. Higher wins; an unknown place wants him least.
pub fn priority(surface: &str) -> i32 {
    SURFACES.iter().position(|s| *s == surface).map(|p| p as i32).unwrap_or(-1)
}

/// A place's key: its surface, plus an id when several of the same kind can be open (two toasts).
pub fn claim_key(surface: &str, id: &str) -> String {
    if id.is_empty() { surface.to_string() } else { format!("{surface}:{id}") }
}

#[derive(Clone)]
struct Claim {
    key: String,
    surface: String,
    /// Who asked first, so two places of the same rank never both get him: the earlier one keeps him.
    seq: u64,
    /// A place and the Quill drawn inside it ask under the same key, so they count as one claim.
    count: u32,
}

#[derive(Clone, Default)]
pub struct Claims {
    list: Vec<Claim>,
    seq: u64,
    holder: Option<String>,
}

impl Claims {
    pub fn new() -> Claims {
        Claims::default()
    }

    /// The key of whoever holds him now, or None when nobody has asked.
    pub fn holder(&self) -> Option<&str> {
        self.holder.as_deref()
    }

    pub fn holds(&self, surface: &str, id: &str) -> bool {
        self.holder.as_deref() == Some(claim_key(surface, id).as_str())
    }

    fn decide(&mut self) {
        let mut best: Option<&Claim> = None;
        for c in &self.list {
            let better = match best {
                None => true,
                Some(b) => priority(&c.surface) > priority(&b.surface) || (c.surface == b.surface && c.seq < b.seq),
            };
            if better {
                best = Some(c);
            }
        }
        self.holder = best.map(|c| c.key.clone());
    }

    /// Asks for him. Asking twice under one key is one claim, let go when both have.
    pub fn claim(&mut self, surface: &str, id: &str) {
        let key = claim_key(surface, id);
        if let Some(c) = self.list.iter_mut().find(|c| c.key == key) {
            c.count += 1;
        } else {
            self.list.push(Claim { key, surface: surface.to_string(), seq: self.seq, count: 1 });
            self.seq += 1;
        }
        self.decide();
    }

    /// Lets go of one ask.
    pub fn release(&mut self, surface: &str, id: &str) {
        let key = claim_key(surface, id);
        if let Some(i) = self.list.iter().position(|c| c.key == key) {
            self.list[i].count -= 1;
            if self.list[i].count == 0 {
                self.list.remove(i);
            }
        }
        self.decide();
    }

    /// Everyone currently asking, highest claim first. Only the first of these holds him.
    pub fn now(&self) -> Vec<String> {
        let mut v: Vec<&Claim> = self.list.iter().collect();
        v.sort_by(|a, b| priority(&b.surface).cmp(&priority(&a.surface)).then(a.seq.cmp(&b.seq)));
        v.into_iter().map(|c| c.key.clone()).collect()
    }

    pub fn clear(&mut self) {
        self.list.clear();
        self.holder = None;
    }
}
