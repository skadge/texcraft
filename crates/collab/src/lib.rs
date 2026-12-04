//! Live editing together (docs/collaboration.md §5): the project as one shared document, what
//! each person in a session shows of themselves, the session's chat, and the messages copies
//! exchange.
//!
//! No sockets here except in [`net`], the plain TCP link of the first version (desktop only).

pub mod doc;
pub mod link;
#[cfg(not(target_arch = "wasm32"))]
pub mod net;
pub mod wire;

pub use doc::{Change, Error, Message, Result, Shared};
pub use link::{Event, Loopback, Transport, Waker};
pub use wire::{Msg, Presence};
