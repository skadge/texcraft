//! Git's command line (`system`), with git installed (opt-in: skipped without it), over a bare
//! repository in a scratch folder: the same commands reach a remote over SSH.

use texcraft_gitwire::Error;
use texcraft_gitwire::system::{available, fetch, is_ssh, push};

use crate::repo::{Scratch, commit, head, init, init_bare};

const MAIN: &str = "refs/heads/main";

#[test]
fn ssh_addresses_are_told_from_others() {
    for url in ["git@github.com:ada/paper.git", "ssh://git@host.example:2222/ada/paper.git", "me@server:papers/thesis"] {
        assert!(is_ssh(url), "{url}");
    }
    for url in ["https://github.com/ada/paper.git", "https://git@git.example/x", "/home/ada/paper.git", "C:/papers/x.git"] {
        assert!(!is_ssh(url), "{url}");
    }
}

#[test]
fn a_push_and_a_fetch_through_git_move_the_branch_and_a_diverged_push_says_pull_first() {
    if !available() {
        return;
    }
    let scratch = Scratch::new("system").unwrap();
    let server = init_bare(&scratch.path("server.git")).unwrap();
    let url = server.display().to_string();
    let a = init(&scratch.path("a")).unwrap();
    let one = commit(&a, &[("main.tex", "one")], "one").unwrap().to_string();
    let pushed = push(&a, &url, &one, MAIN).unwrap();
    assert_eq!((pushed.old.as_deref(), pushed.up_to_date), (None, false));
    assert_eq!(head(&server, MAIN).map(|id| id.to_string()), Some(one.clone()));
    assert!(push(&a, &url, &one, MAIN).unwrap().up_to_date);

    // Another repository fetches it, then the branch moves on there and is fetched again.
    let b = init(&scratch.path("b")).unwrap();
    let fetched = fetch(&b, &url, MAIN, &[]).unwrap();
    assert_eq!((fetched.tip.as_deref(), fetched.received), (Some(one.as_str()), true));
    assert!(!fetch(&b, &url, MAIN, std::slice::from_ref(&one)).unwrap().received, "a commit the repository has was received again");
    assert_eq!(fetch(&b, &url, "refs/heads/none", &[]).unwrap().tip, None);

    // A push that would drop the server's commit is refused, in words.
    let other = commit(&b, &[("main.tex", "other")], "other").unwrap().to_string();
    assert!(matches!(push(&b, &url, &other, MAIN), Err(Error::NotFastForward { .. })));
}
