//! A live project's backend in its git repository (docs/collaboration.md §5.5, §5.9): the
//! project's folder is a clone of the primary repository on a forge, and beside the sources'
//! branch an orphan branch, `texcraft-live`, holds
//! - `room.json`: the room ([`Room`]);
//! - `members/<id>.json`: one per person who may edit ([`Member`]);
//! - `updates/<id>/<seq>.bin`: the updates of the shared document each person published, with
//!   `updates/<id>/<seq>.json` naming the sources' commit published with it.
//!
//! Each person writes only their own files, so two pushes of the live branch never touch the same
//! file; a push refused because the branch moved is answered [`Published::Stale`], and the
//! caller fetches, takes the others' updates in and publishes again.
//!
//! The sources' branch stays ordinary history. A checkpoint commits the sources on it: on top of
//! the remote's commit when this copy is behind it, or as a merge commit of both when the two went
//! apart (the merged text is the shared document's, so the merge has no conflict). Commits that
//! no update names were made outside TeXCraft; [`State::outside`] gives them to the caller to
//! merge in.

use std::path::PathBuf;

use crate::backend::{Access, Backend, Directory, Member, Outside, Publish, Published, Result, Room, State, Update};
use serde::{Deserialize, Serialize};
use texcraft_gitwire::{Http, Remote};
use texcraft_history::{History, Snapshot};

/// The live branch's name.
pub const LIVE_BRANCH: &str = "texcraft-live";

/// How the repository's remote is reached.
pub enum Wire {
    /// Git's smart HTTP protocol over the clients this makes (`texcraft-gitwire`), one per
    /// exchange.
    Http(std::sync::Arc<dyn Fn() -> Box<dyn Http> + Send + Sync>),
    /// Git's own command line (a remote over SSH).
    System,
}

/// The record beside each update: the sources' commit published with it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Record {
    #[serde(default)]
    sources: Option<String>,
    #[serde(default)]
    time: Option<String>,
}

/// The credentials for the remote, asked for before each exchange with it (a sign-in's token
/// may have to be renewed): none for a public repository read without any.
pub type Credentials = Box<dyn FnMut() -> Result<Option<texcraft_gitwire::Credentials>> + Send>;

/// A live project's backend in the git repository its folder is a clone of.
pub struct Git {
    dir: PathBuf,
    /// The remote's HTTPS address (or SSH, with [`Wire::System`]).
    url: String,
    credentials: Credentials,
    wire: Wire,
    /// The remote's name in the clone (`origin`): its branches are tracked as
    /// `refs/remotes/<name>/<branch>`.
    remote_name: String,
    /// The sources' branch on the remote (`main`).
    branch: String,
    access: Access,
    directory: Option<Box<dyn Directory>>,
}

impl std::fmt::Debug for Git {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Git").field("dir", &self.dir).field("url", &self.url).field("branch", &self.branch).finish_non_exhaustive()
    }
}

fn json<T: Serialize>(value: &T) -> Vec<u8> {
    let mut v = serde_json::to_vec_pretty(value).unwrap_or_default();
    v.push(b'\n');
    v
}

impl Git {
    /// The backend of the project in folder `dir`, a clone whose remote `remote_name` is at
    /// `url` and whose sources are on its branch `branch`.
    pub fn new(dir: impl Into<PathBuf>, url: &str, credentials: Credentials, wire: Wire, remote_name: &str, branch: &str) -> Self {
        Self {
            dir: dir.into(),
            url: url.to_owned(),
            credentials,
            wire,
            remote_name: remote_name.to_owned(),
            branch: branch.to_owned(),
            access: Access::Write,
            directory: None,
        }
    }

    /// Who may take part, as the forge says: one's access is asked of it.
    pub fn with_directory(mut self, directory: Box<dyn Directory>) -> Self {
        self.directory = Some(directory);
        self
    }

    /// The remote with fresh credentials, for one operation's exchanges.
    fn remote(&mut self) -> Result<Remote> {
        let credentials = match self.wire {
            Wire::System => None,
            Wire::Http(_) => (self.credentials)()?,
        };
        Ok(Remote::new(&self.url, credentials))
    }

