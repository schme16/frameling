//! The waiting times of a conversation (how long a handshake, a quiet link or a search may take), and the one switch that lifts them.
//!
//! In the app they are the usual few seconds: a person is waiting, and a stuck connection should say so. A test that runs several
//! programs at once on a busy machine has no such need: each program can be starved of the processor for minutes, and a clock that
//! runs out in that time ends the conversation for a reason that has nothing to do with the code. So the test programs turn the
//! limits off, and wait only for what the other side does (a message, or the end of the connection).

use std::sync::atomic::{AtomicBool, Ordering};

static PATIENT: AtomicBool = AtomicBool::new(false);

/// What "no limit" comes to: a day.
const NO_LIMIT_MS: u64 = 24 * 3_600_000;

/// Lifts every waiting limit for this program (or puts them back).
pub fn set(on: bool) {
    PATIENT.store(on, Ordering::SeqCst);
}

pub fn is_patient() -> bool {
    PATIENT.load(Ordering::SeqCst)
}

/// The usual limit, or none while patient.
pub fn ms(usual: u64) -> u64 {
    if is_patient() { NO_LIMIT_MS } else { usual }
}

/// A limit for the app's own waits written as a `Duration`.
pub fn duration(usual: std::time::Duration) -> std::time::Duration {
    std::time::Duration::from_millis(ms(usual.as_millis() as u64))
}
