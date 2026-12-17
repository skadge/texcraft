//! What is Gitea's (and Forgejo's) own: its addresses always name their server, commits through
//! the contents API name each file's blob id, a file changed meanwhile refuses the commit until its
//! new version is taken in, and its trees come in pages.

use std::collections::BTreeMap;

use texcraft_forge::fake::Fake;
use texcraft_forge::{Address, Choices, Error, Loaded, Service, changes, commit, open};

use crate::{GITEA, PROJECT, TOKEN, block_on, client};

const MAIN: &[u8] = b"\\documentclass{article}\n\\begin{document}\nHi\n\\end{document}\n";

fn paper() -> Fake {
    Fake::gitea(GITEA, PROJECT, TOKEN, &[("main.tex", MAIN), ("intro.tex", b"Intro\n"), ("fig/plot.png", b"\x89PNG\0\x01")])
}

#[test]
fn gitea_addresses_name_their_server() {
    for input in [
        "https://git.example.org/owner/paper",
        "https://git.example.org/owner/paper.git",
        "https://git.example.org/owner/paper/src/branch/main/x.tex",
        "git@git.example.org:owner/paper.git",
        "git.example.org/owner/paper",
    ] {
        let a = Address::parse_as(input, Some(Service::Gitea)).unwrap_or_else(|e| panic!("{input}: {e}"));
        assert_eq!((a.service, a.instance.as_str(), a.path.as_str()), (Service::Gitea, GITEA, "owner/paper"), "{input}");
        assert_eq!(a.api(), "https://git.example.org/api/v1");
    }
    // Gitea has no public instance: a bare owner/repository says which server is missing.
    let bare = Address::parse_as("owner/paper", Some(Service::Gitea)).unwrap_err();
    assert!(bare.to_string().contains("server"), "{bare}");
    assert!(Address::parse_as("https://github.com/owner/paper", Some(Service::Gitea)).is_err());
    // Gitea's owners have `_` and `.`, which GitHub's do not.
    assert_eq!(Address::parse_as("https://git.example.org/ada_l.b/paper", Some(Service::Gitea)).unwrap().path, "ada_l.b/paper");
    // Forgejo is the same service.
    assert_eq!(Service::parse("Forgejo"), Some(Service::Gitea));
    assert_eq!(Service::parse("gitea"), Some(Service::Gitea));
}

#[test]
fn a_commit_names_each_file_s_blob_id_and_sends_a_moved_file_again() {
    let fake = paper();
    let Loaded { link, mut files } = block_on(open(&client(&fake).unwrap(), None)).unwrap();
    files.retain(|(p, _)| p != "intro.tex");
    files.iter_mut().filter(|(p, _)| p == "fig/plot.png").for_each(|f| f.0 = "plot.png".to_owned());
    files.iter_mut().filter(|(p, _)| p == "main.tex").for_each(|f| f.1 = b"changed\n".to_vec());
    files.push(("refs.bib".to_owned(), b"@book{x}\n".to_vec()));
    let done = block_on(commit(&client(&fake).unwrap(), &link, &files, "Edit", &Choices::new())).unwrap();

    let ops = fake.last_actions();
    let of = |path: &str| ops.iter().find(|o| o["path"] == path).cloned().unwrap_or_default();
    // An update, a deletion and a move name the version they replace, so that Gitea refuses
    // them when the branch has another.
    for path in ["main.tex", "intro.tex", "plot.png"] {
        let from = if path == "plot.png" { "fig/plot.png" } else { path };
        assert_eq!(of(path)["sha"].as_str(), link.files.get(from).map(String::as_str), "{path}: {ops:?}");
    }
    assert!(of("refs.bib").get("sha").is_none(), "a new file names no version");
    assert_eq!(of("plot.png")["from_path"], "fig/plot.png");
    // The branch holds what the project holds: the moved file was not left empty.
    let on_branch: BTreeMap<String, Vec<u8>> = fake.files("main");
    let ours: BTreeMap<String, Vec<u8>> = files.iter().cloned().collect();
    assert_eq!(on_branch, ours);
    let id = done.commit.unwrap();
    assert_eq!(fake.parent(&id), Some(link.base.clone()));
    assert!(changes(&done.link, &files).unwrap().is_empty());
}

#[test]
fn a_file_changed_meanwhile_is_taken_in_and_the_commit_made_again() {
    let fake = paper();
    let Loaded { link, mut files } = block_on(open(&client(&fake).unwrap(), None)).unwrap();
    // Someone changes the first line of main.tex just before the commit; ours changes the third.
    let theirs = String::from_utf8_lossy(MAIN).replace("article", "book").into_bytes();
    fake.race("main", "main.tex", &theirs);
    files.iter_mut().filter(|(p, _)| p == "main.tex").for_each(|f| f.1 = String::from_utf8_lossy(MAIN).replace("Hi", "Hello").into_bytes());
    let done = block_on(commit(&client(&fake).unwrap(), &link, &files, "Mine", &Choices::new())).unwrap();
    assert!(done.raced, "the commit made meanwhile was not said");
    let main = String::from_utf8(fake.files("main")["main.tex"].clone()).unwrap();
    assert!(main.contains("{book}") && main.contains("Hello"), "a change was lost: {main}");
    // Two tries: the one refused, then the one on the new head.
    let posts = fake.requests().iter().filter(|r| r.starts_with("POST") && r.ends_with("/contents")).count();
    assert_eq!(posts, 2, "{:?}", fake.requests());
}

#[test]
fn a_tree_in_many_pages_is_read_whole_and_one_that_never_ends_is_refused() {
    let fake = paper();
    fake.set_per_page(2);
    let Loaded { files, .. } = block_on(open(&client(&fake).unwrap(), None)).unwrap();
    assert_eq!(files.len(), 3, "a page of the tree was not read");
    let fake = paper();
    fake.set_truncated(true);
    let err = block_on(open(&client(&fake).unwrap(), None)).unwrap_err();
    assert!(matches!(err, Error::Invalid(_) | Error::TooManyFiles { .. }), "{err:?}");
}

#[test]
fn a_wrong_token_and_a_missing_scope_are_said_in_gitea_s_terms() {
    let fake = paper();
    let wrong = texcraft_forge::Client::new(fake.transport(), fake.address(), texcraft_forge::Token::new("wrong").unwrap());
    let err = block_on(open(&wrong, None)).unwrap_err();
    assert_eq!(err, Error::Unauthorized { forge: Service::Gitea });
    assert!(err.to_string().contains("Gitea or Forgejo"), "{err}");
    fake.fail_with(403, &[], r#"{"message":"token does not have at least one of required scope(s)"}"#);
    let err = block_on(open(&client(&fake).unwrap(), None)).unwrap_err();
    assert!(err.to_string().contains("read:repository"), "{err}");
}
