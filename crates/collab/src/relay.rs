//! Meeting over the internet through Nostr relays (docs/collaboration-roadmap.md, L5): the
//! copies of a live project in a session send each other their (sealed) frames as Nostr events
//! through one or more relays, public ones or the project's own.
//!
//! - **Events** are ephemeral (kind [`KIND`], in NIP-01's 20000–29999 range): relays pass them on
//!   to those subscribed and keep none. Each is tagged with the room's public name
//!   ([`crate::seal::room_id`]) in a `t` tag, which every copy of the project subscribes to.
//! - **Keys:** each session makes a new Nostr key pair, used for nothing else, so that nothing
//!   links two sessions or a session to a person. Events are signed as NIP-01 says (BIP-340).
//! - **What a relay sees:** the room's public name, the session's throwaway keys, each copy's
//!   address, and the frames' times and sizes. The frames themselves are sealed with the room's
//!   frame key ([`crate::seal::Sealed`]) above this transport: sessions over relays are always
//!   sealed.
//! - **Content:** the frames' lines, as many as fit in [`MAX_CONTENT`], one per line; a longer
//!   frame (a whole document) is cut into parts, each `~<frame>:<index>:<count>` and a newline
//!   before the part. Events go out at most [`PER_TICK`] every [`TICK`], since relays limit how
//!   fast a connection sends.
//! - **Several relays:** every event goes to each; what arrives twice (by event id) is taken once.
//!   A relay that drops is reconnected; while none is reached for [`GRACE`] the session is said to
//!   be lost ([`Event::Lost`]), and [`Event::Back`] says it is back.
//!
//! [`LocalRelay`] is a minimal relay of our own for tests and demonstrations on one machine or
//! a local network: it checks signatures and passes events on, as a public relay would.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use k256::schnorr::{Signature, SigningKey, VerifyingKey};
use serde_json::{Value, json};
use sha2::Digest;
use tungstenite::{Message, WebSocket};

use crate::link::{Event, Transport, Waker};
use crate::wire::Msg;

/// The events' kind: ephemeral (NIP-01), so relays keep none of them.
pub const KIND: u64 = 25_050;
/// The tag holding the room's public name, which relays index and filter on.
const TAG: &str = "t";
/// The longest content of one event: some relays refuse ephemeral events over 32 KiB.
pub const MAX_CONTENT: usize = 16 * 1024;
/// How often queued frames go out.
pub const TICK: Duration = Duration::from_millis(100);
/// How many events go out at most each [`TICK`].
pub const PER_TICK: usize = 2;
/// How long no relay may be reached before the session is said to be lost.
pub const GRACE: Duration = Duration::from_secs(15);
/// The most parts a frame is cut into (64 MiB, the largest frame a TCP session takes).
const MAX_PARTS: usize = (64 << 20) / MAX_CONTENT;
/// How long the parts of a frame wait for the rest.
const PARTS_WAIT: Duration = Duration::from_secs(120);
/// How many event ids are remembered, to take an event that came through two relays once.
const SEEN: usize = 4096;
/// How long a read waits before the queued frames are sent.
const POLL: Duration = Duration::from_millis(50);
/// How often an idle connection is pinged, so that it is not dropped.
const PING_EVERY: Duration = Duration::from_secs(30);

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| text.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok())).collect()
}

fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).map_err(|e| format!("no random source: {e}"))?;
    Ok(bytes)
}

fn now_secs() -> u64 {
    u64::try_from(chrono::Utc::now().timestamp()).unwrap_or_default()
}

/// An event's id: the SHA-256 of its serialisation (NIP-01).
fn event_id(pubkey: &str, at: u64, kind: u64, tags: &Value, content: &str) -> [u8; 32] {
    let serialised = json!([0, pubkey, at, kind, tags, content]).to_string();
    let digest = sha2::Sha256::digest(serialised.as_bytes());
    let mut id = [0u8; 32];
    id.copy_from_slice(&digest);
    id
}

/// A session's throwaway Nostr keys.
struct Keys {
    secret: SigningKey,
    public: String,
}

