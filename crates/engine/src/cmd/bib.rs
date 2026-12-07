//! A `.bib` file's references for the Tabular view and for agents (docs/design/bibliography-view.md,
//! #98): each reference with its fields as written, how often the project cites it and where, the
//! keys cited that no `.bib` file of the project has, and the problems found; and the commands that
//! edit the file. Every edit is the few byte ranges it needs (`texcraft_latex::bib_edit`), made as
//! one edit of the file, which Undo takes back.

mod fetch;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use serde_json::{Value, json};
use texcraft_forge::task::Pending;
use texcraft_latex::bib;
use texcraft_latex::bib::types::{self, Dialect};
use texcraft_latex::bib_edit::{self, At, Edit, NewEntry};
use texcraft_latex::bib_keys::{self, Pattern};
use texcraft_project::ProjectPath;

pub use fetch::{Fetched, Id};

use super::{CommandSpec, always, path_param};
use crate::{Change, Origin, Result, Session, Transaction};

fn spec(id: &'static str, label: &'static str, params: fn() -> Value, run: fn(&mut Session, &Value) -> Result<Value>, changes: bool) -> CommandSpec {
    CommandSpec { id, label, menu: &[], shortcut: None, params, enabled: always, run, changes }
}

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        spec("bib.entries", "List the References of a .bib File", entries_schema, entries, false),
        spec("bib.set_field", "Set a Field of a Reference", set_field_schema, set_field, true),
        spec("bib.set_type", "Change the Type of a Reference", set_type_schema, set_type, true),
        spec("bib.rename", "Rename a Reference's Key and Its Citations", rename_schema, rename, true),
        spec("bib.add", "Add a Reference", add_schema, add, true),
        spec("bib.duplicate", "Duplicate a Reference", one_schema, duplicate, true),
        spec("bib.remove", "Delete a Reference", one_schema, remove, true),
        spec("bib.paste", "Add References from BibTeX Text", paste_schema, paste, true),
        spec("bib.regenerate_keys", "Regenerate Keys", regenerate_schema, regenerate_keys, true),
        spec("bib.fetch", "Look Up References by DOI or arXiv Identifier", fetch_schema, fetch, false),
        spec("bib.fetched", "The References Looked Up", fetched_schema, fetched, false),
        spec("bib.add_from", "Add References from DOI or arXiv", add_from_schema, add_from, true),
    ]
}

fn entries_schema() -> Value {
    json!({"type": "object", "properties": {
        "path": {"type": "string", "description": "The .bib file."},
        "query": {"type": "string", "description": "Only the references whose key, type, author, title or year contains it (any case)."}
    }, "required": ["path"], "additionalProperties": false})
}

/// The parameters that name an entry.
fn entry_props() -> serde_json::Map<String, Value> {
    let v = json!({
        "path": {"type": "string", "description": "The .bib file."},
        "key": {"type": "string", "description": "The reference's key."},
        "line": {"type": "integer", "description": "The line of its key (from 1), when two references share the key."}
    });
    v.as_object().cloned().unwrap_or_default()
}

fn schema(extra: Value, required: &[&str]) -> Value {
    let mut props = entry_props();
    if let Some(more) = extra.as_object() {
        props.extend(more.clone());
    }
    let mut req = vec!["path", "key"];
    req.extend_from_slice(required);
    json!({"type": "object", "properties": props, "required": req, "additionalProperties": false})
}

fn one_schema() -> Value {
    schema(json!({}), &[])
}

fn set_field_schema() -> Value {
    schema(
        json!({
            "field": {"type": "string", "description": "The field's name (any case)."},
            "value": {"type": ["string", "null"], "description": "Its value as written in the file, LaTeX and all, without the outer braces; null removes the field."}
        }),
        &["field", "value"],
    )
}

fn set_type_schema() -> Value {
    schema(json!({"type": {"type": "string", "description": "The new type (`article`, `book`, …)."}}), &["type"])
}

