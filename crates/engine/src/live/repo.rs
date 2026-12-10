//! The live project (docs/collaboration.md §5.4, §5.5, §5.8): the project's shared document
//! kept on disk, and the backend where the others' work waits when they are not online.
//!
//! The backend's calls answer later, so they run in the background one at a time (a thread on the
//! desktop, the page's event loop in the browser, `texcraft_forge::task`); the session takes
//! their outcomes each frame ([`Session::live_step`]). Git is reached only:
//! - when the project opens, and on joining or coming back (a fetch);
//! - at a checkpoint (a publish): the automatic versions' pace, when someone leaves, when asked;
//! - when a publish is refused because someone published first (a fetch, then the publish again).

use std::collections::VecDeque;
use std::path::PathBuf;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use texcraft_buffer::Origin;
use texcraft_collab::backend::{Access, Admitted, Backend, Member, Outside, Person, Publish, Published, Room, Sources, State as Fetched, Update};
use texcraft_project::{Contents, ProjectPath};

use super::collaborators::Collaborator;
use super::doc::Kept;
use crate::{Result, Session};

/// How long after a failed exchange (offline) the backend is tried again, in seconds.
const RETRY_AFTER: f64 = 120.0;

/// How many times a publish refused as stale is tried again before giving up for now.
const STALE_TRIES: u32 = 3;

/// How often the document is written to disk at most while it changes, in seconds.
const SAVE_EVERY: f64 = 1.0;

/// The base64 of a state vector or update, in the saved state.
fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn unb64(text: &str) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD.decode(text).unwrap_or_default()
}

fn now() -> f64 {
    chrono::Utc::now().timestamp_millis() as f64 / 1000.0
}

/// Where live projects' documents are kept between runs: a folder of the user's data (the
/// desktop), or memory the shell stores (the browser).
#[derive(Debug)]
pub(crate) enum LiveStore {
    Folder(PathBuf),
    Memory {
        /// Each project's document and the state kept beside it.
        docs: std::collections::BTreeMap<String, (Vec<u8>, Vec<u8>)>,
        /// Projects written since the shell last asked.
        changed: std::collections::BTreeSet<String>,
    },
}

/// A project id as a name: letters, digits and dashes.
fn safe(id: &str) -> Option<String> {
    let safe: String = id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    (!safe.is_empty()).then_some(safe)
}

impl LiveStore {
    fn read(&self, id: &str) -> Option<(Vec<u8>, Vec<u8>)> {
        let id = safe(id)?;
        match self {
            LiveStore::Folder(dir) => {
                let dir = dir.join(id);
                Some((std::fs::read(dir.join("document.bin")).ok()?, std::fs::read(dir.join("state.json")).ok()?))
            }
            LiveStore::Memory { docs, .. } => docs.get(&id).cloned(),
        }
    }

    fn write(&mut self, id: &str, doc: Vec<u8>, state: Vec<u8>) -> std::result::Result<(), String> {
        let Some(id) = safe(id) else { return Ok(()) };
        match self {
            LiveStore::Folder(dir) => {
                let dir = dir.join(id);
                let write = |name: &str, bytes: &[u8]| -> std::io::Result<()> {
                    std::fs::create_dir_all(&dir)?;
                    let tmp = dir.join(format!("{name}.tmp"));
                    std::fs::write(&tmp, bytes)?;
                    std::fs::rename(&tmp, dir.join(name))
                };
                write("document.bin", &doc).and_then(|()| write("state.json", &state)).map_err(|e| e.to_string())
            }
            LiveStore::Memory { docs, changed } => {
                docs.insert(id.clone(), (doc, state));
                changed.insert(id);
                Ok(())
            }
        }
    }
}

/// What the copy keeps beside its document, between runs.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Saved {
    /// The room's project id.
    project: String,
    /// This person's last published update.
    seq: u64,
    /// The document's state vector at that update (base64): the next one holds what came after.
    published: String,
    /// The updates applied, by author and count.
    applied: Vec<(String, u64)>,
    /// The backend's version the document has taken in.
    version: Option<String>,
    /// The newest commit made outside TeXCraft that was merged in.
    outside: Option<String>,
}

enum Job {
    Fetch,
    Publish(Box<Publish>),
    Create(Box<(Room, Member, Update)>),
    Join(Box<Member>),
    /// This person's name and access, from the directory.
    Access,
    People,
    Search(String),
    Admit(String, Access),
    /// Takes someone's access away, then moves the room to a new key.
    Dismiss(String),
}

enum Done {
    Fetched(std::result::Result<Fetched, String>),
    Published(std::result::Result<Published, String>),
    Created(std::result::Result<(), String>),
    Joined(std::result::Result<(), String>),
    Access(std::result::Result<(Option<String>, Access), String>),
    People(std::result::Result<Vec<Person>, String>),
    Found(String, std::result::Result<Vec<Person>, String>),
    Admitted(String, Access, std::result::Result<Admitted, String>),
    Dismissed(String, std::result::Result<Room, String>),
}

fn stopped() -> String {
    "The live project's connection stopped: open the project again.".to_owned()
}

fn no_directory() -> String {
    "This project's backend cannot say who takes part: add people on its forge.".to_owned()
}

