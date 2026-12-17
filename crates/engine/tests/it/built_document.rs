//! The document built follows the file shown (#151): a file with its own `\documentclass` is
//! built in the main document's place while it is shown; any other file brings the main back.

use std::sync::{Arc, Mutex};

use serde_json::json;
use texcraft_compile::{Backend, Job, Outcome};
use texcraft_engine::Session;

/// Records the main document of the jobs it is given.
struct Mains(Arc<Mutex<Vec<String>>>);

impl Backend for Mains {
    fn name(&self) -> String {
        "test".to_owned()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        if let Ok(mut seen) = self.0.lock() {
            seen.push(job.main.as_str().to_owned());
        }
        // A PDF, so that the last build's files can be saved.
        let mut outcome = Outcome::unavailable(job.id, "");
        outcome.pdf = Some(Arc::new(b"%PDF-1.7".to_vec()));
        outcome
    }
}

/// Builds, and gives the main document the build was given.
fn built(s: &mut Session, seen: &Arc<Mutex<Vec<String>>>) -> Result<String, String> {
    s.execute("build.compile", &json!({"wait": true}))?;
    seen.lock().map_err(|e| e.to_string())?.last().cloned().ok_or_else(|| "no build".to_owned())
}

#[test]
fn a_file_with_its_own_documentclass_is_built_while_it_is_shown() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut s = Session::with_backend(Box::new(Mains(seen.clone())));
    for path in ["chapter.tex", "poster.tex"] {
        s.execute("file.new", &json!({"path": path})).unwrap();
    }
    s.execute("file.write", &json!({"path": "main.tex", "text": "\\documentclass{article}\n\\begin{document}\\input{chapter}\\end{document}\n"}))
        .unwrap();
    s.execute("file.write", &json!({"path": "chapter.tex", "text": "% \\documentclass{article} in a comment\nText.\n"})).unwrap();
    s.execute("file.write", &json!({"path": "poster.tex", "text": "\\documentclass{beamer}\n\\begin{document}\\end{document}\n"})).unwrap();
    s.execute("file.set_main", &json!({"path": "main.tex"})).unwrap();

    s.execute("file.open", &json!({"path": "main.tex"})).unwrap();
    assert_eq!(built(&mut s, &seen).as_deref(), Ok("main.tex"));

    // The poster, a document of its own: built in the main document's place, the PDF stale.
    s.execute("file.open", &json!({"path": "poster.tex"})).unwrap();
    assert!(s.is_stale(), "showing another document did not ask for a build");
    assert_eq!(built(&mut s, &seen).as_deref(), Ok("poster.tex"));
    let status = s.execute("project.inspect", &json!({})).unwrap();
    assert_eq!((status["main"].as_str(), status["built"].as_str()), (Some("main.tex"), Some("poster.tex")), "{status}");

    // A file of the main document (its `\documentclass` only in a comment): the main again.
    s.execute("file.open", &json!({"path": "chapter.tex"})).unwrap();
    assert!(s.is_stale());
    assert_eq!(built(&mut s, &seen).as_deref(), Ok("main.tex"));

    // Setting the main document keeps it, whatever is shown.
    s.execute("file.open", &json!({"path": "poster.tex"})).unwrap();
    s.execute("file.set_main", &json!({"path": "poster.tex"})).unwrap();
    s.execute("file.open", &json!({"path": "chapter.tex"})).unwrap();
    assert_eq!(built(&mut s, &seen).as_deref(), Ok("poster.tex"));
}

#[test]
fn the_pdf_of_another_document_is_not_saved_as_the_one_shown() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut s = Session::with_backend(Box::new(Mains(seen.clone())));
    s.execute("file.new", &json!({"path": "poster.tex"})).unwrap();
    s.execute("file.write", &json!({"path": "main.tex", "text": "\\documentclass{article}\n"})).unwrap();
    s.execute("file.write", &json!({"path": "poster.tex", "text": "\\documentclass{beamer}\n"})).unwrap();
    s.execute("file.set_main", &json!({"path": "main.tex"})).unwrap();
    s.execute("file.open", &json!({"path": "main.tex"})).unwrap();
    assert_eq!(built(&mut s, &seen).as_deref(), Ok("main.tex"));
    let dir = std::env::temp_dir().join(format!("texcraft-built-document-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let to = dir.join("out.pdf");
    let save = |s: &mut Session| s.execute("build.save_pdf", &json!({"path": to.display().to_string()}));
    let output = |s: &mut Session| s.execute("build.save_output", &json!({"output": "pdf", "path": to.display().to_string()}));
    assert!(save(&mut s).is_ok() && output(&mut s).is_ok(), "the main document's PDF was not saved");

    // The poster shown, its build not finished: the main document's PDF is not saved as it.
    s.execute("file.open", &json!({"path": "poster.tex"})).unwrap();
    let refused = save(&mut s).unwrap_err();
    assert!(refused.contains("main.tex") && refused.contains("poster.tex"), "{refused}");
    assert!(output(&mut s).is_err(), "the main document's files were saved as the poster's");
    // Once the poster is built, it is.
    assert_eq!(built(&mut s, &seen).as_deref(), Ok("poster.tex"));
    assert!(save(&mut s).is_ok() && output(&mut s).is_ok(), "the poster's PDF was not saved once built");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Holds each build until the test lets it go, and writes a PDF.
struct Held(Mutex<std::sync::mpsc::Receiver<()>>);

impl Backend for Held {
    fn name(&self) -> String {
        "test".to_owned()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        if let Ok(go) = self.0.lock() {
            let _ = go.recv();
        }
        let mut outcome = Outcome::unavailable(job.id, "");
        outcome.pdf = Some(Arc::new(b"%PDF-1.7".to_vec()));
        outcome
    }
}

#[test]
fn a_build_of_the_project_open_before_does_not_show_its_pdf_in_the_next() {
    let (go, held) = std::sync::mpsc::channel();
    let mut s = Session::with_backend(Box::new(Held(Mutex::new(held))));
    s.execute("file.write", &json!({"path": "main.tex", "text": "\\documentclass{article}\n"})).unwrap();
    s.execute("build.compile", &json!({})).unwrap();
    assert!(s.is_building());

    // Another project opens while the first one's build runs; then that build ends.
    s.execute("project.new", &json!({})).unwrap();
    go.send(()).unwrap();
    s.wait();
    assert!(s.pdf().is_none(), "the first project's PDF is shown in the second");
    assert!(s.draft_pdf().is_none());

    // The new project's own build still shows its PDF.
    s.execute("file.write", &json!({"path": "main.tex", "text": "\\documentclass{article}\n"})).unwrap();
    go.send(()).unwrap();
    s.execute("build.compile", &json!({"wait": true})).unwrap();
    assert!(s.pdf().is_some());
}
