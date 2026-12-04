//! The project as one shared document (docs/collaboration.md §5.1): text files as yrs texts,
//! binary files whole, the main document, and the session's chat.
//!
//! The editor speaks in character offsets; yrs here counts UTF-8 bytes. Each text keeps a mirror
//! of its contents, equal to the shared text after every call, through which offsets are turned
//! one way and the other.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use texcraft_buffer::{Change as Span, Transaction};
use yrs::types::text::TextEvent;
use yrs::types::{Delta, EntryChange, Event, PathSegment};
use yrs::updates::decoder::Decode;
use yrs::updates::encoder::Encode;
use yrs::{
    Any, Array, ArrayRef, Assoc, DeepObservable, Doc, GetString, IndexedSequence, Map, MapRef, Observable, OffsetKind, Options, Out, ReadTxn,
    StateVector, StickyIndex, Subscription, Text, TextPrelim, TextRef, Transact, Update,
};

/// What went wrong with a shared document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// A change others made, as the editor takes it.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// Edits of a text file, in character offsets of its text before them.
    Edit { path: String, tx: Transaction },
    /// A text file added, or replaced whole.
    Text { path: String, text: String },
    /// A binary file added or replaced.
    Blob { path: String, bytes: Vec<u8> },
    /// A file removed.
    Removed { path: String },
    /// The main document chosen.
    Main { path: String },
    /// New messages in the chat, from this index on.
    Chat { from: usize },
}

/// One message of the session's chat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    /// The author's peer id in the session they wrote it in.
    pub peer: u64,
    pub name: String,
    /// When it was written (RFC 3339, the author's clock).
    pub time: String,
    pub text: String,
}

/// What the observers saw during one transaction, before it is turned into [`Change`]s.
#[derive(Debug)]
enum Seen {
    Delta { path: String, delta: Vec<Step> },
    File { path: String },
    Gone { path: String },
    Blob { path: String },
    BlobGone { path: String },
    Meta,
}

#[derive(Debug)]
enum Step {
    Retain(u32),
    Delete(u32),
    Insert(String),
}

/// The shared document of one project.
pub struct Shared {
    doc: Doc,
    files: MapRef,
    blobs: MapRef,
    meta: MapRef,
    chat: ArrayRef,
    mirrors: HashMap<String, String>,
    main: Option<String>,
    chat_len: usize,
    seen: Arc<Mutex<Vec<Seen>>>,
    _subscriptions: Vec<Subscription>,
}

impl std::fmt::Debug for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shared").field("client", &self.client()).field("files", &self.mirrors.len()).finish_non_exhaustive()
    }
}

impl Shared {
    /// An empty document, for replica `client` (a random id per session, as Yjs). Only its low
    /// 32 bits are used: Yjs's ids are 32-bit, and yrs cannot place the edits of a copy whose id
    /// is wider.
    pub fn new(client: u64) -> Self {
        let doc = Doc::with_options(Options { client_id: client & u64::from(u32::MAX), offset_kind: OffsetKind::Bytes, ..Options::default() });
        let files = doc.get_or_insert_map("files");
        let blobs = doc.get_or_insert_map("blobs");
        let meta = doc.get_or_insert_map("meta");
        let chat = doc.get_or_insert_array("chat");
        let seen: Arc<Mutex<Vec<Seen>>> = Arc::default();
        let mut subscriptions = Vec::new();
        {
            let seen = Arc::clone(&seen);
            subscriptions.push(files.observe_deep(move |txn, events| {
                let mut out = Vec::new();
                for event in events.iter() {
                    match event {
                        Event::Text(e) => {
                            if let Some(path) = key_of(e) {
                                out.push(Seen::Delta { path, delta: steps(e.delta(txn)) });
                            }
                        }
                        Event::Map(e) if e.path().is_empty() => {
                            for (key, change) in e.keys(txn) {
                                let path = key.to_string();
                                out.push(match change {
                                    EntryChange::Removed(_) => Seen::Gone { path },
                                    EntryChange::Inserted(_) | EntryChange::Updated(..) => Seen::File { path },
                                });
                            }
                        }
                        _ => {}
                    }
                }
                if let Ok(mut s) = seen.lock() {
                    s.extend(out);
                }
            }));
        }
        {
            let seen = Arc::clone(&seen);
            subscriptions.push(blobs.observe(move |txn, e| {
                let out: Vec<Seen> = e
                    .keys(txn)
                    .iter()
                    .map(|(key, change)| match change {
                        EntryChange::Removed(_) => Seen::BlobGone { path: key.to_string() },
                        _ => Seen::Blob { path: key.to_string() },
                    })
                    .collect();
                if let Ok(mut s) = seen.lock() {
                    s.extend(out);
                }
            }));
        }
        {
            let seen = Arc::clone(&seen);
            subscriptions.push(meta.observe(move |_, _| {
                if let Ok(mut s) = seen.lock() {
                    s.push(Seen::Meta);
                }
            }));
        }
        Self { doc, files, blobs, meta, chat, mirrors: HashMap::new(), main: None, chat_len: 0, seen, _subscriptions: subscriptions }
    }