fn rename_schema() -> Value {
    schema(
        json!({"to": {"type": "string", "description": "The new key; the citations of the old one in the project's .tex files, and the cross-references to it in its .bib files, change too."}}),
        &["to"],
    )
}

fn after_schema() -> Value {
    json!({"type": "object", "description": "The reference after which to add (else: at the end of the file).", "properties": {
        "key": {"type": "string"}, "line": {"type": "integer"}
    }, "required": ["key"]})
}

fn add_schema() -> Value {
    json!({"type": "object", "properties": {
        "path": {"type": "string", "description": "The .bib file."},
        "type": {"type": "string", "description": "The entry type (`article`, `book`, …)."},
        "key": {"type": "string", "description": "Its key; without one, from the key pattern (`{author:lower}{year}` until another is used: `holt2004`), not one the file has."},
        "fields": {"type": "object", "description": "Field names and values as written, without the outer braces.", "additionalProperties": {"type": "string"}},
        "after": after_schema()
    }, "required": ["path", "type"], "additionalProperties": false})
}

fn paste_schema() -> Value {
    json!({"type": "object", "properties": {
        "path": {"type": "string", "description": "The .bib file."},
        "text": {"type": "string", "description": "BibTeX text (`@article{…}`); its entries are added, a key the file has getting a letter."},
        "after": after_schema()
    }, "required": ["path", "text"], "additionalProperties": false})
}

/// The `.bib` file of `path`, with its text.
fn bib_file(s: &Session, p: &Value) -> Result<(ProjectPath, String)> {
    let path = path_param(p, "path")?;
    if path.extension() != "bib" {
        return Err(format!("{path} is not a .bib file"));
    }
    let text = s.project().text(&path).map_err(|e| e.to_string())?.to_owned();
    Ok((path, text))
}

fn line_param(v: &Value) -> Option<u32> {
    v.get("line").and_then(Value::as_u64).and_then(|l| u32::try_from(l).ok())
}

fn str_param<'a>(p: &'a Value, name: &str) -> Result<&'a str> {
    p.get(name).and_then(Value::as_str).ok_or_else(|| format!("the parameter `{name}` (a string) is missing"))
}

fn at(p: &Value) -> Result<At<'_>> {
    Ok(At { key: str_param(p, "key")?, line: line_param(p) })
}

fn after(p: &Value) -> Result<Option<At<'_>>> {
    match p.get("after") {
        None | Some(Value::Null) => Ok(None),
        Some(a) => Ok(Some(at(a)?)),
    }
}

/// Makes byte edits of `path`'s text as one edit of the file.
fn edit(s: &mut Session, path: &ProjectPath, text: &str, edits: &[Edit]) -> Result<()> {
    if edits.is_empty() {
        return Ok(());
    }
    let mut sorted: Vec<&Edit> = edits.iter().collect();
    sorted.sort_by_key(|e| e.range.start);
    let (mut chars, mut at) = (0, 0);
    let mut changes = Vec::new();
    for e in sorted {
        chars += text[at..e.range.start].chars().count();
        let len = text[e.range.clone()].chars().count();
        changes.push(Change { start: chars, end: chars + len, text: e.text.clone() });
        chars += len;
        at = e.range.end;
    }
    let tx = Transaction::new(changes).map_err(|e| e.to_string())?;
    s.apply_edit(path, &tx, Origin::Local)
}

/// The line of `key`'s entry (the last with it) in `path`, after an edit.
fn line_of(s: &Session, path: &ProjectPath, key: &str) -> Option<u32> {
    let text = s.project().text(path).ok()?;
    bib::references(text).into_iter().rev().find(|r| r.key == key).map(|r| r.line)
}