/// Where the exchanges with the backend stand, for the interface.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    /// One exchange is running: `fetch`, `publish`, `share` or `join`.
    pub running: Option<&'static str>,
    /// The last exchange failed: why, in words (offline, refused, …). The work is kept here.
    pub error: Option<String>,
    /// When the backend was last read and written (RFC 3339).
    pub fetched_at: Option<String>,
    pub published_at: Option<String>,
    /// Files changed both outside TeXCraft and live, where the live text was kept.
    pub conflicts: Vec<String>,
    /// The forge said what this person may do.
    pub access_known: bool,
    /// The last invitation or removal: what it did, or why it failed.
    pub invited: Option<Invited>,
}

/// How the last invitation or removal went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Invited {
    /// What it did, in words.
    Done(String),
    /// Invited: they accept on the forge before they have access (GitHub), in words.
    Asked(String),
    /// Why it failed, in words.
    Failed(String),
    /// The forge has no user named `login`: nothing changed. `service` names the forge.
    NoUser { login: String, service: String },
}

impl Invited {
    /// What happened, in words.
    pub fn message(&self) -> String {
        match self {
            Self::Done(m) | Self::Asked(m) | Self::Failed(m) => m.clone(),
            Self::NoUser { login, service } => format!("No user {login} on {service}."),
        }
    }

    pub fn failed(&self) -> bool {
        !matches!(self, Self::Done(_) | Self::Asked(_))
    }

    fn json(&self) -> Value {
        match self {
            Self::Done(m) => json!({"done": m}),
            Self::Asked(m) => json!({"done": m, "accept": true}),
            Self::Failed(e) => json!({"error": e}),
            Self::NoUser { login, service } => json!({"error": self.message(), "noUser": login, "service": service}),
        }
    }
}

/// A live project: its backend, and what this copy took in and gave.
pub(crate) struct Repo {
    /// The backend while no call runs; a call takes it and gives it back with its outcome.
    backend: Option<Box<dyn Backend>>,
    pending: Option<texcraft_forge::task::Pending<(Box<dyn Backend>, Done)>>,
    wake: texcraft_collab::Waker,
    queue: VecDeque<Job>,
    running: Option<&'static str>,
    pub(crate) room: Option<Room>,
    me: Member,
    members: Vec<Member>,
    access: Access,
    /// This person's name on the forge.
    login: Option<String>,
    /// Those who may write, as the forge last said.
    people: Vec<Person>,
    /// The last search for people: its words and what it found.
    found: Option<(String, Vec<Person>)>,
    describe: String,
    saved: Saved,
    /// The publish running: the state vector and count it publishes.
    publishing: Option<(Vec<u8>, u64)>,
    /// The first update, while sharing.
    sharing: Option<Vec<u8>>,
    want_publish: bool,
    want_fetch: bool,
    stale: u32,
    retry_at: Option<f64>,
    status: Status,
    /// The document as last written to disk (its state vector), and when.
    saved_doc: Option<(Vec<u8>, f64)>,
    /// A sign-in renewed by the backend's calls, to keep.
    renewed: Option<crate::cmd::forge::Renewed>,
    /// Opened online to see whether the project is live: when it is not, say nothing.
    quiet: bool,
}

impl std::fmt::Debug for Repo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Repo").field("room", &self.room).field("describe", &self.describe).field("status", &self.status).finish_non_exhaustive()
    }
}

/// Runs `job` on `backend`: what it did.
async fn run(backend: &mut dyn Backend, job: Job) -> Done {
    match job {
        Job::Fetch => Done::Fetched(backend.fetch().await),
        Job::Publish(p) => Done::Published(backend.publish(&p).await),
        Job::Create(c) => Done::Created(backend.create(&c.0, &c.1, &c.2).await),
        Job::Join(me) => Done::Joined(backend.join(&me).await),
        Job::Access => {
            let login = match backend.directory() {
                Some(d) => d.me().await.ok(),
                None => None,
            };
            Done::Access(backend.access().await.map(|a| (login, a)))
        }
        Job::People => Done::People(match backend.directory() {
            Some(d) => d.people().await,
            None => Err(no_directory()),
        }),
        Job::Search(q) => {
            let found = match backend.directory() {
                Some(d) => d.search(&q).await,
                None => Err(no_directory()),
            };
            Done::Found(q, found)
        }
        Job::Admit(login, access) => {
            let done = match backend.directory() {
                Some(d) => d.admit(&login, access).await,
                None => Err(no_directory()),
            };
            Done::Admitted(login, access, done)
        }
        Job::Dismiss(login) => {
            let dismissed = match backend.directory() {
                Some(d) => d.dismiss(&login).await,
                None => Err(no_directory()),
            };
            let done = match dismissed {
                Ok(()) => backend.rotate(&login).await,
                Err(e) => Err(e),
            };
            Done::Dismissed(login, done)
        }
    }
}

