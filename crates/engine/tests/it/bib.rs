//! `bib.entries` (docs/design/bibliography-view.md, #98): a `.bib` file's references with their
//! citations in the project, the keys cited that no `.bib` file has, and duplicate keys.

use serde_json::{Value, json};
use texcraft_compile::Unavailable;
use texcraft_engine::Session;

fn session() -> Result<Session, String> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    let bib = "@article{lamport1978,\n  author = {Leslie Lamport},\n  title = {Time, Clocks},\n  year = 1978\n}\n\n@book{knuth1984, author = {Donald E. Knuth}, title = {The {\\TeX}book}, year = 1984}\n@misc{knuth1984, title = {Again}}\n";
    let tex = "\\documentclass{article}\n\\begin{document}\nAs \\cite{lamport1978} and \\cite{lamport1978,ghost} say.\n\\bibliography{refs}\n\\end{document}\n";
    s.execute("file.write", &json!({"path": "main.tex", "text": tex}))?;
    s.execute("file.new", &json!({"path": "refs.bib", "text": bib}))?;
    Ok(s)
}

fn keys(v: &Value) -> Vec<&str> {
    v["references"].as_array().into_iter().flatten().filter_map(|r| r["key"].as_str()).collect()
}

#[test]
fn a_reference_counts_its_citations_and_a_key_cited_but_in_no_bib_file_is_missing() -> Result<(), String> {
    let mut s = session()?;
    let v = s.execute("bib.entries", &json!({"path": "refs.bib"}))?;
    let lamport = &v["references"][0];
    assert_eq!(lamport["key"], "lamport1978");
    assert_eq!(lamport["cited"], 2, "{v}");
    assert_eq!(lamport["places"][0], json!({"path": "main.tex", "line": 3}));
    let missing: Vec<&str> = v["missing"].as_array().into_iter().flatten().filter_map(|m| m["key"].as_str()).collect();
    assert_eq!(missing, ["ghost"], "{v}");
    Ok(())
}

#[test]
fn a_key_used_twice_is_a_problem_of_both_entries_and_the_query_filters() -> Result<(), String> {
    let mut s = session()?;
    let found = s.execute("bib.entries", &json!({"path": "refs.bib", "query": "TEXBOOK"}))?;
    assert_eq!(keys(&found), ["knuth1984"], "the query reads the title as it reads, any case: {found}");
    let all = s.execute("bib.entries", &json!({"path": "refs.bib"}))?;
    let flagged = all["references"].as_array().into_iter().flatten().filter(|r| r["problems"].as_array().is_some_and(|p| !p.is_empty())).count();
    assert_eq!(flagged, 2, "{all}");
    Ok(())
}

#[test]
fn only_a_bib_file_has_references() -> Result<(), String> {
    let mut s = session()?;
    assert!(s.execute("bib.entries", &json!({"path": "main.tex"})).is_err());
    Ok(())
}

#[test]
fn an_entry_read_only_in_part_is_a_problem_with_the_readers_message() -> Result<(), String> {
    let mut s = session()?;
    let broken = "@article{whole, title = {Whole}, year = 2001}\n@article{broken, title = {Half} year = 2002}\n";
    s.execute("file.write", &json!({"path": "refs.bib", "text": broken}))?;
    let v = s.execute("bib.entries", &json!({"path": "refs.bib"}))?;
    let of = |key: &str| v["references"].as_array().into_iter().flatten().find(|r| r["key"] == key).cloned().unwrap_or_default();
    assert_eq!(of("whole")["problems"], json!([]), "{v}");
    assert_eq!(of("broken")["problems"], json!(["syntax_error"]), "{v}");
    assert!(of("broken")["error"].as_str().is_some_and(|e| !e.is_empty()), "{v}");
    Ok(())
}
