//! Sharing and live review for the native app (phase 9; `src/share/`, `src/livereview/`, `src/review/`).
//!
//! The network is iroh (QUIC, hole punching, its own relays). Everything above the network is plain Rust over any async byte stream,
//! so the whole conversation runs in tests with no network at all.

pub mod code;
pub mod derive;
pub mod events;
pub mod ink;
pub mod job;
pub mod link;
pub mod live;
pub mod net;
pub mod patience;
pub mod proto;
pub mod review;
pub mod spake2;

pub use tokio::runtime::{Handle, Runtime};

/// The little runtime the app keeps for the network: two threads are plenty for four reviewers and a drawing.
pub fn new_runtime() -> std::io::Result<Runtime> {
    tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("frameling-share").enable_all().build()
}
