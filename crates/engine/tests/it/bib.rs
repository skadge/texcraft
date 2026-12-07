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

fn text(s: &Session, path: &str) -> String {
    texcraft_project::ProjectPath::new(path).ok().and_then(|p| s.project().text(&p).ok().map(str::to_owned)).unwrap_or_default()
}

#[test]
fn renaming_a_key_renames_its_citations_in_the_documents() -> Result<(), String> {
    let mut s = session()?;
    let v = s.execute("bib.rename", &json!({"path": "refs.bib", "key": "lamport1978", "to": "lamport78"}))?;
    assert_eq!(v["citations"], 2, "{v}");
    assert!(text(&s, "refs.bib").starts_with("@article{lamport78,\n"));
    assert!(text(&s, "main.tex").contains("\\cite{lamport78} and \\cite{lamport78,ghost}"), "{}", text(&s, "main.tex"));
    let refused = s.execute("bib.rename", &json!({"path": "refs.bib", "key": "lamport78", "to": "knuth1984"}));
    assert!(refused.is_err(), "a key another reference has");
    Ok(())
}

#[test]
fn a_field_is_set_as_written_and_removed_with_null() -> Result<(), String> {
    let mut s = session()?;
    s.execute("bib.set_field", &json!({"path": "refs.bib", "key": "lamport1978", "field": "journal", "value": "Comm.~ACM"}))?;
    let v = s.execute("bib.entries", &json!({"path": "refs.bib"}))?;
    let fields = &v["references"][0]["fields"];
    let journal = fields.as_array().into_iter().flatten().find(|f| f["name"] == "journal").cloned().unwrap_or_default();
    assert_eq!(journal["value"], "Comm.~ACM", "{v}");
    assert!(v["references"][0]["required"].as_array().is_some_and(|r| !r.is_empty()), "an article's required fields: {v}");
    s.execute("bib.set_field", &json!({"path": "refs.bib", "key": "lamport1978", "field": "journal", "value": null}))?;
    assert!(!text(&s, "refs.bib").contains("journal"));
    Ok(())
}

#[test]
fn a_new_reference_gets_a_key_from_its_author_and_year_and_pasted_ones_keep_theirs() -> Result<(), String> {
    let mut s = session()?;
    let v = s.execute(
        "bib.add",
        &json!({"path": "refs.bib", "type": "book", "fields": {"author": "Donald E. Knuth", "year": "1984"}, "after": {"key": "lamport1978"}}),
    )?;
    assert_eq!(v["key"], "knuth1984a", "knuth1984 is taken: {v}");
    let v = s.execute("bib.paste", &json!({"path": "refs.bib", "text": "@misc{fresh, note = {n}}\n@misc{lamport1978, note = {again}}"}))?;
    let added: Vec<(&str, &str)> =
        v["added"].as_array().into_iter().flatten().filter_map(|a| Some((a["pasted"].as_str()?, a["key"].as_str()?))).collect();
    assert_eq!(added, [("fresh", "fresh"), ("lamport1978", "lamport1978a")]);
    s.execute("bib.remove", &json!({"path": "refs.bib", "key": "fresh"}))?;
    assert_eq!(
        keys(&s.execute("bib.entries", &json!({"path": "refs.bib"}))?),
        ["lamport1978", "knuth1984a", "knuth1984", "knuth1984", "lamport1978a"]
    );
    Ok(())
}