    /// This replica's id.
    pub fn client(&self) -> u64 {
        self.doc.client_id()
    }

    /// The text files, sorted.
    pub fn texts(&self) -> BTreeMap<&str, &str> {
        self.mirrors.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect()
    }

    /// The text of `path`, if it is a shared text file.
    pub fn text(&self, path: &str) -> Option<&str> {
        self.mirrors.get(path).map(String::as_str)
    }

    /// The binary files' paths.
    pub fn blob_paths(&self) -> Vec<String> {
        let txn = self.doc.transact();
        self.blobs.keys(&txn).map(str::to_owned).collect()
    }

    /// The bytes of binary file `path`.
    pub fn blob(&self, path: &str) -> Option<Vec<u8>> {
        let txn = self.doc.transact();
        match self.blobs.get(&txn, path)? {
            Out::Any(Any::Buffer(b)) => Some(b.to_vec()),
            _ => None,
        }
    }

    pub fn main(&self) -> Option<&str> {
        self.main.as_deref()
    }

    /// Adds text file `path` (or replaces it whole); returns the update to send.
    pub fn put_text(&mut self, path: &str, text: &str) -> Vec<u8> {
        let update = {
            let mut txn = self.doc.transact_mut();
            self.files.insert(&mut txn, path, TextPrelim::new(text));
            txn.encode_update_v1()
        };
        self.forget_seen();
        self.mirrors.insert(path.to_owned(), text.to_owned());
        update
    }

    /// Adds binary file `path`, or replaces it; returns the update to send.
    pub fn put_blob(&mut self, path: &str, bytes: &[u8]) -> Vec<u8> {
        let update = {
            let mut txn = self.doc.transact_mut();
            self.blobs.insert(&mut txn, path, Any::Buffer(bytes.into()));
            txn.encode_update_v1()
        };
        self.forget_seen();
        update
    }

    /// Removes file `path`, text or binary; returns the update to send.
    pub fn remove(&mut self, path: &str) -> Vec<u8> {
        let update = {
            let mut txn = self.doc.transact_mut();
            self.files.remove(&mut txn, path);
            self.blobs.remove(&mut txn, path);
            txn.encode_update_v1()
        };
        self.forget_seen();
        self.mirrors.remove(path);
        update
    }

    /// Chooses the main document; returns the update to send.
    pub fn set_main(&mut self, path: &str) -> Vec<u8> {
        let update = {
            let mut txn = self.doc.transact_mut();
            self.meta.insert(&mut txn, "main", path);
            txn.encode_update_v1()
        };
        self.forget_seen();
        self.main = Some(path.to_owned());
        update
    }

    /// Makes `tx` (character offsets in the text as it is) in text file `path`; returns the
    /// update to send.
    pub fn edit(&mut self, path: &str, tx: &Transaction) -> Result<Vec<u8>> {
        let text = self.files_text(path)?;
        let mirror = self.mirrors.get(path).ok_or_else(|| Error(format!("`{path}` is not a shared text")))?;
        let bytes = char_to_byte_table(mirror, tx.changes().iter().flat_map(|c| [c.start, c.end]))
            .ok_or_else(|| Error(format!("the edits do not fit in `{path}`")))?;
        let spans: Vec<(u32, u32, &str)> = tx
            .changes()
            .iter()
            .map(|c| Some((*bytes.get(&c.start)?, *bytes.get(&c.end)?, c.text.as_str())))
            .collect::<Option<_>>()
            .ok_or_else(|| Error(format!("the edits do not fit in `{path}`")))?;
        let new = apply(mirror, &spans).ok_or_else(|| Error(format!("the edits do not fit in `{path}`")))?;
        let update = {
            let mut txn = self.doc.transact_mut();
            // From the end, so that earlier offsets stay right.
            for (s, e, inserted) in spans.iter().rev() {
                let (s, e) = (*s, *e);
                if e > s {
                    text.remove_range(&mut txn, s, e - s);
                }
                if !inserted.is_empty() {
                    text.insert(&mut txn, s, inserted);
                }
            }
            txn.encode_update_v1()
        };
        self.forget_seen();
        self.mirrors.insert(path.to_owned(), new);
        Ok(update)
    }

    /// Adds a message to the chat; returns the update to send.
    pub fn say(&mut self, message: &Message) -> Vec<u8> {
        let json = serde_json::to_string(message).unwrap_or_default();
        let update = {
            let mut txn = self.doc.transact_mut();
            let at = self.chat.len(&txn);
            self.chat.insert(&mut txn, at, json);
            txn.encode_update_v1()
        };
        self.forget_seen();
        self.chat_len = self.chat.len(&self.doc.transact()) as usize;
        update
    }

