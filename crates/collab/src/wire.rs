//! What copies in a session send each other: one JSON object per line.
//!
//! Joining follows Yjs's sync protocol: each side sends its state vector (`Sync1`), and answers
//! one with what the other lacks (`Sync2`); after that every change goes out as an `Update`.
//! Presence is sent whole each time it changes, latest wins, and is never saved.

use serde::{Deserialize, Serialize};

use crate::doc::Message;

/// Where a person is: their file, caret and selection (as sticky positions of the shared
/// document, so they follow everyone's edits), and whom they follow.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Presence {
    pub peer: u64,
    pub name: String,
    /// Their user name on the project's forge, when known: the same on each of their devices.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    /// The file shown, if any.
    #[serde(default)]
    pub file: Option<String>,
    /// The selection's fixed end, then its moving end (the caret).
    #[serde(default, with = "bytes_opt")]
    pub anchor: Option<Vec<u8>>,
    #[serde(default, with = "bytes_opt")]
    pub head: Option<Vec<u8>>,
    /// The peer this person follows.
    #[serde(default)]
    pub following: Option<u64>,
    /// Watching only: their edits are not taken.
    #[serde(default)]
    pub watcher: bool,
    /// How many messages this copy wrote in the chat, so that the others see one is missing.
    #[serde(default)]
    pub said: usize,
}

/// One message of the session's protocol.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Msg {
    /// A copy arrived: who it is.
    Hello {
        peer: u64,
        name: String,
        /// The project's id when it is a live project (its room), so that a copy of another
        /// project is told apart.
        #[serde(default)]
        project: Option<String>,
        /// The peer id this copy last had, when it ended without a goodbye (a page reloaded, a
        /// crash): the others see one person, not two.
        #[serde(default)]
        was: Option<u64>,
        /// Watching only ([`Presence::watcher`]).
        #[serde(default)]
        watcher: bool,
    },
    /// Sync step 1: the sender's state vector.
    Sync1 {
        peer: u64,
        /// Who is asked; everyone when none is named.
        #[serde(default)]
        to: Option<u64>,
        #[serde(with = "bytes")]
        sv: Vec<u8>,
    },
    /// Sync step 2: what the receiver of a `Sync1` lacked, for `to`.
    Sync2 {
        to: u64,
        #[serde(with = "bytes")]
        update: Vec<u8>,
    },
    /// A change of the shared document.
    Update {
        peer: u64,
        #[serde(with = "bytes")]
        update: Vec<u8>,
    },
    Presence(Presence),
    /// A message to everyone in the chat.
    Say {
        message: Message,
    },
    /// The chat so far, for `to`, who just arrived or lacks some of it.
    Chat {
        to: u64,
        messages: Vec<Message>,
    },
    /// Asks `to` for the chat messages it wrote: some did not arrive.
    ChatAsk {
        peer: u64,
        to: u64,
    },
    /// Asks whoever saves for the session to save to the repository now (a Sync), as `message`.
    SaveAsk {
        peer: u64,
        #[serde(default)]
        message: Option<String>,
    },
    /// The repository holds the project as of `digest` ([`crate::Shared::digest`]), committed as
    /// `sources`.
    Saved {
        peer: u64,
        digest: u64,
        #[serde(default)]
        sources: Option<String>,
    },
    /// The project moved to a new room key: read it from the repository, and meet there.
    Moved {
        peer: u64,
    },
    /// Any of the others, sealed with the room's frame key ([`crate::seal`]): only the sender's
    /// peer id is in the clear.
    Sealed {
        from: u64,
        #[serde(with = "bytes")]
        nonce: Vec<u8>,
        #[serde(with = "bytes")]
        data: Vec<u8>,
    },
    /// A copy left.
    Bye {
        peer: u64,
    },
}

impl Msg {
    /// The line that carries it (without its newline).
    pub fn to_line(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    pub fn from_line(line: &str) -> Option<Self> {
        serde_json::from_str(line).ok()
    }
}

mod bytes {
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&STANDARD.encode(v))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        let text = String::deserialize(d)?;
        STANDARD.decode(text).map_err(serde::de::Error::custom)
    }
}

mod bytes_opt {
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &Option<Vec<u8>>, s: S) -> Result<S::Ok, S::Error> {
        match v {
            Some(v) => s.serialize_some(&STANDARD.encode(v)),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<u8>>, D::Error> {
        let text = Option::<String>::deserialize(d)?;
        text.map(|t| STANDARD.decode(t).map_err(serde::de::Error::custom)).transpose()
    }
}