impl Repo {
    fn new(backend: Box<dyn Backend>, me: Member, wake: texcraft_collab::Waker) -> Result<Self> {
        let describe = backend.describe();
        Ok(Self {
            backend: Some(backend),
            pending: None,
            wake,
            queue: VecDeque::new(),
            running: None,
            room: None,
            me,
            members: Vec::new(),
            access: Access::Write,
            login: None,
            people: Vec::new(),
            found: None,
            describe,
            saved: Saved::default(),
            publishing: None,
            sharing: None,
            want_publish: false,
            want_fetch: false,
            stale: 0,
            retry_at: None,
            status: Status::default(),
            saved_doc: None,
            renewed: None,
            quiet: false,
        })
    }

    fn start(&mut self, job: Job, what: &'static str) {
        let Some(mut backend) = self.backend.take() else {
            self.status.error = Some(stopped());
            return;
        };
        let wake = self.wake.clone();
        let started = texcraft_forge::task::spawn(move || async move {
            let done = run(&mut *backend, job).await;
            wake();
            Ok((backend, done))
        });
        match started {
            Ok(pending) => {
                self.pending = Some(pending);
                self.running = Some(what);
            }
            Err(e) => self.status.error = Some(e),
        }
    }

    /// The running call's outcome, once it has one; its backend taken back.
    fn take_done(&mut self) -> Option<Done> {
        let outcome = self.pending.as_mut()?.poll()?;
        self.pending = None;
        match outcome {
            Ok((backend, done)) => {
                self.backend = Some(backend);
                Some(done)
            }
            Err(_) => {
                // The call stopped without an answer: its backend is gone with it.
                self.running = None;
                self.status.error = Some(stopped());
                None
            }
        }
    }

    fn failed(&mut self, why: String) {
        self.status.error = Some(why);
        self.retry_at = Some(now() + RETRY_AFTER);
    }
}

impl Session {
    /// Where live projects keep their documents (the user's data folder; never the project).
    pub fn set_live_store(&mut self, dir: PathBuf) {
        self.live_store = Some(LiveStore::Folder(dir));
    }

    /// Keeps live projects' documents in memory, for a shell that stores them itself (the
    /// browser, in IndexedDB): `kept`, as it stored them (each project's id, document and state),
    /// fills it; [`Session::take_live_kept`] gives what changed since.
    pub fn set_live_kept(&mut self, kept: Vec<(String, Vec<u8>, Vec<u8>)>) {
        let docs = kept.into_iter().map(|(id, doc, state)| (id, (doc, state))).collect();
        self.live_store = Some(LiveStore::Memory { docs, changed: Default::default() });
    }

    /// The live documents kept in memory that changed since last asked, for the shell to store.
    pub fn take_live_kept(&mut self) -> Vec<(String, Vec<u8>, Vec<u8>)> {
        let Some(LiveStore::Memory { docs, changed }) = &mut self.live_store else { return Vec::new() };
        std::mem::take(changed).into_iter().filter_map(|id| docs.get(&id).map(|(d, s)| (id, d.clone(), s.clone()))).collect()
    }

    /// The live project's id, when the project is live here.
    pub fn live_project_id(&self) -> Option<String> {
        self.repo.as_ref().and_then(|r| r.room.as_ref()).map(|r| r.project.clone())
    }

    /// Whether the project is live here (shared through its backend).
    pub fn live_project(&self) -> bool {
        self.repo.is_some()
    }

    fn live_member(&self) -> Result<Member> {
        let author = self.author.as_ref().filter(|a| !a.key.is_empty());
        let author = author.ok_or("Choose your name first (Settings › General).")?;
        Ok(Member { key: author.key.clone(), name: author.name.clone(), user: None })
    }

    fn live_wake(&self) -> texcraft_collab::Waker {
        self.live_waker.clone().unwrap_or_else(|| std::sync::Arc::new(|| {}))
    }

    /// Makes the project live through `backend`: its room, this person as first member, the
    /// document's first state; then a first checkpoint of the sources.
    pub fn live_share_with(&mut self, backend: Box<dyn Backend>) -> Result<()> {
        if self.repo.is_some() {
            return Err("The project is live already.".to_owned());
        }
        let me = self.live_member()?;
        self.doc_or_make()?;
        self.doc_take_local();
        let doc = self.doc.as_ref().ok_or("There is no shared document.")?;
        let project = new_project_id()?;
        let room = Room {
            format: texcraft_collab::backend::FORMAT,
            project: project.clone(),
            key: random_hex(32)?,
            relays: super::DEFAULT_RELAYS.iter().map(|r| (*r).to_owned()).collect(),
        };
        let first = Update { author: me.id(), seq: 1, bytes: doc.shared.snapshot(), sources: None };
        let sv = doc.shared.state_vector();
        let mut repo = Repo::new(backend, me.clone(), self.live_wake())?;
        repo.saved.project = project;
        repo.room = Some(room.clone());
        repo.sharing = Some(sv);
        repo.queue.push_back(Job::Access);
        repo.queue.push_back(Job::Create(Box::new((room, me, first))));
        self.repo = Some(repo);
        Ok(())
    }

