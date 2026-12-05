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
    },
    /// Sync step 1: the sender's state vector.
    Sync1 {
        peer: u64,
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
    /// The chat so far, for `to`, who just arrived (sent by the host).
    Chat {
        to: u64,
        messages: Vec<Message>,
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
