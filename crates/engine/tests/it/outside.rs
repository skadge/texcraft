//! Files changed outside TeXCraft (docs/design/outside-changes.md): a save never overwrites what
//! something else wrote in the project's folder, and what changed there is taken in: reloaded,
//! merged, or in conflict until the user chooses, never lost.

use std::path::{Path, PathBuf};

use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;

type R = Result<(), Box<dyn std::error::Error>>;

fn temp(name: &str) -> std::io::Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("texcraft-it-{}-outside-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn session() -> Session {
    Session::with_backend(Box::new(Unavailable("tests".into())))
}

/// A project of two files saved in `dir`.
fn saved(dir: &Path) -> Result<Session, String> {
    let mut s = session();
    s.execute("file.write", &json!({"path": "main.tex", "text": "\\documentclass{article}\n\\begin{document}\nOne.\n\\end{document}\n"}))?;
    s.execute("file.new", &json!({"path": "notes.tex", "text": "notes\n"}))?;
    s.execute("project.save_as", &json!({"path": dir.display().to_string()}))?;
    Ok(s)
}

fn read(dir: &Path, file: &str) -> String {
    std::fs::read_to_string(dir.join(file)).unwrap_or_default()
}

#[test]
fn an_outside_write_between_two_saves_survives_the_second() -> R {
    let dir = temp("survives")?;
    let mut s = saved(&dir)?;
    // Another program rewrites a file TeXCraft does not change.
    std::fs::write(dir.join("notes.tex"), "written outside\n")?;
    s.execute("file.write", &json!({"path": "main.tex", "text": "\\documentclass{article}\n\\begin{document}\nTwo.\n\\end{document}\n"}))?;
    s.execute("project.write", &json!({}))?;
    assert_eq!(read(&dir, "notes.tex"), "written outside\n", "the save overwrote a file changed outside");
    assert!(read(&dir, "main.tex").contains("Two."), "the file changed in TeXCraft was not written");
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn a_file_changed_on_both_sides_is_not_overwritten_and_the_save_says_so() -> R {
    let dir = temp("both")?;
    let mut s = saved(&dir)?;
    std::fs::write(dir.join("notes.tex"), "theirs\n")?;
    s.execute("file.write", &json!({"path": "notes.tex", "text": "mine\n"}))?;
    let saved = s.execute("project.write", &json!({}));
    assert_eq!(read(&dir, "notes.tex"), "theirs\n", "the save overwrote the outside change");
    let said = saved.err().unwrap_or_default();
    assert!(said.contains("notes.tex"), "the save does not say which file it left: {said}");
    assert!(s.is_dirty(), "the change not written is said to be saved");
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

/// Where `pos` goes through `edit`: moved by what the changes before it inserted and removed.
fn mapped(pos: usize, edit: &texcraft_engine::Transaction) -> usize {
    let mut delta: isize = 0;
    for c in edit.changes().iter().filter(|c| c.end <= pos) {
        delta += c.text.chars().count() as isize - (c.end - c.start) as isize;
    }
    pos.saturating_add_signed(delta)
}

fn text(s: &Session, file: &str) -> String {
    let path = texcraft_engine::project::ProjectPath::new(file).ok();
    path.and_then(|p| s.project().text(&p).ok().map(str::to_owned)).unwrap_or_default()
}

/// Looks at the folder until nothing is settling any more (at most a few looks): a change is taken
/// in at the second look that sees it the same.
pub(super) fn settle(s: &mut Session) -> Result<serde_json::Value, String> {
    let mut all = json!({"reloaded": [], "merged": [], "conflicts": [], "added": [], "deleted": []});
    for _ in 0..5 {
        let done = s.execute("project.check_outside", &json!({}))?;
        for key in ["reloaded", "merged", "conflicts", "added", "deleted"] {
            if let (Some(list), Some(new)) = (all[key].as_array_mut(), done[key].as_array()) {
                list.extend(new.iter().cloned());
            }
        }
        if done["settling"].as_array().is_none_or(Vec::is_empty) {
            break;
        }
    }
    Ok(all)
}

/// Whether some version of the project holds `file` as `want`.
pub(super) fn a_version_holds(s: &mut Session, file: &str, want: &str) -> bool {
    let Ok(list) = s.execute("history.list", &json!({"limit": 200})) else { return false };
    let ids: Vec<String> = list["commits"].as_array().into_iter().flatten().filter_map(|c| c["id"].as_str().map(str::to_owned)).collect();
    ids.iter().any(|id| s.execute("history.show", &json!({"commit": id, "path": file})).is_ok_and(|v| v["text"] == want))
}

pub(super) fn paragraphs(first: &str, third: &str) -> String {
    format!("{first} is the first paragraph.\n\nThe second one stays.\n\n{third} is the third paragraph.\n")
}

#[test]
fn a_file_not_changed_here_is_reloaded_as_an_outside_edit_once_it_settles() -> R {
    let dir = temp("reload")?;
    let mut s = saved(&dir)?;
    let before = s.revision();
    std::fs::write(dir.join("notes.tex"), "notes\nmore notes\n")?;
    let first = s.execute("project.check_outside", &json!({}))?;
    assert_eq!(text(&s, "notes.tex"), "notes\n", "taken in before it settled: {first}");
    let done = settle(&mut s)?;
    assert_eq!(done["reloaded"], json!(["notes.tex"]), "{done}");
    assert_eq!(text(&s, "notes.tex"), "notes\nmore notes\n");
    assert!(!s.is_dirty(), "a reload is not a change to save");
    let path = texcraft_engine::project::ProjectPath::new("notes.tex")?;
    let edits = s.edits_since(&path, before).unwrap_or_default();
    assert!(!edits.is_empty() && edits.iter().all(|e| e.origin == texcraft_engine::Origin::External), "not an outside edit");
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn an_outside_change_above_a_position_shifts_it_by_what_was_inserted_and_one_below_not_at_all() -> R {
    let dir = temp("shift")?;
    let mut s = session();
    let lines: String = (0..50).map(|i| format!("Line {i} of the text.\n")).collect();
    s.execute("file.write", &json!({"path": "main.tex", "text": lines}))?;
    s.execute("project.save_as", &json!({"path": dir.display().to_string()}))?;
    let before = s.revision();
    // The caret at the start of "Line 25".
    let caret = lines.find("Line 25").map(|b| lines[..b].chars().count()).unwrap_or_default();
    let inserted = "A new first line.\n";
    let changed = format!("{inserted}{}", lines.replace("Line 40 of", "Line forty of"));
    std::fs::write(dir.join("main.tex"), &changed)?;
    settle(&mut s)?;
    assert_eq!(text(&s, "main.tex"), changed);
    let path = texcraft_engine::project::ProjectPath::new("main.tex")?;
    let edits = s.edits_since(&path, before).unwrap_or_default();
    assert!(
        edits.iter().all(|e| e.changes.changes().iter().all(|c| c.end <= caret || c.start >= caret)),
        "the edit replaced the text around the position"
    );
    let at = edits.iter().fold(caret, |pos, e| mapped(pos, &e.changes));
    assert_eq!(at, caret + inserted.chars().count(), "the position did not move with the text above it");
    assert!(changed.chars().skip(at).collect::<String>().starts_with("Line 25"));
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn edits_here_and_outside_in_different_paragraphs_merge_after_a_version_and_the_save_writes_both() -> R {
    let dir = temp("merge")?;
    let mut s = session();
    s.execute("file.write", &json!({"path": "main.tex", "text": paragraphs("One", "Three")}))?;
    s.execute("project.save_as", &json!({"path": dir.display().to_string()}))?;
    s.execute("file.write", &json!({"path": "main.tex", "text": paragraphs("Mine", "Three")}))?;
    std::fs::write(dir.join("main.tex"), paragraphs("One", "Theirs"))?;
    let done = settle(&mut s)?;
    assert_eq!(done["merged"], json!(["main.tex"]), "{done}");
    assert_eq!(text(&s, "main.tex"), paragraphs("Mine", "Theirs"));
    assert!(a_version_holds(&mut s, "main.tex", &paragraphs("Mine", "Three")), "no version holds the text before the merge");
    s.execute("project.write", &json!({}))?;
    assert_eq!(read(&dir, "main.tex"), paragraphs("Mine", "Theirs"), "the save did not write the merge");
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

/// A project whose main.tex was changed in the same sentence here and outside: in conflict.
fn in_conflict(dir: &Path) -> Result<Session, Box<dyn std::error::Error>> {
    let mut s = session();
    s.execute("file.write", &json!({"path": "main.tex", "text": paragraphs("One", "Three")}))?;
    s.execute("project.save_as", &json!({"path": dir.display().to_string()}))?;
    s.execute("file.write", &json!({"path": "main.tex", "text": paragraphs("Mine", "Three")}))?;
    std::fs::write(dir.join("main.tex"), paragraphs("Theirs", "Three"))?;
    let done = settle(&mut s)?;
    assert_eq!(done["conflicts"], json!(["main.tex"]), "{done}");
    assert_eq!(text(&s, "main.tex"), paragraphs("Mine", "Three"), "the conflict changed the text here");
    let inspected = s.execute("project.inspect", &json!({}))?;
    assert_eq!(inspected["outside_conflicts"], json!(["main.tex"]), "{inspected}");
    Ok(s)
}

#[test]
fn a_conflict_is_not_saved_until_settled_and_keep_mine_saves_mine_with_theirs_in_a_version() -> R {
    let dir = temp("keep-mine")?;
    let mut s = in_conflict(&dir)?;
    assert!(s.execute("project.write", &json!({})).is_err(), "a file in conflict was said to be saved");
    assert_eq!(read(&dir, "main.tex"), paragraphs("Theirs", "Three"), "the save overwrote theirs");
    s.execute("file.resolve_outside", &json!({"path": "main.tex", "keep": "mine"}))?;
    s.execute("project.write", &json!({}))?;
    assert_eq!(read(&dir, "main.tex"), paragraphs("Mine", "Three"));
    assert!(a_version_holds(&mut s, "main.tex", &paragraphs("Theirs", "Three")), "theirs is lost");
    assert!(settle(&mut s)?["conflicts"].as_array().is_some_and(Vec::is_empty), "saving its own text made a conflict");
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn take_theirs_takes_the_outside_file_with_mine_in_a_version() -> R {
    let dir = temp("take-theirs")?;
    let mut s = in_conflict(&dir)?;
    s.execute("file.resolve_outside", &json!({"path": "main.tex", "keep": "theirs"}))?;
    assert_eq!(text(&s, "main.tex"), paragraphs("Theirs", "Three"));
    assert!(a_version_holds(&mut s, "main.tex", &paragraphs("Mine", "Three")), "mine is lost");
    s.execute("project.write", &json!({}))?;
    assert_eq!(read(&dir, "main.tex"), paragraphs("Theirs", "Three"));
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn show_both_puts_both_sentences_between_markers_with_their_other_changes() -> R {
    let dir = temp("both-sides")?;
    let mut s = session();
    s.execute("file.write", &json!({"path": "main.tex", "text": paragraphs("One", "Three")}))?;
    s.execute("project.save_as", &json!({"path": dir.display().to_string()}))?;
    s.execute("file.write", &json!({"path": "main.tex", "text": paragraphs("Mine", "Three")}))?;
    std::fs::write(dir.join("main.tex"), paragraphs("Theirs", "Changed"))?;
    settle(&mut s)?;
    s.execute("file.resolve_outside", &json!({"path": "main.tex", "keep": "both"}))?;
    let both = text(&s, "main.tex");
    let (start, middle, end) = (both.find("<<<<<<<"), both.find("======="), both.find(">>>>>>>"));
    assert!(start < middle && middle < end && start.is_some(), "no markers in order: {both}");
    assert!(both.contains("Mine") && both.contains("Theirs"), "a side is missing: {both}");
    assert!(both.contains("Changed is the third"), "their change elsewhere is missing: {both}");
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn files_added_and_deleted_outside_join_and_leave_the_project_but_not_temporary_ones() -> R {
    let dir = temp("add-remove")?;
    let mut s = saved(&dir)?;
    s.execute("file.open", &json!({"path": "notes.tex"}))?;
    std::fs::write(dir.join("chapter.tex"), "A chapter.\n")?;
    std::fs::write(dir.join("chapter.tex~"), "a backup\n")?;
    std::fs::remove_file(dir.join("notes.tex"))?;
    let done = settle(&mut s)?;
    assert_eq!(done["added"], json!(["chapter.tex"]), "{done}");
    assert_eq!(done["deleted"], json!(["notes.tex"]), "{done}");
    assert_eq!(text(&s, "chapter.tex"), "A chapter.\n");
    assert!(s.project().get(&texcraft_engine::project::ProjectPath::new("notes.tex")?).is_none());
    assert!(!s.open_files().iter().any(|p| p.as_str() == "notes.tex"), "the deleted file's tab is open");
    assert!(!s.is_dirty());
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn a_file_deleted_outside_with_changes_here_is_in_conflict_and_keep_mine_writes_it_back() -> R {
    let dir = temp("deleted-changed")?;
    let mut s = saved(&dir)?;
    s.execute("file.write", &json!({"path": "notes.tex", "text": "my notes\n"}))?;
    std::fs::remove_file(dir.join("notes.tex"))?;
    let done = settle(&mut s)?;
    assert_eq!(done["conflicts"], json!(["notes.tex"]), "{done}");
    assert_eq!(text(&s, "notes.tex"), "my notes\n");
    s.execute("file.resolve_outside", &json!({"path": "notes.tex", "keep": "mine"}))?;
    s.execute("project.write", &json!({}))?;
    assert_eq!(read(&dir, "notes.tex"), "my notes\n");
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn rapid_writes_and_a_rename_into_place_settle_to_the_last_one() -> R {
    let dir = temp("rapid")?;
    let mut s = saved(&dir)?;
    for n in 1..=4 {
        std::fs::write(dir.join("notes.tex"), format!("draft {n}\n"))?;
        let done = s.execute("project.check_outside", &json!({}))?;
        assert!(done["reloaded"].as_array().is_some_and(Vec::is_empty), "a write still changing was taken in: {done}");
    }
    // The last one written beside it, then renamed over it, as many programs save.
    std::fs::write(dir.join("notes.tex.tmp"), "final\n")?;
    std::fs::rename(dir.join("notes.tex.tmp"), dir.join("notes.tex"))?;
    let done = settle(&mut s)?;
    assert_eq!(done["reloaded"], json!(["notes.tex"]), "{done}");
    assert_eq!(text(&s, "notes.tex"), "final\n");
    assert!(done["added"].as_array().is_some_and(Vec::is_empty), "the temporary file joined the project: {done}");
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn a_build_after_an_outside_change_reads_the_new_text() -> R {
    let dir = temp("build")?;
    let mut s = saved(&dir)?;
    std::fs::write(dir.join("main.tex"), "\\documentclass{article}\n\\begin{document}\nOutside.\n\\end{document}\n")?;
    settle(&mut s)?;
    // Builds read the session's files: the outside text is what they get.
    let job = texcraft_compile::Job::from_project(s.project(), 1).ok_or("no main document")?;
    let main = job.files.iter().find(|f| f.0.as_str() == "main.tex").map(|f| String::from_utf8_lossy(&f.1).into_owned()).unwrap_or_default();
    assert!(main.contains("Outside."), "the build would read the old text: {main}");
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}
