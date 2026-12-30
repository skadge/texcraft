//! A live project's backend over its forge's web API (docs/collaboration.md, the first section,
//! and §5.9; roadmap W1): what the browser uses, since a page cannot speak git to the forges, and
//! what the desktop can use for a project with no clone.
//!
//! It keeps the live branch's layout ([`texcraft_collab::backend::LIVE_BRANCH`]: `room.json`,
//! members, updates) and the protocol of the git backend:
//! - **Making the project live** starts the live branch from the sources' head, in one commit
//!   that removes the sources' files and adds the room, the first member and the first update.
//!   The forges' APIs cannot all make a branch with no parent (GitLab's cannot); the branch's
//!   history does not matter, its files do.
//! - **A checkpoint** commits the sources on the head this copy last read, then the update on the
//!   live branch. The two are separate requests, so the sources' commit says it is a checkpoint
//!   ([`texcraft_collab::backend::checkpoint_message`]): a copy that reads the branch in between
//!   does not take it for a commit made outside TeXCraft. A sources' branch that moved since is
//!   [`Published::Stale`], as with git; the live branch is only ever added to, by each person in
//!   their own files, so a refusal there is tried again at once.
//! - **Commits made outside TeXCraft** are found by walking back from the sources' head, first
//!   parent first, to the newest checkpoint.
//!
//! Every call reads the branches again: there is no clone. Files already read are kept by their
//! blob id, so a fetch reads only what is new.

use std::collections::{BTreeMap, HashMap};

use texcraft_collab::backend::{
    Access, Backend, Directory, Fut, LIVE_BRANCH, Member, Outside, Publish, Published, Record, Result, Room, State, Update, checkpoint_message,
    is_checkpoint, read_live_files, to_json,
};
use texcraft_forge::{Address, ChangeKind, Client, FileChange, Forge, Link, Made, Target, TreeEntry};

use crate::cmd::forge::{Connect, Key, Renewed};

/// How far back from the sources' head a fetch looks for the newest checkpoint.
const WALK: usize = 50;

/// How many times a commit to the live branch is tried when the branch moved meanwhile.
const TRIES: usize = 3;

fn text(e: texcraft_forge::Error) -> String {
    e.to_string()
}

/// How a person reaches the forge: their key, renewed on the way when it expires.
#[derive(Clone)]
pub(crate) struct Reach {
    pub key: Key,
    pub connect: Connect,
    pub clients: texcraft_forge::oauth::Clients,
    pub renewed: Renewed,
    pub address: Address,
}

impl Reach {
    async fn token(&self) -> Result<texcraft_forge::Token> {
        let transport = (self.connect)();
        self.key.clone().token(&*transport, &self.clients, &self.renewed).await.map_err(text)
    }

    async fn client(&self) -> Result<Client> {
        Ok(Client::new((self.connect)(), self.address.clone(), self.token().await?))
    }

    async fn members(&self) -> Result<texcraft_forge::members::Members> {
        Ok(texcraft_forge::members::Members::new((self.connect)(), self.address.clone(), self.token().await?))
    }
}

fn collab_access(a: texcraft_forge::members::Access) -> Access {
    use texcraft_forge::members::Access as A;
    match a {
        A::Write => Access::Write,
        A::Read => Access::Read,
        A::None => Access::None,
    }
}

/// Who may take part in a live project: its repository's members on the forge
/// (docs/collaboration.md §5.3), through its API.
pub(crate) struct ForgeDirectory(pub Reach);

