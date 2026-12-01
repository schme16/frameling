//! What a share tells the app while it runs (`src/share/types.ts`). Both sides are a short story told in events; the app turns each
//! into words. Nothing here names who the other person is: the app never learns that, and never keeps what it did learn.

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SendEvent {
    Starting,
    /// The code is announced and the other person can use it.
    Ready { code: String, expires_at_ms: u64 },
    /// Could not reach the network at all.
    Offline,
    /// Somebody with the right code has connected, and the drawing is on its way.
    Connected,
    Progress { done: u64, total: u64 },
    Sent,
    /// Somebody tried the wrong code. `left` tries remain before the code stops working.
    Wrong { tries: u32, left: u32 },
    /// Too many wrong tries: the code is retired.
    Burned,
    /// The person with the right code went away before the drawing arrived. The code still works.
    Dropped,
    Expired,
    Stopped,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReceiveEvent {
    Starting,
    Looking,
    /// A connection opened, and the code is being checked.
    Checking,
    Progress { done: u64, total: u64 },
    Received { bytes: Vec<u8> },
    /// Somebody answered, but the code did not match.
    Wrong { tries: u32, left: u32 },
    /// Too many wrong tries in a row: stop asking.
    Refused,
    /// Nobody answered in time.
    NoOne,
    Offline,
    Dropped,
    Stopped,
}
