//! A live session (docs/collaboration.md §5): the project's shared document ([`doc`]) edited
//! with the others', their presence, and the session's chat; and the live project ([`repo`]),
//! which keeps the document on disk and meets the others' work through the project's backend
//! when they are not online.
//!
//! A session goes over TCP on a local network, one copy hosting and the others joining it
//! (`texcraft_collab::net`; it ends for everyone when the host leaves), or, for a live project,
//! online through Nostr relays (`texcraft_collab::relay`), where every copy is alike: the earliest
//! peer id commits, and a copy not heard from for [`GONE_AFTER`] seconds is taken to have left.
//! Review threads are in the shared document ([`threads`]).

pub(crate) mod collaborators;
pub(crate) mod doc;
pub mod forge;
pub(crate) mod repo;
pub use collaborators::{Collaborator, check_handle};
pub use repo::Invited;
pub(crate) mod threads;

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

/// How often the comments are put where the document has them while the text changes, in seconds.
const THREADS_EVERY: f64 = 0.5;

/// How long to wait before asking again for updates yrs is missing, in seconds: at first, then
/// twice as long each time none came, up to [`HEARTBEAT`].
const RESYNC_EVERY: f64 = 1.0;

/// How often at most a copy says hello again as relays come back, in seconds.
const GREET_EVERY: f64 = 2.0;

/// How often a Sync asked of the copy that saves for all is asked again, in seconds.
const SAVE_ASK_EVERY: f64 = 3.0;

/// How long that copy may take before the one that asked saves by itself, in seconds.
const SAVE_PATIENCE: f64 = 20.0;

/// Online: how often each copy says it is still here and asks for what it lacks (frames a relay
/// dropped), in seconds.
const HEARTBEAT: f64 = 20.0;

/// Online: how long a copy may stay silent before it is taken to have left, in seconds.
pub const GONE_AFTER: f64 = 60.0;

/// Why nothing can be saved yet: the person has no name. The window asks for it.
pub const NAME_NEEDED: &str = "Choose your name first (Settings › General).";

/// How a copy reaches a room through relays: the relays, and the room's public name.
pub type ConnectRelays = std::sync::Arc<dyn Fn(&[String], &str) -> Result<Box<dyn Transport>> + Send + Sync>;

/// The relays a live project's copies meet on when its room names none (public relays that pass
/// ephemeral events of 16 KiB from anyone on; docs/collaboration.md §5.2).
pub const DEFAULT_RELAYS: &[&str] = &["wss://nos.lol", "wss://nostr.mom", "wss://relay.primal.net"];

/// Whether this copy hosts the session or joined one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Role {
    Host {
        port: u16,
    },
    Guest {
        address: String,
    },
    /// A live project's session through relays: no host.
    Online {
        relays: Vec<String>,
    },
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
    /// Their user name on the project's forge, when their copy says it.
    pub user: Option<String>,
    pub file: Option<ProjectPath>,
    /// Their selection's fixed end and caret, in characters of `file` as it is here.
    pub anchor: Option<usize>,
    pub head: Option<usize>,
    pub following: Option<u64>,
    /// Seconds since their presence last changed.
    pub idle: f64,
}

/// A person in the session, on one device or several (the desktop app and a browser): the copies
/// signed in to one account of the project's forge are one person's.
#[derive(Debug, Clone, PartialEq)]
pub struct Here {
    /// The copy they used last.
    pub peer: Peer,
    /// All their copies but this one, by peer id.
    pub copies: Vec<u64>,
    /// This person, on another device.
    pub me: bool,
}

struct Known {
    presence: Presence,
    /// When their presence last changed.
    changed: f64,
    /// When anything last came from them.
    heard: f64,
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
    /// How long to wait before asking again for what is missing, in seconds.
    ask_wait: f64,
    /// Whose turn it is to be asked, when only one of the others is.
    ask_turn: usize,
    /// Online: when this copy last said it is still here.
    beat: f64,
    /// When this copy last had a turn: after a long pause (a hidden browser tab, a computer
    /// asleep) nobody has left, it just did not listen.
    stepped: f64,
    /// Say hello again (a relay is back), and when it was last said.
    greet: bool,
    greeted: f64,
    /// The peer id this copy last had, when it ended without a goodbye.
    was: Option<u64>,
    /// A Sync asked of the copy that saves for all: since when, when last asked, and as what.
    save_asked: Option<(f64, f64, Option<String>)>,
    /// The room key its frames are sealed with, online.
    room_key: Option<String>,
    /// The project's revision the conflicts were last looked at.
    conflicts_at: u64,
    clock: Clock,
}