    /// The chat, oldest first.
    pub fn messages(&self) -> Vec<Message> {
        let txn = self.doc.transact();
        self.chat
            .iter(&txn)
            .filter_map(|v| match v {
                Out::Any(Any::String(s)) => serde_json::from_str(&s).ok(),
                _ => None,
            })
            .collect()
    }

    /// Whether updates arrived whose predecessors have not: then a sync step fetches them.
    pub fn waiting(&self) -> bool {
        let txn = self.doc.transact();
        let store = txn.store();
        store.pending_update().is_some() || store.pending_ds().is_some()
    }

    /// This document's state vector (sync step 1).
    pub fn state_vector(&self) -> Vec<u8> {
        self.doc.transact().state_vector().encode_v1()
    }

    /// What a replica at state vector `sv` lacks (sync step 2).
    pub fn missing(&self, sv: &[u8]) -> Result<Vec<u8>> {
        let sv = StateVector::decode_v1(sv).map_err(|e| Error(format!("a state vector that cannot be read: {e}")))?;
        Ok(self.doc.transact().encode_state_as_update_v1(&sv))
    }

    /// Everything, as one update (what a new replica needs).
    pub fn snapshot(&self) -> Vec<u8> {
        self.doc.transact().encode_state_as_update_v1(&StateVector::default())
    }

    /// Applies an update from another replica, and says what it changed. Applying an update
    /// twice changes nothing the second time.
    pub fn apply(&mut self, update: &[u8]) -> Result<Vec<Change>> {
        let update = Update::decode_v1(update).map_err(|e| Error(format!("an update that cannot be read: {e}")))?;
        self.forget_seen();
        {
            let mut txn = self.doc.transact_mut();
            txn.apply_update(update).map_err(|e| Error(format!("an update that cannot be applied: {e}")))?;
        }
        let seen = std::mem::take(&mut *self.seen.lock().map_err(|_| Error("the document's observers failed".into()))?);
        let mut changes = Vec::new();
        // The main document is said after the files, so that it names one that is there.
        let mut main_change = None;
        // Files added or replaced whole are read after the transaction; edits inside them are
        // part of their text then.
        let whole: Vec<String> = seen.iter().filter_map(|s| if let Seen::File { path } = s { Some(path.clone()) } else { None }).collect();
        for s in seen {
            match s {
                Seen::Delta { path, delta } if !whole.contains(&path) => {
                    let Some(old) = self.mirrors.get(&path) else { continue };
                    let (tx, new) = from_delta(old, &delta);
                    self.mirrors.insert(path.clone(), new);
                    if !tx.is_empty() {
                        changes.push(Change::Edit { path, tx });
                    }
                }
                Seen::Delta { .. } => {}
                Seen::File { path } => {
                    let text = {
                        let txn = self.doc.transact();
                        match self.files.get(&txn, &path) {
                            Some(Out::YText(t)) => Some(t.get_string(&txn)),
                            _ => None,
                        }
                    };
                    if let Some(text) = text {
                        self.mirrors.insert(path.clone(), text.clone());
                        changes.push(Change::Text { path, text });
                    }
                }
                Seen::Gone { path } => {
                    if self.mirrors.remove(&path).is_some() {
                        changes.push(Change::Removed { path });
                    }
                }
                Seen::Blob { path } => {
                    if let Some(bytes) = self.blob(&path) {
                        changes.push(Change::Blob { path, bytes });
                    }
                }
                Seen::BlobGone { path } => changes.push(Change::Removed { path }),
                Seen::Meta => {
                    let main = {
                        let txn = self.doc.transact();
                        match self.meta.get(&txn, "main") {
                            Some(Out::Any(Any::String(s))) => Some(s.to_string()),
                            _ => None,
                        }
                    };
                    if let Some(path) = main
                        && self.main.as_deref() != Some(path.as_str())
                    {
                        self.main = Some(path.clone());
                        main_change = Some(Change::Main { path });
                    }
                }
            }
        }
        changes.extend(main_change);
        let len = self.chat.len(&self.doc.transact()) as usize;
        if len != self.chat_len {
            changes.push(Change::Chat { from: self.chat_len.min(len) });
            self.chat_len = len;
        }
        Ok(changes)
    }

    /// A position in text file `path` (`at`, in characters) that follows later edits, encoded.
    pub fn sticky(&self, path: &str, at: usize) -> Option<Vec<u8>> {
        let mirror = self.mirrors.get(path)?;
        let byte = *char_to_byte_table(mirror, [at])?.get(&at)?;
        let txn = self.doc.transact();
        let Some(Out::YText(text)) = self.files.get(&txn, path) else { return None };
        let index = text.sticky_index(&txn, byte, Assoc::After)?;
        Some(index.encode_v1())
    }

