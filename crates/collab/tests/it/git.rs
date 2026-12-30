//! The git backend against the fake git server (`texcraft_gitwire::fake`): copies of a project
//! that take turns, work apart and meet again, and a commit made with plain git.

use std::path::{Path, PathBuf};

use texcraft_buffer::Transaction;
use texcraft_collab::Shared;
use texcraft_collab::backend::{Backend, Member, Publish, Published, Room, Sources, Update, now};
use texcraft_collab::git::{Git, Wire};
use texcraft_gitwire::Remote;
use texcraft_gitwire::fake::Server;
use texcraft_history::{History, Snapshot};

const URL: &str = "https://forge.test/ada/paper.git";

/// A scratch folder, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("texcraft-collab-git-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn member(name: &str, key: &str) -> Member {
    Member { key: key.repeat(64 / key.len()), name: name.into(), user: None }
}

fn backend(dir: &Path, server: &Server) -> Git {
    Git::new(
        dir,
        URL,
        Box::new(|| Ok(None)),
        Wire::Http({
            let server = server.clone();
            std::sync::Arc::new(move || Box::new(server.clone()))
        }),
        "origin",
        "main",
    )
}

/// One person's copy: its folder (a clone), its backend and shared document, and what it has
/// taken in.
#[cfg(test)]
struct Copy {
    me: Member,
    git: Git,
    doc: Shared,
    seq: u64,
    published: Vec<u8>,
    version: Option<String>,
    taken: Vec<(String, u64)>,
    dir: PathBuf,
}

#[cfg(test)]
impl Copy {
    fn new(root: &Path, name: &str, key: &str, server: &Server, client: u64) -> Self {
        let dir = root.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        History::init_for_clone(&dir, "main").unwrap();
        let doc = Shared::new(client);
        let published = doc.state_vector();
        Copy { me: member(name, key), git: backend(&dir, server), doc, seq: 0, published, version: None, taken: Vec::new(), dir }
    }

    fn sources(&self) -> Sources {
        let files = self.doc.texts().into_iter().map(|(p, t)| (p.to_owned(), t.as_bytes().to_vec())).collect();
        Sources { files, main: None, owned_dirs: Vec::new() }
    }

    /// Fetches and applies whatever it has not taken in yet.
    fn fetch(&mut self) -> texcraft_collab::backend::State {
        let state = now(self.git.fetch()).unwrap();
        for u in &state.updates {
            let key = (u.author.clone(), u.seq);
            if !self.taken.contains(&key) {
                self.doc.apply(&u.bytes).unwrap();
                self.taken.push(key);
            }
        }
        self.version = state.version.clone();
        state
    }

    /// Publishes a checkpoint, fetching and trying again when someone published first.
    fn publish(&mut self) {
        for _ in 0..3 {
            let bytes = self.doc.missing(&self.published).unwrap();
            let update = Update { author: self.me.id(), seq: self.seq + 1, bytes, sources: None };
            let p = Publish {
                author: self.me.clone(),
                update,
                sources: self.sources(),
                message: format!("Edited by {}", self.me.name),
                version: self.version.clone(),
            };
            match now(self.git.publish(&p)).unwrap() {
                Published::Done { version } => {
                    self.seq += 1;
                    self.taken.push((self.me.id(), self.seq));
                    self.published = self.doc.state_vector();
                    self.version = version;
                    return;
                }
                Published::Stale => {
                    self.fetch();
                }
            }
        }
        panic!("{} could not publish", self.me.name);
    }

    fn type_at(&mut self, path: &str, at: usize, text: &str) {
        self.doc.edit(path, &Transaction::insert(at, text)).unwrap();
    }

    fn text(&self, path: &str) -> String {
        self.doc.text(path).unwrap_or_default().to_owned()
    }

    fn history(&self) -> History {
        History::find(&self.dir).unwrap().unwrap()
    }
}

