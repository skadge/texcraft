//! The whole document's outline (`file.document_outline`, docs/ROADMAP.md E14): through the main
//! file's includes, numbered, and made again when an included file changes.

use serde_json::{Value, json};
use texcraft_compile::Unavailable;
use texcraft_engine::Session;

fn session(files: &[(&str, &str)]) -> Session {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    for (path, text) in files {
        let _ = s.execute("file.new", &json!({"path": path}));
        assert!(s.execute("file.write", &json!({"path": path, "text": text})).is_ok());
    }
    assert!(s.execute("file.set_main", &json!({"path": "main.tex"})).is_ok());
    s
}

fn titles(outline: &Value) -> Vec<(String, String)> {
    outline["entries"]
        .as_array()
        .map(|e| {
            e.iter()
                .filter(|e| e["kind"] == "heading")
                .map(|e| (e["title"].as_str().unwrap_or_default().to_owned(), e["file"].as_str().unwrap_or_default().to_owned()))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn the_outline_follows_the_includes_and_follows_their_edits() {
    let main = "\\documentclass{article}\n\\begin{document}\n\\section{Intro}\n\\input{one}\n\\include{missing}\n\\end{document}\n";
    let mut s = session(&[("main.tex", main), ("one.tex", "\\section{Method}\n")]);
    let outline = s.execute("file.document_outline", &json!({})).unwrap_or_default();
    assert_eq!(titles(&outline), [("Intro".to_owned(), "main.tex".to_owned()), ("Method".to_owned(), "one.tex".to_owned())]);
    let method = &outline["entries"][1];
    assert_eq!(method["number"], "2", "an included heading is numbered after the main file's");
    let missing: Vec<&Value> = outline["entries"].as_array().map(|e| e.iter().filter(|e| e["kind"] == "include").collect()).unwrap_or_default();
    assert!(missing.len() == 1 && missing[0]["problem"] == "missing" && missing[0]["name"] == "missing", "{missing:?}");
    assert!(s.execute("file.write", &json!({"path": "one.tex", "text": "\\section{Method}\n\\section{Results}\n"})).is_ok());
    let after = s.execute("file.document_outline", &json!({})).unwrap_or_default();
    assert!(titles(&after).len() > titles(&outline).len(), "an edit of an included file did not reach the outline");
}

/// A chapter's standalone file, opened, is the document built for a while (#151); back on the
/// main file, the outline is the main file's document again, not the standalone file's (#203).
#[test]
fn the_outline_follows_the_document_built_back_to_the_main_file() {
    let main = "\\documentclass{book}\n\\begin{document}\n\\chapter{Preface}\n\\input{ch/one}\n\\end{document}\n";
    let standalone = "\\documentclass{book}\n\\begin{document}\n\\input{ch/one}\n\\end{document}\n";
    let mut s = session(&[("main.tex", main), ("ch/one.tex", "\\chapter{Method}\n"), ("ch/standalone.tex", standalone)]);
    assert!(s.execute("file.open", &json!({"path": "ch/standalone.tex"})).is_ok());
    let alone = s.execute("file.document_outline", &json!({})).unwrap_or_default();
    assert_eq!(titles(&alone), [("Method".to_owned(), "ch/one.tex".to_owned())], "the standalone file is the document built while it is shown");
    assert!(s.execute("file.open", &json!({"path": "main.tex"})).is_ok());
    let whole = s.execute("file.document_outline", &json!({})).unwrap_or_default();
    assert_eq!(
        titles(&whole),
        [("Preface".to_owned(), "main.tex".to_owned()), ("Method".to_owned(), "ch/one.tex".to_owned())],
        "back on the main file, the outline is still the standalone file's"
    );
}

/// A book whose chapters are each `\input` in an environment the formatted view shows as source
/// (`refsection`, one bibliography a chapter): those chapters are numbered, and the main file's
/// own chapters after them count them (#203).
#[test]
fn chapters_input_inside_an_environment_are_numbered_in_their_place() {
    let main = "\\documentclass{book}\n\\begin{document}\n\\chapter{First}\n\\begin{refsection}[ch/two.bib]\n\\input{ch/two}\n\\printbibliography\n\\end{refsection}\n\\chapter{Third}\n\\end{document}\n";
    let mut s = session(&[("main.tex", main), ("ch/two.tex", "\\chapter{Second}\n\\section{Inside}\n")]);
    let outline = s.execute("file.document_outline", &json!({})).unwrap_or_default();
    let numbers: Vec<(String, String)> = outline["entries"]
        .as_array()
        .map(|e| {
            e.iter().map(|e| (e["title"].as_str().unwrap_or_default().to_owned(), e["number"].as_str().unwrap_or_default().to_owned())).collect()
        })
        .unwrap_or_default();
    let expected: Vec<(String, String)> =
        [("First", "1"), ("Second", "2"), ("Inside", "2.1"), ("Third", "3")].iter().map(|(t, n)| ((*t).to_owned(), (*n).to_owned())).collect();
    assert_eq!(numbers, expected);
}