/// Whether the project's documents use biblatex (biber's fields), else BibTeX's.
fn dialect(s: &Session) -> Dialect {
    let project = s.project();
    let biblatex = project
        .paths()
        .filter(|p| p.extension() == "tex")
        .filter_map(|p| project.text(p).ok())
        .any(|t| t.contains("\\addbibresource") || t.lines().any(|l| l.trim_start().starts_with("\\usepackage") && l.contains("biblatex")));
    if biblatex { Dialect::Biblatex } else { Dialect::Bibtex }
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
    let (path, text) = bib_file(s, p)?;
    let references = bib::references(&text);
    let dialect = dialect(s);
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
            let ty = types::entry_type(&r.kind, dialect);
            let fields: Vec<Value> = r.fields.iter().map(|f| json!({"name": f.name, "value": f.value, "raw": f.raw, "read": f.read})).collect();
            json!({
                "key": r.key,
                "type": r.kind,
                "fields": fields,
                "required": ty.map(|t| t.required.to_vec()).unwrap_or_default(),
                "optional": ty.map(|t| t.optional.to_vec()).unwrap_or_default(),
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
    let dialect = if dialect == Dialect::Biblatex { "biblatex" } else { "bibtex" };
    Ok(json!({"path": path.as_str(), "dialect": dialect, "total": total, "cited": cited_count, "references": list, "missing": missing}))
}

/// `bib.set_field {path, key, line?, field, value}`.
fn set_field(s: &mut Session, p: &Value) -> Result<Value> {
    let (path, text) = bib_file(s, p)?;
    let field = str_param(p, "field")?;
    let value = match p.get("value") {
        Some(Value::String(v)) => Some(v.as_str()),
        Some(Value::Null) => None,
        _ => return Err("the parameter `value` (a string, or null to remove the field) is missing".to_owned()),
    };
    let edits = bib_edit::set_field(&text, at(p)?, field, value)?;
    edit(s, &path, &text, &edits)?;
    Ok(json!({"changed": !edits.is_empty()}))
}

/// `bib.set_type {path, key, line?, type}`.
fn set_type(s: &mut Session, p: &Value) -> Result<Value> {
    let (path, text) = bib_file(s, p)?;
    let edits = bib_edit::set_type(&text, at(p)?, str_param(p, "type")?)?;
    edit(s, &path, &text, &edits)?;
    Ok(json!({}))
}

/// `bib.rename {path, key, line?, to}`: the entry's key, its citations in the project's `.tex`
/// files and the cross-references to it in its `.bib` files.
fn rename(s: &mut Session, p: &Value) -> Result<Value> {
    let (path, text) = bib_file(s, p)?;
    let from = str_param(p, "key")?;
    let to = str_param(p, "to")?;
    let edits = bib_edit::set_key(&text, at(p)?, to)?;
    if edits.is_empty() {
        return Ok(json!({"key": to, "line": line_param(p), "citations": 0, "files": []}));
    }
    // Every file's edits are found before any is made.
    let project = s.project();
    let mut others: Vec<(ProjectPath, String, Vec<Edit>)> = Vec::new();
    let mut citations = 0;
    for other in project.paths() {
        let Ok(t) = project.text(other) else { continue };
        let ext = other.extension();
        let found = match ext.as_str() {
            "tex" => bib_edit::citation_edits(t, from, to),
            "bib" => bib_edit::cross_reference_edits(t, from, to),
            _ => continue,
        };
        if ext == "tex" {
            citations += found.len();
        }
        if !found.is_empty() {
            others.push((other.clone(), t.to_owned(), found));
        }
    }
    let mut own = edits;
    let mut files = vec![path.as_str().to_owned()];
    for (other, t, found) in others {
        if other == path {
            own.extend(found);
        } else {
            edit(s, &other, &t, &found)?;
            files.push(other.as_str().to_owned());
        }
    }
    edit(s, &path, &text, &own)?;
    Ok(json!({"key": to, "line": line_of(s, &path, to), "citations": citations, "files": files}))
}

/// `bib.add {path, type, key?, fields?, after?}`.
fn add(s: &mut Session, p: &Value) -> Result<Value> {
    let (path, text) = bib_file(s, p)?;
    let ty = str_param(p, "type")?;
    let fields: Vec<(String, String)> = match p.get("fields") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Object(m)) => m
            .iter()
            .map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_owned())).ok_or_else(|| format!("the value of the field `{k}` is not a string")))
            .collect::<Result<_>>()?,
        Some(_) => return Err("the parameter `fields` is not an object".to_owned()),
    };
    let key = match p.get("key").and_then(Value::as_str) {
        Some(k) => k.to_owned(),
        None => bib_keys::suggest(&text, &key_pattern(s), ty, &fields),
    };
    let edits = bib_edit::add(&text, after(p)?, ty, &key, &fields)?;
    edit(s, &path, &text, &edits)?;
    Ok(json!({"key": key, "line": line_of(s, &path, &key)}))
}

