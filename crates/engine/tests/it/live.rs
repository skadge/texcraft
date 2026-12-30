//! Live sessions (docs/collaboration.md §5): copies of a project in one session, linked through an
//! in-process hub, end with the same files whatever each types.

use serde_json::json;
use texcraft_collab::Loopback;
use texcraft_engine::Session;
use texcraft_engine::project::ProjectPath;

fn session() -> Session {
    Session::with_backend(Box::new(texcraft_compile::Unavailable("tests".into())))
}

fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("texcraft-live-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn read(s: &mut Session, path: &str) -> String {
    let v = s.execute("file.read", &json!({"path": path})).unwrap_or_default();
    v["text"].as_str().unwrap_or_default().to_owned()
}

/// Steps every copy until nothing more arrives.
fn settle(copies: &mut [&mut Session]) {
    for _ in 0..50 {
        let mut any = false;
        for c in copies.iter_mut() {
            any |= c.live_step();
        }
        if !any {
            // One more round sends what the last arrivals changed nothing of.
            for c in copies.iter_mut() {
                c.live_step();
            }
            return;
        }
    }
}

/// A host with a two-file project and a figure, and a guest joined to it.
#[cfg(test)]
fn pair(name: &str) -> (Session, Session) {
    let hub = Loopback::new();
    let mut host = session();
    host.execute(
        "file.write",
        &json!({"path": "main.tex", "text": "\\documentclass{article}\n\\begin{document}\n\\input{intro}\n\\end{document}\n"}),
    )
    .unwrap();
    host.execute("file.new", &json!({"path": "intro.tex", "text": "Live editing, together.\n"})).unwrap();
    host.live_host(Box::new(hub.connect()), "Ada").unwrap();
    let mut guest = session();
    guest.live_join(Box::new(hub.connect()), "loopback", folder(name), "Bob").unwrap();
    settle(&mut [&mut host, &mut guest]);
    (host, guest)
}

#[test]
fn a_guest_receives_the_project_and_its_main_document() {
    let (mut host, mut guest) = pair("receives");
    assert_eq!(read(&mut guest, "intro.tex"), read(&mut host, "intro.tex"));
    assert_eq!(guest.project().main().map(ProjectPath::as_str), Some("main.tex"));
    assert_eq!(guest.current().map(ProjectPath::as_str), Some("main.tex"), "the main document is shown");
}

#[test]
fn edits_made_at_once_on_both_sides_end_the_same() {
    let (mut host, mut guest) = pair("at-once");
    for i in 0..30 {
        let h = read(&mut host, "intro.tex").chars().count();
        host.execute("file.edit", &json!({"path": "intro.tex", "edits": [{"start": h, "end": h, "text": format!("a{i} ")}]})).unwrap();
        guest.execute("file.edit", &json!({"path": "intro.tex", "edits": [{"start": 0, "end": 0, "text": format!("b{i} ")}]})).unwrap();
        if i % 3 == 0 {
            settle(&mut [&mut host, &mut guest]);
        }
    }
    settle(&mut [&mut host, &mut guest]);
    let (a, b) = (read(&mut host, "intro.tex"), read(&mut guest, "intro.tex"));
    assert_eq!(a, b);
    assert!(a.contains("a29") && a.contains("b29"), "nobody's typing is lost: {a}");
}

#[test]
fn files_added_and_removed_reach_the_others() {
    let (mut host, mut guest) = pair("files");
    guest.execute("file.new", &json!({"path": "results.tex", "text": "Results."})).unwrap();
    host.execute("file.delete", &json!({"path": "intro.tex"})).unwrap();
    settle(&mut [&mut host, &mut guest]);
    assert_eq!(read(&mut host, "results.tex"), "Results.");
    assert!(guest.project().get(&ProjectPath::new("intro.tex").unwrap()).is_none());
}