impl std::fmt::Debug for Live {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Live").field("me", &self.me).field("role", &self.role).field("state", &self.state).finish_non_exhaustive()
    }
}

/// What the time is, in seconds: the system's clock, or one a test moves by hand.
pub type Clock = std::sync::Arc<dyn Fn() -> f64 + Send + Sync>;

fn system_now() -> f64 {
    chrono::Utc::now().timestamp_millis() as f64 / 1000.0
}

impl Live {
    fn new(me: u64, link: Box<dyn Transport>, name: String, role: Role, state: State, clock: Clock) -> Self {
        let wanted = Presence { peer: me, name: name.clone(), ..Presence::default() };
        let t = clock();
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
            ask_wait: RESYNC_EVERY,
            ask_turn: 0,
            beat: t,
            stepped: t,
            greet: false,
            greeted: f64::NEG_INFINITY,
            was: None,
            save_asked: None,
            room_key: None,
            conflicts_at: 0,
            clock,
        }
    }

    /// Whether this copy commits for the session: the host; online, the copy with the smallest
    /// peer id here; anyone cut off from the others. Never one who only watches: they cannot.
    fn commits(&self) -> bool {
        if self.wanted.watcher {
            return false;
        }
        match self.role {
            Role::Host { .. } => true,
            _ if self.state != State::Connected => true,
            Role::Guest { .. } => false,
            Role::Online { .. } => self.peers.iter().all(|(p, k)| k.presence.watcher || *p > self.me),
        }
    }

    fn online(&self) -> bool {
        matches!(self.role, Role::Online { .. })
    }

    /// Something came from `peer`.
    fn heard(&mut self, peer: u64) {
        if let Some(k) = self.peers.get_mut(&peer) {
            k.heard = (self.clock)();
        }
    }

    fn send_update(&self, update: Vec<u8>) {
        self.link.send(&Msg::Update { peer: self.me, update });
    }

    fn hello(&self, project: Option<String>) {
        self.link.send(&Msg::Hello { peer: self.me, name: self.name.clone(), project, was: self.was, watcher: self.wanted.watcher });
    }

    /// Asks for what this copy lacks: everyone, or one of the others, each in turn (they all hold
    /// the document, and it can be large).
    fn ask(&mut self, doc: &Kept, everyone: bool) {
        let to = if everyone || !self.online() { None } else { self.peers.keys().nth(self.ask_turn % self.peers.len().max(1)).copied() };
        self.ask_turn = self.ask_turn.wrapping_add(1);
        self.link.send(&Msg::Sync1 { peer: self.me, to, sv: doc.shared.state_vector() });
    }

    /// The messages this copy wrote.
    fn own_messages(&self) -> Vec<Message> {
        self.messages.iter().filter(|m| m.peer == self.me).cloned().collect()
    }

    /// Where a peer is now, and how much it has said.
    fn take_presence(&mut self, p: Presence) {
        // Some of what they wrote in the chat did not arrive.
        if p.said > self.messages.iter().filter(|m| m.peer == p.peer).count() {
            self.link.send(&Msg::ChatAsk { peer: self.me, to: p.peer });
        }
        let t = (self.clock)();
        match self.peers.get_mut(&p.peer) {
            Some(k) if k.presence == p => k.heard = t,
            _ => {
                if !self.order.contains(&p.peer) {
                    self.order.push(p.peer);
                }
                self.peers.insert(p.peer, Known { presence: p, changed: t, heard: t });
            }
        }
    }

    /// Takes in `messages`, those not here yet, in the order they were written.
    fn take_messages(&mut self, messages: Vec<Message>) {
        let first = self.messages.is_empty();
        let before = self.messages.len();
        for m in messages {
            if !self.messages.contains(&m) {
                self.messages.push(m);
            }
        }
        if self.messages.len() > before {
            // Everyone writes the time in UTC; copies' clocks differ, so ties keep their order.
            self.messages.sort_by_key(|m| chrono::DateTime::parse_from_rfc3339(&m.time).map(|t| t.timestamp_millis()).unwrap_or_default());
            // What was said before this copy came is not news.
            if !first {
                self.unread += self.messages.len() - before;
            }
        }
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
        let link = self.live_seal_hosted(link, me)?;
        let live = Live::new(me, link, name.to_owned(), Role::Host { port }, State::Connected, self.live_clock());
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
        let live = Live::new(me, link, name.to_owned(), Role::Guest { address: address.to_owned() }, State::Joining, self.live_clock());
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
        let link = self.live_seal_hosted(link, me)?;
        let live = Live::new(me, link, name.to_owned(), Role::Guest { address: address.to_owned() }, State::Connected, self.live_clock());
        live.hello(self.live_project_id());
        self.live = Some(live);
        self.live_ask();
        Ok(())
    }

    /// Goes online with this live project: meets the others in its room through `relays`
    /// (`link`, from [`texcraft_collab::relay::Relays`]), with this copy's document. There is no
    /// host: whoever is in the room is in the session.
    pub fn live_go_online(&mut self, link: Box<dyn Transport>, relays: Vec<String>, name: &str) -> Result<()> {
        if self.live.is_some() {
            return Err("A live session is already running: leave it first.".to_owned());
        }
        if self.doc.is_none() || self.live_room_id().is_none() {
            return Err("Only a live project goes online: share the project live first (its sessions are encrypted with its room's key).".to_owned());
        }
        self.doc_take_local();
        let me = self.doc.as_ref().map(|d| d.shared.client()).unwrap_or_default();
        let link = self.live_seal(link, me)?;
        let mut live = Live::new(me, link, name.to_owned(), Role::Online { relays }, State::Connected, self.live_clock());
        live.wanted.watcher = self.live_watching();
        live.room_key = self.repo.as_ref().and_then(|r| r.room.as_ref()).map(|r| r.key.clone());
        live.was = self.live_was(Some(me)).filter(|was| *was != me);
        live.hello(self.live_project_id());
        self.live = Some(live);
        self.live_ask();
        Ok(())
    }

    /// How this copy reaches the others through relays, instead of over the internet (tests): the
    /// relays and the room's public name.
    pub fn set_live_relays(&mut self, connect: ConnectRelays) {
        self.live_connect = Some(connect);
    }

    /// A link to the room named `room` through `relays`.
    pub(crate) fn live_connect(&self, relays: &[String], room: &str) -> Result<Box<dyn Transport>> {
        match &self.live_connect {
            Some(connect) => connect(relays, room),
            None => Ok(Box::new(texcraft_collab::relay::Relays::join(relays, room, self.live_waker())?)),
        }
    }

    /// The project moved to a new room key while this copy was online (someone was removed): it
    /// meets the others in the new room.
    fn live_change_rooms(&mut self) {
        let Some(live) = &self.live else { return };
        let (Role::Online { relays }, Some(old)) = (&live.role, &live.room_key) else { return };
        let Some(key) = self.repo.as_ref().and_then(|r| r.room.as_ref()).map(|r| r.key.clone()) else { return };
        if *old == key {
            return;
        }
        let relays = relays.clone();
        let moved = texcraft_collab::seal::room_id(&key)
            .and_then(|room| self.live_connect(&relays, &room))
            .and_then(|link| texcraft_collab::seal::Sealed::new(link, &key, live.me));
        match moved {
            Ok(link) => {
                if let Some(live) = &mut self.live {
                    // Those still in the old room look for this copy in the new one.
                    live.link.send(&Msg::Moved { peer: live.me });
                    live.link = Box::new(link);
                    live.room_key = Some(key);
                    live.greet = true;
                    live.greeted = f64::NEG_INFINITY;
                }
            }
            Err(e) => {
                if let Some(live) = &mut self.live {
                    live.state = State::Lost(e);
                }
            }
        }
    }

    /// The relays this live project's copies meet on: its room's, or [`DEFAULT_RELAYS`].
    pub fn live_relays(&self) -> Vec<String> {
        let named = self.repo.as_ref().and_then(|r| r.room.as_ref()).map(|r| r.relays.clone()).unwrap_or_default();
        if named.is_empty() { DEFAULT_RELAYS.iter().map(|r| (*r).to_owned()).collect() } else { named }
    }

    /// The live project's room's public name, which its copies meet under.
    pub fn live_room(&self) -> Option<String> {
        self.live_room_id()
    }

    /// A live project's session is sealed with its room's frame key (docs/collaboration.md §5.2):
    /// only those who can read its repository take part. Other sessions go as they are.
    fn live_seal(&self, link: Box<dyn Transport>, me: u64) -> Result<Box<dyn Transport>> {
        match self.repo.as_ref().and_then(|r| r.room.as_ref()) {
            Some(room) => Ok(Box::new(texcraft_collab::seal::Sealed::new(link, &room.key, me)?)),
            None => Ok(link),
        }
    }

    /// [`Session::live_seal`], for a session that goes through a host.
    fn live_seal_hosted(&self, link: Box<dyn Transport>, me: u64) -> Result<Box<dyn Transport>> {
        match self.repo.as_ref().and_then(|r| r.room.as_ref()) {
            Some(room) => Ok(Box::new(texcraft_collab::seal::Sealed::new(link, &room.key, me)?.hosted())),
            None => Ok(link),
        }
    }

    /// The clock the live session and the live project go by, instead of the system's (tests, which
    /// move it by hand).
    pub fn set_live_clock(&mut self, clock: Clock) {
        self.live_clock = Some(clock);
    }

    pub(crate) fn live_clock(&self) -> Clock {
        self.live_clock.clone().unwrap_or_else(|| std::sync::Arc::new(system_now))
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
            live.link.send(&Msg::Sync1 { peer: live.me, to: None, sv: doc.shared.state_vector() });
        }
    }

    /// What wakes the window when something arrives from the others (a repaint request).
    pub fn set_live_waker(&mut self, waker: texcraft_collab::Waker) {
        self.live_waker = Some(waker);
    }

    pub(crate) fn live_waker(&self) -> texcraft_collab::Waker {
        self.live_waker.clone().unwrap_or_else(|| std::sync::Arc::new(|| {}))
    }

    /// Leaves the live session; the project stays as it is. The committer publishes what the
    /// session did (docs/collaboration.md §5.8: a checkpoint when someone leaves).
    pub fn live_leave(&mut self) {
        self.live_send_edits();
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
        // They know this copy left.
        self.live_was(None);
        // A document made for the session alone goes with it.
        if self.repo.is_none() {
            self.doc = None;
        }
    }

    /// The edits made here since the last frame go to the others now.
    fn live_send_edits(&mut self) {
        if self.live.as_ref().is_none_or(|l| l.state == State::Joining) || self.live_watching() {
            return;
        }
        let updates = self.doc_take_local();
        if let Some(live) = &self.live {
            for update in updates {
                live.send_update(update);
            }
        }
    }

    /// The page may be about to go (reloaded, closed, or put aside by the browser): the others get
    /// the last edits and a goodbye, and the document is kept as it is. If the page comes back
    /// after all, the next frame says hello again.
    pub fn live_going_away(&mut self) {
        self.live_send_edits();
        if let Some(live) = &mut self.live {
            live.link.send(&Msg::Bye { peer: live.me });
            live.greet = true;
            live.greeted = f64::NEG_INFINITY;
        }
        self.live_put_aside();
    }

    /// The page is hidden: the browser may run it once a minute, or never again. The others get
    /// the last edits, and the document is kept as it is.
    pub fn live_put_aside(&mut self) {
        self.live_send_edits();
        if let Some(live) = &self.live {
            live.link.flush();
        } else if self.repo.is_some() {
            self.doc_take_local();
        }
        self.save_kept();
    }

    /// The person's name changed: the others see it in the session.
    pub(crate) fn live_renamed(&mut self, name: &str) {
        if let Some(live) = &mut self.live {
            live.name = name.to_owned();
            live.wanted.name = name.to_owned();
        }
    }

    /// Saves the project to its repository now (Sync): this copy, or, in a session, the one that
    /// saves for everyone, who is asked. `message` names the version.
    pub fn live_save_now(&mut self, message: Option<String>) -> Result<()> {
        if self.live_watching() {
            return Err("You may watch this project but not edit it.".to_owned());
        }
        self.live_send_edits();
        if self.live_is_committer() {
            self.live_checkpoint_as(message);
            return Ok(());
        }
        if let Some(live) = &mut self.live {
            let t = (live.clock)();
            live.link.send(&Msg::SaveAsk { peer: live.me, message: message.clone() });
            live.save_asked = Some((t, t, message));
        }
        Ok(())
    }

    /// Whether a Sync asked of the copy that saves for all is not answered yet.
    pub fn live_save_asked(&self) -> bool {
        self.live.as_ref().is_some_and(|l| l.save_asked.is_some())
    }

    /// The repository holds the project as of `digest`: the others in the session know.
    pub(crate) fn live_tell_saved(&mut self, digest: u64, sources: Option<String>) {
        if let Some(live) = &mut self.live {
            live.save_asked = None;
            live.link.send(&Msg::Saved { peer: live.me, digest, sources });
        }
    }

    /// Whether this copy commits for the session: alone, the host, or online the copy with the
    /// smallest peer id.
    pub(crate) fn live_is_committer(&self) -> bool {
        self.live.as_ref().is_none_or(Live::commits)
    }

    /// The others in the session, by name, each person once.
    pub(crate) fn live_names(&self) -> Vec<String> {
        self.live_here().into_iter().filter(|h| !h.me).map(|h| h.peer.name).collect()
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
        let t = (live.clock)();
        live.peers
            .iter()
            .map(|(id, k)| {
                let p = &k.presence;
                let at = |s: &Option<Vec<u8>>| p.file.as_deref().zip(s.as_deref()).and_then(|(f, s)| doc.shared.resolve(f, s));
                Peer {
                    id: *id,
                    name: p.name.clone(),
                    user: p.user.clone(),
                    file: p.file.as_deref().and_then(|f| ProjectPath::new(f).ok()),
                    anchor: at(&p.anchor),
                    head: at(&p.head),
                    following: p.following,
                    idle: (t - k.changed).max(0.0),
                }
            })
            .collect()
    }

    /// The others in the session, each person once whatever the number of their devices, and this
    /// person when on another device too (`me`).
    pub fn live_here(&self) -> Vec<Here> {
        let mine = self.repo.as_ref().and_then(|r| r.login.as_deref());
        let mut here: Vec<Here> = Vec::new();
        for peer in self.live_peers() {
            let same = |user: &str| peer.user.as_deref().is_some_and(|u| u.eq_ignore_ascii_case(user));
            match here.iter_mut().find(|h| h.peer.user.as_deref().is_some_and(same)) {
                Some(h) => {
                    h.copies.push(peer.id);
                    if peer.idle < h.peer.idle {
                        h.peer = peer;
                    }
                }
                None => here.push(Here { copies: vec![peer.id], me: mine.is_some_and(same), peer }),
            }
        }
        here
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
        live.wanted.said = live.own_messages().len();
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
        self.live_change_rooms();
        let Some(mut live) = self.live.take() else {
            // Alone: what is typed goes into the kept document too.
            if self.repo.is_some() {
                self.doc_take_local();
            }
            self.doc_save_soon();
            return arrived;
        };
        live.wanted.watcher = self.live_watching();
        live.wanted.user = self.repo.as_ref().and_then(|r| r.login.clone());
        // A watcher's own changes (files added or removed) stay here.
        if live.state != State::Joining && !self.live_watching() {
            for update in self.doc_take_local() {
                live.send_update(update);
            }
        }
        if self.receive(&mut live) {
            arrived = true;
            if let Some(doc) = &mut self.doc {
                doc.threads_moved = true;
            }
        }
        let t = (live.clock)();
        if let Some(doc) = &mut self.doc
            && doc.threads_moved
            && (t - doc.threads_at).abs() >= THREADS_EVERY
        {
            (doc.threads_moved, doc.threads_at) = (false, t);
            self.threads_follow_document();
        }
        if live.online() {
            // A turn after a long pause: the others were not heard because this copy did not
            // listen, and they may have taken it for gone.
            if t - live.stepped >= GONE_AFTER / 2.0 {
                for k in live.peers.values_mut() {
                    k.heard = t;
                }
                live.greet = true;
            }
            if live.greet && t - live.greeted >= GREET_EVERY {
                live.greet = false;
                live.greeted = t;
                live.beat = t;
                live.hello(self.live_project_id());
                live.sent = None;
                if let Some(doc) = &self.doc {
                    live.ask(doc, true);
                }
            }
            // Still here, and what did a relay drop?
            if t - live.beat >= HEARTBEAT {
                live.beat = t;
                live.sent = None;
                if let Some(doc) = &self.doc {
                    live.ask(doc, false);
                }
            }
            let gone: Vec<u64> = live.peers.iter().filter(|(_, k)| t - k.heard >= GONE_AFTER).map(|(p, _)| *p).collect();
            for peer in gone {
                self.peer_left(&mut live, peer);
                arrived = true;
            }
        }
        // A file settled by what someone typed is in conflict no more.
        if self.revision != live.conflicts_at {
            live.conflicts_at = self.revision;
            self.refresh_live_conflicts();
        }
        live.stepped = t;
        if live.sent.as_ref() != Some(&live.wanted) {
            live.link.send(&Msg::Presence(live.wanted.clone()));
            live.sent = Some(live.wanted.clone());
        }
        if let Some(doc) = &self.doc {
            if !doc.shared.waiting() {
                live.ask_wait = RESYNC_EVERY;
            } else if t - live.asked_at >= live.ask_wait {
                live.ask(doc, false);
                live.asked_at = t;
                live.ask_wait = (live.ask_wait * 2.0).min(HEARTBEAT);
            }
        }
        // A Sync asked of the one who saves: asked again, and done here when they do not answer.
        if let Some((since, last, message)) = live.save_asked.clone() {
            if live.commits() || t - since >= SAVE_PATIENCE {
                live.save_asked = None;
                self.live_checkpoint_here(message);
            } else if t - last >= SAVE_ASK_EVERY {
                live.link.send(&Msg::SaveAsk { peer: live.me, message: message.clone() });
                live.save_asked = Some((since, t, message));
            }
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
                    live.greet = true;
                }
                Event::Message(msg) => self.take(live, msg),
            }
        }
        arrived
    }

    fn take(&mut self, live: &mut Live, msg: Msg) {
        match msg {
            Msg::Hello { peer, name, project, was, watcher } if peer != live.me => self.hello(live, peer, name, project, was, watcher),
            Msg::Sync1 { peer, to, sv } if peer != live.me && live.state != State::Joining => {
                live.heard(peer);
                if to.is_none_or(|to| to == live.me)
                    && let Some(doc) = &self.doc
                    && let Ok(update) = doc.shared.missing(&sv)
                {
                    live.link.send(&Msg::Sync2 { to: peer, update });
                    // And what the newcomer has that this copy lacks (work done while apart).
                    if matches!(live.role, Role::Host { .. }) {
                        live.link.send(&Msg::Sync1 { peer: live.me, to: Some(peer), sv: doc.shared.state_vector() });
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
                live.heard(peer);
                if let Err(e) = self.doc_apply(&update) {
                    log::warn!("live session: {e}");
                }
            }
            Msg::Presence(p) if p.peer != live.me => live.take_presence(p),
            Msg::Say { message } if message.peer != live.me => {
                live.heard(message.peer);
                if !live.messages.contains(&message) {
                    live.messages.push(message);
                    live.unread += 1;
                }
            }
            Msg::Chat { to, messages } if to == live.me => live.take_messages(messages),
            Msg::ChatAsk { peer, to } if to == live.me => {
                live.heard(peer);
                live.link.send(&Msg::Chat { to: peer, messages: live.own_messages() });
            }
            Msg::SaveAsk { peer, message } if peer != live.me => {
                live.heard(peer);
                if live.commits() {
                    self.live_checkpoint_as(message);
                }
            }
            Msg::Saved { peer, digest, sources } if peer != live.me => {
                live.heard(peer);
                live.save_asked = None;
                self.live_saved_as(digest, sources);
            }
            // The new key is in the repository, for those who may still read it.
            Msg::Moved { peer } if peer != live.me => self.live_fetch(),
            // Sealed frames reaching a copy without the room key: a live project's session, which
            // only its members can join.
            Msg::Sealed { .. } if live.state == State::Joining => {
                live.state = State::Lost(
                    "this session is for a live project: open the project's link (or the project, if you have it) to take part".to_owned(),
                );
            }
            Msg::Bye { peer } if peer != live.me => self.peer_left(live, peer),
            _ => {}
        }
    }

    /// `peer` says hello: a newcomer, someone back, or (`was`) a page loaded again.
    fn hello(&mut self, live: &mut Live, peer: u64, name: String, project: Option<String>, was: Option<u64>, watcher: bool) {
        let ours = self.live_project_id();
        if let (Some(ours), Some(theirs)) = (&ours, &project)
            && ours != theirs
        {
            live.state = State::Lost("that session is for another project".to_owned());
            return;
        }
        // The same person, whose page was loaded again: who they were is gone. (A page
        // opened twice says so too: the first, still here, says hello again.)
        match was {
            Some(was) if was == live.me => {
                live.greet = true;
                live.greeted = f64::NEG_INFINITY;
            }
            Some(was) if was != peer => {
                live.peers.remove(&was);
                live.order.retain(|p| *p != was);
            }
            _ => {}
        }
        let t = (live.clock)();
        let known = live.peers.entry(peer).or_insert_with(|| Known { presence: Presence { peer, ..Presence::default() }, changed: t, heard: t });
        known.presence.name = name;
        known.presence.watcher = watcher;
        live.heard(peer);
        if !live.order.contains(&peer) {
            live.order.push(peer);
        }
        // The newcomer learns who is here and where, and what was said.
        live.sent = None;
        if live.commits() && !live.messages.is_empty() {
            live.link.send(&Msg::Chat { to: peer, messages: live.messages.clone() });
        }
        // Online, everyone asks the newcomer for what it did while apart.
        if live.online()
            && let Some(doc) = &self.doc
        {
            live.link.send(&Msg::Sync1 { peer: live.me, to: Some(peer), sv: doc.shared.state_vector() });
        }
    }

    /// `peer` left (said so, or went silent online): the committer publishes what the session
    /// did.
    fn peer_left(&mut self, live: &mut Live, peer: u64) {
        if live.peers.remove(&peer).is_none() && !live.order.contains(&peer) {
            return;
        }
        live.order.retain(|p| *p != peer);
        if live.commits() {
            self.live_checkpoint_soon();
        }
    }

    /// What `session.status` answers.
    pub(crate) fn live_status_json(&self) -> Value {
        let Some(live) = &self.live else { return json!({"state": "none"}) };
        let (role, address) = match &live.role {
            Role::Host { port } => ("host", json!(port)),
            Role::Guest { address } => ("guest", json!(address)),
            Role::Online { relays } => ("online", json!(relays)),
        };
        let state = match &live.state {
            State::Joining => json!("joining"),
            State::Connected => json!("connected"),
            State::Lost(why) => json!({"lost": why}),
        };
        let here = self.live_here();
        let mine = |id: u64| here.iter().any(|h| h.me && h.copies.contains(&id));
        let peers: Vec<Value> = self
            .live_peers()
            .iter()
            .map(|p| {
                json!({"id": p.id.to_string(), "name": p.name, "user": p.user, "me": mine(p.id), "file": p.file.as_ref().map(ProjectPath::as_str),
                       "caret": p.head, "anchor": p.anchor, "following": p.following.map(|f| f.to_string()), "idleSeconds": p.idle})
            })
            .collect();
        json!({"state": state, "role": role, "address": address, "me": live.me.to_string(), "name": live.name,
               "syncAsked": live.save_asked.is_some(), "lost": self.live_lost_json(), "doubled": self.live_doubled_json(), "peers": peers, "messages": live.messages.len(), "unread": live.unread, "encrypted": self.live_sealed()})
    }
}
