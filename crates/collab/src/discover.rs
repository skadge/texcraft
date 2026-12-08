//! Finding a live project's session on the local network (docs/collaboration-roadmap.md, L4):
//! the copy that hosts announces it under the room's public name ([`crate::seal::room_id`]),
//! and the other copies of the project look for that name. Nothing in the announcement links it
//! to the project; the session itself is sealed with the room key.
//!
//! On the desktop, over mDNS (`_texcraft._tcp`, [`Mdns`]); in tests, an in-process
//! [`Nearby`].

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// A session found on the network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The host's name, as they gave it.
    pub name: String,
    /// Where to join it, `host:port`; several, separated by commas, to try in turn (the local
    /// network's addresses first).
    pub address: String,
}

/// Announcing and finding sessions.
pub trait Discovery: Send {
    /// Announces this copy's session of room `room` on `port`, under `name`.
    fn announce(&mut self, room: &str, port: u16, name: &str) -> Result<(), String>;
    /// Stops announcing.
    fn withdraw(&mut self);
    /// Looks for sessions of room `room` from now on (one room at a time).
    fn look(&mut self, room: &str) -> Result<(), String>;
    /// The sessions of the room looked for, found so far and still there (not this copy's own).
    fn found(&mut self) -> Vec<Found>;
}

/// An in-process network, for tests: every [`Nearby`] made from one sees the others'.
#[derive(Clone, Default)]
pub struct Neighbourhood {
    announced: Arc<Mutex<BTreeMap<(String, usize), Found>>>,
    next: Arc<Mutex<usize>>,
}

impl Neighbourhood {
    pub fn new() -> Self {
        Self::default()
    }

    /// A copy on this network.
    pub fn join(&self) -> Nearby {
        let id = self.next.lock().map(|mut n| {
            *n += 1;
            *n
        });
        Nearby { hood: self.clone(), id: id.unwrap_or_default(), room: None }
    }
}

/// One copy on a [`Neighbourhood`].
pub struct Nearby {
    hood: Neighbourhood,
    id: usize,
    room: Option<String>,
}

impl Discovery for Nearby {
    fn announce(&mut self, room: &str, port: u16, name: &str) -> Result<(), String> {
        let mut a = self.hood.announced.lock().map_err(|_| "poisoned".to_owned())?;
        a.insert((room.to_owned(), self.id), Found { name: name.to_owned(), address: format!("127.0.0.1:{port}") });
        Ok(())
    }

    fn withdraw(&mut self) {
        if let Ok(mut a) = self.hood.announced.lock() {
            a.retain(|(_, id), _| *id != self.id);
        }
    }

    fn look(&mut self, room: &str) -> Result<(), String> {
        self.room = Some(room.to_owned());
        Ok(())
    }

    fn found(&mut self) -> Vec<Found> {
        let Some(room) = &self.room else { return Vec::new() };
        let Ok(a) = self.hood.announced.lock() else { return Vec::new() };
        a.iter().filter(|((r, id), _)| r == room && *id != self.id).map(|(_, f)| f.clone()).collect()
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use mdns::Mdns;

#[cfg(not(target_arch = "wasm32"))]
mod mdns {
    use mdns_sd::{Receiver, ServiceDaemon, ServiceEvent, ServiceInfo};
    use std::collections::BTreeMap;

    use super::{Discovery, Found};

    const SERVICE: &str = "_texcraft._tcp.local.";

    /// Sessions announced and found over mDNS on the local network.
    pub struct Mdns {
        daemon: ServiceDaemon,
        /// This copy's announcement: its full name.
        mine: Option<String>,
        /// The room looked for, and the events of the search.
        looking: Option<(String, Receiver<ServiceEvent>)>,
        /// Found, by full name.
        seen: BTreeMap<String, Found>,
    }

    impl Mdns {
        pub fn new() -> Result<Self, String> {
            let daemon = ServiceDaemon::new().map_err(|e| e.to_string())?;
            Ok(Self { daemon, mine: None, looking: None, seen: BTreeMap::new() })
        }
    }

    impl Discovery for Mdns {
        fn announce(&mut self, room: &str, port: u16, name: &str) -> Result<(), String> {
            self.withdraw();
            // A random instance name: the host's name travels in the TXT record only.
            let mut bytes = [0u8; 6];
            getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
            let instance: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
            let host = format!("texcraft-{instance}.local.");
            let props = [("room", room), ("name", name)];
            let info = ServiceInfo::new(SERVICE, &instance, &host, "", port, &props[..]).map_err(|e| e.to_string())?.enable_addr_auto();
            let full = info.get_fullname().to_owned();
            self.daemon.register(info).map_err(|e| e.to_string())?;
            self.mine = Some(full);
            Ok(())
        }

        fn withdraw(&mut self) {
            if let Some(full) = self.mine.take() {
                let _ = self.daemon.unregister(&full);
            }
        }

        fn look(&mut self, room: &str) -> Result<(), String> {
            if self.looking.as_ref().is_some_and(|(r, _)| r == room) {
                return Ok(());
            }
            if self.looking.is_some() {
                let _ = self.daemon.stop_browse(SERVICE);
            }
            self.seen.clear();
            let events = self.daemon.browse(SERVICE).map_err(|e| e.to_string())?;
            self.looking = Some((room.to_owned(), events));
            Ok(())
        }

        fn found(&mut self) -> Vec<Found> {
            if let Some((room, events)) = &self.looking {
                while let Ok(event) = events.try_recv() {
                    match event {
                        ServiceEvent::ServiceResolved(s) if s.get_property_val_str("room") == Some(room.as_str()) => {
                            let mut ips: Vec<std::net::Ipv4Addr> = s.get_addresses_v4().into_iter().collect();
                            if ips.is_empty() {
                                continue;
                            }
                            // The local network's first, this machine's own last.
                            ips.sort_by_key(|ip| (ip.is_loopback(), !ip.is_private(), *ip));
                            let port = s.get_port();
                            let address = ips.iter().map(|ip| format!("{ip}:{port}")).collect::<Vec<_>>().join(",");
                            let name = s.get_property_val_str("name").unwrap_or_default().to_owned();
                            self.seen.insert(s.get_fullname().to_owned(), Found { name, address });
                        }
                        ServiceEvent::ServiceRemoved(_, full) => {
                            self.seen.remove(&full);
                        }
                        _ => {}
                    }
                }
            }
            let mine = self.mine.as_deref();
            self.seen.iter().filter(|(full, _)| Some(full.as_str()) != mine).map(|(_, f)| f.clone()).collect()
        }
    }

    impl Drop for Mdns {
        fn drop(&mut self) {
            self.withdraw();
            let _ = self.daemon.shutdown();
        }
    }
}