    /// Where an encoded sticky position of text file `path` is now, in characters.
    pub fn resolve(&self, path: &str, sticky: &[u8]) -> Option<usize> {
        let index = StickyIndex::decode_v1(sticky).ok()?;
        let txn = self.doc.transact();
        let offset = index.get_offset(&txn)?;
        let mirror = self.mirrors.get(path)?;
        let byte = (offset.index as usize).min(mirror.len());
        Some(mirror.get(..byte).map_or_else(|| mirror.chars().count(), |s| s.chars().count()))
    }

    fn files_text(&self, path: &str) -> Result<TextRef> {
        let txn = self.doc.transact();
        match self.files.get(&txn, path) {
            Some(Out::YText(t)) => Ok(t),
            _ => Err(Error(format!("`{path}` is not a shared text"))),
        }
    }

    /// Local changes raise the observers too; what they saw is not news.
    fn forget_seen(&self) {
        if let Ok(mut s) = self.seen.lock() {
            s.clear();
        }
    }
}

/// The file a text event is about: its key in `files`.
fn key_of(e: &TextEvent) -> Option<String> {
    match e.path().front()? {
        PathSegment::Key(k) => Some(k.to_string()),
        PathSegment::Index(_) => None,
    }
}

fn steps(delta: &[Delta]) -> Vec<Step> {
    delta
        .iter()
        .filter_map(|d| match d {
            Delta::Retain(n, _) => Some(Step::Retain(*n)),
            Delta::Deleted(n) => Some(Step::Delete(*n)),
            Delta::Inserted(Out::Any(Any::String(s)), _) => Some(Step::Insert(s.to_string())),
            Delta::Inserted(..) => None,
        })
        .collect()
}

/// The edits a delta (byte counts) makes to `old`, in characters, and the new text.
fn from_delta(old: &str, delta: &[Step]) -> (Transaction, String) {
    let mut new = String::with_capacity(old.len());
    let mut spans = Vec::new();
    let (mut byte, mut chars) = (0usize, 0usize);
    // Moves `n` bytes forward in `old` (to a character boundary), counting characters.
    let advance = |byte: &mut usize, chars: &mut usize, n: usize| -> std::ops::Range<usize> {
        let start = *byte;
        let mut end = (start + n).min(old.len());
        while !old.is_char_boundary(end) {
            end += 1;
        }
        *chars += old.get(start..end).map_or(0, |s| s.chars().count());
        *byte = end;
        start..end
    };
    for step in delta {
        match step {
            Step::Retain(n) => {
                let r = advance(&mut byte, &mut chars, *n as usize);
                new.push_str(old.get(r).unwrap_or_default());
            }
            Step::Delete(n) => {
                let start = chars;
                advance(&mut byte, &mut chars, *n as usize);
                spans.push(Span { start, end: chars, text: String::new() });
            }
            Step::Insert(s) => {
                new.push_str(s);
                spans.push(Span { start: chars, end: chars, text: s.clone() });
            }
        }
    }
    new.push_str(old.get(byte..).unwrap_or_default());
    // A delete and an insert at one place are one replacement.
    let mut merged: Vec<Span> = Vec::with_capacity(spans.len());
    for s in spans {
        match merged.last_mut() {
            Some(last) if last.end == s.start && (s.start == s.end || last.text.is_empty() || s.text.is_empty()) => {
                last.end = s.end;
                last.text.push_str(&s.text);
            }
            _ => merged.push(s),
        }
    }
    (Transaction::new(merged).unwrap_or_default(), new)
}

/// Byte offsets of the character offsets `wanted` in `text`; `None` when one is past its end.
fn char_to_byte_table(text: &str, wanted: impl IntoIterator<Item = usize>) -> Option<HashMap<usize, u32>> {
    let mut wanted: Vec<usize> = wanted.into_iter().collect();
    wanted.sort_unstable();
    wanted.dedup();
    let mut out = HashMap::with_capacity(wanted.len());
    let mut next = wanted.iter().peekable();
    for (chars, (byte, _)) in text.char_indices().chain(std::iter::once((text.len(), ' '))).enumerate() {
        while next.peek().is_some_and(|w| **w == chars) {
            out.insert(chars, u32::try_from(byte).ok()?);
            next.next();
        }
        if next.peek().is_none() {
            break;
        }
    }
    next.peek().is_none().then_some(out)
}

/// `text` with sorted byte spans replaced; `None` when one does not fit.
fn apply(text: &str, spans: &[(u32, u32, &str)]) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut at = 0usize;
    for (s, e, inserted) in spans {
        out.push_str(text.get(at..*s as usize)?);
        out.push_str(inserted);
        at = *e as usize;
    }
    out.push_str(text.get(at..)?);
    Some(out)
}
