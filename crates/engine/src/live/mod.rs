//! A live session (docs/collaboration.md §5): the project's shared document ([`doc`]) edited
//! with the others', their presence, and the session's chat; and the live project ([`repo`]),
//! which keeps the document on disk and meets the others' work through the project's backend
//! when they are not online.
//!
//! First version of the session: one copy hosts over TCP and the others join it
//! (`texcraft_collab::net`); review threads are not shared yet, and the session ends for everyone
//! when the host leaves.

pub(crate) mod doc;
pub(crate) mod repo;

use std::collections::BTreeMap;

use serde_json::{Value, json};
use texcraft_collab::{Event, Message, Msg, Presence, Transport};
#[cfg(not(target_arch = "wasm32"))]
use texcraft_project::Project;
use texcraft_project::ProjectPath;

pub(crate) use doc::Kept;

/// Starts finding sessions on the local network (the desktop: mDNS), when first needed.
pub type MakeDiscovery = std::sync::Arc<dyn Fn() -> std::result::Result<Box<dyn texcraft_collab::discover::Discovery>, String> + Send + Sync>;

/// Finding sessions over mDNS on the local network (the desktop app's).
#[cfg(not(target_arch = "wasm32"))]
pub fn mdns() -> MakeDiscovery {
    std::sync::Arc::new(|| Ok(Box::new(texcraft_collab::discover::Mdns::new()?)))
}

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
    link: Box<dyn Transport>,
    me: u64,
    name: String,
    role: Role,
    state: State,
    peers: BTreeMap<u64, Known>,
    /// The others' peer ids in the order they arrived: the committer is the earliest still here.
    order: Vec<u64>,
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