/// Ada's project, shared live on the fake forge; Bob's clone, joined.
#[cfg(test)]
fn shared(scratch: &Scratch) -> (Server, Copy, Copy) {
    let server_dir = scratch.0.join("server.git");
    gix::init_bare(&server_dir).unwrap();
    let server = Server::new(&server_dir);
    let mut ada = Copy::new(&scratch.0, "ada", "a1", &server, 11);
    ada.doc.put_text("main.tex", "\\documentclass{article}\n\\begin{document}\nHello.\n\\end{document}\n");
    // Ada's project already has history on the forge before she shares it.
    let h = ada.history();
    let first = h.commit(&Snapshot { files: ada.sources().files, owned_dirs: Vec::new() }, "First draft", None, chrono::Utc::now()).unwrap().unwrap();
    texcraft_gitwire::push(&server, &Remote::new(URL, None), h.git_dir(), &first, "refs/heads/main", false).unwrap();
    h.set_ref("refs/remotes/origin/main", &first, "push").unwrap();
    // Sharing: the room, Ada as first member, the document's first state.
    let room = Room { format: texcraft_collab::backend::FORMAT, project: "p-1".into(), key: "00".repeat(32), relays: Vec::new() };
    let first = Update { author: ada.me.id(), seq: 1, bytes: ada.doc.snapshot(), sources: None };
    now(ada.git.create(&room, &ada.me, &first)).unwrap();
    ada.seq = 1;
    ada.taken.push((ada.me.id(), 1));
    ada.published = ada.doc.state_vector();
    ada.fetch();
    // Bob starts from the live branch, never from the files.
    let mut bob = Copy::new(&scratch.0, "bob", "b2", &server, 22);
    let state = bob.fetch();
    assert_eq!(state.room.as_ref().map(|r| r.project.as_str()), Some("p-1"));
    now(bob.git.join(&bob.me)).unwrap();
    bob.fetch();
    (server, ada, bob)
}

#[test]
fn a_copy_that_joins_gets_the_document_and_becomes_a_member() {
    let scratch = Scratch::new("join");
    let (_server, mut ada, bob) = shared(&scratch);
    assert_eq!(bob.text("main.tex"), ada.text("main.tex"));
    let state = ada.fetch();
    assert_eq!(state.members.len(), 2, "Bob's member file is not on the live branch");
}

#[test]
fn turns_through_the_repository_end_with_the_same_text() {
    let scratch = Scratch::new("turns");
    let (_server, mut ada, mut bob) = shared(&scratch);
    ada.type_at("main.tex", 51, "Ada was here. ");
    ada.publish();
    bob.fetch();
    bob.type_at("main.tex", 51, "Bob too. ");
    bob.publish();
    ada.fetch();
    assert_eq!(ada.text("main.tex"), bob.text("main.tex"));
    assert!(ada.text("main.tex").contains("Ada was here.") && ada.text("main.tex").contains("Bob too."));
    // The sources' branch has the text too, for those who use git alone.
    let head = bob.history().ref_id("refs/remotes/origin/main").unwrap().unwrap();
    let on_main = bob.history().file_at(&head, "main.tex").unwrap().unwrap();
    assert_eq!(String::from_utf8(on_main).unwrap(), bob.text("main.tex"));
}

#[test]
fn work_done_apart_merges_in_a_merge_commit_with_nothing_lost() {
    let scratch = Scratch::new("apart");
    let (_server, mut ada, mut bob) = shared(&scratch);
    // Both edit the same line while apart; Bob publishes first.
    bob.type_at("main.tex", 51, "[Bob] ");
    bob.publish();
    ada.type_at("main.tex", 51, "[Ada] ");
    ada.publish();
    bob.fetch();
    let text = ada.text("main.tex");
    assert_eq!(bob.text("main.tex"), text);
    assert!(text.contains("[Ada]") && text.contains("[Bob]"), "a side's edit was lost: {text:?}");
    // Ada's checkpoint joined both lines of history; its tree is the merged text.
    let h = ada.history();
    let head = h.ref_id("refs/remotes/origin/main").unwrap().unwrap();
    let bobs = bob.history().head().unwrap().unwrap();
    assert!(h.is_ancestor(&bobs, &head).unwrap(), "Bob's commit is not in the history Ada pushed");
    assert_eq!(String::from_utf8(h.file_at(&head, "main.tex").unwrap().unwrap()).unwrap(), text);
}

