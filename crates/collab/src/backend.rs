//! The backend seam (docs/collaboration.md §5.9): the one online service a live project needs
//! for what outlives a session. It says what one may do, holds the room and its members, keeps
//! every person's published updates of the shared document, and keeps the sources' checkpoints.
//!
//! Live data never goes through it (§5.8): it is written at checkpoints and read on opening,
//! joining, coming back and publishing. The session's logic (applying updates, the committer,
//! merging work done apart) is written once above it, in the engine.
//!
//! [`Memory`] keeps everything in memory, for tests; the git backend (a repository on a forge)
//! is `texcraft-collab-git`.

use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

/// The live branch's format version written by this build.
///
/// 2: files are known by ids, and their paths are names (0.45.0-beta.3).
pub const FORMAT: u32 = 2;

/// Whether this build reads a live branch of format version `format`, or why not.
pub fn readable(format: u32) -> Result<()> {
    match format.cmp(&FORMAT) {
        std::cmp::Ordering::Equal => Ok(()),
        std::cmp::Ordering::Greater => {
            Err("This project was shared live by a newer TeXCraft: update TeXCraft to take part.".to_owned())
        }
        std::cmp::Ordering::Less => Err("This project was shared live by an older beta of TeXCraft, which kept it another way: delete the branch texcraft-live of its repository, then share it live again.".to_owned()),
    }
}

/// What one may do in a live project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    /// Nothing: the project cannot be opened.
    None,
    /// Watch: read the project and the session, edit nothing.
    Read,
    /// Edit live, and publish.
    Write,
}

/// A live project's room: made once, when the project is first shared (`room.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Room {
    /// [`FORMAT`] when it was written; another one is refused ([`readable`]).
    pub format: u32,
    /// The project's id: names its kept document on each person's disk.
    pub project: String,
    /// The room key, 32 random bytes as hex: the room id and the frame key are derived from it.
    pub key: String,
    /// The relays the project's copies meet on over the internet (docs/collaboration.md §5.2).
    #[serde(default)]
    pub relays: Vec<String>,
}

/// A person who may edit (`members/<id>.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    /// Their ed25519 public key, as hex (the review identity's).
    pub key: String,
    pub name: String,
    /// Their user name on the backend (the forge), when known.
    #[serde(default)]
    pub user: Option<String>,
}

impl Member {
    /// What names their files: the key's first 16 hexadecimal digits.
    pub fn id(&self) -> String {
        self.key.chars().filter(char::is_ascii_hexdigit).take(16).collect::<String>().to_ascii_lowercase()
    }
}

/// One published update of the shared document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    /// The [`Member::id`] of whoever published it.
    pub author: String,
    /// Their count, from 1.
    pub seq: u64,
    /// The yrs update (v1 encoding).
    pub bytes: Vec<u8>,
    /// The sources' checkpoint published with it, when the backend keeps them apart (a git
    /// commit id).
    pub sources: Option<String>,
}

/// The sources as a checkpoint has them: every file of the project, paths and bytes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sources {
    pub files: Vec<(String, Vec<u8>)>,
    /// The main document, if one is chosen.
    pub main: Option<String>,
    /// Hidden folders whose whole contents are in `files` (the review's): what a backend holds
    /// in them and `files` does not is deleted.
    pub owned_dirs: Vec<String>,
}

/// The sources' files: paths and bytes.
pub type Files = Vec<(String, Vec<u8>)>;

/// Commits of the sources made outside TeXCraft: the sources at the last checkpoint before
/// them, and after each, oldest first. One at a time, so that a copy that took in the first ones
/// before and another that takes them all in now make the same of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outside {
    pub before: Files,
    /// Each commit's id, and the sources after it; never empty.
    pub commits: Vec<(String, Files)>,
}

/// How many commits made outside TeXCraft are taken in one by one; when there are more, the last
/// alone is, with all their changes.
pub const ONE_BY_ONE: usize = 20;

impl Outside {
    /// The newest commit's id: what to remember as taken.
    pub fn id(&self) -> &str {
        self.commits.last().map_or("", |(id, _)| id)
    }

    /// The sources after them all.
    pub fn after(&self) -> &[(String, Vec<u8>)] {
        self.commits.last().map_or(&[], |(_, files)| files)
    }
}

