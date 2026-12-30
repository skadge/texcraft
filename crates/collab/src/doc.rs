//! The project as one shared document (docs/collaboration.md §5.1): text files as yrs texts,
//! binary files whole, the main document, and the review's threads ([`SharedThread`]). The session's chat is not in it (it travels as
//! messages, [`crate::Msg::Say`]), so that it never reaches the repository with the document's
//! updates (docs/collaboration.md §5.8).
//!
//! A file is known by an id for as long as it lives, and its path is only its name (`names`): what
//! someone types in a file while someone else renames it, its comments and its being the main
//! document follow it. A file deleted is marked so (`gone`), and stays deleted whatever others do
//! to it at the same time; its text stays in the document, so that what was typed in it meanwhile
//! can be had back ([`Shared::lost`]). Two files given one name at once are both kept, one under
//! another name, the same on every copy without a word between them ([`Shared::doubled`]).
//!
//! The editor speaks in character offsets; yrs here counts UTF-16 units, as the ids of its
//! characters do (counting bytes, it misplaces sticky positions in accented text). Each text
//! keeps a mirror of its contents, equal to the shared text after every call, through which offsets are turned
//! one way and the other.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use texcraft_buffer::{Change as Span, Transaction};
use yrs::types::text::TextEvent;
use yrs::types::{Delta, Event, PathSegment};
use yrs::updates::decoder::Decode;
use yrs::updates::encoder::Encode;
use yrs::{
    Any, Assoc, DeepObservable, Doc, GetString, IndexedSequence, Map, MapPrelim, MapRef, Observable, OffsetKind, Options, Out, ReadTxn, StateVector,
    StickyIndex, Subscription, Text, TextPrelim, TextRef, Transact, TransactionMut, Update,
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
    /// A file given another path (`to` is free by then: the changes come in an order that works).
    Renamed { from: String, to: String },
    /// The main document chosen.
    Main { path: String },
    /// A review thread changed, was added or was removed ([`Shared::thread`]).
    Thread { id: String },
}

/// A deleted text file that holds what whoever deleted it had not seen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lost {
    pub id: String,
    /// The path it had.
    pub path: String,
    pub text: String,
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

/// What the observers saw during one transaction, before it is turned into [`Change`]s. Files are
/// by id.
#[derive(Debug)]
enum Seen {
    Delta {
        id: String,
        delta: Vec<Step>,
    },
    /// A text added.
    File {
        id: String,
    },
    Blob {
        id: String,
    },
    /// Files named, renamed, deleted or restored.
    Names,
    Meta,
    Thread {
        id: String,
    },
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
    /// The text files, by id.
    texts: MapRef,
    /// The binary files' bytes, by id.
    bytes: MapRef,
    /// The files' paths, by id.
    names: MapRef,
    /// The files deleted, by id: what each was then ([`Shared::mark_of`]); empty once restored.
    gone: MapRef,
    /// By path, the file that had it last, for those who know a file by a path it had.
    had: MapRef,
    meta: MapRef,
    review: MapRef,
    /// The texts, by id, those of deleted files too.
    mirrors: HashMap<String, String>,
    /// The files there are: their ids by path, and their paths by id.
    paths: BTreeMap<String, String>,
    shown: HashMap<String, String>,
    /// The deleted files' marks, by id.
    buried: HashMap<String, String>,
    lost: Vec<Lost>,
    doubled: Vec<(String, String)>,
    /// The main document's id.
    main: Option<String>,
    seen: Arc<Mutex<Vec<Seen>>>,
    _subscriptions: Vec<Subscription>,
}

impl std::fmt::Debug for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shared").field("client", &self.client()).field("files", &self.paths.len()).finish_non_exhaustive()
    }
}