impl Directory for ForgeDirectory {
    fn me(&mut self) -> Fut<'_, String> {
        Box::pin(async move { self.0.members().await?.me().await.map_err(text) })
    }

    fn access(&mut self) -> Fut<'_, Access> {
        Box::pin(async move { Ok(collab_access(self.0.members().await?.access().await.map_err(text)?)) })
    }

    fn search<'a>(&'a mut self, query: &'a str) -> Fut<'a, Vec<texcraft_collab::Person>> {
        Box::pin(async move {
            let found = self.0.members().await?.search(query).await.map_err(text)?;
            Ok(found.into_iter().map(|u| texcraft_collab::Person { login: u.login, name: u.name, access: None }).collect())
        })
    }

    fn people(&mut self) -> Fut<'_, Vec<texcraft_collab::Person>> {
        Box::pin(async move {
            let found = self.0.members().await?.list().await.map_err(text)?;
            Ok(found.into_iter().map(|u| texcraft_collab::Person { login: u.login, name: u.name, access: u.access.map(collab_access) }).collect())
        })
    }

    fn admit<'a>(&'a mut self, login: &'a str, access: Access) -> Fut<'a, texcraft_collab::Admitted> {
        Box::pin(async move {
            use texcraft_forge::members::{Access as A, Added};
            let access = if access == Access::Write { A::Write } else { A::Read };
            Ok(match self.0.members().await?.add(login, access).await {
                Ok(Added::Member) => texcraft_collab::Admitted::Member,
                Ok(Added::Invited) => texcraft_collab::Admitted::Invited,
                Ok(Added::Already) => texcraft_collab::Admitted::Already,
                // Said as such, not as a failed request: the name is what to change.
                Err(texcraft_forge::Error::NoUser { forge, .. }) => texcraft_collab::Admitted::NoUser { service: forge.name().to_owned() },
                Err(e) => return Err(text(e)),
            })
        })
    }

    fn dismiss<'a>(&'a mut self, login: &'a str) -> Fut<'a, ()> {
        Box::pin(async move { self.0.members().await?.remove(login).await.map_err(text) })
    }
}

/// A live project's backend over its forge's web API.
pub(crate) struct ForgeLive {
    reach: Reach,
    /// The sources' branch.
    branch: String,
    access: Access,
    directory: ForgeDirectory,
    /// The heads of the sources' and the live branch as last read: the version a publish is
    /// checked against.
    seen: (Option<String>, Option<String>),
    /// Files read, by blob id.
    blobs: HashMap<String, Vec<u8>>,
    /// The room as last read (or as kept on this computer), for opening offline.
    room: Option<Room>,
}

/// Whether a project loads a file of the branch: not hidden, apart from the review threads (as
/// opening a project from a forge does), or in a folder `owned`.
fn loads(path: &str, owned: &[String]) -> bool {
    let hidden = path.split('/').any(|part| part.starts_with('.'));
    !hidden || texcraft_forge::is_review(path) || owned.iter().any(|d| path.starts_with(&format!("{}/", d.trim_end_matches('/'))))
}

fn version(seen: &(Option<String>, Option<String>)) -> Option<String> {
    Some(format!("{}:{}", seen.0.as_deref().unwrap_or("-"), seen.1.as_deref().unwrap_or("-")))
}

impl ForgeLive {
    /// The live project of `reach`'s repository, whose sources are on `branch`; `room`, as kept
    /// on this computer, when it was live here before.
    pub(crate) fn new(reach: Reach, branch: &str, room: Option<Room>) -> Self {
        Self {
            directory: ForgeDirectory(reach.clone()),
            reach,
            branch: branch.to_owned(),
            access: Access::Write,
            seen: (None, None),
            blobs: HashMap::new(),
            room,
        }
    }

    /// Branch `name`'s head; none when there is no such branch.
    async fn head(c: &Client, name: &str) -> Result<Option<String>> {
        match c.branch(name).await {
            Ok(b) => Ok(Some(b.commit)),
            Err(texcraft_forge::Error::NotFound { .. }) => Ok(None),
            Err(e) => Err(text(e)),
        }
    }

    /// The files of `tree` that `keep` keeps, with their contents (read once per blob).
    async fn files(&mut self, c: &Client, tree: &[TreeEntry], keep: impl Fn(&TreeEntry) -> bool) -> Result<Vec<(String, Vec<u8>)>> {
        let wanted: Vec<&TreeEntry> = tree.iter().filter(|e| e.is_file() && keep(e)).collect();
        let missing: Vec<&str> = wanted.iter().map(|e| e.id.as_str()).filter(|id| !self.blobs.contains_key(*id)).collect();
        for chunk in missing.chunks(texcraft_forge::PARALLEL) {
            let read = texcraft_forge::task::join_all(chunk.iter().map(|id| c.blob(id)).collect()).await;
            for (id, bytes) in chunk.iter().zip(read) {
                if let Some(bytes) = bytes.map_err(text)? {
                    self.blobs.insert((*id).to_owned(), bytes);
                }
            }
        }
        Ok(wanted.iter().filter_map(|e| self.blobs.get(&e.id).map(|b| (e.path.clone(), b.clone()))).collect())
    }

