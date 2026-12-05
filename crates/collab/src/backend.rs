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
pub const FORMAT: u32 = 1;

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
    /// [`FORMAT`] when it was written; a newer one is refused.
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

/// Commits of the sources made outside TeXCraft: the sources at the last checkpoint before
/// them, and after them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outside {
    /// The newest of them (a commit id): what to remember as taken.
    pub id: String,
    pub before: Vec<(String, Vec<u8>)>,
    pub after: Vec<(String, Vec<u8>)>,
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

/// What went wrong talking to the backend.
pub type Result<T> = std::result::Result<T, String>;

/// Someone on the service that decides who may take part (a forge's user).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    /// Their name there (a forge's login).
    pub login: String,
    /// Their display name, when the service gives it.
    pub name: Option<String>,
}

/// What admitting someone did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admitted {
    /// They may write now.
    Member,
    /// They were invited, and accept on the service first (GitHub).
    Invited,
    /// They could already.
    Already,
}

/// Who may take part (docs/collaboration.md §5.3): the service that decides it, as a backend
/// offers it. Calls block.
pub trait Directory: Send {
    /// This person's name there.
    fn me(&mut self) -> Result<String>;
    /// What this person may do.
    fn access(&mut self) -> Result<Access>;
    /// People found by name, to admit.
    fn search(&mut self, query: &str) -> Result<Vec<Person>>;
    /// Those who may write.
    fn people(&mut self) -> Result<Vec<Person>>;
    /// Lets `login` write.
    fn admit(&mut self, login: &str) -> Result<Admitted>;
    /// Takes `login`'s access away.
    fn dismiss(&mut self, login: &str) -> Result<()>;
}

/// The online service behind a live project. Calls block: run them off the interface's thread.
pub trait Backend: Send {
    /// What this person may do.
    fn access(&mut self) -> Result<Access>;
    /// The room as this copy last saw it, without the network: none when the project was not
    /// live then. Opening a live project offline starts from it.
    fn room_here(&mut self) -> Option<Room>;
    /// The backend's state, as far as the live project goes.
    fn fetch(&mut self) -> Result<State>;
    /// Makes the project live: its room, the first member, and the document's first state.
    fn create(&mut self, room: &Room, me: &Member, first: &Update) -> Result<()>;
    /// Adds this person's member entry, on first joining.
    fn join(&mut self, me: &Member) -> Result<()>;
    /// Who may take part, when this backend can say and change it.
    fn directory(&mut self) -> Option<&mut dyn Directory> {
        None
    }
    /// After someone was removed: a new room key, and the member entries of `gone` (a forge
    /// login) deleted. Returns the new room.
    fn rotate(&mut self, gone: &str) -> Result<Room>;
    /// Publishes a checkpoint: the author's update and the sources.
    fn publish(&mut self, checkpoint: &Publish) -> Result<Published>;
    /// Says in words where the project is, for the interface ("gitlab.com/ada/paper").
    fn describe(&self) -> String;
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
    pub outside: Option<(u64, Sources)>,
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
            s.outside = Some((v, sources));
        }
    }
}

impl Backend for Memory {
    fn access(&mut self) -> Result<Access> {
        Ok(self.access.unwrap_or(Access::Write))
    }

    fn room_here(&mut self) -> Option<Room> {
        self.store.lock().ok().and_then(|s| s.room.clone())
    }

    fn fetch(&mut self) -> Result<State> {
        let s = self.store.lock().map_err(|_| "the store is poisoned".to_owned())?;
        let outside = s.outside.as_ref().map(|(v, after)| Outside {
            id: v.to_string(),
            before: s.checkpoints.last().map(|(_, src, _)| src.files.clone()).unwrap_or_default(),
            after: after.files.clone(),
        });
        Ok(State { room: s.room.clone(), members: s.members.clone(), updates: s.updates.clone(), outside, version: Some(s.version.to_string()) })
    }

    fn create(&mut self, room: &Room, me: &Member, first: &Update) -> Result<()> {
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

    fn join(&mut self, me: &Member) -> Result<()> {
        if self.access.unwrap_or(Access::Write) != Access::Write {
            return Err("You may watch this project but not edit it.".to_owned());
        }
        let mut s = self.store.lock().map_err(|_| "the store is poisoned".to_owned())?;
        if !s.members.iter().any(|m| m.key == me.key) {
            s.members.push(me.clone());
            s.version += 1;
        }
        Ok(())
    }

    fn rotate(&mut self, gone: &str) -> Result<Room> {
        let mut s = self.store.lock().map_err(|_| "the store is poisoned".to_owned())?;
        let mut room = s.room.clone().ok_or("The project is not live.")?;
        room.key = new_key()?;
        s.members.retain(|m| m.user.as_deref() != Some(gone));
        s.room = Some(room.clone());
        Ok(room)
    }

    fn publish(&mut self, p: &Publish) -> Result<Published> {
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
        s.outside = None;
        Ok(Published::Done { version: Some(v.to_string()) })
    }

    fn describe(&self) -> String {
        "memory".to_owned()
    }
}

/// A new room key: 32 random bytes, in hexadecimal.
pub fn new_key() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| format!("no random source: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
