//! Sealed frames (docs/collaboration.md §5.2, "Encryption"): every message between the copies of
//! a live project, whatever carries it, encrypted and authenticated with the room's frame key.
//! Only those who can read the project's repository have the room key, so only they can read or
//! send frames; a relay or a host passing frames on sees the sender's peer id and the sizes.
//!
//! The frame key and the room's public name are derived from the room key with HKDF-SHA256;
//! frames are AES-256-GCM with a random 96-bit nonce each.

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};

use crate::link::{Event, Transport};
use crate::wire::Msg;

const SALT: &[u8] = b"texcraft live room";

fn key_bytes(room_key: &str) -> Result<Vec<u8>, String> {
    let hex = room_key.trim();
    if hex.len() < 32 || !hex.len().is_multiple_of(2) {
        return Err("the room key is not usable".to_owned());
    }
    (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| "the room key is not usable".to_owned())).collect()
}

fn derive(room_key: &str, info: &[u8]) -> Result<[u8; 32], String> {
    let ikm = key_bytes(room_key)?;
    let mut out = [0u8; 32];
    hkdf::Hkdf::<sha2::Sha256>::new(Some(SALT), &ikm).expand(info, &mut out).map_err(|_| "the room key is not usable".to_owned())?;
    Ok(out)
}

/// The room's public name: what a relay or a local network sees of it, and nothing that links
/// it to the project (hexadecimal, 32 digits).
pub fn room_id(room_key: &str) -> Result<String, String> {
    let id = derive(room_key, b"room id")?;
    Ok(id[..16].iter().map(|b| format!("{b:02x}")).collect())
}

/// A transport whose frames are sealed with a room's frame key. Frames that are not sealed, or
/// sealed with another key, are dropped. A plain `Bye` is what a host makes for a connection that
/// dropped: it is let through only where there is a host ([`Sealed::hosted`]).
pub struct Sealed {
    inner: Box<dyn Transport>,
    cipher: Aes256Gcm,
    me: u64,
    /// Frames refused so far: a copy of another room, or someone without the key.
    refused: std::sync::atomic::AtomicUsize,
    hosted: bool,
}

impl Sealed {
    /// Seals `inner`'s frames with the frame key of the room whose key is `room_key`; `me` is
    /// this copy's peer id, sent in the clear so a host can tell its connections apart.
    pub fn new(inner: Box<dyn Transport>, room_key: &str, me: u64) -> Result<Self, String> {
        let key = derive(room_key, b"frame key")?;
        let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| "the room key is not usable".to_owned())?;
        Ok(Self { inner, cipher, me, refused: std::sync::atomic::AtomicUsize::new(0), hosted: false })
    }

    /// The frames go through a host, which says itself when a connection drops.
    pub fn hosted(mut self) -> Self {
        self.hosted = true;
        self
    }

    /// How many frames were refused: not sealed, or not with this room's key.
    pub fn refused(&self) -> usize {
        self.refused.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn open(&self, nonce: &[u8], data: &[u8]) -> Option<Msg> {
        if nonce.len() != 12 {
            return None;
        }
        let plain = self.cipher.decrypt(Nonce::from_slice(nonce), data).ok()?;
        Msg::from_line(std::str::from_utf8(&plain).ok()?)
    }
}

impl Transport for Sealed {
    fn send(&self, msg: &Msg) {
        let mut nonce = [0u8; 12];
        if getrandom::fill(&mut nonce).is_err() {
            log::warn!("live session: no random source: a message was not sent");
            return;
        }
        match self.cipher.encrypt(Nonce::from_slice(&nonce), msg.to_line().as_bytes()) {
            Ok(data) => self.inner.send(&Msg::Sealed { from: self.me, nonce: nonce.to_vec(), data }),
            Err(_) => log::warn!("live session: a message could not be sealed"),
        }
    }

    fn flush(&self) {
        self.inner.flush();
    }

    fn try_recv(&self) -> Option<Event> {
        loop {
            match self.inner.try_recv()? {
                Event::Message(Msg::Sealed { nonce, data, .. }) => match self.open(&nonce, &data) {
                    Some(msg) => return Some(Event::Message(msg)),
                    None => {
                        self.refused.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                },
                Event::Message(bye @ Msg::Bye { .. }) if self.hosted => return Some(Event::Message(bye)),
                Event::Message(_) => {
                    self.refused.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
                other @ (Event::Lost(_) | Event::Back) => return Some(other),
            }
        }
    }

    fn port(&self) -> Option<u16> {
        self.inner.port()
    }
}