/// `bib.duplicate {path, key, line?}`: a copy after it, under a new key.
fn duplicate(s: &mut Session, p: &Value) -> Result<Value> {
    let (path, text) = bib_file(s, p)?;
    let (key, edits) = bib_edit::duplicate(&text, at(p)?)?;
    edit(s, &path, &text, &edits)?;
    Ok(json!({"key": key, "line": line_of(s, &path, &key)}))
}

/// `bib.remove {path, key, line?}`.
fn remove(s: &mut Session, p: &Value) -> Result<Value> {
    let (path, text) = bib_file(s, p)?;
    let edits = bib_edit::remove(&text, at(p)?)?;
    edit(s, &path, &text, &edits)?;
    Ok(json!({}))
}

/// `bib.paste {path, text, after?}`.
fn paste(s: &mut Session, p: &Value) -> Result<Value> {
    let (path, text) = bib_file(s, p)?;
    let (keys, edits) = bib_edit::paste(&text, after(p)?, str_param(p, "text")?)?;
    edit(s, &path, &text, &edits)?;
    let added: Vec<Value> = keys.iter().map(|(from, key)| json!({"pasted": from, "key": key, "line": line_of(s, &path, key)})).collect();
    Ok(json!({"added": added}))
}

// Regenerate Keys.

/// The key pattern last used, or the default one.
fn key_pattern(s: &Session) -> Pattern {
    s.settings.key_patterns.first().and_then(|p| Pattern::parse(p).ok()).unwrap_or_default()
}

/// The key patterns kept with the settings.
const KEPT_PATTERNS: usize = 6;

fn regenerate_schema() -> Value {
    json!({"type": "object", "properties": {
        "path": {"type": "string", "description": "The .bib file."},
        "pattern": {"type": "string", "description": "Text with parts in braces: {author}, {authors} (two, or the first and EtAl), {initials}, {year}, {yy}, {word}, {words2}, {words3}, {type}, each with :lower, :upper or :title; text outside braces is kept. Without it, the one last used (at first `{author:lower}{year}`)."},
        "keys": {"type": "array", "items": {"type": "string"}, "description": "The references to give new keys (else all of them); the others keep theirs, which are never taken."},
        "apply": {"type": "boolean", "description": "Rename them, with their citations in the project's .tex files and the cross-references in its .bib files, as one change of each file; the pattern is kept for new references. Without it, only the keys they would get."}
    }, "required": ["path"], "additionalProperties": false})
}

