use std::sync::Arc;

use serde_json::json;
use texcraft_compile::{Backend, Job, Outcome, Status};
use texcraft_engine::Session;

/// "Builds" by handing back the fixture's SyncTeX data with a PDF.
struct Synced;

impl Backend for Synced {
    fn name(&self) -> String {
        "test".to_owned()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        let synctex = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/subfolder.synctex")).ok().map(Arc::new);
        Outcome { status: Status::Built, pdf: Some(Arc::new(b"%PDF-1.7".to_vec())), synctex, ..Outcome::unavailable(job.id, "") }
    }
}

#[test]
fn a_line_of_a_file_in_the_main_documents_folder_goes_to_the_pdf_and_back() {
    let mut s = Session::with_backend(Box::new(Synced));
    for (path, text) in [("paper/main.tex", "main"), ("paper/sections/one.tex", "one")] {
        s.execute("file.new", &json!({"path": path})).unwrap();
        s.execute("file.write", &json!({"path": path, "text": text})).unwrap();
    }
    s.execute("file.set_main", &json!({"path": "paper/main.tex"})).unwrap();
    s.execute("build.compile", &json!({"wait": true})).unwrap();

    // SyncTeX names the file `sections/one.tex`, from the main document's folder.
    let found = s.execute("pdf.locate", &json!({"path": "paper/sections/one.tex", "line": 1})).unwrap();
    let rect = &found["rects"][0];
    assert_eq!(rect["page"], 1, "{found}");
    let (x, y) = (rect["x"].as_f64().unwrap() + 5.0, rect["y"].as_f64().unwrap() + 3.0);
    let back = s.execute("pdf.source", &json!({"page": 1, "x": x, "y": y})).unwrap();
    assert_eq!((back["path"].as_str(), back["line"].as_u64()), (Some("paper/sections/one.tex"), Some(1)), "{back}");

    // The last paragraph of `one.tex` ends in `main.tex` (its line box is tagged with main.tex's
    // line 6), but a click in it goes to its own file (retex-synctex 2.3.0).
    let last = s.execute("pdf.locate", &json!({"path": "paper/sections/one.tex", "line": 3})).unwrap();
    let rect = &last["rects"][0];
    let (x, y) = (rect["x"].as_f64().unwrap() + 5.0, rect["y"].as_f64().unwrap() + 3.0);
    let back = s.execute("pdf.source", &json!({"page": rect["page"], "x": x, "y": y})).unwrap();
    assert_eq!(back["path"].as_str(), Some("paper/sections/one.tex"), "the last paragraph of an included file went elsewhere: {back}");

    let main = s.execute("pdf.locate", &json!({"path": "paper/main.tex", "line": 3})).unwrap();
    assert!(main["rects"].as_array().is_some_and(|r| !r.is_empty()), "the main file's line is not found: {main}");
    assert!(s.execute("pdf.source", &json!({"page": 9, "x": 1.0, "y": 1.0})).is_err(), "a page the PDF does not have gave a place");
}

/// "Builds" a PDF without SyncTeX data.
struct Unsynced;

impl Backend for Unsynced {
    fn name(&self) -> String {
        "test".to_owned()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        Outcome { status: Status::Built, pdf: Some(Arc::new(b"%PDF-1.7".to_vec())), ..Outcome::unavailable(job.id, "") }
    }
}

fn folder(name: &str, files: &[(&str, &str)]) -> std::io::Result<std::path::PathBuf> {
    let dir = std::env::temp_dir().join(format!("texcraft-it-pdf-comment-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (path, text) in files {
        let file = dir.join(path);
        std::fs::create_dir_all(file.parent().unwrap_or(&dir))?;
        std::fs::write(file, text)?;
    }
    Ok(dir)
}

fn opened(dir: &std::path::Path, backend: Box<dyn Backend>) -> Result<Session, String> {
    let mut s = Session::with_backend(backend);
    s.set_author(Some(texcraft_engine::review::Author::new("Ada", "ada-key")));
    s.execute("project.open", &json!({"path": dir.display().to_string()}))?;
    Ok(s)
}

#[test]
fn a_comment_on_an_area_of_the_pdf_is_on_its_source_line_and_keeps_the_area() -> Result<(), Box<dyn std::error::Error>> {
    let dir = folder("synced", &[("paper/main.tex", "main"), ("paper/sections/one.tex", "one\ntwo\n")])?;
    let mut s = opened(&dir, Box::new(Synced))?;
    s.execute("file.set_main", &json!({"path": "paper/main.tex"})).unwrap();
    s.execute("build.compile", &json!({"wait": true})).unwrap();
    let found = s.execute("pdf.locate", &json!({"path": "paper/sections/one.tex", "line": 1})).unwrap();
    let r = &found["rects"][0];
    let area = json!({"page": r["page"], "x": r["x"], "y": r["y"], "width": r["width"], "height": r["height"], "text": "Too small."});
    let made = s.execute("review.comment_on_pdf", &area).unwrap();
    assert_eq!(made["synced"], true, "{made}");
    let anchor = &made["thread"]["anchor"];
    assert_eq!((anchor["path"].as_str(), anchor["quote"]["exact"].as_str()), (Some("paper/sections/one.tex"), Some("one")), "{made}");

    // Read again from the folder: the thread is on its line and has its place on the PDF.
    let mut again = opened(&dir, Box::new(Synced))?;
    let list = again.execute("review.list", &json!({})).unwrap();
    let thread = &list["threads"][0];
    assert_eq!(thread["anchor"]["path"], "paper/sections/one.tex", "{list}");
    assert_eq!(thread["pdf"]["page"], r["page"], "{list}");
    let (x, w) = (thread["pdf"]["x"].as_f64().unwrap_or(-1.0), thread["pdf"]["width"].as_f64().unwrap_or(-1.0));
    assert!((x - r["x"].as_f64().unwrap_or(0.0)).abs() < 0.01 && (w - r["width"].as_f64().unwrap_or(0.0)).abs() < 0.01, "the area changed: {list}");
    Ok(())
}

#[test]
fn without_a_source_place_a_pdf_comment_is_on_the_main_documents_start_and_says_so() -> Result<(), Box<dyn std::error::Error>> {
    let dir = folder("unsynced", &[("main.tex", "\\documentclass{article}\n")])?;
    let mut s = opened(&dir, Box::new(Unsynced))?;
    let point = json!({"page": 1, "x": 100.0, "y": 200.0, "text": "This figure is blurry."});
    assert!(s.execute("review.comment_on_pdf", &point).is_err(), "a comment on a PDF not built yet");
    s.execute("build.compile", &json!({"wait": true})).unwrap();
    let made = s.execute("review.comment_on_pdf", &point).unwrap();
    assert_eq!(made["synced"], false, "{made}");
    assert!(made["note"].as_str().is_some_and(|n| n.contains("main.tex")), "the result does not say where the comment is: {made}");
    let anchor = &made["thread"]["anchor"];
    assert_eq!((anchor["path"].as_str(), anchor["start"].as_u64()), (Some("main.tex"), Some(0)), "{made}");
    assert_eq!(made["thread"]["pdf"]["page"], 1, "{made}");
    Ok(())
}
