//! The project as one shared document (docs/collaboration.md §5.1): text files as yrs texts,
//! binary files whole, the main document, and the review's threads ([`SharedThread`]). The session's chat is not in it (it travels as
//! messages, [`crate::Msg::Say`]), so that it never reaches the repository with the document's
//! updates (docs/collaboration.md §5.8).
//!
//! The editor speaks in character offsets; yrs here counts UTF-16 units, as the ids of its
//! characters do (counting bytes, it misplaces sticky positions in accented text). Each text
//! keeps a mirror of its contents, equal to the shared text after every call, through which offsets are turned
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
    Any, Assoc, DeepObservable, Doc, GetString, IndexedSequence, Map, MapPrelim, MapRef, Observable, OffsetKind, Options, Out, ReadTxn, StateVector,
    StickyIndex, Subscription, Text, TextPrelim, TextRef, Transact, Update,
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
    /// A review thread changed, was added or was removed ([`Shared::thread`]).
    Thread { id: String },
}

/// A review thread as the document holds it; what its parts mean is the review's (the engine's).
/// Each part is a JSON text that the last writer sets whole (the thread's state, each message on
/// its own, so that two replies made at once are both kept). Its passage's ends are sticky
/// positions, so that they follow everyone's edits from wherever the thread was made.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SharedThread {
    pub parts: BTreeMap<String, String>,
    /// Its file, and its passage's start and end in characters of that file's text here (`None`
    /// when the file is not a shared text).
    pub anchor: Option<(String, Option<(usize, usize)>)>,
}