/// What a fetch found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct State {
    /// None: the project is not live (it was never shared).
    pub room: Option<Room>,
    pub members: Vec<Member>,
    /// Every update published, in each author's order. Applying one twice changes nothing; the
    /// caller skips those it applied.
    pub updates: Vec<Update>,
    /// Commits of the sources made outside TeXCraft since the last checkpoint, if any.
    pub outside: Option<Outside>,
    /// The version of the backend's state this is: given back to [`Backend::publish`], which is
    /// refused when the state has moved on since.
    pub version: Option<String>,
}

/// A checkpoint to publish.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Publish {
    pub author: Member,
    /// The document's update since the author's last checkpoint, empty when it did not change:
    /// every checkpoint has one, so the backend can tell its sources from commits made outside
    /// TeXCraft.
    pub update: Update,
    pub sources: Sources,
    /// Names the people whose work it holds, for the sources' history.
    pub message: String,
    /// The [`State::version`] the document has taken in.
    pub version: Option<String>,
}

/// How a publish went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Published {
    /// Published; the backend's new version.
    Done { version: Option<String> },
    /// Someone published since `version`: fetch, take it in, and publish again.
    Stale,
}

/// The line a checkpoint's commit of the sources ends with: `TeXCraft-Checkpoint: <author> <seq>`,
/// the author's member id and the update's count. A backend that commits the sources before the
/// update naming them (the forges' web APIs) is read correctly in between: a commit with this
/// line is TeXCraft's, never one made outside.
pub const CHECKPOINT: &str = "TeXCraft-Checkpoint:";

/// `message` with the checkpoint line of `author`'s update `seq`.
pub fn checkpoint_message(message: &str, author: &str, seq: u64) -> String {
    format!("{}\n\n{CHECKPOINT} {author} {seq}\n", message.trim_end())
}

/// Whether a commit's `message` is a checkpoint's.
pub fn is_checkpoint(message: &str) -> bool {
    message.lines().any(|l| l.trim_start().starts_with(CHECKPOINT))
}

/// The live branch beside the sources' (docs/collaboration.md §5.5): `room.json`,
/// `members/<id>.json`, and `updates/<id>/<seq>.bin` with `updates/<id>/<seq>.json` ([`Record`]).
pub const LIVE_BRANCH: &str = "texcraft-live";

/// The record beside each update: the sources' commit published with it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Record {
    #[serde(default)]
    pub sources: Option<String>,
    #[serde(default)]
    pub time: Option<String>,
}

/// `value` as the live branch writes JSON: pretty, with a last newline.
pub fn to_json<T: Serialize>(value: &T) -> Vec<u8> {
    let mut v = serde_json::to_vec_pretty(value).unwrap_or_default();
    v.push(b'\n');
    v
}

/// The room, members and updates in the live branch's `files` (paths and bytes). Files it does
/// not know are left alone; a room written by a newer format is refused.
pub fn read_live_files(files: impl IntoIterator<Item = (String, Vec<u8>)>) -> Result<(Option<Room>, Vec<Member>, Vec<Update>)> {
    let mut room = None;
    let mut members = Vec::new();
    let mut bins = std::collections::BTreeMap::new();
    let mut records = std::collections::BTreeMap::new();
    for (path, bytes) in files {
        let parts: Vec<&str> = path.split('/').collect();
        match parts.as_slice() {
            ["room.json"] => room = serde_json::from_slice::<Room>(&bytes).ok(),
            ["members", name] if name.ends_with(".json") => {
                if let Ok(m) = serde_json::from_slice::<Member>(&bytes) {
                    members.push(m);
                }
            }
            ["updates", author, name] => {
                if let Some(seq) = name.strip_suffix(".bin").and_then(|n| n.parse::<u64>().ok()) {
                    bins.insert(((*author).to_owned(), seq), bytes);
                } else if let Some(seq) = name.strip_suffix(".json").and_then(|n| n.parse::<u64>().ok()) {
                    records.insert(((*author).to_owned(), seq), serde_json::from_slice::<Record>(&bytes).unwrap_or_default());
                }
            }
            _ => {}
        }
    }
    if let Some(r) = &room {
        readable(r.format)?;
    }
    let updates = bins
        .into_iter()
        .map(|((author, seq), bytes)| {
            let record: Record = records.remove(&(author.clone(), seq)).unwrap_or_default();
            Update { author, seq, bytes, sources: record.sources }
        })
        .collect();
    Ok((room, members, updates))
}

/// What went wrong talking to the backend.
pub type Result<T> = std::result::Result<T, String>;

