//! The browser's link to the relays: one page WebSocket per relay (web-sys). Frames are packed
//! and signed as on the desktop; with no threads, what is queued goes out, and dropped
//! connections are tried again, each time the session asks for what arrived (every frame).

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::{Rc, Weak};

use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{CloseEvent, MessageEvent, WebSocket};

use super::{Address, GRACE, Inbox, Keys, PER_TICK, TICK, hex, millis, now_ms, pack, random, received, subscription};
use crate::link::{Event, Transport, Waker};
use crate::wire::Msg;

/// The longest wait before a dropped relay is tried again.
const RETRY_MAX_MS: i64 = 30_000;

/// The page's calls into a connection; kept while it may call them.
struct Handlers {
    _open: Closure<dyn FnMut()>,
    _message: Closure<dyn FnMut(MessageEvent)>,
    _close: Closure<dyn FnMut(CloseEvent)>,
}

/// One relay's connection.
struct Conn {
    url: String,
    ws: Option<WebSocket>,
    open: bool,
    /// When to try again, after it dropped ([`now_ms`]).
    retry_at: i64,
    /// How long the next wait is.
    wait: i64,
    handlers: Option<Handlers>,
}

struct State {
    keys: Keys,
    room: String,
    sub: String,
    conns: Vec<Conn>,
    /// Frames' lines not packed yet.
    lines: Vec<String>,
    /// Events' contents to send, at most [`PER_TICK`] each [`TICK`].
    queue: VecDeque<String>,
    frame: u64,
    sent_at: i64,
    inbox: Inbox,
    waker: Waker,
}

/// A session's link to the others through relays, in the browser.
pub struct Relays {
    state: Rc<RefCell<State>>,
    relays: Vec<String>,
}

impl std::fmt::Debug for Relays {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Relays").field("relays", &self.relays).finish_non_exhaustive()
    }
}

impl Relays {
    /// Meets the others in room `room` (its public name) through `relays` (`wss://` addresses).
    /// Connects in the background.
    pub fn join(relays: &[String], room: &str, waker: Waker) -> Result<Self, String> {
        let relays: Vec<String> = relays.iter().map(|r| r.trim().to_owned()).filter(|r| !r.is_empty()).collect();
        if relays.is_empty() {
            return Err("No relay is set for this project.".to_owned());
        }
        let https = web_sys::window().and_then(|w| w.location().protocol().ok()).is_some_and(|p| p == "https:");
        for r in &relays {
            let address = Address::parse(r)?;
            if https && !address.tls {
                return Err(format!(
                    "The relay at {}:{} is not reached over TLS (ws://): a page served over https reaches only wss:// relays.",
                    address.host, address.port
                ));
            }
        }
        let conns = relays.iter().map(|url| Conn { url: url.clone(), ws: None, open: false, retry_at: 0, wait: 1000, handlers: None }).collect();
        let state = State {
            keys: Keys::new()?,
            room: room.to_owned(),
            sub: random::<8>().map(|b| hex(&b)).unwrap_or_else(|_| "live".to_owned()),
            conns,
            lines: Vec::new(),
            queue: VecDeque::new(),
            frame: 0,
            sent_at: 0,
            inbox: Inbox::default(),
            waker,
        };
        let link = Self { state: Rc::new(RefCell::new(state)), relays };
        link.pump();
        Ok(link)
    }

    /// The relays used.
    pub fn relays(&self) -> &[String] {
        &self.relays
    }

    /// How many relays are connected now.
    pub fn connected(&self) -> usize {
        self.state.borrow().inbox.up
    }

    /// Connects what is not, sends what is due, and says when no relay was reached for long.
    fn pump(&self) {
        let now = now_ms();
        let count = self.state.borrow().conns.len();
        for i in 0..count {
            let due = {
                let s = self.state.borrow();
                s.conns[i].ws.is_none() && now >= s.conns[i].retry_at
            };
            if due {
                self.connect(i);
            }
        }
        let mut s = self.state.borrow_mut();
        let lines = std::mem::take(&mut s.lines);
        let mut frame = s.frame;
        let packed = pack(lines, &mut frame);
        s.frame = frame;
        s.queue.extend(packed);
        if !s.queue.is_empty() && now - s.sent_at >= millis(TICK) {
            s.sent_at = now;
            for _ in 0..PER_TICK {
                let Some(content) = s.queue.pop_front() else { break };
                send_now(&s, &content);
            }
        }
        if !s.inbox.said_lost
            && let Some(since) = s.inbox.down_since
            && now - since >= millis(GRACE)
        {
            s.inbox.said_lost = true;
            let why = s.inbox.last_error.clone().unwrap_or_else(|| "no answer".to_owned());
            s.inbox.events.push_back(Event::Lost(format!("no relay could be reached ({why})")));
        }
        // More to send: the page draws again soon, and sends it then.
        if !s.queue.is_empty() {
            (s.waker)();
        }
    }

