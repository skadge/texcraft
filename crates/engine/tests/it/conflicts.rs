//! Files in conflict settled passage by passage (docs/design/conflicts.md): one model for a git
//! remote's Sync, a forge's branch and the project's folder changed outside TeXCraft, against the
//! fake forge and the git server in memory.

use serde_json::{Value, json};
use texcraft_engine::Session;
use texcraft_engine::forge::Service;
use texcraft_engine::forge::fake::Fake;

use super::git::{TOKEN, clone_of, head, server, session, temp, text, write};

type R = Result<(), Box<dyn std::error::Error>>;

/// Two paragraphs, and a third line apart from them.
fn paper(first: &str, second: &str, last: &str) -> String {
    format!("\\section{{Intro}}\n{first} opens the paper.\n\nMiddle line stays.\n\n{second} follows it.\n\nAnd the end: {last}.\n")
}

fn listed(s: &mut Session, path: &str) -> Result<Value, String> {
    let all = s.execute("conflict.list", &json!({"path": path}))?;
    all["files"].get(0).cloned().ok_or_else(|| format!("{path} is not listed: {all}"))
}

/// A git project `a` and its clone `b`, where B changed both paragraphs and synced, and A changed
/// the same words of both and the last line: A's Sync is refused.
fn two_passages(name: &str) -> Result<(std::path::PathBuf, Session, Session, texcraft_engine::gitwire::fake::Server), Box<dyn std::error::Error>> {
    let dir = temp(name)?;
    let fake = Fake::account(Service::GitHub, "", "ada", TOKEN);
    let server = server(&dir)?;
    let (a_dir, b_dir) = (dir.join("a"), dir.join("b"));
    let mut a = session(&fake, &server);
    write(&mut a, "main.tex", &paper("Ada", "Bob", "here"))?;
    a.execute("project.save_as", &json!({"path": a_dir.display().to_string()}))?;
    a.execute("git.set_remote", &json!({"name": "origin", "url": "https://github.com/ada/paper.git"}))?;
    a.execute("project.sync", &json!({"token": TOKEN}))?;
    let mut b = clone_of(&a_dir, &b_dir, &fake, &server)?;
    write(&mut b, "main.tex", &paper("Tomato", "Turnip", "here"))?;
    b.execute("project.sync", &json!({"token": TOKEN}))?;
    write(&mut a, "main.tex", &paper("Mango", "Melon", "there"))?;
    let refused = a.execute("project.sync", &json!({"token": TOKEN}));
    assert!(refused.is_err(), "the Sync went through over a conflict: {refused:?}");
    Ok((dir, a, b, server))
}