impl Keys {
    fn new() -> Result<Self, String> {
        // Nearly every 32 bytes are a key; the rest are tried again.
        for _ in 0..16 {
            if let Ok(secret) = SigningKey::from_bytes(&random::<32>()?) {
                let public = hex(&secret.verifying_key().to_bytes());
                return Ok(Self { secret, public });
            }
        }
        Err("no key could be made for the relays".to_owned())
    }

    /// A signed event of the room carrying `content`.
    fn event(&self, room: &str, content: &str) -> Result<Value, String> {
        let at = now_secs();
        let tags = json!([[TAG, room]]);
        let id = event_id(&self.public, at, KIND, &tags, content);
        let sig = self.secret.sign_raw(&id, &random::<32>()?).map_err(|e| e.to_string())?;
        Ok(json!({"id": hex(&id), "pubkey": self.public, "created_at": at, "kind": KIND, "tags": tags,
                  "content": content, "sig": hex(&sig.to_bytes())}))
    }
}

/// Whether `event` is well formed, its id is its content's and its signature its key's.
pub fn verify(event: &Value) -> bool {
    let check = || -> Option<bool> {
        let pubkey = event["pubkey"].as_str()?;
        let id = event_id(pubkey, event["created_at"].as_u64()?, event["kind"].as_u64()?, &event["tags"], event["content"].as_str()?);
        if event["id"].as_str()? != hex(&id) {
            return Some(false);
        }
        let key = VerifyingKey::from_bytes(&unhex(pubkey)?).ok()?;
        let sig = Signature::try_from(unhex(event["sig"].as_str()?)?.as_slice()).ok()?;
        Some(key.verify_raw(&id, &sig).is_ok())
    };
    check().unwrap_or(false)
}

/// Packs frames' lines into event contents: whole lines while they fit, a longer one cut into
/// numbered parts.
fn pack(lines: Vec<String>, frame: &mut u64) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    for line in lines {
        if line.len() > MAX_CONTENT {
            if !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
            let mut parts = Vec::new();
            let mut rest = line.as_str();
            while !rest.is_empty() {
                let mut cut = rest.len().min(MAX_CONTENT);
                while !rest.is_char_boundary(cut) {
                    cut -= 1;
                }
                let (part, tail) = rest.split_at(cut);
                parts.push(part);
                rest = tail;
            }
            *frame += 1;
            let count = parts.len();
            out.extend(parts.into_iter().enumerate().map(|(i, part)| format!("~{frame}:{i}:{count}\n{part}")));
            continue;
        }
        if !current.is_empty() && current.len() + 1 + line.len() > MAX_CONTENT {
            out.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push('\n');
        }
        current.push_str(&line);
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// A frame's parts arrived so far.
struct Parts {
    count: usize,
    got: BTreeMap<usize, String>,
    since: Instant,
}

/// What arrived from the relays, and how they stand.
struct Inbox {
    events: VecDeque<Event>,
    seen: HashSet<String>,
    seen_order: VecDeque<String>,
    parts: HashMap<(String, u64), Parts>,
    /// Relays connected now.
    up: usize,
    /// Since when none is.
    down_since: Option<Instant>,
    /// Whether the session was said to be lost (and not back since).
    said_lost: bool,
    /// Why the last relay that failed did.
    last_error: Option<String>,
}

impl Default for Inbox {
    fn default() -> Self {
        Self {
            events: VecDeque::new(),
            seen: HashSet::new(),
            seen_order: VecDeque::new(),
            parts: HashMap::new(),
            up: 0,
            down_since: Some(Instant::now()),
            said_lost: false,
            last_error: None,
        }
    }
}

impl Inbox {
    /// Takes an event's content from `from`, once.
    fn take(&mut self, id: &str, from: &str, content: &str) {
        if !self.seen.insert(id.to_owned()) {
            return;
        }
        self.seen_order.push_back(id.to_owned());
        if self.seen_order.len() > SEEN
            && let Some(old) = self.seen_order.pop_front()
        {
            self.seen.remove(&old);
        }
        let lines = match content.strip_prefix('~') {
            Some(rest) => self.part(from, rest).into_iter().collect::<Vec<_>>(),
            None => content.lines().map(str::to_owned).collect(),
        };
        for line in lines {
            if let Some(msg) = Msg::from_line(&line) {
                self.events.push_back(Event::Message(msg));
            }
        }
    }

    /// One part of a frame; the whole frame once every part is here.
    fn part(&mut self, from: &str, rest: &str) -> Option<String> {
        let (head, part) = rest.split_once('\n')?;
        let mut nums = head.split(':').map(str::parse::<u64>);
        let (Some(Ok(frame)), Some(Ok(index)), Some(Ok(count))) = (nums.next(), nums.next(), nums.next()) else { return None };
        let (index, count) = (usize::try_from(index).ok()?, usize::try_from(count).ok()?);
        if count == 0 || count > MAX_PARTS || index >= count {
            return None;
        }
        self.parts.retain(|_, p| p.since.elapsed() < PARTS_WAIT);
        let key = (from.to_owned(), frame);
        let parts = self.parts.entry(key.clone()).or_insert_with(|| Parts { count, got: BTreeMap::new(), since: Instant::now() });
        if parts.count != count {
            return None;
        }
        parts.got.insert(index, part.to_owned());
        if parts.got.len() < count {
            return None;
        }
        self.parts.remove(&key).map(|p| p.got.into_values().collect())
    }

    fn connected(&mut self) {
        self.up += 1;
        if self.up == 1 {
            self.down_since = None;
            self.said_lost = false;
            // Whatever went out while no relay was reached is resent by the session.
            self.events.push_back(Event::Back);
        }
    }

    fn disconnected(&mut self, why: String) {
        self.up = self.up.saturating_sub(1);
        if self.up == 0 {
            self.down_since = Some(Instant::now());
        }
        self.last_error = Some(why);
    }
}

fn lock(inbox: &Mutex<Inbox>) -> std::sync::MutexGuard<'_, Inbox> {
    inbox.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A session's link to the others through relays.
pub struct Relays {
    out: Option<Sender<String>>,
    inbox: Arc<Mutex<Inbox>>,
    relays: Vec<String>,
}

impl std::fmt::Debug for Relays {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Relays").field("relays", &self.relays).finish_non_exhaustive()
    }
}