    /// Opens relay `i`'s connection; its calls hold the state weakly, so that they do nothing
    /// once the session is gone.
    fn connect(&self, i: usize) {
        let url = self.state.borrow().conns[i].url.clone();
        let ws = match WebSocket::new(&url) {
            Ok(ws) => ws,
            Err(e) => {
                let mut s = self.state.borrow_mut();
                s.inbox.last_error = Some(format!("{url}: {e:?}"));
                retry_later(&mut s.conns[i]);
                return;
            }
        };
        let weak: Weak<RefCell<State>> = Rc::downgrade(&self.state);
        let open = {
            let weak = weak.clone();
            Closure::<dyn FnMut()>::new(move || {
                let Some(state) = weak.upgrade() else { return };
                let mut s = state.borrow_mut();
                let req = subscription(&s.sub, &s.room);
                let conn = &mut s.conns[i];
                conn.open = true;
                conn.wait = 1000;
                if let Some(ws) = &conn.ws
                    && let Err(e) = ws.send_with_str(&req)
                {
                    log::info!("live session: relay {}: {e:?}", conn.url);
                }
                s.inbox.connected();
                (s.waker)();
            })
        };
        let message = {
            let weak = weak.clone();
            Closure::<dyn FnMut(MessageEvent)>::new(move |e: MessageEvent| {
                let Some(state) = weak.upgrade() else { return };
                let Some(text) = e.data().as_string() else { return };
                let mut s = state.borrow_mut();
                let s = &mut *s;
                let (url, me) = (s.conns[i].url.clone(), s.keys.public.clone());
                match received(&text, &url, &s.room, &me, &mut s.inbox) {
                    Ok(true) => (s.waker)(),
                    Ok(false) => {}
                    Err(why) => {
                        log::info!("live session: relay {url}: {why}");
                        s.inbox.last_error = Some(format!("{url}: {why}"));
                        if let Some(ws) = &s.conns[i].ws
                            && let Err(e) = ws.close()
                        {
                            log::info!("live session: relay {url}: {e:?}");
                        }
                    }
                }
            })
        };
        let close = Closure::<dyn FnMut(CloseEvent)>::new(move |e: CloseEvent| {
            let Some(state) = weak.upgrade() else { return };
            let mut s = state.borrow_mut();
            let s = &mut *s;
            let conn = &mut s.conns[i];
            let why = if e.reason().is_empty() { format!("it closed the connection ({})", e.code()) } else { e.reason() };
            log::info!("live session: relay {}: {why}", conn.url);
            if conn.open {
                s.inbox.disconnected(format!("{}: {why}", conn.url));
            } else {
                s.inbox.last_error = Some(format!("{}: {why}", conn.url));
            }
            conn.open = false;
            // Its handlers stay until the next try: this one is running.
            conn.ws = None;
            retry_later(conn);
            (s.waker)();
        });
        ws.set_onopen(Some(open.as_ref().unchecked_ref()));
        ws.set_onmessage(Some(message.as_ref().unchecked_ref()));
        ws.set_onclose(Some(close.as_ref().unchecked_ref()));
        let mut s = self.state.borrow_mut();
        let conn = &mut s.conns[i];
        conn.ws = Some(ws);
        conn.handlers = Some(Handlers { _open: open, _message: message, _close: close });
    }
}

/// Waits longer each time before relay `conn` is tried again.
fn retry_later(conn: &mut Conn) {
    conn.retry_at = now_ms() + conn.wait;
    conn.wait = (conn.wait * 2).min(RETRY_MAX_MS);
}

/// Signs `content` as an event of the room and sends it to every relay connected now; one that
/// is not misses it (the others resend what is missing when it is back).
fn send_now(s: &State, content: &str) {
    match s.keys.event(&s.room, content) {
        Ok(event) => {
            let text = serde_json::json!(["EVENT", event]).to_string();
            for conn in s.conns.iter().filter(|c| c.open) {
                if let Some(ws) = &conn.ws
                    && let Err(e) = ws.send_with_str(&text)
                {
                    log::info!("live session: relay {}: {e:?}", conn.url);
                }
            }
        }
        Err(e) => log::warn!("live session: a message for the relays could not be signed: {e}"),
    }
}

impl Transport for Relays {
    fn send(&self, msg: &Msg) {
        self.state.borrow_mut().lines.push(msg.to_line());
        self.pump();
    }

    fn try_recv(&self) -> Option<Event> {
        self.pump();
        self.state.borrow_mut().inbox.events.pop_front()
    }

    fn flush(&self) {
        let mut s = self.state.borrow_mut();
        let lines = std::mem::take(&mut s.lines);
        let mut frame = s.frame;
        let packed = pack(lines, &mut frame);
        s.frame = frame;
        s.queue.extend(packed);
        let queue: Vec<String> = s.queue.drain(..).collect();
        for content in &queue {
            send_now(&s, content);
        }
    }
}

impl Drop for Relays {
    fn drop(&mut self) {
        // What is queued (a goodbye) goes out, then the connections close; their calls are taken
        // off first, so that the page calls nothing of a session that is gone.
        self.flush();
        let mut s = self.state.borrow_mut();
        for conn in &mut s.conns {
            if let Some(ws) = conn.ws.take() {
                ws.set_onopen(None);
                ws.set_onmessage(None);
                ws.set_onclose(None);
                if let Err(e) = ws.close() {
                    log::info!("live session: relay {}: {e:?}", conn.url);
                }
            }
        }
    }
}
