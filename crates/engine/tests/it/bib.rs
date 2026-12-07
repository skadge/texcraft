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

#[test]
fn regenerated_keys_rename_their_citations_and_the_preview_changes_nothing() -> Result<(), String> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    let bib = "@article{a,\n  author = {Leslie Lamport},\n  title = {Time, Clocks},\n  year = 1978\n}\n\n@article{b, author = {Leslie Lamport}, title = {Other}, year = 1978, crossref = {a}}\n@book{keep, author = {Donald Knuth}, year = 1984}\n";
    s.execute("file.write", &json!({"path": "main.tex", "text": "\\cite{a,b} \\cite{keep}\n"}))?;
    s.execute("file.new", &json!({"path": "refs.bib", "text": bib}))?;
    let preview = s.execute("bib.regenerate_keys", &json!({"path": "refs.bib", "pattern": "{author:lower}{year}", "keys": ["a", "b"]}))?;
    let pairs: Vec<(&str, &str)> =
        preview["keys"].as_array().into_iter().flatten().filter_map(|k| Some((k["old"].as_str()?, k["new"].as_str()?))).collect();
    assert_eq!(pairs, [("a", "lamport1978"), ("b", "lamport1978a")], "{preview}");
    assert_eq!(preview["keys"][0]["citations"], 1);
    assert_eq!(text(&s, "refs.bib"), bib, "a preview changes nothing");
    s.execute("bib.regenerate_keys", &json!({"path": "refs.bib", "pattern": "{author:lower}{year}", "keys": ["a", "b"], "apply": true}))?;
    assert_eq!(text(&s, "main.tex"), "\\cite{lamport1978,lamport1978a} \\cite{keep}\n");
    let bib_now = text(&s, "refs.bib");
    assert!(
        bib_now.contains("@article{lamport1978,") && bib_now.contains("crossref = {lamport1978}") && bib_now.contains("@book{keep,"),
        "{bib_now}"
    );
    // The pattern is kept: a reference added without a key gets one from it.
    s.execute("bib.regenerate_keys", &json!({"path": "refs.bib", "pattern": "{authors}{yy}", "keys": [], "apply": true}))?;
    let v = s.execute("bib.add", &json!({"path": "refs.bib", "type": "book", "fields": {"author": "Ada Lovelace", "year": "1843"}}))?;
    assert_eq!(v["key"], "Lovelace43");
    assert!(s.execute("bib.regenerate_keys", &json!({"path": "refs.bib", "pattern": "{nope}"})).is_err());
    Ok(())
}

/// Answers doi.org, Crossref and arXiv as they would, without a network.
struct Services {
    asked: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

impl texcraft_engine::forge::Transport for Services {
    fn send(&self, request: texcraft_engine::forge::Request) -> texcraft_engine::forge::Sending<'_> {
        if let Ok(mut asked) = self.asked.lock() {
            asked.push(request.url.clone());
        }
        let url = request.url.as_str();
        let (status, body) = if url == "https://doi.org/10.1145/359545.359563" {
            (200, "@article{Lamport_1978, title={Time, Clocks, and the Ordering of Events}, author={Lamport, Leslie}, journal={Communications of the ACM}, year={1978}, month=jul, DOI={10.1145/359545.359563}}".to_owned())
        } else if url.starts_with("https://doi.org/10.5555/") {
            (406, String::new())
        } else if url == "https://api.crossref.org/works/10.5555/12345678" {
            (200, json!({"message": {"type": "book", "title": ["A Book"], "author": [{"family": "Hopper", "given": "Grace"}], "issued": {"date-parts": [[1952]]}}}).to_string())
        } else if url.starts_with("https://export.arxiv.org/api/query?id_list=2101.00001") {
            (200, "<feed xmlns=\"http://www.w3.org/2005/Atom\"><entry><id>http://arxiv.org/abs/2101.00001v1</id><published>2021-01-01T00:00:00Z</published><title>A Preprint</title><author><name>Alan Turing</name></author></entry></feed>".to_owned())
        } else {
            (404, String::new())
        };
        Box::pin(std::future::ready(Ok(texcraft_engine::forge::Response {
            status,
            body: body.into_bytes(),
            ..texcraft_engine::forge::Response::default()
        })))
    }
}

#[test]
fn references_are_looked_up_by_doi_or_arxiv_and_one_the_file_has_is_not_added_again() -> Result<(), String> {
    let mut s = session()?;
    let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = asked.clone();
    s.set_bib_transport(move || Box::new(Services { asked: log.clone() }));
    let ids = "https://doi.org/10.1145/359545.359563\narXiv:2101.00001v1 10.5555/12345678 10.9999/nothing";
    let looked = s.execute("bib.fetch", &json!({"ids": ids, "path": "refs.bib"}))?;
    let results = looked["results"].as_array().cloned().unwrap_or_default();
    assert_eq!(results.len(), 4, "{looked}");
    assert_eq!(results[0]["key"], "lamport1978a", "a key from the pattern, not one the file has: {looked}");
    assert_eq!(results[1]["type"], "misc");
    assert_eq!(results[2]["fields"][0], json!({"name": "author", "value": "Hopper, Grace"}), "Crossref when the registry gives no BibTeX");
    assert!(results[3]["error"].as_str().is_some_and(|e| e.contains("10.9999/nothing")), "{looked}");
    assert_eq!(text(&s, "refs.bib").matches('@').count(), 3, "a lookup adds nothing");
    let added = s.execute("bib.add_from", &json!({"path": "refs.bib", "results": results}))?;
    assert_eq!(added["added"].as_array().map(Vec::len), Some(3), "{added}");
    assert_eq!(added["failed"].as_array().map(Vec::len), Some(1));
    let bib = text(&s, "refs.bib");
    assert!(bib.contains("doi = {10.1145/359545.359563}") && bib.contains("eprint = {2101.00001}") && bib.contains("month = {7}"), "{bib}");
    // Asked again, the file has them: they are named, not added.
    let again = s.execute("bib.add_from", &json!({"path": "refs.bib", "ids": "10.1145/359545.359563 2101.00001"}))?;
    assert_eq!((again["added"].as_array().map(Vec::len), again["existing"].as_array().map(Vec::len)), (Some(0), Some(2)), "{again}");
    let sent = asked.lock().map(|a| a.clone()).unwrap_or_default();
    assert!(sent.iter().all(|u| !u.contains("refs") && !u.contains("main")), "only identifiers are sent: {sent:?}");
    Ok(())
}