/// `bib.regenerate_keys {path, pattern?, keys?, apply?}`.
fn regenerate_keys(s: &mut Session, p: &Value) -> Result<Value> {
    let (path, text) = bib_file(s, p)?;
    let given = p.get("pattern").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty());
    let pattern = match given {
        Some(g) => Pattern::parse(g)?,
        None => key_pattern(s),
    };
    let only: Option<HashSet<String>> = match p.get("keys") {
        None | Some(Value::Null) => None,
        Some(Value::Array(a)) => Some(a.iter().filter_map(Value::as_str).map(str::to_owned).collect()),
        Some(_) => return Err("the parameter `keys` is not a list of keys".to_owned()),
    };
    let new = bib_keys::regenerate(&text, &pattern, only.as_ref());
    let cited = citations(s);
    let keys: Vec<Value> =
        new.iter().map(|k| json!({"old": k.old, "new": k.new, "line": k.line, "citations": cited.get(&k.old).map_or(0, Vec::len)})).collect();
    let apply = p.get("apply").and_then(Value::as_bool).unwrap_or(false);
    let mut files = Vec::new();
    if apply && !new.is_empty() {
        let renames: HashMap<String, String> = new.iter().map(|k| (k.old.clone(), k.new.clone())).collect();
        let own: Vec<(At<'_>, String)> = new.iter().map(|k| (At { key: &k.old, line: Some(k.line) }, k.new.clone())).collect();
        let mut own = bib_edit::rename_keys(&text, &own)?;
        // Every file's edits are found before any is made.
        let project = s.project();
        let mut others: Vec<(ProjectPath, String, Vec<Edit>)> = Vec::new();
        for other in project.paths() {
            let Ok(t) = project.text(other) else { continue };
            let found = match other.extension().as_str() {
                "tex" => bib_edit::citation_edits_many(t, &renames),
                "bib" => bib_edit::cross_reference_edits_many(t, &renames),
                _ => continue,
            };
            if *other == path {
                own.extend(found);
            } else if !found.is_empty() {
                others.push((other.clone(), t.to_owned(), found));
            }
        }
        files.push(path.as_str().to_owned());
        for (other, t, found) in others {
            edit(s, &other, &t, &found)?;
            files.push(other.as_str().to_owned());
        }
        edit(s, &path, &text, &own)?;
    }
    let text_of = given.map_or_else(|| s.settings.key_patterns.first().cloned().unwrap_or_else(|| bib_keys::DEFAULT.to_owned()), str::to_owned);
    if apply {
        s.settings.key_patterns.retain(|k| *k != text_of);
        s.settings.key_patterns.insert(0, text_of.clone());
        s.settings.key_patterns.truncate(KEPT_PATTERNS);
    }
    Ok(json!({"pattern": text_of, "keys": keys, "applied": apply && !new.is_empty(), "files": files}))
}

// Add from DOI or arXiv.

/// A lookup's results: each identifier as given, with its reference or why there is none.
type Looked = Vec<(String, std::result::Result<Fetched, String>)>;

/// References being looked up by DOI or arXiv identifier, in the background.
pub struct Fetching {
    connect: super::forge::Connect,
    pending: Option<Pending<Looked>>,
    done: Option<Looked>,
}

impl Default for Fetching {
    fn default() -> Self {
        Self { connect: Arc::new(texcraft_forge::transport), pending: None, done: None }
    }
}

impl Session {
    /// Looks references up through the transports `connect` makes, instead of the network (tests).
    pub fn set_bib_transport(&mut self, connect: impl Fn() -> Box<dyn texcraft_forge::Transport> + Send + Sync + 'static) {
        self.bib_fetch.connect = Arc::new(connect);
    }
}

fn ids_param(p: &Value) -> Result<(Vec<Id>, Vec<String>)> {
    let text = match p.get("ids") {
        Some(Value::String(t)) => t.clone(),
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n"),
        _ => return Err("the parameter `ids` (DOIs and arXiv identifiers) is missing".to_owned()),
    };
    let (ids, not) = fetch::ids(&text);
    if ids.is_empty() {
        return Err(if not.is_empty() {
            "No DOI or arXiv identifier was given.".to_owned()
        } else {
            format!("{} is not a DOI or an arXiv identifier.", not.join(", "))
        });
    }
    Ok((ids, not))
}

/// Starts looking `ids` up.
fn start(s: &mut Session, ids: Vec<Id>) -> Result<Pending<Looked>> {
    let connect = s.bib_fetch.connect.clone();
    texcraft_forge::task::spawn(move || async move {
        let transport = connect();
        let mut out = Vec::new();
        for id in ids {
            out.push((id.text(), fetch::fetch(&*transport, &id).await));
        }
        Ok(out)
    })
}

/// Waits for a lookup (the desktop: a browser cannot wait).
fn wait(pending: Pending<Looked>) -> Result<Looked> {
    #[cfg(not(target_arch = "wasm32"))]
    return pending.wait().map_err(|e| e.to_string());
    #[cfg(target_arch = "wasm32")]
    {
        drop(pending);
        Err("A browser cannot wait for the lookup: start it with `wait: false` and read it with `bib.fetched`.".to_owned())
    }
}