#[test]
fn a_sync_in_conflict_lists_each_passage_and_settling_them_sends_the_merge() -> R {
    let (dir, mut a, mut b, server) = two_passages("sync-passages")?;
    let file = listed(&mut a, "main.tex")?;
    let passages = file["passages"].as_array().cloned().unwrap_or_default();
    assert_eq!(passages.len(), 2, "{file}");
    assert_eq!(file["theirs"]["said"], "GitHub (origin/main)", "{file}");
    assert!(
        passages[0]["mine"].as_str().is_some_and(|m| m.contains("Mango")) && passages[0]["theirs"].as_str().is_some_and(|t| t.contains("Tomato"))
    );
    assert_eq!(text(&a, "main.tex"), Some(paper("Mango", "Melon", "there")), "the text changed before the conflict was settled");

    // Not settled yet: a Sync is refused again, and nothing is sent.
    let before = server.get("refs/heads/main");
    assert!(a.execute("project.sync", &json!({"token": TOKEN})).is_err());
    assert_eq!(server.get("refs/heads/main"), before, "a file in conflict was pushed");

    let first = a.execute("conflict.resolve", &json!({"path": "main.tex", "passage": 1, "choice": "mine"}))?;
    assert_eq!(first["resolved"], false);
    let done = a.execute("conflict.resolve", &json!({"path": "main.tex", "passage": 2, "choice": "text", "text": "Kiwi"}))?;
    assert_eq!(done["resolved"], true, "{done}");
    assert_eq!(text(&a, "main.tex"), Some(paper("Mango", "Kiwi", "there")), "the edit and the clean change are in the text");
    assert!(a.conflict_files().is_empty());

    let synced = a.execute("project.sync", &json!({"token": TOKEN}))?;
    assert_eq!(synced["operation"], "sync", "{synced}");
    assert_eq!(server.get("refs/heads/main").map(|id| id.to_string()), Some(head(&mut a)?), "the merge was sent");
    b.execute("project.sync", &json!({"token": TOKEN}))?;
    assert_eq!(text(&b, "main.tex"), Some(paper("Mango", "Kiwi", "there")), "the other side has the settled text");
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn keep_both_puts_yours_then_theirs() -> R {
    let (dir, mut a, _b, _) = two_passages("sync-both")?;
    a.execute("conflict.resolve", &json!({"path": "main.tex", "passage": 2, "choice": "both"}))?;
    let file = listed(&mut a, "main.tex")?;
    let both = file["passages"][1]["text"].as_str().unwrap_or_default().to_owned();
    let (mine, theirs) = (both.find("Melon"), both.find("Turnip"));
    assert!(mine.is_some() && mine < theirs, "yours does not come first: {both:?}");
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

/// Puts `path` back to `to` as the editor's Undo sends it.
fn undo_to(s: &mut Session, path: &str, to: &str) -> Result<Value, String> {
    let len = text(s, path).unwrap_or_default().chars().count();
    s.execute("file.edit", &json!({"path": path, "edits": [{"start": 0, "end": len, "text": to}], "origin": "undo"}))
}

#[test]
fn take_theirs_is_undone_in_the_view_and_the_resolving_edit_by_the_editors_undo() -> R {
    let (dir, mut a, _b, _) = two_passages("sync-undo")?;
    a.execute("conflict.resolve", &json!({"path": "main.tex", "passage": 1, "choice": "theirs"}))?;
    let undone = a.execute("conflict.undo", &json!({"path": "main.tex"}))?;
    assert_eq!(undone["settled"], 0, "{undone}");
    assert!(listed(&mut a, "main.tex")?["passages"][0]["settled"].is_null());
    a.execute("conflict.redo", &json!({"path": "main.tex"}))?;
    let done = a.execute("conflict.resolve", &json!({"path": "main.tex", "passage": 2, "choice": "theirs"}))?;
    assert_eq!(done["resolved"], true);
    let mine = paper("Mango", "Melon", "there");
    assert_ne!(text(&a, "main.tex").as_deref(), Some(mine.as_str()));
    // The editor's Undo of the resolving edit: the file is in conflict again, its last choice
    // taken back, and a Sync does not send yours as if settled.
    undo_to(&mut a, "main.tex", &mine)?;
    let file = listed(&mut a, "main.tex")?;
    assert_eq!(file["settled"], 1, "{file}");
    assert!(a.execute("project.sync", &json!({"token": TOKEN})).is_err(), "the undone file went as settled");
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn keeping_all_of_mine_abandons_the_passages_and_sends_mine() -> R {
    let (dir, mut a, mut b, _) = two_passages("sync-abandon")?;
    a.execute("conflict.resolve", &json!({"path": "main.tex", "passage": 1, "choice": "theirs"}))?;
    a.execute("conflict.resolve_file", &json!({"path": "main.tex", "choice": "mine"}))?;
    let mine = paper("Mango", "Melon", "there");
    assert_eq!(text(&a, "main.tex"), Some(mine.clone()));
    a.execute("project.sync", &json!({"token": TOKEN}))?;
    b.execute("project.sync", &json!({"token": TOKEN}))?;
    assert_eq!(text(&b, "main.tex"), Some(mine));
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn a_forge_branch_changed_again_after_settling_is_merged_not_overwritten() -> R {
    use super::forge::{PAPER, fake, on_paper};
    let fake = fake();
    let mut s = on_paper(&fake)?;
    fake.push("main", &[("main.tex", Some(PAPER.replace("Two.", "Their two.").as_bytes()))]);
    write(&mut s, "main.tex", &PAPER.replace("Two.", "My two."))?;
    assert!(s.execute("forge.pull", &json!({})).is_err());
    let file = listed(&mut s, "main.tex")?;
    assert_eq!(file["passages"].as_array().map(Vec::len), Some(1), "{file}");
    assert_eq!(file["theirs"]["said"], "GitLab (main)");
    s.execute("conflict.resolve", &json!({"path": "main.tex", "passage": 1, "choice": "mine"}))?;
    // Theirs changes another line before the next Sync.
    let newer = PAPER.replace("Two.", "Their two.").replace("Three.", "Their three.");
    fake.push("main", &[("main.tex", Some(newer.as_bytes()))]);
    s.execute("project.sync", &json!({}))?;
    let sent = String::from_utf8(fake.files("main").get("main.tex").cloned().unwrap_or_default())?;
    assert!(sent.contains("My two.") && sent.contains("Their three."), "{sent}");
    Ok(())
}

#[test]
fn a_file_changed_outside_goes_through_the_same_passages_and_saves_the_merge() -> R {
    use super::outside::{a_version_holds, paragraphs, settle};
    let dir = temp("outside-passages")?;
    let mut s = Session::with_backend(Box::new(texcraft_compile::Unavailable("tests".into())));
    write(&mut s, "main.tex", &paragraphs("One", "Three"))?;
    s.execute("project.save_as", &json!({"path": dir.display().to_string()}))?;
    write(&mut s, "main.tex", &paragraphs("Mine", "Three"))?;
    std::fs::write(dir.join("main.tex"), paragraphs("Theirs", "Changed"))?;
    settle(&mut s)?;
    let file = listed(&mut s, "main.tex")?;
    assert_eq!(file["theirs"]["kind"], "outside", "{file}");
    assert_eq!(file["passages"].as_array().map(Vec::len), Some(1), "{file}");
    assert!(s.execute("project.write", &json!({})).is_err(), "a file in conflict was saved");
    s.execute("conflict.resolve", &json!({"path": "main.tex", "passage": 1, "choice": "theirs"}))?;
    s.execute("project.write", &json!({}))?;
    let saved = std::fs::read_to_string(dir.join("main.tex"))?;
    assert_eq!(saved, paragraphs("Theirs", "Changed"));
    assert!(a_version_holds(&mut s, "main.tex", &paragraphs("Mine", "Three")), "yours is lost");
    assert!(settle(&mut s)?["conflicts"].as_array().is_some_and(Vec::is_empty));
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}
