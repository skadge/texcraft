//! Copying files and folders in the project (#211): `file.copy` into a folder, a name already
//! there getting " copy", " copy 2" before its extension, a folder with all it holds, text and
//! binary files alike.

use serde_json::{Value, json};
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::project::ProjectPath;

type R = Result<(), String>;

fn session() -> Result<Session, String> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.execute("file.write", &json!({"path": "main.tex", "text": "Hello.\n"}))?;
    s.execute("file.import", &json!({"path": "figs/plot.png", "data": "iVBORw0KGgo="}))?;
    s.execute("file.new", &json!({"path": "figs/data/points.csv", "text": "1,2\n"}))?;
    Ok(s)
}

fn copy(s: &mut Session, paths: &[&str], to: &str) -> Result<Vec<String>, String> {
    let done = s.execute("file.copy", &json!({"paths": paths, "to": to}))?;
    Ok(done["copied"].as_array().into_iter().flatten().filter_map(|c| c["to"].as_str().map(str::to_owned)).collect())
}

fn contents(s: &Session, path: &str) -> Option<texcraft_engine::project::Contents> {
    s.project().get(&ProjectPath::new(path).ok()?).cloned()
}

#[test]
fn a_copy_beside_its_file_is_named_copy_then_copy_2_before_the_extension() -> R {
    let mut s = session()?;
    assert_eq!(copy(&mut s, &["main.tex"], "")?, ["main copy.tex"]);
    assert_eq!(copy(&mut s, &["main.tex"], "")?, ["main copy 2.tex"]);
    assert_eq!(contents(&s, "main copy 2.tex"), contents(&s, "main.tex"));
    assert!(contents(&s, "main.tex").is_some(), "the copied file went");
    // Into another folder, where its name is free, it keeps it.
    assert_eq!(copy(&mut s, &["main.tex"], "figs")?, ["figs/main.tex"]);
    assert!(s.is_dirty(), "a copy is a change to save");
    Ok(())
}

#[test]
fn a_binary_file_is_copied_byte_for_byte() -> R {
    let mut s = session()?;
    assert_eq!(copy(&mut s, &["figs/plot.png"], "")?, ["plot.png"]);
    let (copied, original) = (contents(&s, "plot.png"), contents(&s, "figs/plot.png"));
    assert!(copied.is_some() && copied == original, "the image's copy differs");
    Ok(())
}

#[test]
fn a_folder_is_copied_with_everything_in_it() -> R {
    let mut s = session()?;
    s.execute("file.new_folder", &json!({"path": "figs/empty"}))?;
    assert_eq!(copy(&mut s, &["figs"], "")?, ["figs copy"]);
    for f in ["figs copy/plot.png", "figs copy/data/points.csv"] {
        assert!(contents(&s, f).is_some(), "{f} was not copied");
    }
    assert!(s.empty_folders().any(|f| f.as_str() == "figs copy/empty"), "the empty folder was not copied");
    // Into itself: what it held when copied, once.
    assert_eq!(copy(&mut s, &["figs"], "figs")?, ["figs/figs"]);
    assert!(contents(&s, "figs/figs/plot.png").is_some());
    assert!(contents(&s, "figs/figs/figs/plot.png").is_none(), "the copy copied itself");
    // A folder's copy has no extension to keep: `v1.0` becomes `v1.0 copy`.
    s.execute("file.new", &json!({"path": "v1.0/a.tex"}))?;
    assert_eq!(copy(&mut s, &["v1.0"], "")?, ["v1.0 copy"]);
    Ok(())
}

#[test]
fn copying_what_is_not_there_or_into_a_file_is_refused() -> R {
    let mut s = session()?;
    assert!(s.execute("file.copy", &json!({"paths": ["nothing.tex"]})).is_err());
    assert!(s.execute("file.copy", &json!({"paths": ["figs/plot.png"], "to": "main.tex"})).is_err());
    let before: Vec<Value> = s.project().paths().map(|p| json!(p.as_str())).collect();
    assert_eq!(before.len(), 3, "a refused copy added files");
    Ok(())
}
