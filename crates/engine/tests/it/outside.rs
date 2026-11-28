//! Files changed outside TeXCraft (docs/design/outside-changes.md): a save never overwrites what
//! something else wrote in the project's folder.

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
