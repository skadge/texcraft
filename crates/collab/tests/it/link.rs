//! The TCP link: a host passes each guest's messages on to the others.

use std::sync::Arc;
use std::time::{Duration, Instant};

use texcraft_collab::net::Link;
use texcraft_collab::{Event, Msg, Transport};

#[cfg(test)]
fn wait_for(link: &dyn Transport, what: impl Fn(&Msg) -> bool) -> Msg {
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until {
        match link.try_recv() {
            Some(Event::Message(m)) if what(&m) => return m,
            Some(_) => {}
            None => std::thread::sleep(Duration::from_millis(10)),
        }
    }
    panic!("nothing arrived in time");
}

#[test]
fn the_host_passes_messages_between_guests() {
    let host = Link::host(0, Arc::new(|| {})).unwrap();
    let address = format!("127.0.0.1:{}", host.port().unwrap());
    let b = Link::join(&address, Arc::new(|| {})).unwrap();
    let c = Link::join(&address, Arc::new(|| {})).unwrap();
    b.send(&Msg::Hello { peer: 2, name: "B".into(), project: None, was: None, watcher: false });
    wait_for(&host, |m| matches!(m, Msg::Hello { peer: 2, .. }));
    // Both connections are in before C speaks.
    let until = Instant::now() + Duration::from_secs(5);
    while host.connections() < 2 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    c.send(&Msg::Update { peer: 3, update: vec![1, 2, 3] });
    assert_eq!(wait_for(&b, |m| matches!(m, Msg::Update { .. })), Msg::Update { peer: 3, update: vec![1, 2, 3] });
    host.send(&Msg::Hello { peer: 1, name: "A".into(), project: None, was: None, watcher: false });
    wait_for(&b, |m| matches!(m, Msg::Hello { peer: 1, .. }));
    wait_for(&c, |m| matches!(m, Msg::Hello { peer: 1, .. }));
    // B leaves: the host and C hear it.
    drop(b);
    wait_for(&host, |m| *m == Msg::Bye { peer: 2 });
    wait_for(&c, |m| *m == Msg::Bye { peer: 2 });
}