impl Relays {
    /// Meets the others in room `room` (its public name) through `relays` (`wss://` addresses;
    /// `ws://` for a relay on this machine or network). Connects in the background.
    pub fn join(relays: &[String], room: &str, waker: Waker) -> Result<Self, String> {
        let relays: Vec<String> = relays.iter().map(|r| r.trim().to_owned()).filter(|r| !r.is_empty()).collect();
        if relays.is_empty() {
            return Err("No relay is set for this project.".to_owned());
        }
        for r in &relays {
            Address::parse(r)?;
        }
        let keys = Keys::new()?;
        let inbox: Arc<Mutex<Inbox>> = Arc::default();
        let mut outs = Vec::new();
        for url in &relays {
            let (tx, rx) = channel::<Arc<String>>();
            let (url, room, me, inbox, waker) = (url.clone(), room.to_owned(), keys.public.clone(), Arc::clone(&inbox), Arc::clone(&waker));
            std::thread::Builder::new()
                .name("live-relay".into())
                .spawn(move || relay_thread(&url, &room, &me, &rx, &inbox, &waker))
                .map_err(|e| e.to_string())?;
            outs.push(tx);
        }
        let (out, lines) = channel::<String>();
        {
            let (room, inbox) = (room.to_owned(), Arc::clone(&inbox));
            std::thread::Builder::new()
                .name("live-relay-send".into())
                .spawn(move || sender_thread(&lines, &outs, &keys, &room, &inbox, &waker))
                .map_err(|e| e.to_string())?;
        }
        Ok(Self { out: Some(out), inbox, relays })
    }

    /// The relays used.
    pub fn relays(&self) -> &[String] {
        &self.relays
    }

    /// How many relays are connected now.
    pub fn connected(&self) -> usize {
        lock(&self.inbox).up
    }
}

impl Transport for Relays {
    fn send(&self, msg: &Msg) {
        if let Some(out) = &self.out {
            let _ = out.send(msg.to_line());
        }
    }

