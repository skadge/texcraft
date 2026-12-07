//! A `.bib` file's references for the Tabular view and for agents (docs/design/bibliography-view.md,
//! #98): each reference with how often the project cites it and where, the keys cited that no
//! `.bib` file of the project has, and the problems found. Reading only, until retex-bib gives the
//! entries' byte ranges (retex #75); then the editing commands come.

use std::collections::HashMap;

use serde_json::{Value, json};
use texcraft_latex::bib;

use super::{CommandSpec, always, path_param};
use crate::{Result, Session};

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: "bib.entries",
        label: "List the References of a .bib File",
        menu: &[],
        shortcut: None,
        params: entries_schema,
        enabled: always,
        run: entries,
        changes: false,
    }]
}

fn entries_schema() -> Value {
    json!({"type": "object", "properties": {
        "path": {"type": "string", "description": "The .bib file."},
        "query": {"type": "string", "description": "Only the references whose key, type, author, title or year contains it (any case)."}
    }, "required": ["path"], "additionalProperties": false})
}

/// The places of a key's citations: the file and the line (from 1).
type Places = Vec<(String, u32)>;

/// Every citation of the project's `.tex` files, by key, in the files' order.
fn citations(s: &Session) -> HashMap<String, Places> {
    let project = s.project();
    let mut out: HashMap<String, Places> = HashMap::new();
    for path in project.paths().filter(|p| p.extension() == "tex") {
        let Ok(text) = project.text(path) else { continue };
        for c in bib::citations(text) {
            out.entry(c.key).or_default().push((path.as_str().to_owned(), c.line + 1));
        }
    }
    out
}

fn places_json(places: &[(String, u32)]) -> Value {
    places.iter().map(|(path, line)| json!({"path": path, "line": line})).collect()
}

/// `bib.entries {path, query?}`.
fn entries(s: &mut Session, p: &Value) -> Result<Value> {
    let path = path_param(p, "path")?;
    if path.extension() != "bib" {
        return Err(format!("{path} is not a .bib file"));
    }
    let text = s.project().text(&path).map_err(|e| e.to_string())?;
    let references = bib::references(text);
    let cited = citations(s);
    // Keys any .bib file of the project has: a citation of one of them is not missing.
    let project = s.project();
    let mut known: std::collections::HashSet<String> = std::collections::HashSet::new();
    for other in project.paths().filter(|q| q.extension() == "bib") {
        if let Ok(t) = project.text(other) {
            known.extend(bib::references(t).into_iter().map(|r| r.key));
        }
    }
    let mut seen: HashMap<&str, usize> = HashMap::new();
    for r in &references {
        *seen.entry(r.key.as_str()).or_default() += 1;
    }
    let query = p.get("query").and_then(Value::as_str).unwrap_or_default().trim().to_lowercase();
    let wanted = |r: &bib::Reference| {
        query.is_empty()
            || [Some(&r.key), Some(&r.kind), r.author.as_ref(), r.title.as_ref(), r.year.as_ref()]
                .into_iter()
                .flatten()
                .any(|v| v.to_lowercase().contains(&query) || bib::readable(v).to_lowercase().contains(&query))
    };
    let total = references.len();
    let cited_count = references.iter().filter(|r| cited.contains_key(&r.key)).count();
    let list: Vec<Value> = references
        .iter()
        .filter(|r| wanted(r))
        .map(|r| {
            let places = cited.get(&r.key).map(Vec::as_slice).unwrap_or_default();
            let mut problems = Vec::new();
            if seen.get(r.key.as_str()).copied().unwrap_or(0) > 1 {
                problems.push("duplicate_key");
            }
            if r.error.is_some() {
                problems.push("syntax_error");
            }
            json!({
                "key": r.key,
                "type": r.kind,
                "line": r.line,
                "author": r.author,
                "authors": r.author.as_deref().map(bib::authors_short),
                "title": r.title,
                "year": r.year,
                "cited": places.len(),
                "places": places_json(places),
                "problems": problems,
                "error": r.error,
            })
        })
        .collect();
    let mut missing: Vec<(&String, &Places)> = cited.iter().filter(|(k, _)| !known.contains(*k)).collect();
    missing.sort_by(|a, b| a.0.cmp(b.0));
    let missing: Vec<Value> = missing
        .into_iter()
        .filter(|(k, _)| query.is_empty() || k.to_lowercase().contains(&query))
        .map(|(k, places)| json!({"key": k, "places": places_json(places)}))
        .collect();
    Ok(json!({"path": path.as_str(), "total": total, "cited": cited_count, "references": list, "missing": missing}))
}
