//! Empty folders (`file.new_folder`) and moving a file into a folder (`file.rename`).

use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::review::Author;

type R = Result<(), String>;

fn session() -> Session {
    Session::with_backend(Box::new(Unavailable("tests".into())))
}

fn empty_folders(s: &Session) -> Vec<String> {
    s.empty_folders().map(|f| f.as_str().to_owned()).collect()
}

#[test]
fn a_new_folder_is_shown_until_a_file_is_in_it_and_never_makes_the_project_unsaved() -> R {
    let mut s = session();
    let dirty = s.is_dirty();
    s.execute("file.new_folder", &json!({"path": "chapters"}))?;
    assert_eq!(empty_folders(&s), ["chapters"]);
    assert_eq!(s.is_dirty(), dirty, "an empty folder has nothing to save");
    assert!(s.execute("file.new_folder", &json!({"path": "chapters"})).is_err(), "made twice");
    assert!(s.execute("file.new_folder", &json!({"path": "main.tex"})).is_err(), "over a file");
    assert!(s.execute("file.new", &json!({"path": "chapters"})).is_err(), "a file over the folder");
    s.execute("file.new", &json!({"path": "chapters/intro.tex"}))?;
    assert!(empty_folders(&s).is_empty(), "the folder now exists through its file");
    assert!(s.execute("file.new_folder", &json!({"path": "chapters"})).is_err(), "a folder with files exists");
    Ok(())
}

#[test]
fn a_file_moved_into_a_folder_keeps_its_tab_its_main_mark_and_its_comments() -> R {
    let mut s = session();
    s.set_author(Some(Author::new("Ada", "k")));
    s.execute("file.write", &json!({"path": "main.tex", "text": "The quick fox."}))?;
    s.execute("review.comment", &json!({"path": "main.tex", "start": 4, "end": 9, "text": "Which?"}))?;
    s.execute("file.new_folder", &json!({"path": "src"}))?;
    s.execute("file.rename", &json!({"from": "main.tex", "to": "src/main.tex"}))?;
    let moved = |p: Option<&texcraft_engine::project::ProjectPath>| p.map(|p| p.as_str().to_owned());
    assert_eq!(moved(s.current()).as_deref(), Some("src/main.tex"), "the shown tab follows");
    assert!(s.open_files().iter().all(|p| p.as_str() != "main.tex"));
    assert_eq!(moved(s.project().main()).as_deref(), Some("src/main.tex"), "the main mark follows");
    let threads = s.execute("review.list", &json!({"path": "src/main.tex"}))?;
    assert_eq!(threads["threads"].as_array().map(Vec::len), Some(1), "the comment follows: {threads}");
    assert!(empty_folders(&s).is_empty());
    Ok(())
}

#[test]
fn a_file_is_not_moved_over_another() -> R {
    let mut s = session();
    s.execute("file.new", &json!({"path": "a/x.tex", "text": "kept"}))?;
    s.execute("file.new", &json!({"path": "x.tex", "text": "moved"}))?;
    let err = s.execute("file.rename", &json!({"from": "x.tex", "to": "a/x.tex"})).unwrap_err();
    assert!(err.contains("already exists"), "{err}");
    assert_eq!(s.execute("file.read", &json!({"path": "a/x.tex"}))?["text"], "kept");
    assert_eq!(s.execute("file.read", &json!({"path": "x.tex"}))?["text"], "moved");
    Ok(())
}

/// A folder deleted takes every file in it, at any depth, and their tabs (#82); a folder whose
/// name only starts the same stays.
#[test]
fn a_folder_deleted_takes_its_files_and_tabs_and_nothing_else() -> R {
    let mut s = session();
    for path in ["chapters/one.tex", "chapters/parts/two.tex", "chapters2/three.tex"] {
        s.execute("file.new", &json!({"path": path}))?;
    }
    s.execute("file.new_folder", &json!({"path": "chapters/empty"}))?;
    s.execute("file.open", &json!({"path": "chapters/parts/two.tex"}))?;
    let before = s.project().paths().count();
    let done = s.execute("file.delete_folder", &json!({"path": "chapters"}))?;
    assert_eq!(done["deleted"].as_array().map(Vec::len), Some(2), "{done}");
    let left: Vec<&str> = s.project().paths().map(|p| p.as_str()).collect();
    assert_eq!(left.len(), before - 2);
    assert!(left.iter().all(|p| !p.starts_with("chapters/")) && left.contains(&"chapters2/three.tex"), "{left:?}");
    assert!(empty_folders(&s).is_empty(), "the empty folder inside stayed");
    assert!(s.current().is_none_or(|p| !p.as_str().starts_with("chapters/")), "a deleted file is still shown");
    assert!(s.execute("file.delete_folder", &json!({"path": "chapters"})).is_err(), "deleted twice");
    // An empty folder alone.
    s.execute("file.new_folder", &json!({"path": "notes"}))?;
    s.execute("file.delete_folder", &json!({"path": "notes"}))?;
    assert!(empty_folders(&s).is_empty());
    Ok(())
}

/// A folder renamed takes every file in it, at any depth, with the file shown and its empty
/// folders; a folder whose name only starts the same stays, and a name taken is refused (#180).
#[test]
fn a_folder_renamed_takes_its_files_and_the_tab_shown() -> R {
    let mut s = session();
    for path in ["chapters/one.tex", "chapters/parts/two.tex", "chapters2/three.tex", "notes/a.tex"] {
        s.execute("file.new", &json!({"path": path}))?;
    }
    s.execute("file.new_folder", &json!({"path": "chapters/empty"}))?;
    s.execute("file.write", &json!({"path": "chapters/parts/two.tex", "text": "two"}))?;
    s.execute("file.open", &json!({"path": "chapters/parts/two.tex"}))?;
    assert!(s.execute("file.rename_folder", &json!({"from": "chapters", "to": "notes"})).is_err(), "renamed over a folder");
    assert!(s.execute("file.rename_folder", &json!({"from": "chapters", "to": "chapters/inner"})).is_err(), "moved into itself");
    let done = s.execute("file.rename_folder", &json!({"from": "chapters", "to": "parts/book"}))?;
    assert_eq!(done["renamed"].as_array().map(Vec::len), Some(2), "{done}");
    let paths: Vec<&str> = s.project().paths().map(|p| p.as_str()).collect();
    assert!(paths.iter().all(|p| !p.starts_with("chapters/")), "{paths:?}");
    assert!(paths.contains(&"parts/book/parts/two.tex") && paths.contains(&"chapters2/three.tex"), "{paths:?}");
    assert_eq!(s.execute("file.read", &json!({"path": "parts/book/parts/two.tex"}))?["text"], "two");
    assert_eq!(s.current().map(|p| p.as_str()), Some("parts/book/parts/two.tex"), "the tab shown did not follow");
    assert_eq!(empty_folders(&s), vec!["parts/book/empty".to_owned()]);
    Ok(())
}