    /// Opens the project live through `backend` when it is live there: from the document kept on
    /// this computer, or (the first time) from the backend's. Says whether it is.
    pub fn live_open_with(&mut self, mut backend: Box<dyn Backend>) -> Result<bool> {
        let Some(room) = backend.room_here() else { return Ok(false) };
        let me = self.live_member().unwrap_or(Member { key: String::new(), name: "Guest".to_owned(), user: None });
        let mut repo = Repo::new(backend, me, self.live_wake())?;
        repo.saved.project = room.project.clone();
        if let Some((kept, saved)) = self.load_kept(&room.project) {
            self.doc = Some(kept);
            repo.saved = saved;
        }
        repo.room = Some(room);
        repo.queue.push_back(Job::Access);
        repo.want_fetch = true;
        self.repo = Some(repo);
        Ok(true)
    }

    /// Opens the project live through `backend` when it does not know offline whether the
    /// project is live (the forge's web API, the browser): the first fetch says, and takes the
    /// document kept on this computer when there is one. A project that is not live there is
    /// said so ([`Session::live_status`]'s error) and closed.
    pub fn live_open_online(&mut self, backend: Box<dyn Backend>) -> Result<()> {
        if self.repo.is_some() {
            return Err("The project is live already.".to_owned());
        }
        let me = self.live_member().unwrap_or(Member { key: String::new(), name: "Guest".to_owned(), user: None });
        let mut repo = Repo::new(backend, me, self.live_wake())?;
        repo.queue.push_back(Job::Access);
        repo.want_fetch = true;
        self.repo = Some(repo);
        Ok(())
    }

    /// A project opened online only to see whether it is live: when it is not, nothing is said.
    pub(crate) fn live_quiet_if_not_live(&mut self, quiet: bool) {
        if let Some(repo) = &mut self.repo {
            repo.quiet = quiet;
        }
    }

    /// Whether this person may only watch the live project: the forge gives them read access,
    /// not write. Their own edits are refused; the others' still arrive.
    pub fn live_watching(&self) -> bool {
        self.repo.as_ref().is_some_and(|r| r.status.access_known && r.access != Access::Write)
    }

    /// Lets `login` (a forge user name) edit the project: added on the forge.
    pub fn live_invite(&mut self, login: &str, access: Access) -> Result<()> {
        let repo = self.repo.as_mut().ok_or("The project is not live: share it live first.")?;
        let login = login.trim().trim_start_matches('@');
        if login.is_empty() {
            return Err("Give the person's user name on the forge.".to_owned());
        }
        repo.status.invited = None;
        if access == Access::None {
            return Err("Give them access to edit or to view.".to_owned());
        }
        repo.queue.push_back(Job::Admit(login.to_owned(), access));
        Ok(())
    }

    /// Takes `login`'s access away on the forge, then moves the project to a new room key.
    pub fn live_remove(&mut self, login: &str) -> Result<()> {
        let repo = self.repo.as_mut().ok_or("The project is not live.")?;
        let login = login.trim().trim_start_matches('@');
        if repo.login.as_deref() == Some(login) {
            return Err("You cannot remove yourself: leave the project on its forge instead.".to_owned());
        }
        repo.status.invited = None;
        repo.queue.push_back(Job::Dismiss(login.to_owned()));
        Ok(())
    }

    /// Asks the forge again who may edit, and searches its users for `query` when given.
    pub fn live_ask_people(&mut self, query: Option<&str>) {
        if let Some(repo) = &mut self.repo {
            match query.map(str::trim).filter(|q| !q.is_empty()) {
                Some(q) => repo.queue.push_back(Job::Search(q.to_owned())),
                None => repo.queue.push_back(Job::People),
            }
        }
    }

    /// How the last invitation or removal went, once the forge answered.
    pub fn live_invited(&self) -> Option<&Invited> {
        self.repo.as_ref().and_then(|r| r.status.invited.as_ref())
    }

    /// Those who may edit, as the forge last said; the last search and what it found.
    pub(crate) fn live_people_json(&self, search: Option<&str>) -> Value {
        let Some(repo) = &self.repo else { return json!({}) };
        let here: Vec<&str> = repo.people.iter().map(|p| p.login.as_str()).chain(repo.login.as_deref()).collect();
        let person = |p: &Person| {
            let access = p.access.map(|a| if a == Access::Write { "edit" } else { "view" });
            json!({"login": p.login, "name": p.name, "access": access})
        };
        json!({
            "me": repo.login,
            "people": repo.people.iter().map(person).collect::<Vec<_>>(),
            "search": repo.found.as_ref().map(|(q, found)| json!({"query": q, "found": found.iter().map(person).collect::<Vec<_>>()})),
            "invited": repo.status.invited.as_ref().map(Invited::json),
            // People remembered from this forge, not in the project: to invite again.
            "previous": self.previous_collaborators(&super::collaborators::host(&repo.describe), &here, search),
        })
    }

    /// Asks for a checkpoint: the sources and this copy's updates published (the committer's
    /// job; others' edits reach it through the session).
    pub fn live_checkpoint_soon(&mut self) {
        if let Some(repo) = &mut self.repo {
            repo.want_publish = true;
        }
    }

    /// Reads the backend again now.
    pub fn live_fetch(&mut self) {
        if let Some(repo) = &mut self.repo {
            repo.want_fetch = true;
        }
    }

    /// Whether the live project is talking to its backend, or has more to ask it.
    pub fn live_repo_busy(&self) -> bool {
        self.repo.as_ref().is_some_and(|r| r.running.is_some() || !r.queue.is_empty())
    }