    fn try_recv(&self) -> Option<Event> {
        lock(&self.inbox).events.pop_front()
    }
}

impl Drop for Relays {
    fn drop(&mut self) {
        // The sending thread sends what is queued (a goodbye), then the connections close.
        self.out.take();
    }
}

/// Packs and signs the frames, and hands each event to every relay's connection.
fn sender_thread(lines: &Receiver<String>, outs: &[Sender<Arc<String>>], keys: &Keys, room: &str, inbox: &Mutex<Inbox>, waker: &Waker) {
    let mut frame = 0u64;
    let mut queue: VecDeque<String> = VecDeque::new();
    let send = |content: &str| match keys.event(room, content) {
        Ok(event) => {
            let text = Arc::new(json!(["EVENT", event]).to_string());
            for out in outs {
                let _ = out.send(Arc::clone(&text));
            }
        }
        Err(e) => log::warn!("live session: a message for the relays could not be signed: {e}"),
    };
    loop {
        let mut got = Vec::new();
        let ended = match lines.recv_timeout(TICK) {
            Ok(line) => {
                got.push(line);
                loop {
                    match lines.try_recv() {
                        Ok(line) => got.push(line),
                        Err(TryRecvError::Empty) => break false,
                        Err(TryRecvError::Disconnected) => break true,
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => false,
            Err(RecvTimeoutError::Disconnected) => true,
        };
        queue.extend(pack(got, &mut frame));
        if ended {
            for content in queue.drain(..) {
                send(&content);
            }
            return;
        }
        for _ in 0..PER_TICK {
            let Some(content) = queue.pop_front() else { break };
            send(&content);
        }
        let mut i = lock(inbox);
        if !i.said_lost
            && let Some(since) = i.down_since
            && since.elapsed() >= GRACE
        {
            i.said_lost = true;
            let why = i.last_error.clone().unwrap_or_else(|| "no answer".to_owned());
            i.events.push_back(Event::Lost(format!("no relay could be reached ({why})")));
            drop(i);
            waker();
        }
    }
}

/// One relay's connection: kept up while the session lasts.
fn relay_thread(url: &str, room: &str, me: &str, rx: &Receiver<Arc<String>>, inbox: &Mutex<Inbox>, waker: &Waker) {
    let sub = random::<8>().map(|b| hex(&b)).unwrap_or_else(|_| "live".to_owned());
    let mut wait = Duration::from_secs(1);
    loop {
        match connect(url) {
            Ok((mut ws, tcp)) => {
                wait = Duration::from_secs(1);
                let req = json!(["REQ", sub, {"kinds": [KIND], "#t": [room]}]).to_string();
                let ended = ws.send(Message::text(req)).map_err(|e| e.to_string()).and_then(|()| {
                    let _ = tcp.set_read_timeout(Some(POLL));
                    lock(inbox).connected();
                    waker();
                    let ended = connection(&mut ws, url, room, me, rx, inbox, waker);
                    lock(inbox).disconnected(ended.as_ref().err().cloned().unwrap_or_default());
                    ended
                });
                match ended {
                    Ok(()) => {
                        let _ = ws.close(None);
                        let _ = ws.flush();
                        return;
                    }
                    Err(why) => {
                        log::info!("live session: relay {url}: {why}");
                        lock(inbox).last_error = Some(format!("{url}: {why}"));
                    }
                }
            }
            Err(why) => {
                log::info!("live session: relay {url}: {why}");
                lock(inbox).last_error = Some(format!("{url}: {why}"));
            }
        }
        // Waits before trying again; what is sent meanwhile does not reach this relay (the
        // others resend what is missing when one is back). Ends with the session.
        let until = Instant::now() + wait;
        loop {
            match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        wait = (wait * 2).min(Duration::from_secs(30));
    }
}

/// Sends what is queued and takes what arrives, until the session ends (`Ok`) or the connection
/// fails (why).
fn connection(
    ws: &mut WebSocket<Stream>,
    url: &str,
    room: &str,
    me: &str,
    rx: &Receiver<Arc<String>>,
    inbox: &Mutex<Inbox>,
    waker: &Waker,
) -> Result<(), String> {
    let mut pinged = Instant::now();
    loop {
        loop {
            match rx.try_recv() {
                Ok(text) => ws.send(Message::text(text.as_str())).map_err(|e| e.to_string())?,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }
        if pinged.elapsed() >= PING_EVERY {
            ws.send(Message::Ping(Vec::new().into())).map_err(|e| e.to_string())?;
            pinged = Instant::now();
        }
        match ws.read() {
            Ok(Message::Text(text)) => {
                let v: Value = serde_json::from_str(text.as_str()).unwrap_or_default();
                match v[0].as_str() {
                    Some("EVENT") => {
                        let e = &v[2];
                        let ours =
                            e["kind"].as_u64() == Some(KIND) && e["tags"].as_array().is_some_and(|t| t.iter().any(|t| t[0] == TAG && t[1] == room));
                        if ours
                            && e["pubkey"].as_str() != Some(me)
                            && let (Some(id), Some(from), Some(content)) = (e["id"].as_str(), e["pubkey"].as_str(), e["content"].as_str())
                        {
                            lock(inbox).take(id, from, content);
                            waker();
                        }
                    }
                    Some("OK") if v[2] == json!(false) => log::warn!("live session: relay {url} refused a message: {}", v[3]),
                    Some("NOTICE") => log::info!("live session: relay {url} says: {}", v[1]),
                    Some("CLOSED") => return Err(format!("it ended the subscription: {}", v[2])),
                    _ => {}
                }
            }
            Ok(Message::Close(_)) => return Err("it closed the connection".to_owned()),
            Ok(_) => {}
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// A relay's address.
struct Address {
    tls: bool,
    host: String,
    port: u16,
}

impl Address {
    fn parse(url: &str) -> Result<Self, String> {
        let bad = || format!("{url} is not a relay's address (wss://…)");
        let (tls, rest) = if let Some(r) = url.strip_prefix("wss://") {
            (true, r)
        } else if let Some(r) = url.strip_prefix("ws://") {
            (false, r)
        } else {
            return Err(bad());
        };
        let authority = rest.split(['/', '?']).next().unwrap_or_default();
        let (host, port) = match authority.rsplit_once(':') {
            Some((h, p)) => (h, p.parse::<u16>().map_err(|_| bad())?),
            None => (authority, if tls { 443 } else { 80 }),
        };
        if host.is_empty() {
            return Err(bad());
        }
        Ok(Self { tls, host: host.to_owned(), port })
    }
}

/// A connection, encrypted or not.
enum Stream {
    Plain(TcpStream),
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, TcpStream>>),
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(s) => s.read(buf),
            Self::Tls(s) => s.read(buf),
        }
    }
}

impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(s) => s.write(buf),
            Self::Tls(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::Plain(s) => s.flush(),
            Self::Tls(s) => s.flush(),
        }
    }
}

/// TLS as the forge client does it: Mozilla's roots and the system's store.
fn tls_config() -> Result<Arc<rustls::ClientConfig>, String> {
    static CONFIG: OnceLock<Result<Arc<rustls::ClientConfig>, String>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let mut roots = rustls::RootCertStore::empty();
            for c in webpki_root_certs::TLS_SERVER_ROOT_CERTS {
                let _ = roots.add(c.clone());
            }
            let system = rustls_native_certs::load_native_certs();
            for c in system.certs {
                let _ = roots.add(c);
            }
            let config = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .map_err(|e| e.to_string())?
                .with_root_certificates(roots)
                .with_no_client_auth();
            Ok(Arc::new(config))
        })
        .clone()
}

/// Connects to the relay at `url`: the WebSocket, and its socket (to set its timeouts).
fn connect(url: &str) -> Result<(WebSocket<Stream>, TcpStream), String> {
    let address = Address::parse(url)?;
    let addr = (address.host.as_str(), address.port)
        .to_socket_addrs()
        .map_err(|e| e.to_string())?
        .next()
        .ok_or_else(|| format!("{} has no address", address.host))?;
    let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(10)).map_err(|e| e.to_string())?;
    tcp.set_nodelay(true).map_err(|e| e.to_string())?;
    tcp.set_read_timeout(Some(Duration::from_secs(10))).map_err(|e| e.to_string())?;
    tcp.set_write_timeout(Some(Duration::from_secs(10))).map_err(|e| e.to_string())?;
    let handle = tcp.try_clone().map_err(|e| e.to_string())?;
    let stream = if address.tls {
        let name = rustls::pki_types::ServerName::try_from(address.host.clone()).map_err(|e| e.to_string())?;
        let conn = rustls::ClientConnection::new(tls_config()?, name).map_err(|e| e.to_string())?;
        Stream::Tls(Box::new(rustls::StreamOwned::new(conn, tcp)))
    } else {
        Stream::Plain(tcp)
    };
    match tungstenite::client::client(url, stream) {
        Ok((ws, _)) => Ok((ws, handle)),
        Err(tungstenite::HandshakeError::Failure(e)) => Err(e.to_string()),
        Err(tungstenite::HandshakeError::Interrupted(_)) => Err("the connection timed out".to_owned()),
    }
}