/// A backend's answer, to come: the desktop waits for it on a thread of its own, the browser on
/// the page's event loop (docs/collaboration.md, W1). Not `Send`: a browser's request is not.
pub type Fut<'a, T> = std::pin::Pin<Box<dyn std::future::Future<Output = Result<T>> + 'a>>;

/// An answer that is there already, from a backend whose calls are done at once (git on disk,
/// memory).
pub fn ready<'a, T: 'a>(value: Result<T>) -> Fut<'a, T> {
    Box::pin(std::future::ready(value))
}

/// The answer of `future` when it has one without waiting: a backend whose calls are done at
/// once (tests, [`Memory`], the git backend). A call that would wait is an error.
pub fn now<T>(future: Fut<'_, T>) -> Result<T> {
    let mut future = future;
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    match future.as_mut().poll(&mut cx) {
        std::task::Poll::Ready(v) => v,
        std::task::Poll::Pending => Err("The backend's answer is not there yet.".to_owned()),
    }
}

/// Someone on the service that decides who may take part (a forge's user).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    /// Their name there (a forge's login).
    pub login: String,
    /// Their display name, when the service gives it.
    pub name: Option<String>,
    /// What they may do, when listed as one of the project's people (not when found by name).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access: Option<Access>,
}

/// What admitting someone did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Admitted {
    /// They may write now.
    Member,
    /// They were invited, and accept on the service first (GitHub).
    Invited,
    /// They could already.
    Already,
    /// The service has nobody of that name: nothing changed. `service` names it ("GitLab").
    NoUser { service: String },
}

/// Who may take part (docs/collaboration.md §5.3): the service that decides it, as a backend
/// offers it.
pub trait Directory: Send {
    /// This person's name there.
    fn me(&mut self) -> Fut<'_, String>;
    /// What this person may do.
    fn access(&mut self) -> Fut<'_, Access>;
    /// People found by name, to admit.
    fn search<'a>(&'a mut self, query: &'a str) -> Fut<'a, Vec<Person>>;
    /// Those who may take part: edit, or watch.
    fn people(&mut self) -> Fut<'_, Vec<Person>>;
    /// Lets `login` edit ([`Access::Write`]) or watch ([`Access::Read`]).
    fn admit<'a>(&'a mut self, login: &'a str, access: Access) -> Fut<'a, Admitted>;
    /// Takes `login`'s access away.
    fn dismiss<'a>(&'a mut self, login: &'a str) -> Fut<'a, ()>;
}

/// The online service behind a live project. Its calls answer later ([`Fut`]): run them off the
/// interface's thread, or on the page's event loop.
pub trait Backend: Send {
    /// What this person may do.
    fn access(&mut self) -> Fut<'_, Access>;
    /// The room as this copy last saw it, without the network: none when the project was not
    /// live then. Opening a live project offline starts from it.
    fn room_here(&mut self) -> Option<Room>;
    /// The backend's state, as far as the live project goes.
    fn fetch(&mut self) -> Fut<'_, State>;
    /// Makes the project live: its room, the first member, and the document's first state.
    fn create<'a>(&'a mut self, room: &'a Room, me: &'a Member, first: &'a Update) -> Fut<'a, ()>;
    /// Adds this person's member entry, on first joining; writes it again when it changed (their
    /// name).
    fn join<'a>(&'a mut self, me: &'a Member) -> Fut<'a, ()>;
    /// Who may take part, when this backend can say and change it.
    fn directory(&mut self) -> Option<&mut dyn Directory> {
        None
    }
    /// After someone was removed: a new room key, and the member entries of `gone` (a forge
    /// login) deleted. Returns the new room.
    fn rotate<'a>(&'a mut self, gone: &'a str) -> Fut<'a, Room>;
    /// Publishes a checkpoint: the author's update and the sources.
    fn publish<'a>(&'a mut self, checkpoint: &'a Publish) -> Fut<'a, Published>;
    /// Says in words where the project is, for the interface ("gitlab.com/ada/paper").
    fn describe(&self) -> String;
    /// What tells this project from any other, with no network: a document kept on this
    /// computer is found again by it.
    fn place(&self) -> String {
        self.describe()
    }
}

/// What a [`Memory`] backend holds; shared by every handle to it.
#[derive(Debug, Default)]
pub struct Store {
    pub room: Option<Room>,
    pub members: Vec<Member>,
    pub updates: Vec<Update>,
    /// Every checkpoint of the sources, oldest first, with the version it made.
    pub checkpoints: Vec<(u64, Sources, String)>,
    /// Sources written outside TeXCraft since the last checkpoint.
    pub outside: Vec<(u64, Sources)>,
    pub version: u64,
}