#[test]
fn a_commit_made_with_plain_git_is_given_as_made_outside() {
    let scratch = Scratch::new("outside");
    let (server, mut ada, mut bob) = shared(&scratch);
    ada.type_at("main.tex", 51, "Live. ");
    ada.publish();
    bob.fetch();
    // Bob's history now has Ada's checkpoint; a commit on top of it, with git alone.
    let h = bob.history();
    let remote = h.ref_id("refs/remotes/origin/main").unwrap().unwrap();
    h.move_head(&remote, "test").unwrap();
    let edited = bob.text("main.tex").replace("Hello.", "Hello, world.");
    let c = h
        .commit(
            &Snapshot { files: vec![("main.tex".into(), edited.clone().into_bytes())], owned_dirs: Vec::new() },
            "By hand",
            None,
            chrono::Utc::now(),
        )
        .unwrap()
        .unwrap();
    texcraft_gitwire::push(&server, &Remote::new(URL, None), h.git_dir(), &c, "refs/heads/main", false).unwrap();
    let state = ada.fetch();
    let outside = state.outside.expect("the commit made with git alone is not reported");
    assert_eq!(outside.id(), c);
    let after = outside.after().iter().find(|(p, _)| p == "main.tex").map(|(_, b)| String::from_utf8_lossy(b).into_owned());
    assert_eq!(after.as_deref(), Some(edited.as_str()));
    let before = outside.before.iter().find(|(p, _)| p == "main.tex").map(|(_, b)| String::from_utf8_lossy(b).into_owned());
    assert_eq!(before.as_deref(), Some(ada.text("main.tex").as_str()));
}

/// No network: every request fails.
struct Offline;

impl texcraft_gitwire::Http for Offline {
    fn get(&self, _: &str, _: &[(String, String)]) -> Result<texcraft_gitwire::Reply, String> {
        Err("no network".into())
    }
    fn post(&self, _: &str, _: &[(String, String)], _: Vec<u8>) -> Result<texcraft_gitwire::Reply, String> {
        Err("no network".into())
    }
}

#[test]
fn a_checkpoint_made_offline_comes_back_as_a_merge_commit_of_both_histories() {
    let scratch = Scratch::new("offline");
    let (server, mut ada, mut bob) = shared(&scratch);
    // Ada, offline: her checkpoint is committed here, and cannot be pushed.
    ada.git = Git::new(&ada.dir, URL, Box::new(|| Ok(None)), Wire::Http(std::sync::Arc::new(|| Box::new(Offline))), "origin", "main");
    ada.type_at("main.tex", 51, "[Ada offline] ");
    let bytes = ada.doc.missing(&ada.published).unwrap();
    let p = Publish {
        author: ada.me.clone(),
        update: Update { author: ada.me.id(), seq: ada.seq + 1, bytes, sources: None },
        sources: ada.sources(),
        message: "Offline".into(),
        version: ada.version.clone(),
    };
    assert!(now(ada.git.publish(&p)).is_err(), "an offline publish said it worked");
    let offline = ada.history().head().unwrap().unwrap();
    // Meanwhile Bob publishes.
    bob.type_at("main.tex", 51, "[Bob] ");
    bob.publish();
    // Ada is back.
    ada.git = backend(&ada.dir, &server);
    ada.publish();
    bob.fetch();
    let text = bob.text("main.tex");
    assert_eq!(ada.text("main.tex"), text);
    assert!(text.contains("[Ada offline]") && text.contains("[Bob]"), "a side's edit was lost: {text:?}");
    let h = ada.history();
    let head = h.ref_id("refs/remotes/origin/main").unwrap().unwrap();
    let bobs = bob.history().ref_id("refs/heads/main").unwrap().unwrap();
    assert!(h.is_ancestor(&offline, &head).unwrap() && h.is_ancestor(&bobs, &head).unwrap(), "the pushed history lacks one side");
    assert_eq!(String::from_utf8(h.file_at(&head, "main.tex").unwrap().unwrap()).unwrap(), text);
}
