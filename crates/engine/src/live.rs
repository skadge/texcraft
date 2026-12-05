//! A live session (docs/collaboration.md §5): this copy's project kept in one shared document
//! with the others', their presence, and the session's chat.
//!
//! The session's edit log is the way in: each step sends the edits made here since the last
//! one, and applies the others' as edits of origin `Remote`, which the editor follows as it
//! follows an agent's. A file whose text differs from the shared one anyway (replaced whole, or
//! an edit log that overflowed) is brought back by a diff.
//!
//! First version: one copy hosts over TCP and the others join it (`texcraft_collab::net`). The
//! shared document lives as long as the session; it is not kept on disk yet, review threads are
//! not shared yet, and the session ends for everyone when the host leaves.

use std::collections::{BTreeMap, HashMap};

use serde_json::{Value, json};
use texcraft_buffer::{Origin, Transaction};
use texcraft_collab::{Change, Event, Message, Msg, Presence, Shared, Transport};
#[cfg(not(target_arch = "wasm32"))]
use texcraft_project::Project;
use texcraft_project::{Contents, ProjectPath};

use crate::{Result, Session};

/// How long to wait before asking again for updates yrs is missing, in seconds.
const RESYNC_EVERY: f64 = 1.0;

/// Whether this copy hosts the session or joined one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Role {
    Host { port: u16 },
    Guest { address: String },
}

/// Where the session stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// Joined, waiting for the project from the others.
    Joining,
    Connected,
    /// The connection is lost; edits made since are kept here.
    Lost(String),
}

/// Someone else in the session, as the interface shows them.
#[derive(Debug, Clone, PartialEq)]
pub struct Peer {
    pub id: u64,
    pub name: String,
    pub file: Option<ProjectPath>,
    /// Their selection's fixed end and caret, in characters of `file` as it is here.
    pub anchor: Option<usize>,
    pub head: Option<usize>,
    pub following: Option<u64>,
    /// Seconds since their presence last changed.
    pub idle: f64,
}

struct Known {
    presence: Presence,
    changed: f64,
}

pub(crate) struct Live {
    shared: Shared,
    link: Box<dyn Transport>,
    me: u64,
    name: String,
    role: Role,
    state: State,
    peers: BTreeMap<u64, Known>,
    /// The session revision whose edits are in the shared document.
    seen: u64,
    /// The binary files sent, by path: their length and a hash, to see a change.
    blobs: HashMap<String, (usize, u64)>,
    messages: Vec<Message>,
    unread: usize,
    /// This copy's presence: what was last sent, and what is wanted.
    sent: Option<Presence>,
    wanted: Presence,
    asked_at: f64,
}

impl std::fmt::Debug for Live {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Live").field("me", &self.me).field("role", &self.role).field("state", &self.state).finish_non_exhaustive()
    }
}

fn now() -> f64 {
    chrono::Utc::now().timestamp_millis() as f64 / 1000.0
}

fn random_id() -> Result<u64> {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).map_err(|e| format!("no random source for the session: {e}"))?;
    // 32 bits, as Yjs's client ids (texcraft_collab::Shared::new).
    Ok(u64::from_le_bytes(bytes) & u64::from(u32::MAX))
}

fn hash(bytes: &[u8]) -> u64 {
    // FNV-1a: enough to notice a changed figure.
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}

impl Live {
    fn new(shared: Shared, link: Box<dyn Transport>, name: String, role: Role, state: State) -> Self {
        let me = shared.client();
        let wanted = Presence { peer: me, name: name.clone(), ..Presence::default() };
        Self {
            shared,
            link,
            me,
            name,
            role,
            state,
            peers: BTreeMap::new(),
            seen: 0,
            blobs: HashMap::new(),
            messages: Vec::new(),
            unread: 0,
            sent: None,
            wanted,
            asked_at: 0.0,
        }
    }

    fn send_update(&self, update: Vec<u8>) {
        self.link.send(&Msg::Update { peer: self.me, update });
    }

    fn hello(&self) {
        self.link.send(&Msg::Hello { peer: self.me, name: self.name.clone(), project: None });
    }
}