/// The reference of `path`'s text that has the DOI or arXiv identifier of `id` already: its key
/// and line.
fn existing(text: &str, id: &str) -> Option<(String, u32)> {
    let id = Id::parse(id)?;
    let file = bib::syntax::parse(text);
    let same = |e: &bib::syntax::Entry| {
        let field = |n: &str| e.field(n).map(|f| f.value.text.trim().to_lowercase());
        let doi = field("doi").and_then(|d| match Id::parse(&d) {
            Some(Id::Doi(d)) => Some(d.to_lowercase()),
            _ => None,
        });
        match &id {
            Id::Doi(d) => doi.as_deref() == Some(d.to_lowercase().as_str()),
            Id::Arxiv(a, _) => {
                let a = a.to_lowercase();
                field("eprint").and_then(|e| Id::parse(&e)).is_some_and(|e| matches!(e, Id::Arxiv(x, _) if x.to_lowercase() == a))
                    || doi.as_deref() == Some(format!("10.48550/arxiv.{a}").as_str())
            }
        }
    };
    let e = file.entries().find(|e| e.error.is_none() && same(e))?;
    let k = e.key.as_ref()?;
    Some((k.text.clone(), file.position(text, k.span.start).line))
}

/// A lookup's results as JSON: for `path`'s text, the key each would get and the reference that
/// has it already.
fn looked_json(s: &Session, text: Option<&str>, looked: &Looked) -> Vec<Value> {
    let pattern = key_pattern(s);
    let mut taken: HashSet<String> = text.map(|t| bib::references(t).into_iter().map(|r| r.key).collect()).unwrap_or_default();
    looked
        .iter()
        .map(|(id, r)| match r {
            Err(e) => json!({"id": id, "error": e}),
            Ok(f) => {
                let fields: Vec<Value> = f.fields.iter().map(|(k, v)| json!({"name": k, "value": v})).collect();
                let mut v = json!({"id": id, "type": f.ty, "fields": fields});
                if let Some(t) = text {
                    if let Some((key, line)) = existing(t, id) {
                        v["existing"] = json!({"key": key, "line": line});
                    } else {
                        let key = bib_edit::unique_key(&taken, &pattern.key(&f.ty, &|n| f.field(n).map(str::to_owned)));
                        taken.insert(key.clone());
                        v["key"] = json!(key);
                    }
                }
                v
            }
        })
        .collect()
}

fn fetch_schema() -> Value {
    json!({"type": "object", "properties": {
        "ids": {"type": ["string", "array"], "items": {"type": "string"}, "description": "DOIs (`10.1145/359545.359563`), arXiv identifiers (`2101.00001`, `hep-th/9901001`) or links to either, one or more a line. Only the identifier is sent, to doi.org (Crossref when its registry gives no BibTeX) or arXiv."},
        "path": {"type": "string", "description": "A .bib file: each reference gets the key it would have there (from the key pattern), or the reference that has its DOI or arXiv identifier already."},
        "wait": {"type": "boolean", "description": "Wait for the answers (the default; the desktop only). With false, the lookup runs in the background and `bib.fetched` gives its results."}
    }, "required": ["ids"], "additionalProperties": false})
}

fn fetched_schema() -> Value {
    json!({"type": "object", "properties": {
        "path": {"type": "string", "description": "As for `bib.fetch`."}
    }, "additionalProperties": false})
}

fn add_from_schema() -> Value {
    json!({"type": "object", "properties": {
        "path": {"type": "string", "description": "The .bib file."},
        "ids": {"type": ["string", "array"], "items": {"type": "string"}, "description": "As for `bib.fetch`: looked up, then added (the desktop only)."},
        "results": {"type": "array", "items": {"type": "object"}, "description": "References `bib.fetch` gave, added without asking again."},
        "after": after_schema()
    }, "required": ["path"], "additionalProperties": false})
}