    /// What the forge says this person may do (written access until told otherwise).
    pub fn with_access(mut self, access: Access) -> Self {
        self.access = access;
        self
    }

    fn history(&self) -> Result<History> {
        History::find(&self.dir)?.ok_or_else(|| format!("{} is not in a git repository.", self.dir.display()))
    }

    fn tracking(&self, branch: &str) -> String {
        format!("refs/remotes/{}/{branch}", self.remote_name)
    }

    /// Fetches the remote's `branch`; its commit, none when the remote has no such branch.
    fn fetch_branch(&self, remote: &Remote, h: &History, branch: &str) -> Result<Option<String>> {
        let reference = format!("refs/heads/{branch}");
        let tracking = self.tracking(branch);
        let tips: Vec<String> = [h.ref_id(&reference)?, h.ref_id(&tracking)?].into_iter().flatten().collect();
        let fetched = match &self.wire {
            Wire::Http(http) => texcraft_gitwire::fetch(&*http(), remote, h.git_dir(), &reference, &tips),
            Wire::System => texcraft_gitwire::system::fetch(h.git_dir(), &self.url, &reference, &tips),
        }
        .map_err(|e| e.to_string())?;
        if let Some(tip) = &fetched.tip {
            h.set_ref(&tracking, tip, "texcraft: fetch")?;
        }
        Ok(fetched.tip)
    }

    /// Pushes `commit` to the remote's `branch`; false when the remote moved on meanwhile.
    fn push_branch(&self, remote: &Remote, h: &History, commit: &str, branch: &str) -> Result<bool> {
        let reference = format!("refs/heads/{branch}");
        let pushed = match &self.wire {
            Wire::Http(http) => texcraft_gitwire::push(&*http(), remote, h.git_dir(), commit, &reference, false),
            Wire::System => texcraft_gitwire::system::push(h.git_dir(), &self.url, commit, &reference),
        };
        match pushed {
            Ok(_) => {
                h.set_ref(&self.tracking(branch), commit, "texcraft: push")?;
                Ok(true)
            }
            Err(texcraft_gitwire::Error::NotFastForward { .. }) => Ok(false),
            // git's command line says it in words.
            Err(e) if e.to_string().contains("non-fast-forward") || e.to_string().contains("fetch first") => Ok(false),
            Err(e) => Err(e.to_string()),
        }
    }

    /// What this copy last saw of the remote: the version a publish is checked against.
    fn version(&self, h: &History) -> Result<Option<String>> {
        let s = h.ref_id(&self.tracking(&self.branch))?.unwrap_or_else(|| "-".to_owned());
        let l = h.ref_id(&self.tracking(LIVE_BRANCH))?.unwrap_or_else(|| "-".to_owned());
        Ok(Some(format!("{s}:{l}")))
    }