/// A backend in memory, for tests: every handle cloned from one sees the same store.
#[derive(Debug, Clone, Default)]
pub struct Memory {
    pub store: Arc<Mutex<Store>>,
    pub access: Option<Access>,
}

impl Memory {
    pub fn new() -> Self {
        Self::default()
    }

    /// Writes `sources` as a co-author using git alone would.
    pub fn edit_outside(&self, sources: Sources) {
        if let Ok(mut s) = self.store.lock() {
            s.version += 1;
            let v = s.version;
            s.outside.push((v, sources));
        }
    }
}

impl Backend for Memory {
    fn access(&mut self) -> Fut<'_, Access> {
        ready(Ok(self.access.unwrap_or(Access::Write)))
    }

    fn room_here(&mut self) -> Option<Room> {
        self.store.lock().ok().and_then(|s| s.room.clone())
    }

    fn fetch(&mut self) -> Fut<'_, State> {
        ready(self.fetch_now())
    }

    fn create<'a>(&'a mut self, room: &'a Room, me: &'a Member, first: &'a Update) -> Fut<'a, ()> {
        ready(self.create_now(room, me, first))
    }

    fn join<'a>(&'a mut self, me: &'a Member) -> Fut<'a, ()> {
        ready(self.join_now(me))
    }

    fn rotate<'a>(&'a mut self, gone: &'a str) -> Fut<'a, Room> {
        ready(self.rotate_now(gone))
    }

    fn publish<'a>(&'a mut self, p: &'a Publish) -> Fut<'a, Published> {
        ready(self.publish_now(p))
    }

    fn describe(&self) -> String {
        "memory".to_owned()
    }
}

impl Memory {
    fn fetch_now(&mut self) -> Result<State> {
        let s = self.store.lock().map_err(|_| "the store is poisoned".to_owned())?;
        let outside = (!s.outside.is_empty()).then(|| Outside {
            before: s.checkpoints.last().map(|(_, src, _)| src.files.clone()).unwrap_or_default(),
            commits: s.outside.iter().map(|(v, after)| (v.to_string(), after.files.clone())).collect(),
        });
        Ok(State { room: s.room.clone(), members: s.members.clone(), updates: s.updates.clone(), outside, version: Some(s.version.to_string()) })
    }

    fn create_now(&mut self, room: &Room, me: &Member, first: &Update) -> Result<()> {
        let mut s = self.store.lock().map_err(|_| "the store is poisoned".to_owned())?;
        if s.room.is_some() {
            return Err("The project is live already.".to_owned());
        }
        s.room = Some(room.clone());
        s.members.push(me.clone());
        s.updates.push(first.clone());
        s.version += 1;
        Ok(())
    }

    fn join_now(&mut self, me: &Member) -> Result<()> {
        if self.access.unwrap_or(Access::Write) != Access::Write {
            return Err("You may watch this project but not edit it.".to_owned());
        }
        let mut s = self.store.lock().map_err(|_| "the store is poisoned".to_owned())?;
        if !s.members.contains(me) {
            s.members.retain(|m| m.key != me.key);
            s.members.push(me.clone());
            s.version += 1;
        }
        Ok(())
    }

    fn rotate_now(&mut self, gone: &str) -> Result<Room> {
        let mut s = self.store.lock().map_err(|_| "the store is poisoned".to_owned())?;
        let mut room = s.room.clone().ok_or("The project is not live.")?;
        room.key = new_key()?;
        s.members.retain(|m| m.user.as_deref() != Some(gone));
        s.room = Some(room.clone());
        Ok(room)
    }

    fn publish_now(&mut self, p: &Publish) -> Result<Published> {
        if self.access.unwrap_or(Access::Write) != Access::Write {
            return Err("You may watch this project but not edit it.".to_owned());
        }
        let mut s = self.store.lock().map_err(|_| "the store is poisoned".to_owned())?;
        if p.version != Some(s.version.to_string()) {
            return Ok(Published::Stale);
        }
        s.version += 1;
        let v = s.version;
        let mut u = p.update.clone();
        u.sources = Some(v.to_string());
        s.updates.push(u);
        s.checkpoints.push((v, p.sources.clone(), p.message.clone()));
        s.outside.clear();
        Ok(Published::Done { version: Some(v.to_string()) })
    }
}

/// A new room key: 32 random bytes, in hexadecimal.
pub fn new_key() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| format!("no random source: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