    /// The project's files at commit `commit`.
    async fn sources_at(&mut self, c: &Client, commit: &str) -> Result<Vec<(String, Vec<u8>)>> {
        let tree = c.tree(commit).await.map_err(text)?;
        self.files(c, &tree, |e| loads(&e.path, &[])).await
    }

    /// The sources' commits made outside TeXCraft since the newest checkpoint before `head`.
    async fn outside(&mut self, c: &Client, head: &str, named: &[String]) -> Result<Option<Outside>> {
        let mut at = head.to_owned();
        // The commits on the way, newest first.
        let mut made: Vec<String> = Vec::new();
        for _ in 0..WALK {
            let info = c.commit_info(&at).await.map_err(text)?;
            if named.contains(&at) || is_checkpoint(&info.message) {
                if at == head {
                    return Ok(None);
                }
                let before = self.sources_at(c, &at).await?;
                if made.len() > texcraft_collab::backend::ONE_BY_ONE {
                    made.truncate(1);
                }
                let mut commits = Vec::new();
                for id in made.into_iter().rev() {
                    let files = self.sources_at(c, &id).await?;
                    commits.push((id, files));
                }
                return Ok(Some(Outside { before, commits }));
            }
            made.push(at.clone());
            match info.parents.first() {
                Some(p) => at = p.clone(),
                None => return Ok(None),
            }
        }
        Ok(None)
    }

    /// The live branch at `live`: its room, members and updates.
    async fn read_live(&mut self, c: &Client, live: &str) -> Result<(Option<Room>, Vec<Member>, Vec<Update>)> {
        let tree = c.tree(live).await.map_err(text)?;
        let files = self.files(c, &tree, |_| true).await?;
        read_live_files(files)
    }

    /// Commits `add` (and removes `remove`) on the live branch, whose head was `live`, trying
    /// again on the new head when it moved meanwhile: each person writes only their own files.
    async fn commit_live(&mut self, c: &Client, mut live: String, add: &[(String, Vec<u8>)], remove: &[String], message: &str) -> Result<String> {
        for _ in 0..TRIES {
            let tree = c.tree(&live).await.map_err(text)?;
            let there: BTreeMap<&str, &str> = tree.iter().filter(|e| e.is_file()).map(|e| (e.path.as_str(), e.id.as_str())).collect();
            let mut changes = Vec::new();
            for (path, bytes) in add {
                let id = texcraft_forge::blob_id(bytes).map_err(text)?;
                match there.get(path.as_str()) {
                    None => changes.push(FileChange { path: path.clone(), kind: ChangeKind::Added, from: None }),
                    Some(old) if !old.eq_ignore_ascii_case(&id) => {
                        changes.push(FileChange { path: path.clone(), kind: ChangeKind::Modified, from: None })
                    }
                    Some(_) => {}
                }
            }
            for path in remove {
                if there.contains_key(path.as_str()) {
                    changes.push(FileChange { path: path.clone(), kind: ChangeKind::Deleted, from: None });
                }
            }
            if changes.is_empty() {
                return Ok(live);
            }
            match c.commit(Target::Branch { name: LIVE_BRANCH, head: &live }, message, &changes, add).await.map_err(text)? {
                Made::Commit { id, .. } => return Ok(id),
                Made::Moved => live = Self::head(c, LIVE_BRANCH).await?.ok_or("The project's live branch is gone.")?,
            }
        }
        Err("The live branch kept moving: try again.".to_owned())
    }

