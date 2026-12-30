//! Live projects (docs/collaboration.md §5.4–§5.6) over the in-memory backend: copies that take
//! turns, work apart and meet again, keep their document between runs, take in commits made
//! outside TeXCraft, and join a session with the work they did alone.

use serde_json::json;
use texcraft_collab::Loopback;
use texcraft_collab::backend::{Memory, Sources};
use texcraft_engine::Session;
use texcraft_engine::review::Author;

const MAIN: &str = "\\documentclass{article}\n\\begin{document}\nHello.\n\\end{document}\n";

fn store(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("texcraft-live-project-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// A person's copy: their name and key, the shared store for their kept documents.
fn person(name: &str, key: &str, store: &std::path::Path) -> Session {
    let mut s = Session::with_backend(Box::new(texcraft_compile::Unavailable("tests".into())));
    s.set_author(Some(Author::new(name, key.repeat(64 / key.len()))));
    s.set_live_store(store.join(name));
    s
}

fn text(s: &mut Session) -> String {
    let v = s.execute("file.read", &json!({"path": "main.tex"})).unwrap_or_default();
    v["text"].as_str().unwrap_or_default().to_owned()
}

fn write(s: &mut Session, text: &str) {
    s.execute("file.write", &json!({"path": "main.tex", "text": text})).unwrap_or_default();
}

fn settle(s: &mut Session) {
    assert!(s.live_repo_wait(10.0), "the backend did not settle: {}", s.execute("live.status", &json!({})).unwrap_or_default());
}

/// Ada shares her project; Bob opens it from the backend.
#[cfg(test)]
fn shared(name: &str) -> (Memory, Session, Session, std::path::PathBuf) {
    let dir = store(name);
    let backend = Memory::new();
    let mut ada = person("Ada", "a1", &dir);
    write(&mut ada, MAIN);
    ada.live_share_with(Box::new(backend.clone())).unwrap();
    settle(&mut ada);
    let mut bob = person("Bob", "b2", &dir);
    assert!(bob.live_open_with(Box::new(backend.clone())).unwrap());
    settle(&mut bob);
    (backend, ada, bob, dir)
}

#[test]
fn a_copy_opened_from_the_backend_gets_the_project_and_becomes_a_member() {
    let (backend, mut ada, mut bob, _) = shared("open");
    assert_eq!(text(&mut bob), text(&mut ada));
    let members = backend.store.lock().unwrap().members.len();
    assert_eq!(members, 2, "Bob did not add himself as a member");
}

#[test]
fn turns_through_the_backend_end_with_the_same_text() {
    let (_, mut ada, mut bob, _) = shared("turns");
    write(&mut bob, &MAIN.replace("Hello.", "Hello from Bob."));
    bob.live_checkpoint_soon();
    settle(&mut bob);
    ada.live_fetch();
    settle(&mut ada);
    assert_eq!(text(&mut ada), text(&mut bob));
    assert!(text(&mut ada).contains("Hello from Bob."));
}

#[test]
fn work_done_apart_merges_with_nothing_lost() {
    let (_, mut ada, mut bob, _) = shared("apart");
    write(&mut bob, &MAIN.replace("Hello.", "Hello. Bob's sentence."));
    write(&mut ada, &MAIN.replace("\\begin{document}\n", "\\begin{document}\nAda's opening.\n"));
    bob.live_checkpoint_soon();
    settle(&mut bob);
    // Ada publishes on a stale version: refused, she takes Bob's work in, and publishes again.
    ada.live_checkpoint_soon();
    settle(&mut ada);
    bob.live_fetch();
    settle(&mut bob);
    let merged = text(&mut ada);
    assert_eq!(text(&mut bob), merged);
    assert!(merged.contains("Ada's opening.") && merged.contains("Bob's sentence."), "a side's edit was lost: {merged:?}");
}

#[test]
fn a_copy_reopened_carries_on_from_its_kept_document() {
    let (backend, mut ada, mut bob, dir) = shared("kept");
    // Ada edits without publishing, and closes.
    write(&mut ada, &MAIN.replace("Hello.", "Hello, kept."));
    ada.live_step();
    let on_disk = text(&mut ada);
    drop(ada);
    // Meanwhile Bob publishes.
    write(&mut bob, &MAIN.replace("\\end{document}", "Bob's end.\n\\end{document}"));
    bob.live_checkpoint_soon();
    settle(&mut bob);
    // Ada opens the project again: her files as she left them, her kept document.
    let mut ada = person("Ada", "a1", &dir);
    write(&mut ada, &on_disk);
    assert!(ada.live_open_with(Box::new(backend.clone())).unwrap());
    settle(&mut ada);
    let t = text(&mut ada);
    assert!(t.contains("Hello, kept.") && t.contains("Bob's end."), "work was lost on reopening: {t:?}");
}

#[test]
fn a_change_made_outside_texcraft_is_merged_in() {
    let (backend, mut ada, _bob, _) = shared("outside");
    write(&mut ada, &MAIN.replace("\\begin{document}\n", "\\begin{document}\nLive line.\n"));
    ada.live_checkpoint_soon();
    settle(&mut ada);
    // A co-author using git alone changes another line.
    let published = text(&mut ada);
    let theirs = published.replace("Hello.", "Hello, by hand.");
    backend.edit_outside(Sources { files: vec![("main.tex".into(), theirs.into_bytes())], main: None, owned_dirs: Vec::new() });
    // Ada typed meanwhile on yet another line.
    write(&mut ada, &published.replace("\\end{document}", "Ada again.\n\\end{document}"));
    ada.live_fetch();
    settle(&mut ada);
    let t = text(&mut ada);
    assert!(t.contains("Hello, by hand.") && t.contains("Ada again.") && t.contains("Live line."), "a side was lost: {t:?}");
}

#[test]
fn joining_a_session_with_work_done_alone_brings_it_to_the_others() {
    let (backend, mut ada, mut bob, _) = shared("session");
    // Bob works alone, then joins Ada's session with his copy.
    write(&mut bob, &MAIN.replace("Hello.", "Hello, written alone."));
    let hub = Loopback::new();
    ada.live_host(Box::new(hub.connect()), "Ada").unwrap();
    bob.live_join_here(Box::new(hub.connect()), "loopback", "Bob").unwrap();
    for _ in 0..20 {
        ada.live_step();
        bob.live_step();
    }
    assert_eq!(text(&mut ada), text(&mut bob));
    assert!(text(&mut ada).contains("written alone"));
    // In the session, Ada (the host) commits for both, whoever asks.
    let before = backend.store.lock().unwrap().updates.len();
    bob.execute("project.sync", &json!({"background": true})).unwrap();
    let saved =
        step_until(&mut ada, &mut bob, |a, b| [a, b].into_iter().all(|s| s.execute("live.status", &json!({})).unwrap()["unsaved"] == json!(false)));
    assert!(saved, "Bob's Sync did not save the session's text");
    let store = backend.store.lock().unwrap();
    let new: Vec<&str> = store.updates.iter().skip(before).map(|u| u.author.as_str()).collect();
    assert_eq!(new, ["a1a1a1a1a1a1a1a1"], "not one commit, by the one who saves for both");
}

/// Over git, as the window does it: Ada shares her project live on its forge; Bob's copy of the
/// folder opens live; their turns meet through the live branch, and the sources' branch gets
/// ordinary commits a plain git user can pull.
#[test]
fn over_git_a_project_shared_live_opens_live_in_another_copy_and_turns_meet() -> Result<(), Box<dyn std::error::Error>> {
    use super::git::{TOKEN, clone_of, server, session, temp};
    use texcraft_engine::forge::Service;
    use texcraft_engine::forge::fake::Fake;
    let dir = temp("live")?;
    let fake = Fake::account(Service::GitHub, "", "ada", TOKEN);
    let server = server(&dir)?;
    let (a_dir, b_dir) = (dir.join("a"), dir.join("b"));
    let mut ada = session(&fake, &server);
    ada.set_author(Some(Author::new("Ada", "a1".repeat(32))));
    ada.set_live_store(dir.join("ada-store"));
    write(&mut ada, MAIN);
    ada.execute("project.save_as", &json!({"path": a_dir.display().to_string()}))?;
    ada.execute("forge.create_repository", &json!({"service": "github", "name": "paper", "token": TOKEN}))?;
    ada.execute("live.share", &json!({}))?;
    settle(&mut ada);
    let status = ada.execute("live.status", &json!({}))?;
    assert_eq!(status["live"], true, "{status}");
    assert!(server.get("refs/heads/texcraft-live").is_some(), "the live branch was not pushed");

    // Bob's copy of the folder (as a clone makes it) opens live; he signs in on his first fetch,
    // whatever sign-in this computer has and the server refuses.
    let mut bob = clone_of(&a_dir, &b_dir, &fake, &server)?;
    bob.set_author(Some(Author::new("Bob", "b2".repeat(32))));
    bob.set_live_store(dir.join("bob-store"));
    bob.execute("live.fetch", &json!({"token": TOKEN}))?;
    settle(&mut bob);
    assert!(bob.live_project(), "{}", bob.execute("live.status", &json!({}))?);
    assert_eq!(text(&mut bob), text(&mut ada));

    // Bob's turn, then Ada's.
    write(&mut bob, &MAIN.replace("Hello.", "Hello from Bob."));
    bob.execute("live.publish", &json!({"wait": 10}))?;
    let main_before = server.get("refs/heads/main");
    ada.execute("live.fetch", &json!({"wait": 10}))?;
    assert!(text(&mut ada).contains("Hello from Bob."));
    let now = text(&mut ada);
    write(&mut ada, &now.replace("\\end{document}", "Ada's end.\n\\end{document}"));
    let done = ada.execute("live.publish", &json!({"wait": 10}))?;
    assert!(done["error"].is_null(), "{done}");
    assert_ne!(server.get("refs/heads/main"), main_before, "the sources' branch did not move");
    bob.execute("live.fetch", &json!({"wait": 10}))?;
    assert_eq!(text(&mut bob), text(&mut ada));
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

/// Inviting through the forge (docs/collaboration.md §5.3): Ada invites Bob by his user name and
/// gives him the link, which holds no secret; Bob opens it and has the project live. With read
/// access only, Bob watches: his own edits are refused. Removing him moves the room to a new key.
#[test]
fn an_invited_person_opens_the_link_and_one_who_may_only_read_watches() -> Result<(), Box<dyn std::error::Error>> {
    use super::git::{TOKEN, server, session, temp};
    use texcraft_engine::forge::Service;
    use texcraft_engine::forge::fake::Fake;
    let dir = temp("invite")?;
    let fake = Fake::account(Service::GitHub, "", "ada", TOKEN);
    let server = server(&dir)?;
    let mut ada = session(&fake, &server);
    ada.set_author(Some(Author::new("Ada", "a1".repeat(32))));
    ada.set_live_store(dir.join("ada-store"));
    write(&mut ada, MAIN);
    ada.execute("project.save_as", &json!({"path": dir.join("a").display().to_string()}))?;
    ada.execute("forge.create_repository", &json!({"service": "github", "name": "paper", "token": TOKEN}))?;
    ada.execute("live.share", &json!({}))?;
    settle(&mut ada);

    fake.add_user("bob");
    let found = ada.execute("live.people", &json!({"search": "bo", "wait": 10}))?;
    assert!(found["search"]["found"].to_string().contains("bob"), "{found}");
    let invited = ada.execute("live.invite", &json!({"user": "bob", "wait": 10}))?;
    assert!(fake.invited().contains(&"bob".to_owned()), "bob was not invited on the forge: {invited}");
    let link = invited["link"].as_str().ok_or("no link")?.to_owned();
    assert!(!link.contains(TOKEN) && link.starts_with("texcraft://join#"), "{link}");

    // Bob accepts and opens the link.
    fake.accept("bob");
    let mut bob = session(&fake, &server);
    bob.set_author(Some(Author::new("Bob", "b2".repeat(32))));
    bob.set_live_store(dir.join("bob-store"));
    bob.execute("live.open_link", &json!({"link": link, "folder": dir.join("b").display().to_string(), "token": TOKEN}))?;
    settle(&mut bob);
    assert!(bob.live_project() && !bob.live_watching(), "{}", bob.execute("live.status", &json!({}))?);
    assert_eq!(text(&mut bob), text(&mut ada));

    // Carol may only read: she watches, and her edits are refused.
    fake.set_can_push(false);
    let mut carol = session(&fake, &server);
    carol.set_author(Some(Author::new("Carol", "c3".repeat(32))));
    carol.set_live_store(dir.join("carol-store"));
    carol.execute("live.open_link", &json!({"link": link, "folder": dir.join("c").display().to_string(), "token": TOKEN}))?;
    carol.live_repo_wait(10.0);
    assert!(carol.live_watching(), "{}", carol.execute("live.status", &json!({}))?);
    let refused = carol.execute("file.write", &json!({"path": "main.tex", "text": "Carol's text"}));
    assert!(refused.is_err(), "a watcher edited the project");
    let comment = carol.execute("review.comment", &json!({"path": "main.tex", "start": 0, "end": 1, "text": "Carol's comment"}));
    assert!(comment.is_err(), "a watcher commented");
    fake.set_can_push(true);

    // Removing Bob: off the forge, and a new room key on the live branch.
    let before = server.get("refs/heads/texcraft-live");
    let removed = ada.execute("live.remove", &json!({"user": "bob", "wait": 10}))?;
    assert!(!fake.members().contains_key("bob"), "{removed}");
    assert_ne!(server.get("refs/heads/texcraft-live"), before, "the room was not moved to a new key");
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

/// A live project's session is sealed with its room key: a copy of the project joins it, and a
/// copy without the key (joining into a new folder) is told the session is a live project's.
#[test]
fn a_live_projects_session_is_sealed_and_a_copy_without_its_key_is_told_why() {
    let (_, mut ada, mut bob, dir) = shared("sealed");
    let hub = Loopback::new();
    ada.live_host(Box::new(hub.connect()), "Ada").unwrap();
    assert_eq!(ada.execute("session.status", &json!({})).unwrap()["encrypted"], json!(true));
    bob.live_join_here(Box::new(hub.connect()), "loopback", "Bob").unwrap();
    let mut eve = person("Eve", "e5", &dir);
    eve.live_join(Box::new(hub.connect()), "loopback", dir.join("eve-folder"), "Eve").unwrap();
    write(&mut ada, &MAIN.replace("Hello.", "Hello, sealed."));
    for _ in 0..20 {
        ada.live_step();
        bob.live_step();
        eve.live_step();
    }
    assert!(text(&mut bob).contains("Hello, sealed."), "a member did not get the edit");
    assert!(!text(&mut eve).contains("Hello"), "a copy without the room key read the project");
    let status = eve.execute("session.status", &json!({})).unwrap();
    assert!(status["state"]["lost"].as_str().is_some_and(|w| w.contains("live project")), "{status}");
}

/// On one network, a copy of a live project finds the session another copy hosts, by itself,
/// and joins it with its own work; the session goes from the list when it ends.
#[test]
fn a_session_of_the_project_is_found_on_the_network_and_joined() {
    let (_, mut ada, mut bob, _) = shared("nearby");
    let net = texcraft_collab::discover::Neighbourhood::new();
    for s in [&mut ada, &mut bob] {
        let net = net.clone();
        s.set_live_discovery(std::sync::Arc::new(move || Ok(Box::new(net.join()))));
    }
    assert!(bob.live_nearby().is_empty());
    let hub = Loopback::new();
    ada.live_host(Box::new(hub.connect()), "Ada").unwrap();
    let found = bob.live_nearby();
    assert_eq!(found.len(), 1, "Ada's session was not found: {found:?}");
    assert_eq!(found[0].name, "Ada");
    // A copy of another project does not see it.
    let (_, _, mut other, _) = shared("nearby-other");
    let net2 = net.clone();
    other.set_live_discovery(std::sync::Arc::new(move || Ok(Box::new(net2.join()))));
    assert!(other.live_nearby().is_empty(), "another project's copy found the session");
    bob.live_join_here(Box::new(hub.connect()), &found[0].address, "Bob").unwrap();
    for _ in 0..10 {
        ada.live_step();
        bob.live_step();
    }
    assert!(bob.execute("session.status", &json!({})).unwrap()["peers"].to_string().contains("Ada"));
    bob.live_leave();
    ada.live_leave();
    assert!(bob.live_nearby().is_empty(), "the session stayed listed after it ended");
}

/// A commit made outside TeXCraft that changed the same passage as the live text: the live text
/// stays, the file is in conflict with both sides, and settling it (theirs here) is an edit that
/// the next checkpoint publishes.
#[test]
fn a_clash_with_a_commit_made_outside_is_settled_in_the_conflict_view() {
    let (backend, mut ada, mut bob, _) = shared("clash");
    let theirs = MAIN.replace("Hello.", "Hello, by hand.");
    backend.edit_outside(Sources { files: vec![("main.tex".into(), theirs.clone().into_bytes())], main: None, owned_dirs: Vec::new() });
    write(&mut ada, &MAIN.replace("Hello.", "Hello, live."));
    ada.live_fetch();
    settle(&mut ada);
    assert!(text(&mut ada).contains("Hello, live."), "the live text was not kept");
    let list = ada.execute("conflict.list", &json!({})).unwrap();
    assert!(list.to_string().contains("main.tex") && list.to_string().contains("by hand"), "{list}");
    ada.execute("conflict.resolve_file", &json!({"path": "main.tex", "choice": "theirs"})).unwrap();
    assert_eq!(text(&mut ada), theirs);
    ada.live_checkpoint_soon();
    settle(&mut ada);
    bob.live_fetch();
    settle(&mut bob);
    assert_eq!(text(&mut bob), theirs, "the settled text did not reach the others");
}

/// Steps both copies until `done`, for at most ten seconds (frames go through a relay's threads).
#[cfg(test)]
fn step_until(a: &mut Session, b: &mut Session, done: impl Fn(&mut Session, &mut Session) -> bool) -> bool {
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_secs(10) {
        a.live_step();
        b.live_step();
        if done(a, b) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    false
}

/// Online through a relay (as a public one, on this machine): two copies of a live project that
/// worked apart go online, meet in the project's room with no host, end with the same text,
/// talk, and one of them (not both) commits for the session; the relay sees none of the text.
#[test]
fn copies_of_a_live_project_meet_online_through_a_relay() {
    let relay = texcraft_collab::relay::LocalRelay::start("127.0.0.1:0").unwrap();
    let (_, mut ada, mut bob, _) = shared("online");
    write(&mut ada, &MAIN.replace("Hello.", "Hello from Ada's train."));
    write(&mut bob, &MAIN.replace("\\end{document}", "Bob's postscript.\n\\end{document}"));
    let relays = json!({"relays": [relay.url()]});
    ada.execute("session.online", &relays).unwrap();
    bob.execute("session.online", &relays).unwrap();
    let met = step_until(&mut ada, &mut bob, |a, b| {
        let (ta, tb) = (text(a), text(b));
        ta == tb && ta.contains("train") && ta.contains("postscript")
    });
    assert!(met, "the copies did not meet: {:?} / {:?}", text(&mut ada), text(&mut bob));
    let status = ada.execute("session.status", &json!({})).unwrap();
    assert_eq!(status["role"], json!("online"));
    assert_eq!(status["encrypted"], json!(true));
    assert!(status["peers"].to_string().contains("Bob"), "{status}");
    // Exactly one commits for the session.
    let committers =
        [&mut ada, &mut bob].into_iter().filter_map(|s| s.execute("live.status", &json!({})).ok()).filter(|s| s["committer"] == json!(true)).count();
    assert_eq!(committers, 1);
    ada.execute("session.say", &json!({"text": "see you at the station"})).unwrap();
    assert!(step_until(&mut ada, &mut bob, |_, b| b.live_messages().iter().any(|m| m.text.contains("station"))));
    assert!(relay.contents().iter().all(|c| !c.contains("train") && !c.contains("station")), "the relay read the session");
    // Bob leaves: Ada sees it.
    bob.live_leave();
    assert!(step_until(&mut ada, &mut bob, |a, _| a.live_peers().is_empty()), "Bob's leaving was not seen");
}

/// The passage a copy's thread `id` is on, read from that copy's text.
#[cfg(test)]
fn passage(s: &mut Session, id: texcraft_engine::review::Id) -> Option<String> {
    let t = s.review().get(id)?.clone();
    Some(text(s).chars().skip(t.anchor.start).take(t.anchor.end - t.anchor.start).collect())
}

/// In a session, the review is shared as it is made: a comment reaches the other copy on its
/// passage though that copy was typing before it at the same time, two replies made at once are
/// both kept, and resolving and deleting reach the other copy too.
#[test]
fn in_a_session_comments_and_replies_reach_the_others_as_they_are_made() {
    let (_, mut ada, mut bob, _) = shared("review-session");
    let hub = Loopback::new();
    ada.live_host(Box::new(hub.connect()), "Ada").unwrap();
    bob.live_join_here(Box::new(hub.connect()), "loopback", "Bob").unwrap();
    let steps = |a: &mut Session, b: &mut Session| {
        for _ in 0..10 {
            a.live_step();
            b.live_step();
        }
    };
    steps(&mut ada, &mut bob);
    let at = MAIN.find("Hello").unwrap();
    let made = ada.execute("review.comment", &json!({"path": "main.tex", "start": at, "end": at + 5, "text": "Too short a greeting?"})).unwrap();
    let id = texcraft_engine::review::Id::parse(made["id"].as_str().unwrap()).unwrap();
    // At once, before the comment reaches him, Bob types above the passage.
    write(&mut bob, &MAIN.replace("\\begin{document}", "\\begin{document}\nA new first line."));
    steps(&mut ada, &mut bob);
    assert_eq!(text(&mut ada), text(&mut bob));
    assert_eq!(passage(&mut bob, id).as_deref(), Some("Hello"), "the comment is off its passage on Bob's copy");
    assert_eq!(passage(&mut ada, id).as_deref(), Some("Hello"));
    // Both reply at once.
    ada.execute("review.reply", &json!({"id": id.to_string(), "text": "Ada's reply"})).unwrap();
    bob.execute("review.reply", &json!({"id": id.to_string(), "text": "Bob's reply"})).unwrap();
    steps(&mut ada, &mut bob);
    for s in [&ada, &bob] {
        let texts: Vec<&str> = s.review().get(id).unwrap().messages.iter().map(|m| m.text.as_str()).collect();
        assert!(texts.contains(&"Ada's reply") && texts.contains(&"Bob's reply"), "a reply was lost: {texts:?}");
    }
    assert_eq!(ada.review().get(id), bob.review().get(id));
    bob.execute("review.resolve", &json!({"id": id.to_string()})).unwrap();
    steps(&mut ada, &mut bob);
    assert!(!ada.review().get(id).unwrap().is_open(), "Bob's resolving did not reach Ada");
    ada.execute("review.delete", &json!({"id": id.to_string()})).unwrap();
    steps(&mut ada, &mut bob);
    assert!(bob.review().get(id).is_none(), "the deleted thread stayed on Bob's copy");
}

/// Without a session, a thread travels with the live project's updates through its repository.
#[test]
fn a_comment_made_alone_reaches_the_other_copy_through_the_repository() {
    let (_, mut ada, mut bob, _) = shared("review-turns");
    let at = MAIN.find("Hello").unwrap();
    let made = bob.execute("review.suggest", &json!({"path": "main.tex", "start": at, "end": at + 6, "text": "Good morning."})).unwrap();
    let id = texcraft_engine::review::Id::parse(made["id"].as_str().unwrap()).unwrap();
    bob.live_step();
    bob.live_checkpoint_soon();
    settle(&mut bob);
    ada.live_fetch();
    settle(&mut ada);
    ada.live_step();
    let t = ada.review().get(id).expect("Bob's suggestion did not reach Ada").clone();
    assert_eq!(t.suggestion.map(|s| s.replacement).as_deref(), Some("Good morning."));
    assert_eq!(passage(&mut ada, id).as_deref(), Some("Hello."));
    // Accepted by Ada: the text and the suggestion's state reach Bob.
    ada.execute("review.accept", &json!({"id": id.to_string()})).unwrap();
    ada.live_step();
    ada.live_checkpoint_soon();
    settle(&mut ada);
    bob.live_fetch();
    settle(&mut bob);
    assert!(text(&mut bob).contains("Good morning.") && !text(&mut bob).contains("Hello."));
    assert!(!bob.review().get(id).unwrap().is_open());
}

/// A suggestion accepted on both copies at once: its replacement ends in the text once, and both
/// copies say who accepted it alike.
#[test]
fn a_suggestion_accepted_on_two_copies_at_once_is_applied_once() {
    let (_, mut ada, mut bob, _) = shared("review-accept");
    let hub = Loopback::new();
    ada.live_host(Box::new(hub.connect()), "Ada").unwrap();
    bob.live_join_here(Box::new(hub.connect()), "loopback", "Bob").unwrap();
    let steps = |a: &mut Session, b: &mut Session| {
        for _ in 0..10 {
            a.live_step();
            b.live_step();
        }
    };
    let at = MAIN.find("Hello").unwrap();
    let made = ada.execute("review.suggest", &json!({"path": "main.tex", "start": at, "end": at + 6, "text": "Good morning."})).unwrap();
    steps(&mut ada, &mut bob);
    let id = made["id"].as_str().unwrap().to_owned();
    ada.execute("review.accept", &json!({"id": id})).unwrap();
    bob.execute("review.accept", &json!({"id": id})).unwrap();
    steps(&mut ada, &mut bob);
    assert_eq!(text(&mut ada), text(&mut bob));
    assert_eq!(text(&mut ada).matches("Good morning.").count(), 1, "{}", text(&mut ada));
    assert!(!text(&mut ada).contains("Hello"));
    let tid = texcraft_engine::review::Id::parse(&id).unwrap();
    assert_eq!(ada.review().get(tid).map(|t| &t.state), bob.review().get(tid).map(|t| &t.state));
}

/// Ada shares her project through the forge's web API (the browser's way, W1); Bob opens it
/// online, with nothing on his computer. On GitLab and on GitHub.
fn through_the_forge_web_api(fake: texcraft_engine::forge::fake::Fake, name: &str) -> Result<(), Box<dyn std::error::Error>> {
    use texcraft_engine::live::forge::forge_backend;
    let dir = store(name);
    let transports = fake.clone();
    let connect: std::sync::Arc<dyn Fn() -> Box<dyn texcraft_engine::forge::Transport> + Send + Sync> =
        std::sync::Arc::new(move || transports.transport());
    let token = texcraft_engine::forge::Token::new("tok")?;
    let backend = || forge_backend(connect.clone(), fake.address(), token.clone(), "main");

    let mut ada = person("Ada", "a1", &dir);
    write(&mut ada, MAIN);
    ada.live_share_with(backend())?;
    settle(&mut ada);
    let live = fake.files("texcraft-live");
    assert!(live.contains_key("room.json") && !live.contains_key("main.tex"), "the live branch: {:?}", live.keys().collect::<Vec<_>>());

    // Bob opens it online: the first fetch says it is live and gives him the document.
    let mut bob = person("Bob", "b2", &dir);
    bob.live_open_online(backend())?;
    settle(&mut bob);
    assert_eq!(text(&mut bob), text(&mut ada));
    assert_eq!(fake.files("texcraft-live").keys().filter(|p| p.starts_with("members/")).count(), 2, "Bob is not a member");

    // Bob's checkpoint reaches the sources' branch, and Ada takes it in.
    write(&mut bob, &MAIN.replace("Hello.", "Hello from Bob."));
    bob.live_checkpoint_soon();
    settle(&mut bob);
    let main = String::from_utf8(fake.files("main").get("main.tex").cloned().unwrap_or_default())?;
    assert!(main.contains("Hello from Bob."), "the sources' branch: {main:?}");
    ada.live_fetch();
    settle(&mut ada);
    assert!(text(&mut ada).contains("Hello from Bob."));

    // A co-author commits on the forge by hand; Ada, who typed meanwhile, keeps both.
    let theirs = main.replace("\\begin{document}\n", "\\begin{document}\nBy hand.\n");
    fake.push("main", &[("main.tex", Some(theirs.as_bytes()))]);
    let mine = text(&mut ada).replace("\\end{document}", "Ada again.\n\\end{document}");
    write(&mut ada, &mine);
    ada.live_fetch();
    settle(&mut ada);
    let t = text(&mut ada);
    assert!(t.contains("By hand.") && t.contains("Ada again.") && t.contains("Hello from Bob."), "a side was lost: {t:?}");
    // Bob's own checkpoint was never taken for a commit made outside: nothing doubled.
    assert_eq!(t.matches("Hello from Bob.").count(), 1, "{t:?}");
    Ok(())
}

#[test]
fn a_project_shared_through_gitlabs_web_api_opens_online_and_turns_meet() -> Result<(), Box<dyn std::error::Error>> {
    let fake = texcraft_engine::forge::fake::Fake::new("https://gitlab.example", "ada/paper", "tok", &[("main.tex", MAIN.as_bytes())]);
    through_the_forge_web_api(fake, "web-gitlab")
}

#[test]
fn a_project_shared_through_githubs_web_api_opens_online_and_turns_meet() -> Result<(), Box<dyn std::error::Error>> {
    let fake = texcraft_engine::forge::fake::Fake::github("ada/paper", "tok", &[("main.tex", MAIN.as_bytes())]);
    through_the_forge_web_api(fake, "web-github")
}

/// The browser's way, by commands (W1): Ada opens her project from GitLab, which says nothing
/// of live editing while it is not live, and shares it live; the link she copies opens it for
/// Bob from the forge, with no folder, and he joins it.
#[test]
fn a_projects_link_opens_it_from_the_forge_and_joins_it_live() -> Result<(), Box<dyn std::error::Error>> {
    let fake = texcraft_engine::forge::fake::Fake::new("https://gitlab.example", "ada/paper", "tok", &[("main.tex", MAIN.as_bytes())]);
    let dir = store("link-from-forge");
    let open = |name: &str, key: &str| {
        let mut s = person(name, key, &dir);
        let served = fake.clone();
        s.set_forge_transport(move || served.transport());
        s
    };
    let mut ada = open("Ada", "a1");
    ada.execute("forge.open", &json!({"url": fake.address().web_url(), "token": "tok"}))?;
    settle(&mut ada);
    let status = ada.execute("live.status", &json!({}))?;
    assert!(!ada.live_project() && status["error"].is_null(), "a project that is not live says so on opening: {status}");

    ada.execute("live.share", &json!({}))?;
    settle(&mut ada);
    assert!(ada.live_project());
    let link = ada.execute("live.link", &json!({}))?["link"].as_str().unwrap_or_default().to_owned();

    let mut bob = open("Bob", "b2");
    bob.execute("live.open_link", &json!({"link": link, "token": "tok"}))?;
    settle(&mut bob);
    assert!(bob.live_project(), "Bob's copy is not live: {}", bob.execute("live.status", &json!({}))?);
    assert_eq!(text(&mut bob), text(&mut ada));
    assert_eq!(fake.files("texcraft-live").keys().filter(|p| p.starts_with("members/")).count(), 2, "Bob is not a member");

    // Carol may only view: the forge gives her read access, and the people say so.
    fake.add_user("carol");
    let invited = ada.execute("live.invite", &json!({"user": "carol", "access": "view", "wait": 10}))?;
    let people = ada.execute("live.people", &json!({"wait": 10}))?;
    let carol = people["people"].as_array().and_then(|all| all.iter().find(|p| p["login"] == "carol")).cloned().unwrap_or_default();
    assert_eq!(carol["access"], "view", "{invited} {people}");
    // Below GitLab's Developer (30), who may push.
    assert!(fake.members().get("carol").is_some_and(|level| *level < 30), "{:?}", fake.members());

    // Inviting her again to edit changes her access (the Live panel's Change Access).
    let changed = ada.execute("live.invite", &json!({"user": "carol", "access": "edit", "wait": 10}))?;
    assert!(fake.members().get("carol").is_some_and(|level| *level >= 30), "{changed} {:?}", fake.members());
    let people = ada.execute("live.people", &json!({"wait": 10}))?;
    let carol = people["people"].as_array().and_then(|all| all.iter().find(|p| p["login"] == "carol")).cloned().unwrap_or_default();
    assert_eq!(carol["access"], "edit", "{people}");
    assert!(people["invited"]["done"].as_str().is_some_and(|d| d.contains("can now edit")), "{people}");
    Ok(())
}

/// Inviting a name the forge does not know (issue #110): the command says so in a few words,
/// typed so the panel and an agent can tell it from a failed request, and nobody is added.
#[test]
fn inviting_a_name_the_forge_does_not_know_says_so() -> Result<(), Box<dyn std::error::Error>> {
    use texcraft_engine::forge::fake::Fake;
    for (fake, forge) in [
        (Fake::new("https://gitlab.example", "ada/paper", "tok", &[("main.tex", MAIN.as_bytes())]), "GitLab"),
        (Fake::github("ada/paper", "tok", &[("main.tex", MAIN.as_bytes())]), "GitHub"),
    ] {
        let dir = store(&format!("no-user-{forge}"));
        let mut ada = person("Ada", "a1", &dir);
        let served = fake.clone();
        ada.set_forge_transport(move || served.transport());
        ada.execute("forge.open", &json!({"url": fake.address().web_url(), "token": "tok"}))?;
        settle(&mut ada);
        ada.execute("live.share", &json!({}))?;
        settle(&mut ada);
        let refused = ada.execute("live.invite", &json!({"user": "zed", "wait": 10}));
        let said = refused.err().ok_or("inviting a name the forge does not know was not refused")?;
        assert!(said.contains("zed") && said.contains(forge), "{said}");
        assert!(!said.contains("could not be read"), "said as a failed request: {said}");
        let people = ada.execute("live.people", &json!({"refresh": false}))?;
        assert_eq!(people["invited"]["noUser"], "zed", "{people}");
        assert!(fake.members().is_empty() && fake.invited().is_empty(), "someone was added: {:?}", fake.members());
    }
    Ok(())
}

/// Ada and Bob online in their live project's room, on a relay of this machine.
#[cfg(test)]
fn online(name: &str) -> (Memory, texcraft_collab::relay::LocalRelay, Session, Session, std::path::PathBuf) {
    let relay = texcraft_collab::relay::LocalRelay::start("127.0.0.1:0").unwrap();
    let (backend, mut ada, mut bob, dir) = shared(name);
    for s in [&mut ada, &mut bob] {
        s.execute("session.online", &json!({"relays": [relay.url()]})).unwrap();
    }
    assert!(step_until(&mut ada, &mut bob, |a, b| a.live_peers().len() == 1 && b.live_peers().len() == 1), "they did not meet");
    (backend, relay, ada, bob, dir)
}

/// Bob's page is loaded again, with no goodbye heard: he is there once, not beside a ghost of who
/// he was (#258).
#[test]
fn a_page_loaded_again_is_the_same_person_not_another() {
    let (backend, relay, mut ada, bob, dir) = online("reload");
    let before = ada.live_peers()[0].id;
    // Gone without a word: the browser ended the page.
    std::mem::forget(bob);
    let mut bob = person("Bob", "b2", &dir);
    assert!(bob.live_open_with(Box::new(backend)).unwrap());
    settle(&mut bob);
    bob.execute("session.online", &json!({"relays": [relay.url()]})).unwrap();
    assert!(step_until(&mut ada, &mut bob, |a, _| a.live_peers().iter().any(|p| p.id != before)), "Bob did not come back");
    assert_eq!(ada.live_peers().len(), 1, "Ada sees a ghost: {:?}", ada.live_peers().iter().map(|p| &p.name).collect::<Vec<_>>());
}

/// The steps of #260: Bob changes the title and presses Sync, then Ada changes it again and
/// presses Sync. One copy commits for both, so there is no conflict.
#[test]
fn one_after_the_other_pressing_sync_makes_no_conflict() {
    let (backend, _relay, mut ada, mut bob, _) = online("sync-in-turn");
    for (writer, word) in [(1, "Bob's title"), (0, "Ada's title"), (1, "Bob's again")] {
        let both = [&mut ada, &mut bob];
        for (i, s) in both.into_iter().enumerate() {
            if i == writer {
                write(s, &MAIN.replace("Hello.", word));
            }
        }
        assert!(step_until(&mut ada, &mut bob, |a, b| text(a).contains(word) && text(b).contains(word)), "{word:?} did not reach the other");
        let presser = if writer == 0 { &mut ada } else { &mut bob };
        presser.execute("project.sync", &json!({"background": true})).unwrap();
        let saved = step_until(&mut ada, &mut bob, |a, b| {
            [a, b].into_iter().all(|s| s.execute("live.status", &json!({})).unwrap()["unsaved"] == json!(false))
        });
        assert!(saved, "Sync did not save {word:?}");
    }
    for s in [&ada, &bob] {
        assert!(s.live_conflicts().is_empty(), "a conflict with oneself: {:?}", s.live_conflicts());
    }
    let store = backend.store.lock().unwrap();
    let authors: std::collections::BTreeSet<&str> = store.updates.iter().skip(1).map(|u| u.author.as_str()).collect();
    assert_eq!(authors.len(), 1, "both committed for the session: {authors:?}");
}

/// A name given or changed while in the session: the others see it in the list of people (#261),
/// and on the comments made before (#262).
#[test]
fn a_changed_name_reaches_the_others_and_ones_comments() {
    let (_backend, _relay, mut ada, mut bob, _) = online("rename");
    let at = MAIN.find("Hello").unwrap();
    bob.execute("review.comment", &json!({"path": "main.tex", "start": at, "end": at + 5, "text": "Too short?"})).unwrap();
    assert!(step_until(&mut ada, &mut bob, |a, _| a.review().threads().len() == 1), "the comment did not arrive");
    bob.set_author(Some(Author::new("Roberta", "b2".repeat(32))));
    let renamed = step_until(&mut ada, &mut bob, |a, _| {
        a.live_peers().iter().any(|p| p.name == "Roberta") && a.review().threads()[0].author().is_some_and(|by| by.name == "Roberta")
    });
    let by = ada.review().threads()[0].author().map(|a| a.name.clone());
    assert!(renamed, "Ada still sees {:?}, and a comment by {by:?}", ada.live_peers().iter().map(|p| p.name.clone()).collect::<Vec<_>>());
}

/// A conflict once settled is not said any more, on any copy (#264).
#[test]
fn a_conflict_once_settled_is_no_longer_said() {
    let (backend, _relay, mut ada, mut bob, _) = online("settled");
    let theirs = MAIN.replace("Hello.", "Hello, by hand.");
    backend.edit_outside(Sources { files: vec![("main.tex".into(), theirs.clone().into_bytes())], main: None, owned_dirs: Vec::new() });
    write(&mut ada, &MAIN.replace("Hello.", "Hello, live."));
    assert!(step_until(&mut ada, &mut bob, |_, b| text(b).contains("Hello, live.")));
    for s in [&mut ada, &mut bob] {
        s.live_fetch();
    }
    // One of them may save for both before the other looks: then only the first is asked.
    let said = step_until(&mut ada, &mut bob, |a, b| !a.live_conflicts().is_empty() || !b.live_conflicts().is_empty());
    assert!(said, "the conflict is not said");
    let asked = if ada.live_conflicts().is_empty() { &mut bob } else { &mut ada };
    asked.execute("conflict.resolve_file", &json!({"path": "main.tex", "choice": "theirs"})).unwrap();
    let gone = step_until(&mut ada, &mut bob, |a, b| a.live_conflicts().is_empty() && b.live_conflicts().is_empty());
    assert!(gone, "still said: Ada {:?}, Bob {:?}", ada.live_conflicts(), bob.live_conflicts());
    assert!(step_until(&mut ada, &mut bob, |a, b| text(a) == theirs && text(b) == theirs), "the settled text is not everyone's");
    for s in [&mut ada, &mut bob] {
        let status = s.execute("live.status", &json!({})).unwrap();
        assert_eq!(status["conflicts"], json!([]), "the status still says it: {status}");
    }
}

/// A commit made with git changes a file that was renamed live meanwhile: the change goes into the
/// file under its new name.
#[test]
fn a_commit_outside_follows_a_file_renamed_live() {
    let (backend, mut ada, _bob, _) = shared("outside-rename");
    write(&mut ada, &MAIN.replace("\\end{document}", "Bye.\n\\end{document}"));
    ada.execute("live.publish", &json!({"wait": 10.0})).unwrap();
    let Some((_, mut sources, _)) = backend.store.lock().unwrap().checkpoints.last().cloned() else { panic!("nothing was published") };
    for (path, bytes) in &mut sources.files {
        if path == "main.tex" {
            *bytes = String::from_utf8_lossy(bytes).replace("Hello.", "Hello from git.").into_bytes();
        }
    }
    backend.edit_outside(sources);
    ada.execute("file.rename", &json!({"from": "main.tex", "to": "thesis.tex"})).unwrap();
    ada.execute("live.fetch", &json!({"wait": 10.0})).unwrap();
    settle(&mut ada);
    let text = ada.execute("file.read", &json!({"path": "thesis.tex"})).unwrap();
    assert!(text["text"].as_str().unwrap().contains("Hello from git."), "the commit's change is lost: {text}");
    assert!(ada.live_conflicts().is_empty(), "{:?}", ada.live_conflicts());
}
