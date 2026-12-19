//! Who versions are made by (#205): the email a commit carries comes from the repository's own
//! configuration, else TeXCraft's, else git's for the user; with none, a session that asks for
//! one refuses the commit, which is made once an email is given.

use std::path::PathBuf;

use serde_json::{Value, json};
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::cmd::identity::needs_email;
use texcraft_engine::history::Configured;

type R = Result<(), Box<dyn std::error::Error>>;

fn temp(name: &str) -> std::io::Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("texcraft-it-{}-identity-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// A session that sees `git` as git's configuration for the user, whatever the machine's is.
fn session(git: Configured) -> Session {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.set_git_globals(git);
    s
}

fn latest(s: &mut Session) -> Result<Value, String> {
    Ok(s.execute("history.list", &json!({"limit": 1}))?["commits"][0].clone())
}

fn edit_and_version(s: &mut Session, text: &str) -> Result<Value, String> {
    s.execute("file.write", &json!({"path": "main.tex", "text": text}))?;
    s.execute("history.version", &json!({"message": text}))
}

#[test]
fn with_no_email_known_a_session_that_asks_refuses_the_commit_until_one_is_given() -> R {
    let dir = temp("asks")?;
    let mut s = session(Configured::default());
    s.set_asks_for_email(true);
    s.execute("file.write", &json!({"path": "main.tex", "text": "one"}))?;
    let saved = s.execute("project.save_as", &json!({"path": dir.display().to_string()}))?;
    // The save is made; its version is not, and says why.
    assert!(dir.join("main.tex").exists());
    assert!(saved["history"]["commit"].is_null(), "{saved}");
    assert!(needs_email(saved["history"]["error"].as_str().unwrap_or_default()), "{saved}");
    let refused = edit_and_version(&mut s, "two").err().unwrap_or_default();
    assert!(needs_email(&refused), "{refused}");

    s.execute("git.set_identity", &json!({"name": "Ada", "email": "ada@example.org"}))?;
    let made = s.execute("history.version", &json!({}))?;
    assert!(made["commit"].is_string(), "{made}");
    let commit = latest(&mut s)?;
    assert_eq!((commit["author"].as_str(), commit["email"].as_str()), (Some("Ada"), Some("ada@example.org")));
    Ok(())
}

#[test]
fn a_session_that_does_not_ask_commits_without_an_email() -> R {
    let dir = temp("agents")?;
    let mut s = session(Configured::default());
    s.execute("file.write", &json!({"path": "main.tex", "text": "one"}))?;
    s.execute("project.save_as", &json!({"path": dir.display().to_string()}))?;
    assert_eq!(latest(&mut s)?["email"], "", "an agent's session is not stopped for an email");
    Ok(())
}

#[test]
fn git_configuration_gives_the_email_and_the_repository_s_own_wins_over_texcraft_s() -> R {
    let dir = temp("config")?;
    let git = Configured { name: Some("Ada Lovelace".into()), email: Some("ada@home.example".into()) };
    let mut s = session(git);
    s.set_asks_for_email(true);
    s.execute("file.write", &json!({"path": "main.tex", "text": "one"}))?;
    s.execute("project.save_as", &json!({"path": dir.display().to_string()}))?;
    let first = latest(&mut s)?;
    assert_eq!((first["author"].as_str(), first["email"].as_str()), (Some("Ada Lovelace"), Some("ada@home.example")), "git's for the user");
    let said = s.execute("git.identity", &json!({}))?;
    assert_eq!(said["email_from"], "git", "{said}");

    // TeXCraft's own comes before git's for the user...
    s.execute("git.set_identity", &json!({"email": "ada@texcraft.example"}))?;
    edit_and_version(&mut s, "two")?;
    assert_eq!(latest(&mut s)?["email"], "ada@texcraft.example");

    // ...and the repository's own configuration before both, as git does.
    let config = dir.join(".git").join("config");
    let mut text = std::fs::read_to_string(&config)?;
    text.push_str("[user]\n\temail = ada@work.example\n");
    std::fs::write(&config, text)?;
    s.execute("project.open", &json!({"path": dir.display().to_string()}))?;
    edit_and_version(&mut s, "three")?;
    assert_eq!(latest(&mut s)?["email"], "ada@work.example");
    assert_eq!(s.execute("git.identity", &json!({}))?["email_from"], "repository");
    Ok(())
}

#[test]
fn an_email_git_cannot_carry_is_refused() -> R {
    let mut s = session(Configured::default());
    for bad in ["ada", "ada@", "Ada <ada@example.org>", "a da@example.org"] {
        assert!(s.execute("git.set_identity", &json!({"email": bad})).is_err(), "{bad} taken");
    }
    assert_eq!(s.execute("git.identity", &json!({}))?["email"], Value::Null);
    Ok(())
}

#[test]
fn a_project_whose_remote_is_on_a_forge_commits_with_that_forge_s_identity() -> R {
    let dir = temp("forge")?;
    let mut s = session(Configured::default());
    s.set_asks_for_email(true);
    s.execute("git.set_identity", &json!({"name": "Ada", "email": "ada@home.example"}))?;
    s.execute("git.set_identity", &json!({"forge": "GitLab.com", "email": "ada@gitlab.example"}))?;
    s.execute("file.write", &json!({"path": "main.tex", "text": "one"}))?;
    s.execute("project.save_as", &json!({"path": dir.display().to_string()}))?;
    assert_eq!(latest(&mut s)?["email"], "ada@home.example", "no remote yet: the general identity");

    s.execute("git.set_remote", &json!({"name": "origin", "url": "https://gitlab.com/ada/paper.git"}))?;
    edit_and_version(&mut s, "two")?;
    let commit = latest(&mut s)?;
    assert_eq!(
        (commit["author"].as_str(), commit["email"].as_str()),
        (Some("Ada"), Some("ada@gitlab.example")),
        "the forge's email, the general name"
    );
    let said = s.execute("git.identity", &json!({}))?;
    assert_eq!(
        (said["forge"].as_str(), said["email_from"].as_str(), said["name_from"].as_str()),
        (Some("gitlab.com"), Some("forge"), Some("texcraft"))
    );

    // A remote on another forge: the general identity again.
    s.execute("git.set_remote", &json!({"name": "origin", "url": "git@github.com:ada/paper.git"}))?;
    edit_and_version(&mut s, "three")?;
    assert_eq!(latest(&mut s)?["email"], "ada@home.example");

    // The repository's own configuration wins over the forge's.
    s.execute("git.set_remote", &json!({"name": "origin", "url": "https://gitlab.com/ada/paper.git"}))?;
    let config = dir.join(".git").join("config");
    let mut text = std::fs::read_to_string(&config)?;
    text.push_str("[user]\n\temail = ada@work.example\n");
    std::fs::write(&config, text)?;
    s.execute("project.open", &json!({"path": dir.display().to_string()}))?;
    edit_and_version(&mut s, "four")?;
    assert_eq!(latest(&mut s)?["email"], "ada@work.example");

    // Emptied, the forge's identity is forgotten.
    s.execute("git.set_identity", &json!({"forge": "gitlab.com", "email": ""}))?;
    assert_eq!(s.execute("git.identity", &json!({}))?["forges"], json!({}));
    Ok(())
}
