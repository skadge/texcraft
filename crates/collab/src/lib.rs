//! Live editing together (docs/collaboration.md §5): the project as one shared document, what
//! each person in a session shows of themselves, the messages copies exchange (the chat among
//! them), and the two seams other backends plug into: [`Transport`] for live messages and
//! [`Backend`] for what outlives a session.
//!
//! Sockets only in [`net`] (TCP on a local network), [`relay`] (Nostr relays, over the internet;
//! in the browser through its WebSocket) and [`discover`] (mDNS); `net` and `discover` are
//! desktop only.

pub mod backend;
pub mod discover;
pub mod doc;
/// The git backend (docs/collaboration.md §5.5): desktop only, with the `git` feature.
#[cfg(all(feature = "git", not(target_arch = "wasm32")))]
pub mod git;
pub mod link;
#[cfg(not(target_arch = "wasm32"))]
pub mod net;
/// Meeting through Nostr relays.
pub mod relay;
pub mod seal;
pub mod wire;

pub use backend::{
    Access, Admitted, Backend, Directory, Member, Memory, Outside, Person, Publish, Published, Room, Sources, State as BackendState, Update,
};
pub use doc::{Change, Error, Lost, Message, Result, Shared, SharedThread};
pub use link::{Event, Loopback, Transport, Waker};
pub use wire::{Msg, Presence};