/// In a thread's map: its parts' keys start with this; its anchor is under the other keys.
const PART: &str = "p:";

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
    Thread { id: String },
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
    review: MapRef,
    mirrors: HashMap<String, String>,
    main: Option<String>,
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
        let doc = Doc::with_options(Options { client_id: client & u64::from(u32::MAX), offset_kind: OffsetKind::Utf16, ..Options::default() });
        let files = doc.get_or_insert_map("files");
        let blobs = doc.get_or_insert_map("blobs");
        let meta = doc.get_or_insert_map("meta");
        let review = doc.get_or_insert_map("review");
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
        {
            let seen = Arc::clone(&seen);
            subscriptions.push(review.observe_deep(move |txn, events| {
                let mut out = Vec::new();
                for event in events.iter() {
                    match event.path().front() {
                        // A thread's own map changed.
                        Some(PathSegment::Key(id)) => out.push(Seen::Thread { id: id.to_string() }),
                        Some(PathSegment::Index(_)) => {}
                        // Threads added or removed.
                        None => {
                            if let Event::Map(e) = event {
                                out.extend(e.keys(txn).keys().map(|id| Seen::Thread { id: id.to_string() }));
                            }
                        }
                    }
                }
                if let Ok(mut s) = seen.lock() {
                    s.extend(out);
                }
            }));
        }
        Self { doc, files, blobs, meta, review, mirrors: HashMap::new(), main: None, seen, _subscriptions: subscriptions }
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
        let offsets = offset_table(mirror, tx.changes().iter().flat_map(|c| [c.start, c.end]))
            .ok_or_else(|| Error(format!("the edits do not fit in `{path}`")))?;
        let spans: Vec<(Offset, Offset, &str)> = tx
            .changes()
            .iter()
            .map(|c| Some((*offsets.get(&c.start)?, *offsets.get(&c.end)?, c.text.as_str())))
            .collect::<Option<_>>()
            .ok_or_else(|| Error(format!("the edits do not fit in `{path}`")))?;
        let new = apply(mirror, &spans).ok_or_else(|| Error(format!("the edits do not fit in `{path}`")))?;
        let update = {
            let mut txn = self.doc.transact_mut();
            // From the end, so that earlier offsets stay right.
            for (s, e, inserted) in spans.iter().rev() {
                let (s, e) = (s.units, e.units);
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

    /// Whether something replica `client` wrote is in the document.
    pub fn holds(&self, client: u64) -> bool {
        self.doc.transact().state_vector().get(&(client & u64::from(u32::MAX))) > 0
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

    /// A number for what the document holds (its files, main document and review): the same on
    /// two copies that hold the same. `blobs` are the binary files' lengths and hashes, which the
    /// caller has already.
    pub fn digest(&self, blobs: &HashMap<String, (usize, u64)>) -> u64 {
        // FNV-1a over each part and its length, so that parts cannot run into each other.
        let mut h = 0xcbf2_9ce4_8422_2325_u64;
        let mut add = |bytes: &[u8]| {
            for b in (bytes.len() as u64).to_le_bytes().iter().chain(bytes) {
                h = (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3);
            }
        };
        for (path, text) in self.texts() {
            add(path.as_bytes());
            add(text.as_bytes());
        }
        for (path, (len, hash)) in blobs.iter().collect::<BTreeMap<_, _>>() {
            add(path.as_bytes());
            add(&(*len as u64).to_le_bytes());
            add(&hash.to_le_bytes());
        }
        add(self.main().unwrap_or_default().as_bytes());
        let mut threads = self.thread_ids();
        threads.sort();
        for id in threads {
            add(id.as_bytes());
            for (key, value) in self.thread_parts(&id) {
                add(key.as_bytes());
                add(value.as_bytes());
            }
        }
        h
    }

    /// Review thread `id`'s parts, its passage not looked up.
    fn thread_parts(&self, id: &str) -> BTreeMap<String, String> {
        let txn = self.doc.transact();
        let Some(Out::YMap(map)) = self.review.get(&txn, id) else { return BTreeMap::new() };
        let part = |(key, value): (&str, Out)| match value {
            Out::Any(Any::String(v)) if key.starts_with(PART) => Some((key.to_owned(), v.to_string())),
            _ => None,
        };
        map.iter(&txn).filter_map(part).collect()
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
        let mut threads: Vec<String> = Vec::new();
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
                Seen::Thread { id } => {
                    if !threads.contains(&id) {
                        threads.push(id);
                    }
                }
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
        // Threads after the texts, so that their passages are found in the new text.
        changes.extend(threads.into_iter().map(|id| Change::Thread { id }));
        Ok(changes)
    }

    /// The review threads' ids.
    pub fn thread_ids(&self) -> Vec<String> {
        let txn = self.doc.transact();
        self.review.keys(&txn).map(str::to_owned).collect()
    }

    /// Review thread `id`, its passage resolved in the texts as they are here.
    pub fn thread(&self, id: &str) -> Option<SharedThread> {
        let (parts, path, ends) = {
            let txn = self.doc.transact();
            let Some(Out::YMap(map)) = self.review.get(&txn, id) else { return None };
            let mut parts = BTreeMap::new();
            let (mut path, mut start, mut end) = (None, None, None);
            for (key, value) in map.iter(&txn) {
                match (key, value) {
                    (k, Out::Any(Any::String(v))) if k.starts_with(PART) => {
                        parts.insert(k[PART.len()..].to_owned(), v.to_string());
                    }
                    ("path", Out::Any(Any::String(v))) => path = Some(v.to_string()),
                    ("start", Out::Any(Any::Buffer(b))) => start = Some(b.to_vec()),
                    ("end", Out::Any(Any::Buffer(b))) => end = Some(b.to_vec()),
                    _ => {}
                }
            }
            (parts, path, start.zip(end))
        };
        let anchor = path.map(|path| {
            let at = ends.and_then(|(s, e)| Some((self.resolve(&path, &s)?, self.resolve(&path, &e)?)));
            (path, at.map(|(s, e)| (s, e.max(s))))
        });
        Some(SharedThread { parts, anchor })
    }

    /// Where review thread `id`'s passage is now, in characters of text file `path`; none when it is
    /// on another file, or not placed.
    pub fn thread_place(&self, id: &str, path: &str) -> Option<(usize, usize)> {
        let (start, end) = {
            let txn = self.doc.transact();
            let Some(Out::YMap(map)) = self.review.get(&txn, id) else { return None };
            let bytes = |key: &str| match map.get(&txn, key) {
                Some(Out::Any(Any::Buffer(b))) => Some(b.to_vec()),
                _ => None,
            };
            if !matches!(map.get(&txn, "path"), Some(Out::Any(Any::String(p))) if &*p == path) {
                return None;
            }
            (bytes("start")?, bytes("end")?)
        };
        let (start, end) = (self.resolve(path, &start)?, self.resolve(path, &end)?);
        Some((start, end.max(start)))
    }

    /// Makes review thread `id` hold `parts` and, given one, the passage `start..end`
    /// (characters) of text file `path`; only what differs is written. Parts it has that are not
    /// given stay (a message is never removed, only marked deleted, so a copy that has not seen
    /// a reply yet does not take it away). Returns the update to send, or `None` when it held
    /// them already.
    pub fn thread_set(&mut self, id: &str, parts: &BTreeMap<String, String>, anchor: Option<(&str, usize, usize)>) -> Option<Vec<u8>> {
        let current = self.thread(id);
        let ends = match anchor {
            Some((path, start, end)) => {
                let shared = self.mirrors.contains_key(path);
                let same = current
                    .as_ref()
                    .and_then(|t| t.anchor.as_ref())
                    .is_some_and(|(p, at)| p == path && (*at == Some((start, end)) || (at.is_none() && !shared)));
                if same { None } else { Some((path, self.sticky_at(path, start, Assoc::After), self.sticky_at(path, end, Assoc::Before))) }
            }
            None => None,
        };
        let old = current.map(|t| t.parts).unwrap_or_default();
        if parts.iter().all(|(k, v)| old.get(k) == Some(v)) && ends.is_none() {
            return None;
        }
        let update = {
            let mut txn = self.doc.transact_mut();
            let map = match self.review.get(&txn, id) {
                Some(Out::YMap(m)) => m,
                _ => self.review.insert(&mut txn, id, MapPrelim::default()),
            };
            for (key, value) in parts {
                if old.get(key) != Some(value) {
                    map.insert(&mut txn, format!("{PART}{key}"), value.as_str());
                }
            }
            if let Some((path, start, end)) = ends {
                map.insert(&mut txn, "path", path);
                match (start, end) {
                    (Some(s), Some(e)) => {
                        map.insert(&mut txn, "start", Any::Buffer(s.into()));
                        map.insert(&mut txn, "end", Any::Buffer(e.into()));
                    }
                    _ => {
                        map.remove(&mut txn, "start");
                        map.remove(&mut txn, "end");
                    }
                }
            }
            txn.encode_update_v1()
        };
        self.forget_seen();
        Some(update)
    }

    /// Removes review thread `id`; returns the update to send, or `None` when there was none.
    pub fn thread_remove(&mut self, id: &str) -> Option<Vec<u8>> {
        let update = {
            let mut txn = self.doc.transact_mut();
            self.review.remove(&mut txn, id)?;
            txn.encode_update_v1()
        };
        self.forget_seen();
        Some(update)
    }

    /// A position in text file `path` (`at`, in characters) that follows later edits, encoded.
    pub fn sticky(&self, path: &str, at: usize) -> Option<Vec<u8>> {
        self.sticky_at(path, at, Assoc::After)
    }

    /// A sticky position kept with the character after it (`After`: text typed at it goes
    /// before it) or before it (`Before`: text typed at it goes after it).
    fn sticky_at(&self, path: &str, at: usize, assoc: Assoc) -> Option<Vec<u8>> {
        let mirror = self.mirrors.get(path)?;
        let at = offset_table(mirror, [at])?.get(&at)?.units;
        let txn = self.doc.transact();
        let Some(Out::YText(text)) = self.files.get(&txn, path) else { return None };
        let index = text.sticky_index(&txn, at, assoc)?;
        Some(index.encode_v1())
    }

    /// Where an encoded sticky position of text file `path` is now, in characters.
    pub fn resolve(&self, path: &str, sticky: &[u8]) -> Option<usize> {
        let index = StickyIndex::decode_v1(sticky).ok()?;
        let txn = self.doc.transact();
        let offset = index.get_offset(&txn)?;
        let mirror = self.mirrors.get(path)?;
        let mut units = 0;
        Some(
            mirror
                .chars()
                .take_while(|c| {
                    units += c.len_utf16();
                    units <= offset.index as usize
                })
                .count(),
        )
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

/// The edits a delta (counts of UTF-16 units) makes to `old`, in characters, and the new text.
fn from_delta(old: &str, delta: &[Step]) -> (Transaction, String) {
    let mut new = String::with_capacity(old.len());
    let mut spans = Vec::new();
    let (mut byte, mut chars) = (0usize, 0usize);
    // Moves `n` UTF-16 units forward in `old` (to a whole character), counting characters.
    let advance = |byte: &mut usize, chars: &mut usize, n: usize| -> std::ops::Range<usize> {
        let start = *byte;
        let mut units = 0;
        for c in old.get(start..).unwrap_or_default().chars() {
            if units >= n {
                break;
            }
            units += c.len_utf16();
            *byte += c.len_utf8();
            *chars += 1;
        }
        let end = *byte;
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

/// A place in a text: in bytes, for the mirror, and in UTF-16 units, for yrs.
#[derive(Debug, Clone, Copy, Default)]
struct Offset {
    byte: usize,
    units: u32,
}

/// Where the character offsets `wanted` are in `text`; `None` when one is past its end.
fn offset_table(text: &str, wanted: impl IntoIterator<Item = usize>) -> Option<HashMap<usize, Offset>> {
    let mut wanted: Vec<usize> = wanted.into_iter().collect();
    wanted.sort_unstable();
    wanted.dedup();
    let mut out = HashMap::with_capacity(wanted.len());
    let mut next = wanted.iter().peekable();
    let mut units = 0usize;
    for (chars, (byte, c)) in text.char_indices().chain(std::iter::once((text.len(), ' '))).enumerate() {
        while next.peek().is_some_and(|w| **w == chars) {
            out.insert(chars, Offset { byte, units: u32::try_from(units).ok()? });
            next.next();
        }
        if next.peek().is_none() {
            break;
        }
        units += c.len_utf16();
    }
    next.peek().is_none().then_some(out)
}

/// `text` with sorted spans replaced; `None` when one does not fit.
fn apply(text: &str, spans: &[(Offset, Offset, &str)]) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut at = 0usize;
    for (s, e, inserted) in spans {
        out.push_str(text.get(at..s.byte)?);
        out.push_str(inserted);
        at = e.byte;
    }
    out.push_str(text.get(at..)?);
    Some(out)
}