    /// The room, members and updates at commit `live` of the live branch.
    fn read_live(h: &History, live: &str) -> Result<(Option<Room>, Vec<Member>, Vec<Update>)> {
        let mut room = None;
        let mut members = Vec::new();
        let mut bins = std::collections::BTreeMap::new();
        let mut records = std::collections::BTreeMap::new();
        for (path, bytes) in h.tree_files(live)? {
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
        if let Some(r) = &room
            && r.format > crate::backend::FORMAT
        {
            return Err("This project was shared live by a newer TeXCraft: update TeXCraft to open it live.".to_owned());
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

    /// The sources' commits made outside TeXCraft: `head` when no update names it, with the
    /// sources at the newest named commit before it.
    fn outside(h: &History, head: &str, named: &[String]) -> Result<Option<Outside>> {
        if named.iter().any(|n| n == head) {
            return Ok(None);
        }
        let mut bases: Vec<&String> = Vec::new();
        for n in named {
            if !bases.contains(&n) && h.is_ancestor(n, head).unwrap_or(false) {
                bases.push(n);
            }
        }
        // The newest: no other base comes after it.
        let base = bases.iter().find(|b| !bases.iter().any(|o| o != *b && h.is_ancestor(b, o).unwrap_or(false)));
        let Some(base) = base else { return Ok(None) };
        Ok(Some(Outside { id: head.to_owned(), before: h.files_at(base)?, after: h.files_at(head)? }))
    }

    /// Commits `files` on the live branch over its last fetched commit, as `message`.
    fn commit_live(&self, h: &History, add: Vec<(String, Vec<u8>)>, message: &str) -> Result<String> {
        self.commit_live_less(h, add, &[], message)
    }

    /// As [`Git::commit_live`], without the files `remove`.
    fn commit_live_less(&self, h: &History, add: Vec<(String, Vec<u8>)>, remove: &[String], message: &str) -> Result<String> {
        let base = h.ref_id(&self.tracking(LIVE_BRANCH))?;
        let mut files = match &base {
            Some(b) => h.tree_files(b)?,
            None => Vec::new(),
        };
        files.retain(|(p, _)| !remove.contains(p));
        for (path, bytes) in add {
            files.retain(|(p, _)| *p != path);
            files.push((path, bytes));
        }
        let parents: Vec<String> = base.into_iter().collect();
        h.commit_files(&format!("refs/heads/{LIVE_BRANCH}"), &files, &parents, message, chrono::Utc::now())
    }

    /// The sources committed for a checkpoint, over what the remote has: the new commit's id (or
    /// HEAD's, when nothing changed).
    fn commit_sources(&self, h: &History, p: &Publish) -> Result<String> {
        let snapshot = Snapshot { files: p.sources.files.clone(), owned_dirs: p.sources.owned_dirs.clone() };
        let remote = h.ref_id(&self.tracking(&self.branch))?;
        let head = h.head()?;
        let now = chrono::Utc::now();
        let person = texcraft_history::Person::new(p.author.name.clone(), String::new());
        let commit = |h: &History| -> Result<Option<String>> { h.commit(&snapshot, &p.message, Some(&person), now) };
        let made = match (&head, &remote) {
            (_, None) => commit(h)?,
            (Some(head), Some(remote)) if head == remote || h.is_ancestor(remote, head)? => commit(h)?,
            (None, Some(remote)) => {
                h.move_head(remote, "texcraft: up to the remote")?;
                commit(h)?
            }
            (Some(head), Some(remote)) if h.is_ancestor(head, remote)? => {
                h.move_head(remote, "texcraft: up to the remote")?;
                commit(h)?
            }
            (Some(_), Some(remote)) => Some(h.commit_merge(&snapshot, remote, &p.message, Some(&person), now)?),
        };
        match made.or(h.head()?) {
            Some(id) => Ok(id),
            None => Err("There is nothing to commit in the project yet.".to_owned()),
        }
    }
}

impl Backend for Git {
    fn access(&mut self) -> Result<Access> {
        if let Some(d) = &mut self.directory {
            self.access = d.access()?;
        }
        Ok(self.access)
    }

    fn directory(&mut self) -> Option<&mut dyn Directory> {
        match &mut self.directory {
            Some(d) => Some(d.as_mut()),
            None => None,
        }
    }

    fn rotate(&mut self, gone: &str) -> Result<Room> {
        let h = self.history()?;
        let remote = self.remote()?;
        for _ in 0..3 {
            let Some(live) = self.fetch_branch(&remote, &h, LIVE_BRANCH)? else { return Err("The project is not live.".to_owned()) };
            let (room, members, _) = Self::read_live(&h, &live)?;
            let mut room = room.ok_or("The project's live branch has no room.")?;
            room.key = crate::backend::new_key()?;
            let remove: Vec<String> =
                members.iter().filter(|m| m.user.as_deref() == Some(gone)).map(|m| format!("members/{}.json", m.id())).collect();
            let commit = self.commit_live_less(&h, vec![("room.json".to_owned(), json(&room))], &remove, &format!("{gone} no longer takes part"))?;
            if self.push_branch(&remote, &h, &commit, LIVE_BRANCH)? {
                return Ok(room);
            }
        }
        Err("The live branch kept moving: try again.".to_owned())
    }

    fn room_here(&mut self) -> Option<Room> {
        let h = self.history().ok()?;
        let live = h.ref_id(&self.tracking(LIVE_BRANCH)).ok().flatten()?;
        Self::read_live(&h, &live).ok()?.0
    }

    fn fetch(&mut self) -> Result<State> {
        let h = self.history()?;
        let remote = self.remote()?;
        let live = self.fetch_branch(&remote, &h, LIVE_BRANCH)?;
        let sources = self.fetch_branch(&remote, &h, &self.branch)?;
        let version = self.version(&h)?;
        let Some(live) = live else { return Ok(State { version, ..State::default() }) };
        let (room, members, updates) = Self::read_live(&h, &live)?;
        let named: Vec<String> = updates.iter().filter_map(|u| u.sources.clone()).collect();
        let outside = match &sources {
            Some(head) => Self::outside(&h, head, &named)?,
            None => None,
        };
        Ok(State { room, members, updates, outside, version })
    }

    fn create(&mut self, room: &Room, me: &Member, first: &Update) -> Result<()> {
        let h = self.history()?;
        let remote = self.remote()?;
        if self.fetch_branch(&remote, &h, LIVE_BRANCH)?.is_some() {
            return Err("The project is live already: open it again to take part.".to_owned());
        }
        let id = me.id();
        let record = Record { sources: h.head()?, time: Some(chrono::Utc::now().to_rfc3339()) };
        let files = vec![
            ("room.json".to_owned(), json(room)),
            (format!("members/{id}.json"), json(me)),
            (format!("updates/{id}/{}.bin", first.seq), first.bytes.clone()),
            (format!("updates/{id}/{}.json", first.seq), json(&record)),
        ];
        let commit = self.commit_live(&h, files, &format!("Shared live by {}", me.name))?;
        if !self.push_branch(&remote, &h, &commit, LIVE_BRANCH)? {
            return Err("Someone shared the project live at the same time: open it again to take part.".to_owned());
        }
        Ok(())
    }

    fn join(&mut self, me: &Member) -> Result<()> {
        if self.access != Access::Write {
            return Err("You may watch this project but not edit it.".to_owned());
        }
        let h = self.history()?;
        let remote = self.remote()?;
        for _ in 0..3 {
            let Some(live) = self.fetch_branch(&remote, &h, LIVE_BRANCH)? else { return Err("The project is not live.".to_owned()) };
            let (_, members, _) = Self::read_live(&h, &live)?;
            if members.iter().any(|m| m.key == me.key) {
                return Ok(());
            }
            let commit = self.commit_live(&h, vec![(format!("members/{}.json", me.id()), json(me))], &format!("{} joins", me.name))?;
            if self.push_branch(&remote, &h, &commit, LIVE_BRANCH)? {
                return Ok(());
            }
        }
        Err("The live branch kept moving while joining: try again.".to_owned())
    }

    fn publish(&mut self, p: &Publish) -> Result<Published> {
        if self.access != Access::Write {
            return Err("You may watch this project but not edit it.".to_owned());
        }
        let h = self.history()?;
        let remote = self.remote()?;
        if p.version != self.version(&h)? {
            return Ok(Published::Stale);
        }
        let sources = self.commit_sources(&h, p)?;
        let id = p.author.id();
        let seq = p.update.seq;
        let record = Record { sources: Some(sources.clone()), time: Some(chrono::Utc::now().to_rfc3339()) };
        let files = vec![(format!("updates/{id}/{seq}.bin"), p.update.bytes.clone()), (format!("updates/{id}/{seq}.json"), json(&record))];
        let live = self.commit_live(&h, files, &format!("Updates of {}", p.author.name))?;
        // The updates first: sources whose updates are published are never taken for commits
        // made outside TeXCraft.
        if !self.push_branch(&remote, &h, &live, LIVE_BRANCH)? {
            return Ok(Published::Stale);
        }
        if !self.push_branch(&remote, &h, &sources, &self.branch)? {
            return Ok(Published::Stale);
        }
        Ok(Published::Done { version: self.version(&h)? })
    }

    fn describe(&self) -> String {
        self.url.trim_end_matches(".git").replace("https://", "")
    }
}