/// A minimal relay on this machine, for tests and demonstrations: it checks each event's
/// signature and passes it on to the subscriptions it matches (`kinds` and `#t`), keeping none.
pub struct LocalRelay {
    port: u16,
    stop: Arc<AtomicBool>,
    hub: Arc<Mutex<RelayHub>>,
    passed: Arc<AtomicUsize>,
}

#[derive(Default)]
struct RelayHub {
    next: usize,
    conns: Vec<RelayConn>,
    /// Every content passed on, for tests to look at what a relay sees.
    contents: Vec<String>,
}

struct RelayConn {
    id: usize,
    out: Sender<String>,
    subs: Vec<(String, Value)>,
}

impl LocalRelay {
    /// Listens on `bind` (`127.0.0.1:0` for any free port on this machine).
    pub fn start(bind: &str) -> std::io::Result<Self> {
        let listener = TcpListener::bind(bind)?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let stop = Arc::new(AtomicBool::new(false));
        let hub: Arc<Mutex<RelayHub>> = Arc::default();
        let passed = Arc::new(AtomicUsize::new(0));
        {
            let (stop, hub, passed) = (Arc::clone(&stop), Arc::clone(&hub), Arc::clone(&passed));
            std::thread::Builder::new().name("local-relay".into()).spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let (stop, hub, passed) = (Arc::clone(&stop), Arc::clone(&hub), Arc::clone(&passed));
                            let _ = std::thread::Builder::new().name("local-relay-conn".into()).spawn(move || serve(stream, &stop, &hub, &passed));
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(20)),
                        Err(e) => log::warn!("local relay: {e}"),
                    }
                }
            })?;
        }
        Ok(Self { port, stop, hub, passed })
    }

    /// Its address, for [`Relays::join`].
    pub fn url(&self) -> String {
        format!("ws://127.0.0.1:{}", self.port)
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// How many events it passed on.
    pub fn passed(&self) -> usize {
        self.passed.load(Ordering::Relaxed)
    }

    /// The contents of the events it passed on: all a relay learns of a session.
    pub fn contents(&self) -> Vec<String> {
        self.hub.lock().map(|h| h.contents.clone()).unwrap_or_default()
    }

    /// Drops every connection (as a relay that restarts), keeping on listening.
    pub fn drop_connections(&self) {
        if let Ok(mut h) = self.hub.lock() {
            h.conns.clear();
        }
    }
}

