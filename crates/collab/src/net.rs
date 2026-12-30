//! The first version's link between copies: plain TCP, one host that the others connect to, the
//! host passing every message on to everyone else (a star). Meant for a local network or one
//! machine; encryption, meeting through relays and the repository's permission come later
//! (docs/collaboration-roadmap.md, L4 and L5).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::link::{Event, Transport, Waker};
use crate::wire::Msg;

/// The longest line taken (a snapshot with figures in it can be large).
const MAX_LINE: usize = 64 << 20;

struct Conn {
    id: usize,
    peer: Option<u64>,
    out: Sender<String>,
    stream: TcpStream,
}

#[derive(Default)]
struct Hub {
    conns: Vec<Conn>,
    next: usize,
}

/// A copy's link to the others.
pub struct Link {
    inbox: Receiver<Event>,
    /// Host: every guest's connection. Guest: the one to the host.
    hub: Arc<Mutex<Hub>>,
    stop: Arc<AtomicBool>,
    host: Option<SocketAddr>,
}

impl std::fmt::Debug for Link {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Link").field("host", &self.host).finish_non_exhaustive()
    }
}

impl Link {
    /// Listens on `port` (0: any free port) on every interface, and passes messages on between
    /// the copies that connect.
    pub fn host(port: u16, waker: Waker) -> std::io::Result<Self> {
        let listener = TcpListener::bind(("0.0.0.0", port))?;
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?;
        let (tx, inbox) = channel();
        let hub: Arc<Mutex<Hub>> = Arc::default();
        let stop = Arc::new(AtomicBool::new(false));
        {
            let (hub, stop) = (Arc::clone(&hub), Arc::clone(&stop));
            std::thread::Builder::new().name("live-accept".into()).spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => accept(stream, &hub, &tx, &waker),
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(100)),
                        Err(e) => log::warn!("live session: accepting a connection: {e}"),
                    }
                }
            })?;
        }
        Ok(Self { inbox, hub, stop, host: Some(addr) })
    }

    /// Connects to the host at `address` (`host:port`; several separated by commas are tried in
    /// turn, as a session found on the network gives them).
    pub fn join(address: &str, waker: Waker) -> std::io::Result<Self> {
        let mut last = std::io::Error::new(std::io::ErrorKind::NotFound, format!("no address for {address}"));
        let mut connected = None;
        let several = address.contains(',');
        for one in address.split(',').map(str::trim).filter(|a| !a.is_empty()) {
            let Some(addr) = one.to_socket_addrs()?.next() else { continue };
            match TcpStream::connect_timeout(&addr, Duration::from_secs(if several { 2 } else { 5 })) {
                Ok(s) => {
                    connected = Some(s);
                    break;
                }
                Err(e) => last = e,
            }
        }
        let stream = connected.ok_or(last)?;
        stream.set_nodelay(true)?;
        let (tx, inbox) = channel();
        let hub: Arc<Mutex<Hub>> = Arc::default();
        let (out, rx) = channel::<String>();
        writer(stream.try_clone()?, rx)?;
        if let Ok(mut h) = hub.lock() {
            h.conns.push(Conn { id: 0, peer: None, out, stream: stream.try_clone()? });
        }
        std::thread::Builder::new().name("live-read".into()).spawn(move || {
            let why = read_lines(stream, |line| {
                if let Some(msg) = Msg::from_line(line) {
                    let _ = tx.send(Event::Message(msg));
                    waker();
                }
            });
            let _ = tx.send(Event::Lost(why));
            waker();
        })?;
        Ok(Self { inbox, hub, stop: Arc::new(AtomicBool::new(false)), host: None })
    }

    /// How many copies are connected to this one.
    pub fn connections(&self) -> usize {
        self.hub.lock().map(|h| h.conns.len()).unwrap_or(0)
    }
}

impl Transport for Link {
    /// The port this copy listens on, when it is the host.
    fn port(&self) -> Option<u16> {
        self.host.map(|a| a.port())
    }

    /// Sends `msg` to every other copy.
    fn send(&self, msg: &Msg) {
        let line = msg.to_line();
        if let Ok(hub) = self.hub.lock() {
            for c in &hub.conns {
                let _ = c.out.send(line.clone());
            }
        }
    }

    /// The next thing that arrived, if any.
    fn try_recv(&self) -> Option<Event> {
        self.inbox.try_recv().ok()
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Ok(hub) = self.hub.lock() {
            for c in &hub.conns {
                let _ = c.stream.shutdown(Shutdown::Both);
            }
        }
    }
}

/// A guest connected to the host: its writer, and a reader that passes its lines on.
fn accept(stream: TcpStream, hub: &Arc<Mutex<Hub>>, tx: &Sender<Event>, waker: &Waker) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_nodelay(true);
    let (out, rx) = channel::<String>();
    let (Ok(write_half), Ok(keep)) = (stream.try_clone(), stream.try_clone()) else { return };
    if writer(write_half, rx).is_err() {
        return;
    }
    let id = {
        let Ok(mut h) = hub.lock() else { return };
        let id = h.next;
        h.next += 1;
        h.conns.push(Conn { id, peer: None, out, stream: keep });
        id
    };
    let (hub, tx, waker) = (Arc::clone(hub), tx.clone(), Arc::clone(waker));
    let spawned = std::thread::Builder::new().name("live-guest".into()).spawn(move || {
        read_lines(stream, |line| {
            let Some(msg) = Msg::from_line(line) else { return };
            if let Ok(mut h) = hub.lock() {
                if let Msg::Hello { peer, .. } | Msg::Sealed { from: peer, .. } = &msg
                    && let Some(c) = h.conns.iter_mut().find(|c| c.id == id)
                {
                    c.peer = Some(*peer);
                }
                for c in h.conns.iter().filter(|c| c.id != id) {
                    let _ = c.out.send(line.to_owned());
                }
            }
            let _ = tx.send(Event::Message(msg));
            waker();
        });
        // Gone: the others hear it from the host.
        let peer = hub.lock().ok().and_then(|mut h| {
            let at = h.conns.iter().position(|c| c.id == id)?;
            let gone = h.conns.remove(at);
            gone.peer
        });
        if let Some(peer) = peer {
            let bye = Msg::Bye { peer };
            if let Ok(h) = hub.lock() {
                for c in &h.conns {
                    let _ = c.out.send(bye.to_line());
                }
            }
            let _ = tx.send(Event::Message(bye));
            waker();
        }
    });
    if spawned.is_err() {
        log::warn!("live session: no thread for a new connection");
    }
}

fn writer(mut stream: TcpStream, rx: Receiver<String>) -> std::io::Result<()> {
    std::thread::Builder::new().name("live-write".into()).spawn(move || {
        for line in rx {
            if stream.write_all(line.as_bytes()).and_then(|()| stream.write_all(b"\n")).is_err() {
                break;
            }
        }
    })?;
    Ok(())
}

/// Reads lines until the connection ends; says why it ended.
fn read_lines(stream: TcpStream, mut each: impl FnMut(&str)) -> String {
    let mut reader = BufReader::new(stream);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.by_ref().take(MAX_LINE as u64).read_until(b'\n', &mut buf) {
            Ok(0) => return "the connection was closed".to_owned(),
            Ok(_) if buf.last() != Some(&b'\n') && buf.len() >= MAX_LINE => return "a message was too large".to_owned(),
            Ok(_) => {
                if let Ok(line) = std::str::from_utf8(&buf) {
                    each(line.trim_end());
                }
            }
            Err(e) => return e.to_string(),
        }
    }
}