    /// Where the exchanges with the backend stand.
    pub fn live_repo_status(&self) -> Option<&Status> {
        self.repo.as_ref().map(|r| &r.status)
    }

    /// Waits until the backend has nothing left to do, or `seconds` pass (tests, the command
    /// line, and closing). Says whether it is idle.
    pub fn live_repo_wait(&mut self, seconds: f64) -> bool {
        let until = now() + seconds;
        loop {
            self.repo_step();
            let Some(repo) = &self.repo else { return true };
            let idle = repo.running.is_none() && repo.queue.is_empty() && !repo.want_fetch && !(repo.want_publish && self.live_is_committer());
            if idle || repo.status.error.is_some() && repo.running.is_none() {
                return idle;
            }
            // A browser cannot wait: its calls end on the page's event loop, between frames.
            if cfg!(target_arch = "wasm32") || now() >= until {
                return false;
            }
            #[cfg(not(target_arch = "wasm32"))]
            if self.repo.as_ref().is_some_and(|r| r.running.is_some()) {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
    }

    /// Takes the backend's outcomes and starts what is wanted next. Says whether anything came.
    pub(crate) fn repo_step(&mut self) -> bool {
        let mut came = false;
        loop {
            let Some(repo) = &mut self.repo else { return came };
            let Some(done) = repo.take_done() else { break };
            came = true;
            self.repo_done(done);
        }
        if let Some(slot) = self.repo.as_ref().and_then(|r| r.renewed.clone()) {
            self.keep_renewed(&slot);
        }
        let committer = self.live_is_committer();
        let Some(repo) = &mut self.repo else { return came };
        if repo.running.is_some() {
            return came;
        }
        if let Some(mut job) = repo.queue.pop_front() {
            // The member as the directory named them, when it answered first.
            if let Job::Create(c) = &mut job {
                c.1 = repo.me.clone();
            }
            let what = match &job {
                Job::Create(_) => "share",
                Job::Join(_) => "join",
                Job::Access => "access",
                Job::People | Job::Search(_) => "people",
                Job::Admit(..) => "invite",
                Job::Dismiss(_) => "remove",
                Job::Fetch => "fetch",
                Job::Publish(_) => "publish",
            };
            repo.start(job, what);
            return came;
        }
        if repo.retry_at.is_some_and(|t| now() < t) {
            return came;
        }
        if repo.want_fetch {
            repo.want_fetch = false;
            repo.start(Job::Fetch, "fetch");
        } else if repo.want_publish && committer && repo.sharing.is_none() {
            repo.want_publish = false;
            match self.prepare_publish() {
                Ok(Some(p)) => {
                    if let Some(repo) = &mut self.repo {
                        repo.start(Job::Publish(Box::new(p)), "publish");
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    if let Some(repo) = &mut self.repo {
                        repo.status.error = Some(e);
                    }
                }
            }
        }
        came
    }

    fn repo_done(&mut self, done: Done) {
        if let Some(repo) = &mut self.repo {
            repo.running = None;
        }
        let stamp = chrono::Utc::now().to_rfc3339();
        match done {
            Done::Created(Ok(())) => {
                if let Some(repo) = &mut self.repo {
                    repo.saved.seq = 1;
                    repo.saved.applied.push((repo.me.id(), 1));
                    repo.saved.published = repo.sharing.take().map(|sv| b64(&sv)).unwrap_or_default();
                    repo.status.error = None;
                    // The sources' first checkpoint, over the backend's state as it is now.
                    repo.want_fetch = true;
                    repo.want_publish = true;
                }
                self.save_kept();
            }
            Done::Created(Err(e)) => {
                // Not live after all.
                self.repo = None;
                self.live_failed_share = Some(e);
            }
            Done::Access(r) => {
                if let Some(repo) = &mut self.repo {
                    match r {
                        Ok((login, access)) => {
                            if access == Access::None {
                                let name = login.as_deref().map(|l| format!(" (your user name there: {l})")).unwrap_or_default();
                                repo.status.error = Some(format!("This project is private and you are not on it: ask its owner to add you{name}."));
                            }
                            repo.access = access;
                            if login.is_some() {
                                repo.me.user = login.clone();
                            }
                            repo.login = login;
                            repo.status.access_known = true;
                        }
                        Err(e) => log::warn!("live project: access not known: {e}"),
                    }
                }
            }
            Done::People(r) => {
                let mut met = Vec::new();
                if let Some(repo) = &mut self.repo {
                    match r {
                        Ok(people) => {
                            let forge = super::collaborators::host(&repo.describe);
                            met = people
                                .iter()
                                .filter(|p| repo.login.as_deref().is_none_or(|me| !me.eq_ignore_ascii_case(&p.login)))
                                .map(|p| Collaborator { forge: forge.clone(), login: p.login.clone(), name: p.name.clone() })
                                .collect();
                            repo.people = people;
                        }
                        Err(e) => log::info!("live project: the people are not known: {e}"),
                    }
                }
                // Remembered, the oldest last, to offer when inviting to another project.
                for who in met.into_iter().rev() {
                    self.remember_collaborator(who);
                }
            }
            Done::Found(q, r) => {
                if let Some(repo) = &mut self.repo {
                    repo.found = Some((q, r.unwrap_or_default()));
                }
            }
            Done::Admitted(login, access, r) => {
                if let (Ok(Admitted::Member | Admitted::Invited | Admitted::Already), Some(repo)) = (&r, &self.repo) {
                    let known = |p: &Person| p.login.eq_ignore_ascii_case(&login);
                    let name =
                        repo.people.iter().chain(repo.found.iter().flat_map(|(_, f)| f.iter())).find(|p| known(p)).and_then(|p| p.name.clone());
                    let who = Collaborator { forge: super::collaborators::host(&repo.describe), login: login.clone(), name };
                    self.remember_collaborator(who);
                }
                if let Some(repo) = &mut self.repo {
                    repo.status.invited = Some(match r {
                        // Added, or there already and given this access (Change Access).
                        Ok(Admitted::Member | Admitted::Already) if access == Access::Write => {
                            Invited::Done(format!("{login} can now edit the project."))
                        }
                        Ok(Admitted::Member | Admitted::Already) => Invited::Done(format!("{login} can now view the project.")),
                        Ok(Admitted::Invited) => {
                            Invited::Asked(format!("{login} is invited: they accept the invitation on the forge, then open the link."))
                        }
                        Ok(Admitted::NoUser { service }) => Invited::NoUser { login, service },
                        Err(e) => Invited::Failed(format!("{login} could not be added: {e}")),
                    });
                    repo.queue.push_back(Job::People);
                }
            }
            Done::Dismissed(login, r) => {
                if let Some(repo) = &mut self.repo {
                    match r {
                        Ok(room) => {
                            repo.room = Some(room);
                            repo.status.invited =
                                Some(Invited::Done(format!("{login} no longer takes part. They keep the copy they already had, as with any clone.")));
                        }
                        Err(e) => repo.status.invited = Some(Invited::Failed(format!("{login} could not be removed: {e}"))),
                    }
                    repo.queue.push_back(Job::People);
                }
            }
            Done::Joined(r) => {
                if let (Err(e), Some(repo)) = (r, &mut self.repo) {
                    repo.status.error = Some(e);
                }
            }
            Done::Fetched(Ok(state)) => {
                if let Some(repo) = &mut self.repo {
                    repo.status.fetched_at = Some(stamp);
                    repo.status.error = None;
                    repo.retry_at = None;
                }
                if let Err(e) = self.take_fetched(state)
                    && let Some(repo) = &mut self.repo
                {
                    repo.status.error = Some(e);
                }
                self.save_kept();
            }
            Done::Fetched(Err(_)) if self.repo.as_ref().is_some_and(|r| r.quiet && r.room.is_none()) => {
                // Only looking whether the project is live, and the forge could not say.
                self.repo = None;
            }
            Done::Fetched(Err(e)) => {
                if let Some(repo) = &mut self.repo {
                    repo.failed(format!("The project's repository could not be reached ({e}). Your work is kept here."));
                }
            }
            Done::Published(Ok(Published::Done { version })) => {
                if let Some(repo) = &mut self.repo {
                    if let Some((sv, seq)) = repo.publishing.take() {
                        repo.saved.seq = seq;
                        repo.saved.published = b64(&sv);
                        let me = repo.me.id();
                        repo.saved.applied.push((me, seq));
                    }
                    repo.saved.version = version;
                    repo.status.published_at = Some(stamp);
                    repo.status.error = None;
                    repo.stale = 0;
                    repo.retry_at = None;
                }
                self.save_kept();
            }
            Done::Published(Ok(Published::Stale)) => {
                if let Some(repo) = &mut self.repo {
                    repo.publishing = None;
                    repo.stale += 1;
                    if repo.stale <= STALE_TRIES {
                        repo.want_fetch = true;
                        repo.want_publish = true;
                    } else {
                        repo.stale = 0;
                        repo.failed("Others kept publishing at the same time: trying again later. Your work is kept here.".to_owned());
                        repo.want_publish = true;
                    }
                }
            }
            Done::Published(Err(e)) => {
                if let Some(repo) = &mut self.repo {
                    repo.publishing = None;
                    repo.want_publish = true;
                    repo.failed(format!("The checkpoint could not be published ({e}). It is kept here and sent when the repository can be reached."));
                }
            }
        }
    }

    /// Takes in what a fetch found: the others' updates, commits made outside TeXCraft.
    fn take_fetched(&mut self, state: Fetched) -> Result<()> {
        let Some(room) = state.room else {
            if self.repo.as_ref().is_some_and(|r| r.room.is_none()) {
                // Opened online, and not live there.
                let quiet = self.repo.as_ref().is_some_and(|r| r.quiet);
                self.repo = None;
                if !quiet {
                    self.live_failed_share = Some("This project is not shared live yet: share it live first.".to_owned());
                }
                return Ok(());
            }
            return Err("The project is no longer live in its repository.".to_owned());
        };
        // Opened online: the document kept on this computer, if this copy took part before.
        if self.doc.is_none()
            && self.repo.as_ref().is_some_and(|r| r.room.is_none())
            && let Some((kept, saved)) = self.load_kept(&room.project)
        {
            self.doc = Some(kept);
            if let Some(repo) = &mut self.repo {
                repo.saved = saved;
            }
        }
        if room.format > texcraft_collab::backend::FORMAT {
            return Err("This project was shared live by a newer TeXCraft: update TeXCraft to take part.".to_owned());
        }
        let Some(repo) = &mut self.repo else { return Ok(()) };
        if repo.saved.project != room.project {
            repo.saved = Saved { project: room.project.clone(), ..Saved::default() };
        }
        repo.room = Some(room);
        repo.members = state.members.clone();
        let fresh = self.doc.is_none();
        if fresh {
            // The first time: the backend's document is the truth, never the files.
            let mut kept = Kept::empty()?;
            for u in &state.updates {
                kept.shared.apply(&u.bytes).map_err(|e| e.to_string())?;
            }
            let sv = kept.shared.state_vector();
            self.doc = Some(kept);
            self.doc_to_project()?;
            if let Some(repo) = &mut self.repo {
                repo.saved.applied = state.updates.iter().map(|u| (u.author.clone(), u.seq)).collect();
                repo.saved.published = b64(&sv);
            }
        } else {
            // What arrived from the session's own edits first, so nothing typed is taken for
            // the others'.
            for update in self.doc_take_local() {
                self.live_forward(&update);
            }
            for u in &state.updates {
                let key = (u.author.clone(), u.seq);
                let applied = self.repo.as_ref().is_some_and(|r| r.saved.applied.contains(&key));
                if applied {
                    continue;
                }
                if let Err(e) = self.doc_apply(&u.bytes) {
                    log::warn!("live project: an update could not be applied: {e}");
                    continue;
                }
                self.live_forward(&u.bytes);
                if let Some(repo) = &mut self.repo {
                    repo.saved.applied.push(key);
                }
            }
        }
        if let Some(o) = state.outside {
            let taken = self.repo.as_ref().and_then(|r| r.saved.outside.clone());
            if taken.as_deref() != Some(o.id.as_str()) {
                let conflicts = self.take_outside(&o);
                if let Some(repo) = &mut self.repo {
                    repo.saved.outside = Some(o.id.clone());
                    repo.status.conflicts = conflicts;
                    // The merged text goes back as a checkpoint, so the outside commit is in
                    // the history it publishes.
                    repo.want_publish = true;
                }
            }
        }
        let Some(repo) = &mut self.repo else { return Ok(()) };
        repo.saved.version = state.version;
        let member = !repo.me.key.is_empty() && repo.members.iter().any(|m| m.key == repo.me.key);
        if !member && !repo.me.key.is_empty() && repo.access == Access::Write {
            let me = repo.me.clone();
            repo.queue.push_back(Job::Join(Box::new(me)));
        }
        Ok(())
    }

    /// Merges commits made outside TeXCraft into the project, three-way against the sources
    /// before them; the edits reach the document as this copy's. Returns the files changed on
    /// both sides that could not be merged (the live text is kept).
    fn take_outside(&mut self, o: &Outside) -> Vec<String> {
        let mut conflicts = Vec::new();
        let get = |files: &[(String, Vec<u8>)], path: &str| files.iter().find(|(p, _)| p == path).map(|(_, b)| b.clone());
        let mut paths: Vec<&String> = o.before.iter().chain(o.after.iter()).map(|(p, _)| p).collect();
        paths.sort();
        paths.dedup();
        for path in paths {
            let Ok(p) = ProjectPath::new(path) else { continue };
            let (base, theirs) = (get(&o.before, path), get(&o.after, path));
            if base == theirs {
                continue;
            }
            let ours = self.project.get(&p).map(|c| c.as_bytes().to_vec());
            let outcome: std::result::Result<(), String> = match (&base, &theirs, &ours) {
                // Changed outside only: take theirs.
                (_, Some(t), Some(o)) if Some(o) == base.as_ref() || o == t => self.put_outside(&p, t),
                (None, Some(t), None) => self.put_outside(&p, t),
                (Some(b), None, Some(o)) if o == b => self.project.remove(&p).map(|_| self.touch()).map_err(|e| e.to_string()),
                (Some(_), None, None) => Ok(()),
                (Some(b), Some(t), Some(o)) => match texcraft_forge::merge::merge3(b, o, t) {
                    Some(merged) => self.put_outside(&p, &merged),
                    None => Err(String::new()),
                },
                _ => Err(String::new()),
            };
            if let Err(e) = outcome {
                if !e.is_empty() {
                    log::warn!("live project: {path}: {e}");
                }
                // A text file goes to the conflict view, passage by passage; the live text stays
                // until it is settled.
                let text = |b: &Option<Vec<u8>>| b.as_ref().and_then(|b| String::from_utf8(b.clone()).ok());
                if matches!(self.project.get(&p), Some(Contents::Text(_))) && (theirs.is_none() || text(&theirs).is_some()) {
                    self.live_conflict(&p, text(&base), text(&theirs));
                }
                conflicts.push(path.clone());
            }
        }
        conflicts
    }

    fn put_outside(&mut self, p: &ProjectPath, bytes: &[u8]) -> Result<()> {
        let contents = match std::str::from_utf8(bytes) {
            Ok(t) if !t.contains('\0') => Contents::Text(t.to_owned()),
            _ => Contents::Binary(bytes.to_vec()),
        };
        match (self.project.get(p).is_some(), contents) {
            (true, Contents::Text(t)) => self.write_text(p, t, Origin::External),
            (true, c) => {
                self.project.set(p, c).map_err(|e| e.to_string())?;
                self.touch();
                Ok(())
            }
            (false, c) => {
                self.project.add(p.clone(), c).map_err(|e| e.to_string())?;
                self.touch();
                Ok(())
            }
        }
    }

    /// The checkpoint to publish now, if there is a document and a room.
    fn prepare_publish(&mut self) -> Result<Option<Publish>> {
        for update in self.doc_take_local() {
            self.live_forward(&update);
        }
        let snapshot = crate::cmd::history_snapshot(self)?;
        let main = self.project.main().map(|m| m.as_str().to_owned());
        let mut names = self.live_names();
        let Some(repo) = &mut self.repo else { return Ok(None) };
        if repo.me.key.is_empty() {
            return Err("Choose your name first (Settings › General).".to_owned());
        }
        if repo.access != Access::Write {
            return Ok(None);
        }
        let Some(doc) = &self.doc else { return Ok(None) };
        let published = unb64(&repo.saved.published);
        let bytes = doc.shared.missing(&published).map_err(|e| e.to_string())?;
        let seq = repo.saved.seq + 1;
        names.insert(0, repo.me.name.clone());
        names.dedup();
        let message = match names.as_slice() {
            [one] => format!("Edited by {one} in TeXCraft"),
            [rest @ .., last] => format!("Edited live by {} and {last} in TeXCraft", rest.join(", ")),
            [] => "Edited in TeXCraft".to_owned(),
        };
        repo.publishing = Some((doc.shared.state_vector(), seq));
        Ok(Some(Publish {
            author: repo.me.clone(),
            update: Update { author: repo.me.id(), seq, bytes, sources: None },
            sources: Sources { files: snapshot.files, main, owned_dirs: snapshot.owned_dirs },
            message,
            version: repo.saved.version.clone(),
        }))
    }

    /// The document kept for project `id`, and what was kept beside it.
    fn load_kept(&self, id: &str) -> Option<(Kept, Saved)> {
        let (state, saved) = self.live_store.as_ref()?.read(id)?;
        let saved: Saved = serde_json::from_slice(&saved).ok()?;
        let kept = Kept::load(&state).ok()?;
        Some((kept, saved))
    }

    /// Writes the document and what is kept beside it (after a change, at most every second).
    pub(crate) fn doc_save_soon(&mut self) {
        let Some(repo) = &self.repo else { return };
        let Some(doc) = &self.doc else { return };
        let sv = doc.shared.state_vector();
        let t = now();
        match &repo.saved_doc {
            Some((last, at)) if *last == sv || t - at < SAVE_EVERY => {}
            _ => self.save_kept(),
        }
    }

    fn save_kept(&mut self) {
        let Some(repo) = &self.repo else { return };
        let Some(doc) = &self.doc else { return };
        let Some(store) = &mut self.live_store else { return };
        let saved = serde_json::to_vec_pretty(&repo.saved).unwrap_or_default();
        let sv = doc.shared.state_vector();
        if let Err(e) = store.write(&repo.saved.project, doc.shared.snapshot(), saved) {
            log::warn!("live project: the document could not be kept: {e}");
            return;
        }
        if let Some(repo) = &mut self.repo {
            repo.saved_doc = Some((sv, now()));
        }
    }

    /// What `live.status` answers.
    pub(crate) fn live_repo_json(&self) -> Value {
        let Some(repo) = &self.repo else {
            return json!({"live": false, "error": self.live_failed_share});
        };
        json!({
            "live": true,
            "project": repo.room.as_ref().map(|r| r.project.clone()),
            "where": repo.describe,
            "relays": self.live_relays(),
            "me": repo.me.name,
            "members": repo.members.iter().map(|m| json!({"name": m.name, "id": m.id(), "user": m.user})).collect::<Vec<_>>(),
            "running": repo.running,
            "error": repo.status.error,
            "fetchedAt": repo.status.fetched_at,
            "publishedAt": repo.status.published_at,
            "conflicts": repo.status.conflicts,
            "published": repo.saved.seq,
            "committer": self.live_is_committer(),
            "access": match repo.access { Access::Write => "write", Access::Read => "read", Access::None => "none" },
            "watching": self.live_watching(),
            "login": repo.login,
        })
    }

    /// The live project's thread keeps the sign-in it renews here (desktop).
    pub(crate) fn live_keep_renewed(&mut self, slot: crate::cmd::forge::Renewed) {
        if let Some(repo) = &mut self.repo {
            repo.renewed = Some(slot);
        }
    }
}

/// A new project id: a random UUID (version 4).
fn new_project_id() -> Result<String> {
    let h = random_hex(16)?;
    Ok(format!("{}-{}-4{}-{}-{}", &h[0..8], &h[8..12], &h[13..16], &h[16..20], &h[20..32]))
}

fn random_hex(len: usize) -> Result<String> {
    let mut bytes = vec![0u8; len];
    getrandom::fill(&mut bytes).map_err(|e| format!("no random source: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
