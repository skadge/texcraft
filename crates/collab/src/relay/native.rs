//! The desktop's link to the relays: a thread per relay over tungstenite and rustls, one that
//! packs and signs; and [`LocalRelay`], a relay of our own for tests.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tungstenite::{Message, WebSocket};

use super::{Address, GRACE, Inbox, Keys, PER_TICK, TICK, hex, millis, now_ms, pack, random, received, subscription, verify};
use crate::link::{Event, Transport, Waker};
use crate::wire::Msg;

/// How long a read waits before the queued frames are sent.
const POLL: Duration = Duration::from_millis(50);
/// How often an idle connection is pinged, so that it is not dropped.
const PING_EVERY: Duration = Duration::from_secs(30);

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
            && now_ms() - since >= millis(GRACE)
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
                let req = subscription(&sub, room);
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
                let came = received(text.as_str(), url, room, me, &mut lock(inbox))?;
                if came {
                    waker();
                }
            }
            Ok(Message::Close(_)) => return Err("it closed the connection".to_owned()),
            Ok(_) => {}
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(e) => return Err(e.to_string()),
        }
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
