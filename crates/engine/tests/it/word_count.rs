//! Word Count (`project.word_count`, #141): the document's count through its includes, and a
//! passage's.

use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;

#[test]
fn the_document_is_counted_through_its_includes_and_a_passage_apart() {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    let main = "\\documentclass{article}\n\\begin{document}\n\\section{Intro}\nFirst words here.\n\\input{one}\n\\end{document}\n";
    for (path, text) in [("main.tex", main), ("one.tex", "More words, and $x$.\n")] {
        let _ = s.execute("file.new", &json!({"path": path}));
        assert!(s.execute("file.write", &json!({"path": path, "text": text})).is_ok());
    }
    assert!(s.execute("file.set_main", &json!({"path": "main.tex"})).is_ok());
    let start = main.find("First").unwrap_or(0);
    let counted =
        s.execute("project.word_count", &json!({"path": "main.tex", "start": start, "end": start + "First words".len()})).unwrap_or_default();
    let document = &counted["document"];
    assert_eq!(document["headings"], 1);
    assert_eq!(document["inline_formulas"], 1, "the included file's formula is counted");
    assert_eq!(counted["files"], json!(["main.tex", "one.tex"]));
    let words = |v: &serde_json::Value| v["words"].as_u64().unwrap_or_default();
    let selection = &counted["selection"];
    assert!(words(selection) > 0 && words(selection) < words(document), "{counted}");
}
