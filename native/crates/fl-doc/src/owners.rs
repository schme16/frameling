//! Who registered what (`src/core/owners.ts`). A feature's registrations run inside `with_owner(feature_id, ...)`; every
//! registry that adds something calls `owned_undo` with the way to take it away again. `remove_owned(feature_id)` then
//! undoes exactly what that feature added, so turning a feature off leaves nothing behind and turning it on again puts it
//! all back. Registrations made outside `with_owner` belong to no one and stay for good.
//!
//! TypeScript keeps this in module globals; here it is one `Owners` handle that the registries and the choices share
//! (clone it, every clone is the same book).

use std::cell::RefCell;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

type Undo = Box<dyn FnOnce()>;

#[derive(Default)]
struct Inner {
    undoers: HashMap<String, Vec<Undo>>,
    current: Option<String>,
}

#[derive(Clone, Default)]
pub struct Owners(Rc<RefCell<Inner>>);

/// Puts the previous owner back, even when the closure panics (TypeScript's `finally`).
struct Restore<'a> {
    owners: &'a Owners,
    before: Option<String>,
}

impl Drop for Restore<'_> {
    fn drop(&mut self) {
        self.owners.0.borrow_mut().current = self.before.take();
    }
}

impl Owners {
    pub fn new() -> Self {
        Self::default()
    }

    /// Runs `f` with `owner` as the one registering things. Nests.
    pub fn with_owner<T>(&self, owner: &str, f: impl FnOnce() -> T) -> T {
        let before = self.0.borrow_mut().current.replace(owner.to_string());
        let _restore = Restore { owners: self, before };
        f()
    }

    pub fn current_owner(&self) -> Option<String> {
        self.0.borrow().current.clone()
    }

    /// Registries call this right after adding something. Does nothing when no feature is registering (an empty owner
    /// name counts as none, as it does in TypeScript).
    pub fn owned_undo(&self, undo: impl FnOnce() + 'static) {
        let mut inner = self.0.borrow_mut();
        let Some(owner) = inner.current.clone().filter(|o| !o.is_empty()) else { return };
        inner.undoers.entry(owner).or_default().push(Box::new(undo));
    }

    /// Takes away everything `owner` registered, newest first. Returns how many things went.
    pub fn remove_owned(&self, owner: &str) -> usize {
        let list = self.0.borrow_mut().undoers.remove(owner).unwrap_or_default();
        let n = list.len();
        for undo in list.into_iter().rev() {
            // One thing failing to go must not leave the rest behind.
            let _ = catch_unwind(AssertUnwindSafe(undo));
        }
        n
    }

    pub fn owned_count(&self, owner: &str) -> usize {
        self.0.borrow().undoers.get(owner).map_or(0, Vec::len)
    }
}