impl Drop for LocalRelay {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn matches(filter: &Value, event: &Value) -> bool {
    let kind_ok = filter["kinds"].as_array().is_none_or(|k| k.iter().any(|k| *k == event["kind"]));
    let tags_ok = filter
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some((k.strip_prefix('#')?, v.as_array()?)))
        .all(|(name, wanted)| event["tags"].as_array().is_some_and(|tags| tags.iter().any(|t| t[0] == name && wanted.contains(&t[1]))));
    kind_ok && tags_ok
}

fn serve(stream: TcpStream, stop: &AtomicBool, hub: &Mutex<RelayHub>, passed: &AtomicUsize) {
    let _ = stream.set_nonblocking(false);
    let Ok(handle) = stream.try_clone() else { return };
    let Ok(mut ws) = tungstenite::accept(stream) else { return };
    let _ = handle.set_read_timeout(Some(POLL));
    let (out, rx) = channel::<String>();
    let id = {
        let Ok(mut h) = hub.lock() else { return };
        h.next += 1;
        let id = h.next;
        h.conns.push(RelayConn { id, out, subs: Vec::new() });
        id
    };
    while !stop.load(Ordering::Relaxed) {
        // Dropped from the hub (drop_connections): the connection ends.
        if hub.lock().map(|h| !h.conns.iter().any(|c| c.id == id)).unwrap_or(true) {
            break;
        }
        while let Ok(text) = rx.try_recv() {
            if ws.send(Message::text(text)).is_err() {
                break;
            }
        }
        let text = match ws.read() {
            Ok(Message::Text(t)) => t.as_str().to_owned(),
            Ok(Message::Close(_)) => break,
            Ok(_) => continue,
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
            Err(_) => break,
        };
        let v: Value = serde_json::from_str(&text).unwrap_or_default();
        let Ok(mut h) = hub.lock() else { break };
        match v[0].as_str() {
            Some("EVENT") => {
                let event = &v[1];
                let ok = verify(event);
                let reply = json!(["OK", event["id"], ok, if ok { "" } else { "invalid: bad signature" }]).to_string();
                if let Some(c) = h.conns.iter().find(|c| c.id == id) {
                    let _ = c.out.send(reply);
                }
                if ok {
                    passed.fetch_add(1, Ordering::Relaxed);
                    let content = event["content"].as_str().unwrap_or_default().to_owned();
                    h.contents.push(content);
                    for c in &h.conns {
                        for (sub, filter) in &c.subs {
                            if matches(filter, event) {
                                let _ = c.out.send(json!(["EVENT", sub, event]).to_string());
                            }
                        }
                    }
                }
            }
            Some("REQ") => {
                if let (Some(sub), Some(c)) = (v[1].as_str(), h.conns.iter_mut().find(|c| c.id == id)) {
                    c.subs.retain(|(s, _)| s != sub);
                    c.subs.push((sub.to_owned(), v[2].clone()));
                    let _ = c.out.send(json!(["EOSE", sub]).to_string());
                }
            }
            Some("CLOSE") => {
                if let (Some(sub), Some(c)) = (v[1].as_str(), h.conns.iter_mut().find(|c| c.id == id)) {
                    c.subs.retain(|(s, _)| s != sub);
                }
            }
            _ => {}
        }
    }
    if let Ok(mut h) = hub.lock() {
        h.conns.retain(|c| c.id != id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_longer_than_an_event_comes_back_whole() {
        let big = Msg::Update { peer: 9, update: vec![7; 3 * MAX_CONTENT] };
        let long = big.to_line();
        let short = Msg::Bye { peer: 7 }.to_line();
        let mut frame = 0;
        let contents = pack(vec![short.clone(), long.clone(), short.clone()], &mut frame);
        assert!(contents.len() > 3, "the long frame is cut into parts");
        assert!(contents.iter().all(|c| c.len() <= MAX_CONTENT + 32));
        let mut inbox = Inbox::default();
        // Parts arrive in any order, and some twice.
        let mut order: Vec<usize> = (0..contents.len()).rev().collect();
        order.push(1);
        for i in order {
            inbox.take(&format!("id{i}"), "peer", &contents[i]);
            inbox.take(&format!("id{i}"), "peer", &contents[i]);
        }
        let byes = inbox.events.iter().filter(|e| **e == Event::Message(Msg::Bye { peer: 7 })).count();
        assert_eq!(byes, 2, "each short frame once");
        let bigs = inbox.events.iter().filter(|e| **e == Event::Message(big.clone())).count();
        assert_eq!(bigs, 1, "the long frame once, put together");
        assert!(inbox.parts.is_empty());
    }

    #[test]
    fn a_signed_event_verifies_and_a_changed_one_does_not() {
        let keys = Keys::new().unwrap();
        let mut event = keys.event("room", "hello").unwrap();
        assert!(verify(&event));
        event["content"] = json!("hullo");
        assert!(!verify(&event));
    }
}