impl Live {
    fn new(me: u64, link: Box<dyn Transport>, name: String, role: Role, state: State) -> Self {
        let wanted = Presence { peer: me, name: name.clone(), ..Presence::default() };
        Self {
            link,
            me,
            name,
            role,
            state,
            peers: BTreeMap::new(),
            order: Vec::new(),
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

    fn hello(&self, project: Option<String>) {
        self.link.send(&Msg::Hello { peer: self.me, name: self.name.clone(), project });
    }
}

impl Session {
    /// Hosts a live session of the open project through `link`; others join it with the host's
    /// address.
    pub fn live_host(&mut self, link: Box<dyn Transport>, name: &str) -> Result<()> {
        if self.live.is_some() {
            return Err("A live session is already running: leave it first.".to_owned());
        }
        let port = link.port().unwrap_or_default();
        self.doc_or_make()?;
        // Anything typed before the session is in the document, not news to the others.
        self.doc_take_local();
        let me = self.doc.as_ref().map(|d| d.shared.client()).unwrap_or_default();
        let link = self.live_seal(link, me)?;
        let live = Live::new(me, link, name.to_owned(), Role::Host { port }, State::Connected);
        live.hello(self.live_project_id());
        self.live = Some(live);
        // Others with the project on this network find the session by itself.
        if let Some(room) = self.live_room_id()
            && let Some(d) = self.live_discovery()
            && let Err(e) = d.announce(&room, port, name)
        {
            log::warn!("live session: not announced on the network: {e}");
        }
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
        self.doc = Some(Kept::empty()?);
        let me = self.doc.as_ref().map(|d| d.shared.client()).unwrap_or_default();
        let live = Live::new(me, link, name.to_owned(), Role::Guest { address: address.to_owned() }, State::Joining);
        live.hello(None);
        self.live = Some(live);
        self.live_ask();
        Ok(())
    }

    /// Joins a live session of this live project through `link`, with this copy's document: what
    /// was done here while apart goes to the others, and theirs comes here.
    pub fn live_join_here(&mut self, link: Box<dyn Transport>, address: &str, name: &str) -> Result<()> {
        if self.live.is_some() {
            return Err("A live session is already running: leave it first.".to_owned());
        }
        if self.doc.is_none() || self.live_project_id().is_none() {
            return Err("This project is not live here: join into a new folder instead.".to_owned());
        }
        self.doc_take_local();
        let me = self.doc.as_ref().map(|d| d.shared.client()).unwrap_or_default();
        let link = self.live_seal(link, me)?;
        let live = Live::new(me, link, name.to_owned(), Role::Guest { address: address.to_owned() }, State::Connected);
        live.hello(self.live_project_id());
        self.live = Some(live);
        self.live_ask();
        Ok(())
    }

    /// A live project's session is sealed with its room's frame key (docs/collaboration.md §5.2):
    /// only those who can read its repository take part. Other sessions go as they are.
    fn live_seal(&self, link: Box<dyn Transport>, me: u64) -> Result<Box<dyn Transport>> {
        match self.repo.as_ref().and_then(|r| r.room.as_ref()) {
            Some(room) => Ok(Box::new(texcraft_collab::seal::Sealed::new(link, &room.key, me)?)),
            None => Ok(link),
        }
    }

    /// How this copy finds live projects' sessions on the local network (the desktop: mDNS).
    pub fn set_live_discovery(&mut self, make: MakeDiscovery) {
        self.discovery_make = Some(make);
    }

    fn live_discovery(&mut self) -> Option<&mut Box<dyn texcraft_collab::discover::Discovery>> {
        if self.discovery.is_none() {
            let make = self.discovery_make.take()?;
            match make() {
                Ok(d) => self.discovery = Some(d),
                Err(e) => log::warn!("live session: cannot look on the network: {e}"),
            }
        }
        self.discovery.as_mut()
    }

    /// The live project's room's public name (docs/collaboration.md §5.2).
    fn live_room_id(&self) -> Option<String> {
        let room = self.repo.as_ref()?.room.as_ref()?;
        texcraft_collab::seal::room_id(&room.key).ok()
    }

    /// Sessions of this live project found on the local network, when this copy is in none.
    pub fn live_nearby(&mut self) -> Vec<texcraft_collab::discover::Found> {
        if self.live.is_some() {
            return Vec::new();
        }
        let Some(room) = self.live_room_id() else { return Vec::new() };
        if self.discovery_room.as_deref() != Some(room.as_str()) {
            let Some(d) = self.live_discovery() else { return Vec::new() };
            if let Err(e) = d.look(&room) {
                log::warn!("live session: cannot look on the network: {e}");
                return Vec::new();
            }
            self.discovery_room = Some(room);
        }
        self.discovery.as_mut().map(|d| d.found()).unwrap_or_default()
    }

    /// Whether the session's frames are sealed (a live project's session).
    pub fn live_sealed(&self) -> bool {
        self.live.is_some() && self.repo.as_ref().is_some_and(|r| r.room.is_some())
    }

    /// Sync step 1: asks the others for what this copy's document lacks.
    fn live_ask(&self) {
        if let (Some(live), Some(doc)) = (&self.live, &self.doc) {
            live.link.send(&Msg::Sync1 { peer: live.me, sv: doc.shared.state_vector() });
        }
    }

    /// What wakes the window when something arrives from the others (a repaint request).
    pub fn set_live_waker(&mut self, waker: texcraft_collab::Waker) {
        self.live_waker = Some(waker);
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn live_waker(&self) -> texcraft_collab::Waker {
        self.live_waker.clone().unwrap_or_else(|| std::sync::Arc::new(|| {}))
    }

    /// Leaves the live session; the project stays as it is. The committer publishes what the
    /// session did (docs/collaboration.md §5.8: a checkpoint when someone leaves).
    pub fn live_leave(&mut self) {
        let was_committer = self.live_is_committer();
        if let Some(live) = self.live.take() {
            live.link.send(&Msg::Bye { peer: live.me });
            if matches!(live.role, Role::Host { .. })
                && let Some(d) = &mut self.discovery
            {
                d.withdraw();
            }
        }
        if was_committer {
            self.live_checkpoint_soon();
        }
        // A document made for the session alone goes with it.
        if self.repo.is_none() {
            self.doc = None;
        }
    }

    /// Whether this copy commits for the session: alone, or the earliest joiner still here (the
    /// host, who is always first in this version).
    pub(crate) fn live_is_committer(&self) -> bool {
        match &self.live {
            None => true,
            Some(live) => matches!(live.role, Role::Host { .. }) || live.state != State::Connected,
        }
    }

    /// The others in the session, by name.
    pub(crate) fn live_names(&self) -> Vec<String> {
        self.live.as_ref().map(|l| l.peers.values().map(|k| k.presence.name.clone()).collect()).unwrap_or_default()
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
        let Some(doc) = &self.doc else { return Vec::new() };
        let t = now();
        live.peers
            .iter()
            .map(|(id, k)| {
                let p = &k.presence;
                let at = |s: &Option<Vec<u8>>| p.file.as_deref().zip(s.as_deref()).and_then(|(f, s)| doc.shared.resolve(f, s));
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
        let (anchor, head) = match (&file, &self.doc) {
            (Some(f), Some(doc)) => (doc.shared.sticky(f, anchor), doc.shared.sticky(f, head)),
            _ => (None, None),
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
        let mut arrived = self.repo_step();
        let Some(mut live) = self.live.take() else {
            // Alone: what is typed goes into the kept document too.
            if self.repo.is_some() {
                self.doc_take_local();
            }
            self.doc_save_soon();
            return arrived;
        };
        // A watcher's own changes (files added or removed) stay here.
        if live.state != State::Joining && !self.live_watching() {
            for update in self.doc_take_local() {
                live.send_update(update);
            }
        }
        arrived |= self.receive(&mut live);
        let t = now();
        if live.sent.as_ref() != Some(&live.wanted) {
            live.link.send(&Msg::Presence(live.wanted.clone()));
            live.sent = Some(live.wanted.clone());
        }
        if let Some(doc) = &self.doc
            && doc.shared.waiting()
            && t - live.asked_at >= RESYNC_EVERY
        {
            live.link.send(&Msg::Sync1 { peer: live.me, sv: doc.shared.state_vector() });
            live.asked_at = t;
        }
        self.live = Some(live);
        self.doc_save_soon();
        arrived
    }

    /// Sends updates that reached the document another way (the backend) to the others.
    pub(crate) fn live_forward(&self, update: &[u8]) {
        if let Some(live) = &self.live
            && live.state == State::Connected
        {
            live.send_update(update.to_vec());
        }
    }

    /// Takes what arrived; says whether anything did.
    fn receive(&mut self, live: &mut Live) -> bool {
        let mut arrived = false;
        while let Some(event) = live.link.try_recv() {
            arrived = true;
            match event {
                Event::Lost(why) => live.state = State::Lost(why),
                // Reconnected (relays): what was sent meanwhile may be lost, so this copy says
                // who it is again and asks for what it lacks; the others do the same on its Hello.
                Event::Back => {
                    if matches!(live.state, State::Lost(_)) {
                        live.state = State::Connected;
                    }
                    live.hello(self.live_project_id());
                    live.sent = None;
                    if let Some(doc) = &self.doc {
                        live.link.send(&Msg::Sync1 { peer: live.me, sv: doc.shared.state_vector() });
                    }
                }
                Event::Message(msg) => self.take(live, msg),
            }
        }
        arrived
    }

    fn take(&mut self, live: &mut Live, msg: Msg) {
        match msg {
            Msg::Hello { peer, name, project } if peer != live.me => {
                let ours = self.live_project_id();
                if let (Some(ours), Some(theirs)) = (&ours, &project)
                    && ours != theirs
                {
                    live.state = State::Lost("that session is for another project".to_owned());
                    return;
                }
                live.peers.entry(peer).or_insert_with(|| Known { presence: Presence { peer, name, ..Presence::default() }, changed: now() });
                if !live.order.contains(&peer) {
                    live.order.push(peer);
                }
                // The newcomer learns who is here and where, and what was said.
                live.sent = None;
                if matches!(live.role, Role::Host { .. }) && !live.messages.is_empty() {
                    live.link.send(&Msg::Chat { to: peer, messages: live.messages.clone() });
                }
            }
            Msg::Sync1 { peer, sv } if peer != live.me && live.state != State::Joining => {
                if let Some(doc) = &self.doc
                    && let Ok(update) = doc.shared.missing(&sv)
                {
                    live.link.send(&Msg::Sync2 { to: peer, update });
                    // And what the newcomer has that this copy lacks (work done while apart).
                    if matches!(live.role, Role::Host { .. }) {
                        live.link.send(&Msg::Sync1 { peer: live.me, sv: doc.shared.state_vector() });
                    }
                }
            }
            Msg::Sync2 { to, update } if to == live.me => {
                if let Err(e) = self.doc_apply(&update) {
                    log::warn!("live session: {e}");
                }
                if live.state == State::Joining {
                    live.state = State::Connected;
                    if let Some(main) = self.project.main().cloned() {
                        crate::cmd::file_show(self, &main);
                    }
                }
            }
            Msg::Update { peer, update } if peer != live.me => {
                if let Err(e) = self.doc_apply(&update) {
                    log::warn!("live session: {e}");
                }
            }
            Msg::Presence(p) if p.peer != live.me => {
                live.peers.insert(p.peer, Known { presence: p, changed: now() });
            }
            Msg::Say { message } if message.peer != live.me => {
                live.messages.push(message);
                live.unread += 1;
            }
            Msg::Chat { to, messages } if to == live.me && live.messages.is_empty() => {
                live.messages = messages;
            }
            // Sealed frames reaching a copy without the room key: a live project's session, which
            // only its members can join.
            Msg::Sealed { .. } if live.state == State::Joining => {
                live.state = State::Lost(
                    "this session is for a live project: open the project's link (or the project, if you have it) to take part".to_owned(),
                );
            }
            Msg::Bye { peer } => {
                live.peers.remove(&peer);
                live.order.retain(|p| *p != peer);
                // Someone left: the committer publishes what the session did.
                if matches!(live.role, Role::Host { .. }) {
                    self.live_checkpoint_soon();
                }
            }
            _ => {}
        }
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
               "peers": peers, "messages": live.messages.len(), "unread": live.unread, "encrypted": self.live_sealed()})
    }
}
