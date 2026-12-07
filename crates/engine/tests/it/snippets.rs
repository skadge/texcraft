//! Snippets (docs/design/snippets.md): expanding a body's marks, and `snippet.*`.

use serde_json::{Value, json};
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::snippets::{Mark, Piece, expand, parse, write};

type R = Result<(), String>;

fn session() -> Session {
    Session::with_backend(Box::new(Unavailable("tests".into())))
}

fn text(s: &mut Session, path: &str) -> String {
    let v = s.execute("file.read", &json!({ "path": path })).unwrap_or_default();
    v.get("text").and_then(Value::as_str).unwrap_or_default().to_owned()
}

#[test]
fn the_selection_mark_wraps_a_selection_or_takes_the_caret() {
    let wrapped = expand(r"\textbf{${selection}}", "word", "", "");
    assert_eq!(wrapped.text, r"\textbf{word}");
    assert_eq!(wrapped.caret, wrapped.text.chars().count(), "after the snippet");
    let empty = expand(r"\textbf{${selection}}", "", "", "");
    assert_eq!(empty.text, r"\textbf{}");
    assert_eq!(&empty.text[..empty.caret], r"\textbf{", "inside the braces");
    let caret = expand(r"\item ${caret}${selection}", "x", "", "");
    assert_eq!(&caret.text[..caret.caret], r"\item ", "the caret mark wins over the end");
}

#[test]
fn a_field_met_twice_is_filled_in_both_places_and_fields_come_in_their_numbers_order() {
    let x = expand(r"\begin{${2:env}}${1}\end{${2}}", "", "", "");
    assert_eq!(x.text, r"\begin{env}\end{env}", "the second place takes the first one's default");
    let numbers: Vec<u32> = x.fields.iter().map(|(n, _)| *n).collect();
    assert_eq!(numbers, [1, 2]);
    let places = &x.fields[1].1;
    assert_eq!(places.len(), 2);
    for r in places {
        assert_eq!(x.text.chars().skip(r.start).take(r.len()).collect::<String>(), "env");
    }
}

#[test]
fn latex_dollars_stay_text_and_a_doubled_dollar_writes_a_literal_mark() {
    for body in [r"$x$ and ${\alpha}$", r"${selection", "${0}", "${ 1}", "${1x}"] {
        assert!(parse(body).iter().all(|p| matches!(p, Piece::Text(_))), "{body} has no mark");
    }
    assert_eq!(expand("$${selection}", "kept out", "", "").text, "${selection}");
    let pieces = parse(r"a ${1:b} $${caret} ${clipboard}");
    assert!(pieces.contains(&Piece::Mark(Mark::Field(1, "b".into()))));
    assert!(pieces.contains(&Piece::Mark(Mark::Clipboard)));
    assert_eq!(parse(&write(&pieces)), pieces, "written back, read the same");
}

#[test]
fn a_body_takes_its_lines_indentation_and_a_selection_keeps_its_own() {
    let x = expand("\\begin{a}\n  ${selection}\n\\end{a}", "one\n    two", "", "    ");
    assert_eq!(x.text, "\\begin{a}\n      one\n    two\n    \\end{a}");
}

#[test]
fn inserting_a_snippet_replaces_the_selection_and_says_where_the_fields_are() -> R {
    let mut s = session();
    s.execute("file.write", &json!({"path": "main.tex", "text": "Hello world."}))?;
    let id = s.execute("snippet.add", &json!({"name": "Emphasis", "body": r"\emph{${selection}}${1:!}"}))?;
    let id = id.get("id").and_then(Value::as_str).ok_or("no id")?.to_owned();
    let done = s.execute("snippet.insert", &json!({"id": id, "path": "main.tex", "start": 6, "end": 11}))?;
    let after = text(&mut s, "main.tex");
    assert_eq!(after, r"Hello \emph{world}!.");
    let place = &done["fields"][0]["places"][0];
    let (a, b) = (place["start"].as_u64().unwrap_or(0) as usize, place["end"].as_u64().unwrap_or(0) as usize);
    assert_eq!(after.chars().skip(a).take(b.saturating_sub(a)).collect::<String>(), "!", "the field's place in the file");
    assert!(s.execute("snippet.insert", &json!({"id": id, "path": "main.tex", "start": 99})).is_err(), "past the end");
    Ok(())
}

#[test]
fn snippets_are_added_moved_edited_and_removed_in_order() -> R {
    let mut s = session();
    let names = |s: &mut Session| -> Vec<String> {
        let v = s.execute("snippet.list", &json!({})).unwrap_or_default();
        v["snippets"].as_array().into_iter().flatten().filter_map(|x| x["name"].as_str().map(str::to_owned)).collect()
    };
    let before = s.snippets_revision();
    for name in ["A", "B", "A"] {
        s.execute("snippet.add", &json!({"name": name, "body": ""}))?;
    }
    assert!(s.snippets_revision() > before, "the app learns to keep them");
    let ids: Vec<String> = s.snippets().iter().map(|x| x.id.clone()).collect();
    assert_ne!(ids[0], ids[2], "the same name gets its own id");
    s.execute("snippet.move", &json!({"id": ids[2], "to": 0}))?;
    s.execute("snippet.edit", &json!({"id": ids[1], "name": "Bee"}))?;
    assert_eq!(names(&mut s), ["A", "A", "Bee"]);
    assert!(s.execute("snippet.edit", &json!({"id": ids[1], "name": "  "})).is_err(), "a name is needed");
    s.execute("snippet.remove", &json!({"id": ids[0]}))?;
    assert_eq!(names(&mut s), ["A", "Bee"]);
    assert_eq!(s.snippets()[0].id, ids[2]);
    Ok(())
}