fn text_of(s: &Session, p: &Value) -> Result<Option<String>> {
    match p.get("path") {
        None | Some(Value::Null) => Ok(None),
        Some(_) => Ok(Some(bib_file(s, p)?.1)),
    }
}

/// `bib.fetch {ids, path?, wait?}`.
fn fetch(s: &mut Session, p: &Value) -> Result<Value> {
    let (ids, not) = ids_param(p)?;
    let text = text_of(s, p)?;
    let pending = start(s, ids)?;
    if p.get("wait").and_then(Value::as_bool).unwrap_or(true) {
        let looked = wait(pending)?;
        return Ok(json!({"results": looked_json(s, text.as_deref(), &looked), "unread": not}));
    }
    s.bib_fetch.pending = Some(pending);
    s.bib_fetch.done = None;
    Ok(json!({"started": true, "unread": not}))
}

/// `bib.fetched {path?}`: the lookup in the background, once it has ended.
fn fetched(s: &mut Session, p: &Value) -> Result<Value> {
    if let Some(pending) = &mut s.bib_fetch.pending
        && let Some(outcome) = pending.poll()
    {
        s.bib_fetch.pending = None;
        s.bib_fetch.done = Some(outcome.unwrap_or_else(|e| vec![(String::new(), Err(e.to_string()))]));
    }
    let text = text_of(s, p)?;
    let results = s.bib_fetch.done.as_ref().map(|d| looked_json(s, text.as_deref(), d));
    Ok(json!({"fetching": s.bib_fetch.pending.is_some(), "results": results}))
}

/// `bib.add_from {path, ids | results, after?}`: the references not in the file yet, keys from
/// the key pattern; those it has are named, not added again.
fn add_from(s: &mut Session, p: &Value) -> Result<Value> {
    let (path, text) = bib_file(s, p)?;
    let results: Vec<Value> = match p.get("results") {
        Some(Value::Array(r)) => looked_json(s, Some(&text), &r.iter().map(from_json).collect()),
        _ => {
            let (ids, _) = ids_param(p)?;
            let pending = start(s, ids)?;
            looked_json(s, Some(&text), &wait(pending)?)
        }
    };
    let mut entries = Vec::new();
    let (mut existing, mut failed) = (Vec::new(), Vec::new());
    for r in &results {
        if let Some(e) = r.get("error") {
            failed.push(json!({"id": r["id"], "error": e}));
        } else if let Some(e) = r.get("existing") {
            existing.push(json!({"id": r["id"], "key": e["key"], "line": e["line"]}));
        } else {
            let fields = r["fields"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|f| Some((f["name"].as_str()?.to_owned(), f["value"].as_str()?.to_owned())))
                .collect();
            entries.push((
                r["id"].clone(),
                NewEntry { ty: r["type"].as_str().unwrap_or("misc").to_owned(), key: r["key"].as_str().unwrap_or_default().to_owned(), fields },
            ));
        }
    }
    let list: Vec<NewEntry> = entries.iter().map(|(_, e)| e.clone()).collect();
    let edits = bib_edit::add_many(&text, after(p)?, &list)?;
    edit(s, &path, &text, &edits)?;
    let added: Vec<Value> = entries.iter().map(|(id, e)| json!({"id": id, "key": e.key, "line": line_of(s, &path, &e.key)})).collect();
    Ok(json!({"added": added, "existing": existing, "failed": failed}))
}

/// A result of `bib.fetch` given back: its reference, or why there is none.
fn from_json(v: &Value) -> (String, std::result::Result<Fetched, String>) {
    let id = v["id"].as_str().unwrap_or_default().to_owned();
    if let Some(e) = v["error"].as_str() {
        return (id, Err(e.to_owned()));
    }
    let fields = v["fields"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| Some((f["name"].as_str()?.to_owned(), f["value"].as_str()?.to_owned())))
        .collect();
    (id, Ok(Fetched { ty: v["type"].as_str().unwrap_or("misc").to_owned(), fields }))
}
