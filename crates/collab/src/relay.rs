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
use std::time::Duration;

use k256::schnorr::{Signature, SigningKey, VerifyingKey};
use serde_json::{Value, json};
use sha2::Digest;

use crate::link::Event;
use crate::wire::Msg;

#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(not(target_arch = "wasm32"))]
pub use native::{LocalRelay, Relays};
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
pub use web::Relays;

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

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| text.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok())).collect()
}

pub(crate) fn random<const N: usize>() -> Result<[u8; N], String> {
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
pub(crate) struct Keys {
    secret: SigningKey,
    pub(crate) public: String,
}

impl Keys {
    pub(crate) fn new() -> Result<Self, String> {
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
    pub(crate) fn event(&self, room: &str, content: &str) -> Result<Value, String> {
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
pub(crate) fn pack(lines: Vec<String>, frame: &mut u64) -> Vec<String> {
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
    /// When the first part came ([`now_ms`]).
    since: i64,
}

/// What arrived from the relays, and how they stand.
pub(crate) struct Inbox {
    pub(crate) events: VecDeque<Event>,
    seen: HashSet<String>,
    seen_order: VecDeque<String>,
    parts: HashMap<(String, u64), Parts>,
    /// Relays connected now.
    pub(crate) up: usize,
    /// Since when none is ([`now_ms`]).
    pub(crate) down_since: Option<i64>,
    /// Whether the session was said to be lost (and not back since).
    pub(crate) said_lost: bool,
    /// Why the last relay that failed did.
    pub(crate) last_error: Option<String>,
}

impl Default for Inbox {
    fn default() -> Self {
        Self {
            events: VecDeque::new(),
            seen: HashSet::new(),
            seen_order: VecDeque::new(),
            parts: HashMap::new(),
            up: 0,
            down_since: Some(now_ms()),
            said_lost: false,
            last_error: None,
        }
    }
}

impl Inbox {
    /// Takes an event's content from `from`, once.
    pub(crate) fn take(&mut self, id: &str, from: &str, content: &str) {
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
        let now = now_ms();
        self.parts.retain(|_, p| now - p.since < millis(PARTS_WAIT));
        let key = (from.to_owned(), frame);
        let parts = self.parts.entry(key.clone()).or_insert_with(|| Parts { count, got: BTreeMap::new(), since: now });
        if parts.count != count {
            return None;
        }
        parts.got.insert(index, part.to_owned());
        if parts.got.len() < count {
            return None;
        }
        self.parts.remove(&key).map(|p| p.got.into_values().collect())
    }

    pub(crate) fn connected(&mut self) {
        self.up += 1;
        self.down_since = None;
        self.said_lost = false;
        // Whatever went out while this relay was not reached is resent by the session: some of
        // the others may be on this one only.
        self.events.push_back(Event::Back);
    }

    pub(crate) fn disconnected(&mut self, why: String) {
        self.up = self.up.saturating_sub(1);
        if self.up == 0 {
            self.down_since = Some(now_ms());
        }
        self.last_error = Some(why);
    }
}

/// Takes a relay's message `text` (`url`'s) into `inbox`: an event of the room from another
/// copy (not `me`). Says whether one came; an error when the relay ended the subscription.
pub(crate) fn received(text: &str, url: &str, room: &str, me: &str, inbox: &mut Inbox) -> Result<bool, String> {
    let v: Value = serde_json::from_str(text).unwrap_or_default();
    match v[0].as_str() {
        Some("EVENT") => {
            let e = &v[2];
            let ours = e["kind"].as_u64() == Some(KIND) && e["tags"].as_array().is_some_and(|t| t.iter().any(|t| t[0] == TAG && t[1] == room));
            if ours
                && e["pubkey"].as_str() != Some(me)
                && let (Some(id), Some(from), Some(content)) = (e["id"].as_str(), e["pubkey"].as_str(), e["content"].as_str())
            {
                inbox.take(id, from, content);
                return Ok(true);
            }
        }
        Some("OK") if v[2] == json!(false) => log::warn!("live session: relay {url} refused a message: {}", v[3]),
        Some("NOTICE") => log::info!("live session: relay {url} says: {}", v[1]),
        Some("CLOSED") => return Err(format!("it ended the subscription: {}", v[2])),
        _ => {}
    }
    Ok(false)
}

/// The subscription a copy asks a relay for: the room's events.
pub(crate) fn subscription(sub: &str, room: &str) -> String {
    json!(["REQ", sub, {"kinds": [KIND], "#t": [room]}]).to_string()
}

/// Now, in milliseconds (a clock the browser has too).
pub(crate) fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub(crate) fn millis(d: Duration) -> i64 {
    i64::try_from(d.as_millis()).unwrap_or(i64::MAX)
}

/// A relay's address.
pub(crate) struct Address {
    pub(crate) tls: bool,
    pub(crate) host: String,
    pub(crate) port: u16,
}

impl Address {
    pub(crate) fn parse(url: &str) -> Result<Self, String> {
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
