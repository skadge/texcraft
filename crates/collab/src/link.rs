//! How copies reach each other, whatever carries the messages: TCP in the first version
//! ([`crate::net`]), an in-process hub in tests ([`Loopback`]).

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use crate::wire::Msg;

/// Called whenever something arrives, so a window that sleeps wakes up to show it.
pub type Waker = Arc<dyn Fn() + Send + Sync>;

/// `Send` on the desktop, where links run beside threads; nothing in the browser, where
/// everything runs on the page's one thread (its WebSocket is not `Send`).
#[cfg(not(target_arch = "wasm32"))]
pub trait MaybeSend: Send {}
#[cfg(not(target_arch = "wasm32"))]
impl<T: Send + ?Sized> MaybeSend for T {}
/// `Send` on the desktop; nothing in the browser.
#[cfg(target_arch = "wasm32")]
pub trait MaybeSend {}
#[cfg(target_arch = "wasm32")]
impl<T: ?Sized> MaybeSend for T {}

/// What a link reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Message(Msg),
    /// The connection to the others is lost.
    Lost(String),
    /// The connection is back (or made): what was sent meanwhile may not have arrived.
    Back,
}

/// A copy's way to the others.
pub trait Transport: MaybeSend {
    /// Sends `msg` to every other copy.
    fn send(&self, msg: &Msg);
    /// The next thing that arrived, if any.
    fn try_recv(&self) -> Option<Event>;
    /// Sends what waits for its turn now: the page is about to go, or to stop running.
    fn flush(&self) {}
    /// The port this copy listens on, when it is the host.
    fn port(&self) -> Option<u16> {
        None
    }
}

/// An in-process hub: every endpoint's messages reach all the others, in the order sent.
#[derive(Clone, Default)]
pub struct Loopback {
    ends: Arc<Mutex<Ends>>,
}

#[derive(Default)]
struct Ends {
    next: usize,
    list: Vec<(usize, Sender<Event>)>,
}

impl Loopback {
    pub fn new() -> Self {
        Self::default()
    }

    /// A new endpoint on the hub.
    pub fn connect(&self) -> LoopbackEnd {
        let (tx, rx) = channel();
        let id = {
            let mut ends = self.ends.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let id = ends.next;
            ends.next += 1;
            ends.list.push((id, tx));
            id
        };
        LoopbackEnd { id, hub: self.clone(), rx: Mutex::new(rx) }
    }
}

/// One endpoint of a [`Loopback`] hub; dropping it tells the others it left only if it said Bye.
pub struct LoopbackEnd {
    id: usize,
    hub: Loopback,
    rx: Mutex<Receiver<Event>>,
}

impl Transport for LoopbackEnd {
    fn send(&self, msg: &Msg) {
        if let Ok(ends) = self.hub.ends.lock() {
            for (_, tx) in ends.list.iter().filter(|(id, _)| *id != self.id) {
                let _ = tx.send(Event::Message(msg.clone()));
            }
        }
    }

    fn try_recv(&self) -> Option<Event> {
        self.rx.lock().ok()?.try_recv().ok()
    }
}

impl Drop for LoopbackEnd {
    fn drop(&mut self) {
        if let Ok(mut ends) = self.hub.ends.lock() {
            ends.list.retain(|(id, _)| *id != self.id);
        }
    }
}