    fn fetch_now(&mut self) -> Fut<'_, State> {
        Box::pin(async move {
            let c = self.reach.client().await?;
            let live = Self::head(&c, LIVE_BRANCH).await?;
            let sources = Self::head(&c, &self.branch).await?;
            self.seen = (sources.clone(), live.clone());
            let version = version(&self.seen);
            let Some(live) = live else { return Ok(State { version, ..State::default() }) };
            let (room, members, updates) = self.read_live(&c, &live).await?;
            let named: Vec<String> = updates.iter().filter_map(|u| u.sources.clone()).collect();
            let outside = match &sources {
                Some(head) => self.outside(&c, head, &named).await?,
                None => None,
            };
            if room.is_some() {
                self.room.clone_from(&room);
            }
            Ok(State { room, members, updates, outside, version })
        })
    }
}

impl Backend for ForgeLive {
    fn access(&mut self) -> Fut<'_, Access> {
        Box::pin(async move {
            self.access = self.directory.access().await?;
            Ok(self.access)
        })
    }

    fn room_here(&mut self) -> Option<Room> {
        self.room.clone()
    }

    fn directory(&mut self) -> Option<&mut dyn Directory> {
        Some(&mut self.directory)
    }

    fn fetch(&mut self) -> Fut<'_, State> {
        self.fetch_now()
    }

    fn create<'a>(&'a mut self, room: &'a Room, me: &'a Member, first: &'a Update) -> Fut<'a, ()> {
        Box::pin(async move {
            let c = self.reach.client().await?;
            if Self::head(&c, LIVE_BRANCH).await?.is_some() {
                return Err("The project is live already: open it again to take part.".to_owned());
            }
            let sources = Self::head(&c, &self.branch)
                .await?
                .ok_or_else(|| format!("The branch {} has no commit yet: sync the project first.", self.branch))?;
            let id = me.id();
            let record = Record { sources: Some(sources.clone()), time: Some(chrono::Utc::now().to_rfc3339()) };
            let files = vec![
                ("room.json".to_owned(), to_json(room)),
                (format!("members/{id}.json"), to_json(me)),
                (format!("updates/{id}/{}.bin", first.seq), first.bytes.clone()),
                (format!("updates/{id}/{}.json", first.seq), to_json(&record)),
            ];
            // The branch starts from the sources' head, without their files.
            let tree = c.tree(&sources).await.map_err(text)?;
            let mut changes: Vec<FileChange> =
                tree.iter().filter(|e| e.is_file()).map(|e| FileChange { path: e.path.clone(), kind: ChangeKind::Deleted, from: None }).collect();
            for (path, _) in &files {
                changes.retain(|c| c.path != *path);
                changes.push(FileChange { path: path.clone(), kind: ChangeKind::Added, from: None });
            }
            let made =
                c.commit(Target::NewBranch { name: LIVE_BRANCH, start: &sources }, &format!("Shared live by {}", me.name), &changes, &files).await;
            match made {
                Ok(Made::Commit { id, .. }) => {
                    self.seen = (Some(sources), Some(id));
                    self.room = Some(room.clone());
                    Ok(())
                }
                Ok(Made::Moved) | Err(texcraft_forge::Error::Refused { .. }) => {
                    Err("Someone shared the project live at the same time: open it again to take part.".to_owned())
                }
                Err(e) => Err(text(e)),
            }
        })
    }

    fn join<'a>(&'a mut self, me: &'a Member) -> Fut<'a, ()> {
        Box::pin(async move {
            if self.access != Access::Write {
                return Err("You may watch this project but not edit it.".to_owned());
            }
            let c = self.reach.client().await?;
            let live = Self::head(&c, LIVE_BRANCH).await?.ok_or("The project is not live.")?;
            // Written only when it is not there as it is.
            let mine = format!("members/{}.json", me.id());
            let id = self.commit_live(&c, live, &[(mine, to_json(me))], &[], &format!("{} joins", me.name)).await?;
            self.seen.1 = Some(id);
            Ok(())
        })
    }

    fn rotate<'a>(&'a mut self, gone: &'a str) -> Fut<'a, Room> {
        Box::pin(async move {
            let c = self.reach.client().await?;
            let live = Self::head(&c, LIVE_BRANCH).await?.ok_or("The project is not live.")?;
            let (room, members, _) = self.read_live(&c, &live).await?;
            let mut room = room.ok_or("The project's live branch has no room.")?;
            room.key = texcraft_collab::backend::new_key()?;
            let remove: Vec<String> =
                members.iter().filter(|m| m.user.as_deref() == Some(gone)).map(|m| format!("members/{}.json", m.id())).collect();
            let id =
                self.commit_live(&c, live, &[("room.json".to_owned(), to_json(&room))], &remove, &format!("{gone} no longer takes part")).await?;
            self.seen.1 = Some(id);
            self.room = Some(room.clone());
            Ok(room)
        })
    }

    fn publish<'a>(&'a mut self, p: &'a Publish) -> Fut<'a, Published> {
        Box::pin(async move {
            if self.access != Access::Write {
                return Err("You may watch this project but not edit it.".to_owned());
            }
            if p.version != version(&self.seen) {
                return Ok(Published::Stale);
            }
            let (Some(head), Some(live)) = self.seen.clone() else { return Err("The project is not live.".to_owned()) };
            let c = self.reach.client().await?;
            // The sources, on the head last read: refused (stale) when it moved since.
            let tree = c.tree(&head).await.map_err(text)?;
            let base: BTreeMap<String, String> = tree
                .iter()
                .filter(|e| e.is_file() && loads(&e.path, &p.sources.owned_dirs))
                .map(|e| (e.path.clone(), e.id.to_ascii_lowercase()))
                .collect();
            let link = Link {
                address: self.reach.address.clone(),
                project_id: 0,
                web_url: String::new(),
                branch: self.branch.clone(),
                base: head.clone(),
                files: base,
                skipped: Vec::new(),
            };
            let changes = texcraft_forge::changes(&link, &p.sources.files).map_err(text)?;
            let id = p.author.id();
            let seq = p.update.seq;
            let sources = if changes.is_empty() {
                head.clone()
            } else {
                let message = checkpoint_message(&p.message, &id, seq);
                match c.commit(Target::Branch { name: &self.branch, head: &head }, &message, &changes, &p.sources.files).await.map_err(text)? {
                    Made::Commit { id, .. } => id,
                    Made::Moved => return Ok(Published::Stale),
                }
            };
            self.seen.0 = Some(sources.clone());
            // Then the update, naming them.
            let record = Record { sources: Some(sources), time: Some(chrono::Utc::now().to_rfc3339()) };
            let files = vec![(format!("updates/{id}/{seq}.bin"), p.update.bytes.clone()), (format!("updates/{id}/{seq}.json"), to_json(&record))];
            let live = self.commit_live(&c, live, &files, &[], &format!("Updates of {}", p.author.name)).await?;
            self.seen.1 = Some(live);
            Ok(Published::Done { version: version(&self.seen) })
        })
    }

    fn describe(&self) -> String {
        self.reach.address.web_url().replace("https://", "")
    }

    fn place(&self) -> String {
        format!("{}#{}", self.describe(), self.branch)
    }
}

/// A live project's backend over its forge's web API, reached with a personal access token
/// `token` through the transports `connect` makes: the project at `address`, its sources on
/// `branch`. What the browser uses, and tests over `texcraft_forge::fake`.
pub fn forge_backend(connect: Connect, address: Address, token: texcraft_forge::Token, branch: &str) -> Box<dyn Backend> {
    let reach = Reach { key: Key::Token(token), connect, clients: texcraft_forge::oauth::Clients::default(), renewed: Renewed::default(), address };
    Box::new(ForgeLive::new(reach, branch, None))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_files_stay_out_but_review_and_owned_folders_load() {
        assert!(loads("main.tex", &[]));
        assert!(!loads(".gitignore", &[]));
        assert!(!loads("figs/.cache/x", &[]));
        assert!(loads(".texcraft/notes/a.json", &[".texcraft/notes".to_owned()]));
    }

    #[test]
    fn a_checkpoint_line_marks_the_commit() {
        let m = checkpoint_message("Version by Ada", "0123456789abcdef", 4);
        assert!(is_checkpoint(&m) && m.contains(texcraft_collab::backend::CHECKPOINT));
        assert!(!is_checkpoint("Fix a typo"));
    }
}