impl Shared {
    /// An empty document, for replica `client` (a random id per session, as Yjs). Only its low
    /// 32 bits are used: Yjs's ids are 32-bit, and yrs cannot place the edits of a copy whose id
    /// is wider.
    pub fn new(client: u64) -> Self {
        let doc = Doc::with_options(Options { client_id: client & u64::from(u32::MAX), offset_kind: OffsetKind::Utf16, ..Options::default() });
        let texts = doc.get_or_insert_map("texts");
        let bytes = doc.get_or_insert_map("bytes");
        let names = doc.get_or_insert_map("names");
        let gone = doc.get_or_insert_map("gone");
        let had = doc.get_or_insert_map("had");
        let meta = doc.get_or_insert_map("meta");
        let review = doc.get_or_insert_map("review");
        let seen: Arc<Mutex<Vec<Seen>>> = Arc::default();
        let mut subscriptions = Vec::new();
        {
            let seen = Arc::clone(&seen);
            subscriptions.push(texts.observe_deep(move |txn, events| {
                let mut out = Vec::new();
                for event in events.iter() {
                    match event {
                        Event::Text(e) => {
                            if let Some(id) = key_of(e) {
                                out.push(Seen::Delta { id, delta: steps(e.delta(txn)) });
                            }
                        }
                        Event::Map(e) if e.path().is_empty() => out.extend(e.keys(txn).keys().map(|id| Seen::File { id: id.to_string() })),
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
            subscriptions.push(bytes.observe(move |txn, e| {
                let out: Vec<Seen> = e.keys(txn).keys().map(|id| Seen::Blob { id: id.to_string() }).collect();
                if let Ok(mut s) = seen.lock() {
                    s.extend(out);
                }
            }));
        }
        for map in [&names, &gone] {
            let seen = Arc::clone(&seen);
            subscriptions.push(map.observe(move |_, _| {
                if let Ok(mut s) = seen.lock() {
                    s.push(Seen::Names);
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
        Self {
            doc,
            texts,
            bytes,
            names,
            gone,
            had,
            meta,
            review,
            mirrors: HashMap::new(),
            paths: BTreeMap::new(),
            shown: HashMap::new(),
            buried: HashMap::new(),
            lost: Vec::new(),
            doubled: Vec::new(),
            main: None,
            seen,
            _subscriptions: subscriptions,
        }
    }

    /// This replica's id.
    pub fn client(&self) -> u64 {
        self.doc.client_id()
    }

    /// The text files, sorted.
    pub fn texts(&self) -> BTreeMap<&str, &str> {
        self.paths.iter().filter_map(|(path, id)| Some((path.as_str(), self.mirrors.get(id)?.as_str()))).collect()
    }

    /// The text of `path`, if it is a shared text file.
    pub fn text(&self, path: &str) -> Option<&str> {
        self.mirrors.get(self.paths.get(path)?).map(String::as_str)
    }

    /// The binary files' paths.
    pub fn blob_paths(&self) -> Vec<String> {
        self.paths.iter().filter(|(_, id)| !self.mirrors.contains_key(*id)).map(|(path, _)| path.clone()).collect()
    }

    /// The bytes of binary file `path`.
    pub fn blob(&self, path: &str) -> Option<Vec<u8>> {
        self.blob_of(self.paths.get(path)?)
    }

    fn blob_of(&self, id: &str) -> Option<Vec<u8>> {
        let txn = self.doc.transact();
        match self.bytes.get(&txn, id)? {
            Out::Any(Any::Buffer(b)) => Some(b.to_vec()),
            _ => None,
        }
    }

    /// The main document's path.
    pub fn main(&self) -> Option<&str> {
        self.shown.get(self.main.as_ref()?).map(String::as_str)
    }

    /// The id of the file at `path` or, when none is there now, of the last that was, which may
    /// have been renamed or deleted since.
    pub fn id_once(&self, path: &str) -> Option<String> {
        self.paths.get(path).cloned().or_else(|| match self.had.get(&self.doc.transact(), path)? {
            Out::Any(Any::String(id)) => Some(id.to_string()),
            _ => None,
        })
    }

    /// The path of file `id` now; none when it was deleted (or never was).
    pub fn path_of(&self, id: &str) -> Option<&str> {
        self.shown.get(id).map(String::as_str)
    }

    /// The deleted text files that hold what whoever deleted them had not seen: typed at the same
    /// time, or by someone who was offline. The same on every copy.
    pub fn lost(&self) -> &[Lost] {
        &self.lost
    }

    /// The files that go by another path than the one given to them, as another file has it: the
    /// path given, and the one it goes by.
    pub fn doubled(&self) -> &[(String, String)] {
        &self.doubled
    }

    /// Adds text file `path` (or replaces its text whole); returns the update to send.
    pub fn put_text(&mut self, path: &str, text: &str) -> Vec<u8> {
        let old = self.paths.get(path).cloned();
        let id = old.clone().filter(|id| self.mirrors.contains_key(id));
        let new = id.is_none().then(|| self.new_id());
        let mut buried = None;
        let update = {
            let mut txn = self.doc.transact_mut();
            if let Some(Out::YText(shared)) = id.as_ref().and_then(|id| self.texts.get(&txn, id)) {
                let len = shared.len(&txn);
                shared.remove_range(&mut txn, 0, len);
                shared.insert(&mut txn, 0, text);
            }
            if let Some(new) = &new {
                self.settle_names(&mut txn);
                if let Some(old) = &old {
                    buried = Some(self.bury(&mut txn, old));
                }
                self.texts.insert(&mut txn, new.as_str(), TextPrelim::new(text));
                self.name(&mut txn, new, path);
            }
            txn.encode_update_v1()
        };
        self.forget_seen();
        self.buried.extend(buried);
        if let Some(new) = &new {
            self.now_at(new, path);
        }
        if let Some(id) = new.or(id) {
            self.mirrors.insert(id, text.to_owned());
        }
        update
    }

    /// Adds binary file `path`, or replaces it; returns the update to send.
    pub fn put_blob(&mut self, path: &str, bytes: &[u8]) -> Vec<u8> {
        let old = self.paths.get(path).cloned();
        let id = old.clone().filter(|id| !self.mirrors.contains_key(id));
        let new = id.is_none().then(|| self.new_id());
        let mut buried = None;
        let update = {
            let mut txn = self.doc.transact_mut();
            if let Some(new) = &new {
                self.settle_names(&mut txn);
                if let Some(old) = &old {
                    buried = Some(self.bury(&mut txn, old));
                }
                self.name(&mut txn, new, path);
            }
            if let Some(id) = new.as_ref().or(id.as_ref()) {
                self.bytes.insert(&mut txn, id.as_str(), Any::Buffer(bytes.into()));
            }
            txn.encode_update_v1()
        };
        self.forget_seen();
        self.buried.extend(buried);
        if let Some(new) = &new {
            self.now_at(new, path);
        }
        update
    }

    /// Deletes file `path`, text or binary; returns the update to send.
    pub fn remove(&mut self, path: &str) -> Vec<u8> {
        let mut buried = None;
        let update = {
            let mut txn = self.doc.transact_mut();
            if let Some(id) = self.paths.get(path) {
                self.settle_names(&mut txn);
                buried = Some(self.bury(&mut txn, id));
            }
            txn.encode_update_v1()
        };
        self.forget_seen();
        self.buried.extend(buried);
        self.doubled.clear();
        if let Some(id) = self.paths.remove(path) {
            self.shown.remove(&id);
        }
        update
    }

    /// Gives the file at `from` the path `to` (a file still there under it was deleted); returns
    /// the update to send, or `None` when there is no such file.
    pub fn rename(&mut self, from: &str, to: &str) -> Option<Vec<u8>> {
        let id = self.paths.get(from)?.clone();
        let mut buried = None;
        let over = self.paths.get(to).filter(|over| **over != id);
        let update = {
            let mut txn = self.doc.transact_mut();
            self.settle_names(&mut txn);
            if let Some(over) = over {
                buried = Some(self.bury(&mut txn, over));
            }
            self.name(&mut txn, &id, to);
            txn.encode_update_v1()
        };
        self.forget_seen();
        self.buried.extend(buried);
        self.now_at(&id, to);
        Some(update)
    }

    /// Brings deleted file `id` back, under the path it had or, when another file has that now,
    /// one like it. Returns the update to send, and the file's path. Two copies that do it at
    /// once bring back the one file.
    pub fn restore(&mut self, id: &str) -> Option<(Vec<u8>, String)> {
        let path = self.lost.iter().find(|l| l.id == id)?.path.clone();
        let path = if self.paths.contains_key(&path) { free_name(&path, |p| self.paths.contains_key(p)) } else { path };
        let update = {
            let mut txn = self.doc.transact_mut();
            self.settle_names(&mut txn);
            self.gone.insert(&mut txn, id, "");
            self.name(&mut txn, id, &path);
            txn.encode_update_v1()
        };
        self.forget_seen();
        self.now_at(id, &path);
        self.buried.remove(id);
        self.lost.retain(|l| l.id != id);
        Some((update, path))
    }

    /// Deleted file `id` is deleted with what was typed in it: it is no longer in
    /// [`Shared::lost`]. Returns the update to send.
    pub fn discard(&mut self, id: &str) -> Option<Vec<u8>> {
        self.lost.iter().find(|l| l.id == id)?;
        let buried;
        let update = {
            let mut txn = self.doc.transact_mut();
            buried = self.bury(&mut txn, id);
            txn.encode_update_v1()
        };
        self.forget_seen();
        self.buried.extend([buried]);
        self.lost.retain(|l| l.id != id);
        Some(update)
    }

    /// Adds `text` as a deleted file that was at `path`, to have back ([`Shared::lost`]); returns
    /// the update to send.
    pub fn put_lost(&mut self, path: &str, text: &str) -> Vec<u8> {
        let id = self.new_id();
        let update = {
            let mut txn = self.doc.transact_mut();
            self.texts.insert(&mut txn, id.as_str(), TextPrelim::new(text));
            self.names.insert(&mut txn, id.as_str(), path);
            // No file is this when it is deleted.
            self.gone.insert(&mut txn, id.as_str(), "unseen");
            txn.encode_update_v1()
        };
        self.forget_seen();
        self.mirrors.insert(id, text.to_owned());
        self.look_up();
        update
    }

    /// Chooses the main document; returns the update to send.
    pub fn set_main(&mut self, path: &str) -> Vec<u8> {
        let update = {
            let mut txn = self.doc.transact_mut();
            if let Some(id) = self.paths.get(path) {
                self.meta.insert(&mut txn, "main", id.as_str());
                self.main = Some(id.clone());
            }
            txn.encode_update_v1()
        };
        self.forget_seen();
        update
    }

    /// An id for a new file: this replica's, and how much it wrote before, so no other file has it,
    /// and replicas made alike (a commit's, on several copies) give the same.
    fn new_id(&self) -> String {
        let client = self.doc.client_id();
        format!("{client:x}.{:x}", self.doc.transact().state_vector().get(&client))
    }

    /// Gives file `id` the path `path`.
    fn name(&self, txn: &mut TransactionMut<'_>, id: &str, path: &str) {
        self.names.insert(txn, id, path);
        self.had.insert(txn, path, id);
    }

    /// The path file `id` was given.
    fn name_of<T: ReadTxn>(&self, txn: &T, id: &str) -> Option<String> {
        match self.names.get(txn, id)? {
            Out::Any(Any::String(path)) => Some(path.to_string()),
            _ => None,
        }
    }

    /// A path file `id` had: for a document just loaded in which the file's path is on its way.
    fn name_it_had<T: ReadTxn>(&self, txn: &T, id: &str) -> Option<String> {
        self.had.iter(txn).filter(|(_, had)| matches!(had, Out::Any(Any::String(had)) if **had == *id)).map(|(path, _)| path.to_owned()).min()
    }

    /// What file `id` is: its path and text.
    fn mark_of<T: ReadTxn>(&self, txn: &T, id: &str) -> String {
        let name = self.name_of(txn, id).unwrap_or_default();
        let text = self.mirrors.get(id).map(String::as_str).unwrap_or_default();
        format!("{:016x}", fnv([name.as_bytes(), text.as_bytes()]))
    }

    /// Marks file `id` deleted, as it is now. A binary file's bytes go.
    fn bury(&self, txn: &mut TransactionMut<'_>, id: &str) -> (String, String) {
        let mark = self.mark_of(txn, id);
        self.gone.insert(txn, id, mark.as_str());
        if self.bytes.contains_key(txn, id) {
            self.bytes.remove(txn, id);
        }
        (id.to_owned(), mark)
    }

    /// Files that go by another path than theirs keep it from now on: otherwise, once the file
    /// that has their path is renamed or deleted, they would change names by themselves.
    fn settle_names(&self, txn: &mut TransactionMut<'_>) {
        for (_, path) in &self.doubled {
            if let Some(id) = self.paths.get(path) {
                self.name(txn, id, path);
            }
        }
    }

    /// File `id` goes by `path` now, by this copy's doing: the names were settled, so nothing else
    /// changes, and the files need not all be looked up again.
    fn now_at(&mut self, id: &str, path: &str) {
        self.doubled.clear();
        if let Some(from) = self.shown.insert(id.to_owned(), path.to_owned()) {
            self.paths.remove(&from);
        }
        if let Some(over) = self.paths.insert(path.to_owned(), id.to_owned()).filter(|over| over != id) {
            self.shown.remove(&over);
        }
    }

    /// Which files there are, and by which path each goes: the one it was given, or, of several
    /// given one path, that path for the first by id and one like it for the others.
    fn look_up(&mut self) {
        let mut paths = BTreeMap::new();
        let mut doubled = Vec::new();
        let mut buried = HashMap::new();
        let mut lost = Vec::new();
        {
            let txn = self.doc.transact();
            let mut claims: Vec<(String, String)> = Vec::new();
            // What replaces a value can arrive after its removal: until then, what was known
            // holds. (Names and marks are never taken out for good.)
            let ids: BTreeSet<&str> = self.texts.keys(&txn).chain(self.bytes.keys(&txn)).chain(self.shown.keys().map(String::as_str)).collect();
            for id in ids {
                let known = || self.shown.get(id).cloned().or_else(|| self.name_it_had(&txn, id));
                let Some(name) = self.name_of(&txn, id).or_else(known) else { continue };
                let mark = match self.gone.get(&txn, id) {
                    Some(Out::Any(Any::String(mark))) => Some(mark.to_string()).filter(|m| !m.is_empty()),
                    _ => self.buried.get(id).cloned(),
                };
                match mark {
                    None => claims.push((name, id.to_owned())),
                    Some(mark) => {
                        if let Some(text) = self.mirrors.get(id).filter(|t| !t.trim().is_empty())
                            && mark != self.mark_of(&txn, id)
                        {
                            lost.push(Lost { id: id.to_owned(), path: name, text: text.clone() });
                        }
                        buried.insert(id.to_owned(), mark);
                    }
                }
            }
            claims.sort();
            let given: HashSet<String> = claims.iter().map(|(name, _)| name.clone()).collect();
            for (name, id) in claims {
                let path = if paths.contains_key(&name) {
                    let path = free_name(&name, |p| given.contains(p) || paths.contains_key(p));
                    doubled.push((name, path.clone()));
                    path
                } else {
                    name
                };
                paths.insert(path, id);
            }
        }
        lost.sort_by(|a, b| (&a.path, &a.id).cmp(&(&b.path, &b.id)));
        self.lost = lost;
        self.doubled = doubled;
        self.buried = buried;
        self.shown = paths.iter().map(|(path, id)| (id.clone(), path.clone())).collect();
        self.paths = paths;
    }

    /// Makes `tx` (character offsets in the text as it is) in text file `path`; returns the
    /// update to send.
    pub fn edit(&mut self, path: &str, tx: &Transaction) -> Result<Vec<u8>> {
        let text = self.files_text(path)?;
        let id = self.paths.get(path).cloned().unwrap_or_default();
        let mirror = self.mirrors.get(&id).ok_or_else(|| Error(format!("`{path}` is not a shared text")))?;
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
        self.mirrors.insert(id, new);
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
        let mut h = FNV;
        let mut add = |bytes: &[u8]| h = fnv_more(h, bytes);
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
        for l in &self.lost {
            add(l.id.as_bytes());
            add(l.path.as_bytes());
            add(l.text.as_bytes());
        }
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
        let before = self.shown.clone();
        let main = self.main.clone();
        let mut names = false;
        let mut edits: Vec<(String, Transaction)> = Vec::new();
        let mut blobs: HashSet<String> = HashSet::new();
        let mut threads: Vec<String> = Vec::new();
        // Texts added are read after the transaction; edits inside them are part of them then.
        let whole: HashSet<String> = seen.iter().filter_map(|s| if let Seen::File { id } = s { Some(id.clone()) } else { None }).collect();
        for s in seen {
            match s {
                Seen::Delta { id, delta } if !whole.contains(&id) => {
                    let Some(old) = self.mirrors.get(&id) else { continue };
                    let (tx, new) = from_delta(old, &delta);
                    self.mirrors.insert(id.clone(), new);
                    // Typed in a file deleted meanwhile.
                    names |= !before.contains_key(&id);
                    if !tx.is_empty() {
                        edits.push((id, tx));
                    }
                }
                Seen::Delta { .. } => {}
                Seen::File { id } => {
                    names = true;
                    let text = match self.texts.get(&self.doc.transact(), &id) {
                        Some(Out::YText(t)) => Some(t.get_string(&self.doc.transact())),
                        _ => None,
                    };
                    if let Some(text) = text {
                        self.mirrors.insert(id, text);
                    }
                }
                Seen::Blob { id } => {
                    names = true;
                    blobs.insert(id);
                }
                Seen::Names => names = true,
                Seen::Thread { id } => {
                    if !threads.contains(&id) {
                        threads.push(id);
                    }
                }
                Seen::Meta => {
                    if let Some(Out::Any(Any::String(id))) = self.meta.get(&self.doc.transact(), "main") {
                        self.main = Some(id.to_string());
                    }
                }
            }
        }
        if names {
            self.look_up();
        }
        let mut changes = self.files_changed(&before, &blobs);
        for (id, tx) in edits {
            if let Some(path) = self.shown.get(&id).filter(|_| before.contains_key(&id)) {
                changes.push(Change::Edit { path: path.clone(), tx });
            }
        }
        // The main document is said after the files, so that it names one that is there.
        if let Some(id) = &self.main
            && let Some(path) = self.shown.get(id)
            && (self.main != main || !before.contains_key(id))
        {
            changes.push(Change::Main { path: path.clone() });
        }
        // Threads after the texts, so that their passages are found in the new text.
        changes.extend(threads.into_iter().map(|id| Change::Thread { id }));
        Ok(changes)
    }

    /// The changes that take the files `before` (their paths, by id) to those there are now, in an
    /// order in which each path is free when it is taken. `blobs` changed their bytes.
    fn files_changed(&self, before: &HashMap<String, String>, blobs: &HashSet<String>) -> Vec<Change> {
        let sorted = |mut list: Vec<(String, String)>| {
            list.sort();
            list
        };
        let mut changes = Vec::new();
        let mut taken: HashSet<String> = before.values().cloned().collect();
        for (path, _) in sorted(before.iter().filter(|(id, _)| !self.shown.contains_key(*id)).map(|(id, p)| (p.clone(), id.clone())).collect()) {
            taken.remove(&path);
            changes.push(Change::Removed { path });
        }
        let mut moves =
            sorted(before.iter().filter_map(|(id, from)| self.shown.get(id).filter(|to| *to != from).map(|to| (from.clone(), to.clone()))).collect());
        while !moves.is_empty() {
            let (from, to) = match moves.iter().position(|(_, to)| !taken.contains(to)) {
                Some(free) => moves.remove(free),
                // They took each other's paths: one steps aside.
                None => {
                    let (from, to) = moves.remove(0);
                    let aside = free_name(&from, |p| taken.contains(p) || self.paths.contains_key(p));
                    moves.push((aside.clone(), to));
                    (from, aside)
                }
            };
            taken.remove(&from);
            taken.insert(to.clone());
            changes.push(Change::Renamed { from, to });
        }
        for (path, id) in &self.paths {
            let new = !before.contains_key(id);
            match self.mirrors.get(id) {
                Some(text) if new => changes.push(Change::Text { path: path.clone(), text: text.clone() }),
                None if new || blobs.contains(id) => {
                    changes.extend(self.blob_of(id).map(|bytes| Change::Blob { path: path.clone(), bytes }));
                }
                _ => {}
            }
        }
        changes
    }

    /// The review threads' ids.
    pub fn thread_ids(&self) -> Vec<String> {
        let txn = self.doc.transact();
        self.review.keys(&txn).map(str::to_owned).collect()
    }

    /// Review thread `id`, its passage resolved in the texts as they are here.
    pub fn thread(&self, id: &str) -> Option<SharedThread> {
        let txn = self.doc.transact();
        let Some(Out::YMap(map)) = self.review.get(&txn, id) else { return None };
        let part = |(key, value): (&str, Out)| match value {
            Out::Any(Any::String(v)) => Some((key.strip_prefix(PART)?.to_owned(), v.to_string())),
            _ => None,
        };
        let parts = map.iter(&txn).filter_map(part).collect();
        // Its file by its path now, or, once deleted, by the last it had.
        let string = |key: &str| match map.get(&txn, key) {
            Some(Out::Any(Any::String(v))) => Some(v.to_string()),
            _ => None,
        };
        let path = string("file").and_then(|file| self.shown.get(&file).cloned().or_else(|| self.name_of(&txn, &file))).or_else(|| string("path"));
        let anchor = path.map(|path| (path, self.thread_place(id).map(|(_, at)| at)));
        Some(SharedThread { parts, anchor })
    }

    /// The file review thread `id`'s passage is in, and where it is there now, in characters; none
    /// when it is not placed, or its file was deleted.
    pub fn thread_place(&self, id: &str) -> Option<(&str, (usize, usize))> {
        let txn = self.doc.transact();
        let Some(Out::YMap(map)) = self.review.get(&txn, id) else { return None };
        let Some(Out::Any(Any::String(file))) = map.get(&txn, "file") else { return None };
        let path = self.shown.get(&*file)?;
        let end = |key: &str| match map.get(&txn, key) {
            Some(Out::Any(Any::Buffer(b))) => self.resolve(path, &b),
            _ => None,
        };
        let (start, end) = (end("start")?, end("end")?);
        Some((path, (start, end.max(start))))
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
                let shared = self.text(path).is_some();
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
                match self.paths.get(path) {
                    Some(file) => {
                        map.insert(&mut txn, "file", file.as_str());
                    }
                    None => {
                        map.remove(&mut txn, "file");
                    }
                }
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
        let id = self.paths.get(path)?;
        let at = offset_table(self.mirrors.get(id)?, [at])?.get(&at)?.units;
        let txn = self.doc.transact();
        let Some(Out::YText(text)) = self.texts.get(&txn, id) else { return None };
        let index = text.sticky_index(&txn, at, assoc)?;
        Some(index.encode_v1())
    }

    /// Where an encoded sticky position of text file `path` is now, in characters.
    pub fn resolve(&self, path: &str, sticky: &[u8]) -> Option<usize> {
        let index = StickyIndex::decode_v1(sticky).ok()?;
        let txn = self.doc.transact();
        let offset = index.get_offset(&txn)?;
        let mirror = self.text(path)?;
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
        match self.paths.get(path).and_then(|id| self.texts.get(&txn, id)) {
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

/// The file a text event is about: its id.
fn key_of(e: &TextEvent) -> Option<String> {
    match e.path().front()? {
        PathSegment::Key(k) => Some(k.to_string()),
        PathSegment::Index(_) => None,
    }
}

/// `path` with a number before its extension, the first that is not `taken`: `intro-2.tex`.
fn free_name(path: &str, taken: impl Fn(&str) -> bool) -> String {
    let (folder, name) = path.rfind('/').map_or(("", path), |i| path.split_at(i + 1));
    let (stem, extension) = match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name, ""),
    };
    let mut n = 2_usize;
    loop {
        let path = format!("{folder}{stem}-{n}{extension}");
        if !taken(&path) {
            return path;
        }
        n += 1;
    }
}

const FNV: u64 = 0xcbf2_9ce4_8422_2325;

/// FNV-1a over `parts`, each with its length, so that they cannot run into each other.
fn fnv<'a>(parts: impl IntoIterator<Item = &'a [u8]>) -> u64 {
    parts.into_iter().fold(FNV, fnv_more)
}

fn fnv_more(h: u64, bytes: &[u8]) -> u64 {
    (bytes.len() as u64).to_le_bytes().iter().chain(bytes).fold(h, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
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