#[test]
fn the_chat_and_carets_reach_the_others() {
    let (mut host, mut guest) = pair("chat");
    guest.live_say("I'll take the introduction.").unwrap();
    let intro = ProjectPath::new("intro.tex").unwrap();
    guest.live_place(Some(&intro), 5, 12);
    settle(&mut [&mut host, &mut guest]);
    assert_eq!(host.live_messages().last().map(|m| m.text.as_str()), Some("I'll take the introduction."));
    assert_eq!(host.live_unread(), 1);
    let bob = host.live_peers().into_iter().find(|p| p.name == "Bob").expect("Bob is here");
    assert_eq!((bob.file, bob.anchor, bob.head), (Some(intro.clone()), Some(5), Some(12)));
    // Text typed before Bob's caret moves it along, in the host's copy.
    host.execute("file.edit", &json!({"path": "intro.tex", "edits": [{"start": 0, "end": 0, "text": "Now: "}]})).unwrap();
    settle(&mut [&mut host, &mut guest]);
    let bob = host.live_peers().into_iter().find(|p| p.name == "Bob").expect("Bob is here");
    assert_eq!(bob.head, Some(17));
}

#[test]
fn a_guest_that_leaves_is_gone_for_the_others() {
    let (mut host, mut guest) = pair("leaves");
    assert_eq!(host.live_peers().len(), 1);
    guest.live_leave();
    settle(&mut [&mut host]);
    assert!(host.live_peers().is_empty());
    // The guest keeps the project.
    assert!(!read(&mut guest, "intro.tex").is_empty());
}

/// Bob types in the file Ada renames, at the same time (it was lost, for everyone): it goes with
/// the file, as do his tab and the comments.
#[test]
fn what_is_typed_in_a_file_while_it_is_renamed_is_kept_with_its_tab_and_comments() {
    let (mut host, mut guest) = pair("rename-typing");
    guest.execute("file.open", &json!({"path": "intro.tex"})).unwrap();
    guest.set_author(Some(texcraft_engine::review::Author::new("Bob", "b2".repeat(32))));
    guest.execute("review.comment", &json!({"path": "intro.tex", "start": 0, "end": 4, "text": "Alive?"})).unwrap();
    settle(&mut [&mut host, &mut guest]);
    host.execute("file.rename", &json!({"from": "intro.tex", "to": "start.tex"})).unwrap();
    guest.execute("file.edit", &json!({"path": "intro.tex", "edits": [{"start": 0, "end": 0, "text": "Bob was here. "}]})).unwrap();
    settle(&mut [&mut host, &mut guest]);
    for s in [&mut host, &mut guest] {
        assert_eq!(read(s, "start.tex"), "Bob was here. Live editing, together.\n");
        assert!(s.project().get(&ProjectPath::new("intro.tex").unwrap()).is_none(), "the old file is still there");
        let anchor = &s.review().threads()[0].anchor;
        assert_eq!((anchor.path.as_str(), anchor.start), ("start.tex", 14), "the comment is off its passage");
    }
    assert_eq!(guest.current().map(ProjectPath::as_str), Some("start.tex"), "Bob's tab did not follow");
}

/// Ada deletes the file Bob types in, at the same time: it is gone, and either can bring it back
/// with what Bob typed; the other sees it then, and there is nothing left to bring back.
#[test]
fn a_file_deleted_while_someone_types_in_it_can_be_brought_back() {
    let (mut host, mut guest) = pair("delete-typing");
    host.execute("file.delete", &json!({"path": "intro.tex"})).unwrap();
    guest.execute("file.edit", &json!({"path": "intro.tex", "edits": [{"start": 0, "end": 0, "text": "Bob was here. "}]})).unwrap();
    settle(&mut [&mut host, &mut guest]);
    for s in [&host, &guest] {
        assert!(s.project().get(&ProjectPath::new("intro.tex").unwrap()).is_none(), "the deletion did not win");
        assert_eq!(s.live_lost().len(), 1, "what Bob typed is nowhere");
    }
    let id = host.live_lost()[0].id.clone();
    host.execute("live.restore_file", &json!({"id": id})).unwrap();
    settle(&mut [&mut host, &mut guest]);
    for s in [&mut host, &mut guest] {
        assert_eq!(read(s, "intro.tex"), "Bob was here. Live editing, together.\n");
        assert!(s.live_lost().is_empty());
    }
}
