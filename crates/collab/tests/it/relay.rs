//! Sessions through Nostr relays (L5): copies meet in a room on a relay, sealed, and carry on
//! when the relay drops them.

use std::sync::Arc;
use std::time::{Duration, Instant};

use texcraft_collab::relay::{LocalRelay, Relays};
use texcraft_collab::seal::{Sealed, room_id};
use texcraft_collab::{Event, Msg, Transport};

const KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

#[cfg(test)]
fn sealed(relay: &LocalRelay, me: u64) -> Sealed {
    let room = room_id(KEY).unwrap();
    let link = Relays::join(&[relay.url()], &room, Arc::new(|| {})).unwrap();
    Sealed::new(Box::new(link), KEY, me).unwrap()
}

/// What `t` receives within a few seconds, until `done` says enough.
fn gather(t: &dyn Transport, done: impl Fn(&[Event]) -> bool) -> Vec<Event> {
    gather_for(t, Duration::from_secs(10), done)
}

fn gather_for(t: &dyn Transport, wait: Duration, done: impl Fn(&[Event]) -> bool) -> Vec<Event> {
    let start = Instant::now();
    let mut got = Vec::new();
    while start.elapsed() < wait {
        while let Some(e) = t.try_recv() {
            got.push(e);
        }
        if done(&got) {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    got
}

fn said(events: &[Event], text: &str) -> bool {
    events.iter().any(|e| matches!(e, Event::Message(Msg::Say { message }) if message.text == text))
}

fn say(t: &dyn Transport, text: &str) {
    t.send(&Msg::Say { message: texcraft_collab::Message { peer: 1, name: "A".into(), time: String::new(), text: text.into() } });
}

#[test]
fn two_copies_meet_on_a_relay_which_sees_nothing_of_what_they_say() {
    let relay = LocalRelay::start("127.0.0.1:0").unwrap();
    let a = sealed(&relay, 1);
    let b = sealed(&relay, 2);
    // Both connected before anything is said (frames sent before are resent by the session).
    gather(&a, |e| e.contains(&Event::Back));
    gather(&b, |e| e.contains(&Event::Back));
    say(&a, "a secret word");
    let got = gather(&b, |e| said(e, "a secret word"));
    assert!(said(&got, "a secret word"), "{got:?}");
    // Taken once, though the relay echoes it to its sender too.
    assert!(!said(&gather_for(&a, Duration::from_millis(500), |_| false), "a secret word"));
    assert!(relay.passed() > 0);
    assert!(relay.contents().iter().all(|c| !c.contains("secret")), "the relay sees sealed frames only");
}

#[test]
fn a_dropped_connection_comes_back() {
    let relay = LocalRelay::start("127.0.0.1:0").unwrap();
    let a = sealed(&relay, 1);
    let b = sealed(&relay, 2);
    gather(&a, |e| e.contains(&Event::Back));
    gather(&b, |e| e.contains(&Event::Back));
    relay.drop_connections();
    let back = gather(&b, |e| e.contains(&Event::Back));
    assert!(back.contains(&Event::Back), "{back:?}");
    gather(&a, |e| e.contains(&Event::Back));
    say(&a, "after");
    assert!(said(&gather(&b, |e| said(e, "after")), "after"));
}