impl Session {
    /// Hosts a live session of the open project through `link`; others join it with the host's
    /// address.
    pub fn live_host(&mut self, link: Box<dyn Transport>, name: &str) -> Result<()> {
        if self.live.is_some() {
            return Err("A live session is already running: leave it first.".to_owned());
        }
        if self.project.not_loaded().next().is_some() {
            return Err("Some of the project's files are too large to load, so they cannot be shared live.".to_owned());
        }
        let port = link.port().unwrap_or_default();
        let mut shared = Shared::new(random_id()?);
        let mut blobs = HashMap::new();
        for (path, contents) in self.project.files() {
            match contents {
                Contents::Text(t) => {
                    shared.put_text(path.as_str(), t);
                }
                Contents::Binary(b) => {
                    shared.put_blob(path.as_str(), b);
                    blobs.insert(path.as_str().to_owned(), (b.len(), hash(b)));
                }
            }
        }
        if let Some(main) = self.project.main() {
            shared.set_main(main.as_str());
        }
        let mut live = Live::new(shared, link, name.to_owned(), Role::Host { port }, State::Connected);
        live.seen = self.revision;
        live.blobs = blobs;
        live.hello();
        self.live = Some(live);
        Ok(())
    }

    /// Joins a live session through `link`: the project comes from the others into `folder`, which
    /// must be empty or not exist yet.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn live_join(&mut self, link: Box<dyn Transport>, address: &str, folder: std::path::PathBuf, name: &str) -> Result<()> {
        if self.live.is_some() {
            return Err("A live session is already running: leave it first.".to_owned());
        }
        if folder.exists() && std::fs::read_dir(&folder).map_err(|e| format!("{}: {e}", folder.display()))?.next().is_some() {
            return Err(format!("{} is not empty: choose a new folder for the shared project.", folder.display()));
        }
        std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        self.replace_project(Project::new(), Some(folder));
        self.join_with(link, address, name)
    }

    /// Joins with the project already emptied.
    #[cfg(not(target_arch = "wasm32"))]
    fn join_with(&mut self, link: Box<dyn Transport>, address: &str, name: &str) -> Result<()> {
        let shared = Shared::new(random_id()?);
        let live = Live::new(shared, link, name.to_owned(), Role::Guest { address: address.to_owned() }, State::Joining);
        live.hello();
        live.link.send(&Msg::Sync1 { peer: live.me, sv: live.shared.state_vector() });
        self.live = Some(live);
        Ok(())
    }

    /// What wakes the window when something arrives from the others (a repaint request).
    pub fn set_live_waker(&mut self, waker: texcraft_collab::Waker) {
        self.live_waker = Some(waker);
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn live_waker(&self) -> texcraft_collab::Waker {
        self.live_waker.clone().unwrap_or_else(|| std::sync::Arc::new(|| {}))
    }

    /// Leaves the live session; the project stays as it is.
    pub fn live_leave(&mut self) {
        if let Some(live) = self.live.take() {
            live.link.send(&Msg::Bye { peer: live.me });
        }
    }

    pub fn live_role(&self) -> Option<&Role> {
        self.live.as_ref().map(|l| &l.role)
    }

    pub fn live_state(&self) -> Option<&State> {
        self.live.as_ref().map(|l| &l.state)
    }

    /// This copy's id and name in the session.
    pub fn live_me(&self) -> Option<(u64, &str)> {
        self.live.as_ref().map(|l| (l.me, l.name.as_str()))
    }

    /// The others in the session, their places resolved in the text as it is here.
    pub fn live_peers(&self) -> Vec<Peer> {
        let Some(live) = &self.live else { return Vec::new() };
        let t = now();
        live.peers
            .iter()
            .map(|(id, k)| {
                let p = &k.presence;
                let at = |s: &Option<Vec<u8>>| p.file.as_deref().zip(s.as_deref()).and_then(|(f, s)| live.shared.resolve(f, s));
                Peer {
                    id: *id,
                    name: p.name.clone(),
                    file: p.file.as_deref().and_then(|f| ProjectPath::new(f).ok()),
                    anchor: at(&p.anchor),
                    head: at(&p.head),
                    following: p.following,
                    idle: (t - k.changed).max(0.0),
                }
            })
            .collect()
    }

    /// The session's chat, oldest first.
    pub fn live_messages(&self) -> &[Message] {
        self.live.as_ref().map_or(&[], |l| l.messages.as_slice())
    }

    /// Messages from others since [`Session::live_read`].
    pub fn live_unread(&self) -> usize {
        self.live.as_ref().map_or(0, |l| l.unread)
    }

    pub fn live_read(&mut self) {
        if let Some(l) = &mut self.live {
            l.unread = 0;
        }
    }

    /// Writes `text` to everyone in the session.
    pub fn live_say(&mut self, text: &str) -> Result<()> {
        let live = self.live.as_mut().ok_or("There is no live session.")?;
        let text = text.trim();
        if text.is_empty() {
            return Err("The message is empty.".to_owned());
        }
        let message = Message { peer: live.me, name: live.name.clone(), time: chrono::Utc::now().to_rfc3339(), text: text.to_owned() };
        live.link.send(&Msg::Say { message: message.clone() });
        live.messages.push(message);
        Ok(())
    }

    /// Where this copy's caret is, for the others: the file shown and the selection (characters).
    pub fn live_place(&mut self, file: Option<&ProjectPath>, anchor: usize, head: usize) {
        let Some(live) = &mut self.live else { return };
        let file = file.map(|f| f.as_str().to_owned());
        let (anchor, head) = match &file {
            Some(f) => (live.shared.sticky(f, anchor), live.shared.sticky(f, head)),
            None => (None, None),
        };
        live.wanted.file = file;
        live.wanted.anchor = anchor;
        live.wanted.head = head;
    }

    /// Follows `peer` (or stops following): the others see it.
    pub fn live_follow(&mut self, peer: Option<u64>) {
        if let Some(live) = &mut self.live {
            live.wanted.following = peer;
        }
    }

    /// One round of the session: sends what changed here, takes what came from the others. The
    /// frontends call it each frame; it says whether anything arrived.
    pub fn live_step(&mut self) -> bool {
        let Some(mut live) = self.live.take() else { return false };
        if live.state != State::Joining {
            self.send_local(&mut live);
        }
        let arrived = self.receive(&mut live);
        let t = now();
        if live.sent.as_ref() != Some(&live.wanted) {
            live.link.send(&Msg::Presence(live.wanted.clone()));
            live.sent = Some(live.wanted.clone());
        }
        if live.shared.waiting() && t - live.asked_at >= RESYNC_EVERY {
            live.link.send(&Msg::Sync1 { peer: live.me, sv: live.shared.state_vector() });
            live.asked_at = t;
        }
        self.live = Some(live);
        arrived
    }

    /// The edits made here since the last step, and files added, removed or replaced.
    fn send_local(&mut self, live: &mut Live) {
        if live.seen == self.revision {
            return;
        }
        if let Some(edits) = self.edits.all_since(live.seen) {
            for e in edits.into_iter().filter(|e| e.origin != Origin::Remote) {
                if let Ok(update) = live.shared.edit(e.path.as_str(), &e.changes) {
                    live.send_update(update);
                }
            }
        }
        // Whatever the edits did not account for.
        let mut here: Vec<&str> = Vec::new();
        for (path, contents) in self.project.files() {
            let p = path.as_str();
            here.push(p);
            match contents {
                Contents::Text(text) => match live.shared.text(p) {
                    Some(shared) if shared == text => {}
                    Some(shared) => {
                        let tx = Transaction::diff(shared, text);
                        if let Ok(update) = live.shared.edit(p, &tx) {
                            live.send_update(update);
                        }
                    }
                    None => {
                        let update = live.shared.put_text(p, text);
                        live.send_update(update);
                    }
                },
                Contents::Binary(bytes) => {
                    let mark = (bytes.len(), hash(bytes));
                    if live.blobs.get(p) != Some(&mark) {
                        let update = live.shared.put_blob(p, bytes);
                        live.blobs.insert(p.to_owned(), mark);
                        live.send_update(update);
                    }
                }
            }
        }
        let gone: Vec<String> =
            live.shared.texts().keys().map(|p| (*p).to_owned()).chain(live.blobs.keys().cloned()).filter(|p| !here.contains(&p.as_str())).collect();
        for p in gone {
            live.blobs.remove(&p);
            let update = live.shared.remove(&p);
            live.send_update(update);
        }
        if let Some(main) = self.project.main()
            && live.shared.main() != Some(main.as_str())
        {
            let update = live.shared.set_main(main.as_str());
            live.send_update(update);
        }
        live.seen = self.revision;
    }

    /// Takes what arrived; says whether anything did.
    fn receive(&mut self, live: &mut Live) -> bool {
        let mut arrived = false;
        while let Some(event) = live.link.try_recv() {
            arrived = true;
            match event {
                Event::Lost(why) => live.state = State::Lost(why),
                Event::Message(msg) => self.take(live, msg),
            }
        }
        arrived
    }

    fn take(&mut self, live: &mut Live, msg: Msg) {
        match msg {
            Msg::Hello { peer, name, .. } if peer != live.me => {
                live.peers.entry(peer).or_insert_with(|| Known { presence: Presence { peer, name, ..Presence::default() }, changed: now() });
                // The newcomer learns who is here and where, and what was said.
                live.sent = None;
                if matches!(live.role, Role::Host { .. }) && !live.messages.is_empty() {
                    live.link.send(&Msg::Chat { to: peer, messages: live.messages.clone() });
                }
            }
            Msg::Say { message } if message.peer != live.me => {
                live.messages.push(message);
                live.unread += 1;
            }
            Msg::Chat { to, messages } if to == live.me && live.messages.is_empty() => {
                live.messages = messages;
            }
            Msg::Sync1 { peer, sv } if peer != live.me && live.state != State::Joining => {
                if let Ok(update) = live.shared.missing(&sv) {
                    live.link.send(&Msg::Sync2 { to: peer, update });
                }
            }
            Msg::Sync2 { to, update } if to == live.me => {
                self.apply_shared(live, &update);
                if live.state == State::Joining {
                    live.state = State::Connected;
                    if let Some(main) = self.project.main().cloned() {
                        crate::cmd::file_show(self, &main);
                    }
                }
            }
            Msg::Update { peer, update } if peer != live.me => self.apply_shared(live, &update),
            Msg::Presence(p) if p.peer != live.me => {
                live.peers.insert(p.peer, Known { presence: p, changed: now() });
            }
            Msg::Bye { peer } => {
                live.peers.remove(&peer);
            }
            _ => {}
        }
    }

    fn apply_shared(&mut self, live: &mut Live, update: &[u8]) {
        let changes = match live.shared.apply(update) {
            Ok(c) => c,
            Err(e) => {
                log::warn!("live session: {e}");
                return;
            }
        };
        for change in changes {
            if let Err(e) = self.take_change(live, change) {
                log::warn!("live session: {e}");
            }
        }
        // What arrived is in the shared document already.
        live.seen = self.revision;
    }

    fn take_change(&mut self, live: &mut Live, change: Change) -> Result<()> {
        let path = |p: &str| ProjectPath::new(p).map_err(|e| e.to_string());
        match change {
            Change::Edit { path: p, tx } => self.apply_edit(&path(&p)?, &tx, Origin::Remote)?,
            Change::Text { path: p, text } => {
                let p = path(&p)?;
                if self.project.get(&p).is_some() {
                    self.write_text(&p, text, Origin::Remote)?;
                } else {
                    self.project.add(p, Contents::Text(text)).map_err(|e| e.to_string())?;
                    self.touch();
                }
            }
            Change::Blob { path: p, bytes } => {
                live.blobs.insert(p.clone(), (bytes.len(), hash(&bytes)));
                let p = path(&p)?;
                let contents = Contents::Binary(bytes);
                if self.project.get(&p).is_some() { self.project.set(&p, contents) } else { self.project.add(p, contents) }
                    .map_err(|e| e.to_string())?;
                self.touch();
            }
            Change::Removed { path: p } => {
                live.blobs.remove(&p);
                let p = path(&p)?;
                if self.project.get(&p).is_some() {
                    self.project.remove(&p).map_err(|e| e.to_string())?;
                    crate::cmd::file_close_tab(self, &p);
                    self.touch();
                }
            }
            Change::Main { path: p } => {
                let p = path(&p)?;
                if self.project.get(&p).is_some() {
                    self.project.set_main(&p).map_err(|e| e.to_string())?;
                    self.touch();
                }
            }
        }
        Ok(())
    }

    /// What `session.status` answers.
    pub(crate) fn live_status_json(&self) -> Value {
        let Some(live) = &self.live else { return json!({"state": "none"}) };
        let (role, address) = match &live.role {
            Role::Host { port } => ("host", json!(port)),
            Role::Guest { address } => ("guest", json!(address)),
        };
        let state = match &live.state {
            State::Joining => json!("joining"),
            State::Connected => json!("connected"),
            State::Lost(why) => json!({"lost": why}),
        };
        let peers: Vec<Value> = self
            .live_peers()
            .iter()
            .map(|p| {
                json!({"id": p.id.to_string(), "name": p.name, "file": p.file.as_ref().map(ProjectPath::as_str),
                       "caret": p.head, "anchor": p.anchor, "following": p.following.map(|f| f.to_string()), "idleSeconds": p.idle})
            })
            .collect();
        json!({"state": state, "role": role, "address": address, "me": live.me.to_string(), "name": live.name,
               "peers": peers, "messages": live.messages.len(), "unread": live.unread})
    }
}
