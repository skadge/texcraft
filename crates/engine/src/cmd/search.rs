//! Finding and replacing across the project's text files: what the side panel's Search shows,
//! with the same matching as `file.find` and `file.replace` ([`crate::find::Query`]).

use serde_json::{Value, json};
use texcraft_project::{Contents, ProjectPath};

use super::file::{query, query_properties, replacements};
use super::{CommandSpec, always, string};
use crate::find::MAX_MATCHES;
use crate::{Origin, Result, Session};

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "project.find",
            label: "Find in Project",
            menu: &[],
            shortcut: None,
            params: find_schema,
            enabled: always,
            run: find,
            changes: false,
        },
        CommandSpec {
            id: "project.replace",
            label: "Replace in Project",
            menu: &[],
            shortcut: None,
            params: replace_schema,
            enabled: always,
            run: replace,
            changes: true,
        },
    ]
}

/// `files`: only these files, for finding and replacing.
fn files_property() -> Value {
    json!({"type": "array", "items": {"type": "string"}, "description": "Only in these files (default: every text file of the project); the editor's open tabs for Only Open Files."})
}

fn find_schema() -> Value {
    let mut props = query_properties();
    props.remove("path");
    props.insert("files".to_owned(), files_property());
    json!({"type": "object", "properties": props, "required": ["pattern"], "additionalProperties": false})
}

fn replace_schema() -> Value {
    let mut props = query_properties();
    props.remove("path");
    props.insert("replacement".to_owned(), json!({"type": "string", "description": "The replacement; with `regex`, `$1` is the first group."}));
    props.insert("files".to_owned(), files_property());
    props.insert(
        "skip".to_owned(),
        json!({"type": "array", "description": "Matches left as they are, by their file, line and column (from 1) as `project.find` gives them.", "items": {"type": "object", "properties": {
            "path": {"type": "string"},
            "line": {"type": "integer", "minimum": 1},
            "column": {"type": "integer", "minimum": 1}
        }, "required": ["path", "line", "column"], "additionalProperties": false}}),
    );
    json!({"type": "object", "properties": props, "required": ["pattern", "replacement"], "additionalProperties": false})
}

/// The project's text files, in path order.
fn text_files(s: &Session) -> Vec<ProjectPath> {
    s.project.files().filter(|(_, c)| matches!(c, Contents::Text(_))).map(|(p, _)| p.clone()).collect()
}

/// `files`, or every text file of the project. A file listed that is not text is left out when
/// finding (`text_only`), and an error when replacing.
fn chosen_files(s: &Session, p: &Value, text_only: bool) -> Result<Vec<ProjectPath>> {
    match p.get("files") {
        None | Some(Value::Null) => Ok(text_files(s)),
        Some(Value::Array(list)) => {
            let paths = list
                .iter()
                .map(|v| {
                    let name = v.as_str().ok_or("`files` lists paths (strings)")?;
                    ProjectPath::new(name).map_err(|e| e.to_string())
                })
                .collect::<Result<Vec<_>>>()?;
            Ok(if text_only { paths.into_iter().filter(|p| matches!(s.project.get(p), Some(Contents::Text(_)))).collect() } else { paths })
        }
        Some(_) => Err("`files` is a list of paths".to_owned()),
    }
}

/// Lists the matches in every text file (or in `files`), grouped by file: each with its line and column (from 1,
/// in characters), its text, and its line's text before and after it. At most
/// [`MAX_MATCHES`] in all; `truncated` says when the limit was reached.
fn find(s: &mut Session, p: &Value) -> Result<Value> {
    let q = query(p)?;
    q.compile()?;
    let mut files = Vec::new();
    let mut total = 0;
    for path in chosen_files(s, p, true)? {
        let text = s.project.text(&path).map_err(|e| e.to_string())?;
        let mut ranges = q.matches(text)?;
        if ranges.is_empty() {
            continue;
        }
        ranges.truncate(MAX_MATCHES - total);
        let places = crate::find::places(text, &ranges);
        let matches: Vec<Value> = ranges
            .iter()
            .zip(places)
            .map(|(r, at)| json!({"line": at.line, "column": at.column, "text": &text[r.clone()], "before": at.before, "after": at.after}))
            .collect();
        total += matches.len();
        files.push(json!({"path": path.as_str(), "count": matches.len(), "matches": matches}));
        if total >= MAX_MATCHES {
            break;
        }
    }
    // At the limit, there may be more.
    Ok(json!({"count": total, "files": files, "truncated": total >= MAX_MATCHES}))
}

/// `skip`'s matches: their file, line and column.
fn skipped(p: &Value) -> Result<Vec<(String, usize, usize)>> {
    let Some(list) = p.get("skip").filter(|v| !v.is_null()) else { return Ok(Vec::new()) };
    let list = list.as_array().ok_or("`skip` is a list of matches")?;
    list.iter()
        .map(|m| {
            let n = |k: &str| m.get(k).and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok());
            match (m.get("path").and_then(Value::as_str), n("line"), n("column")) {
                (Some(path), Some(line), Some(column)) => Ok((path.to_owned(), line, column)),
                _ => Err("each match of `skip` has a `path`, a `line` and a `column`".to_owned()),
            }
        })
        .collect()
}

/// Replaces every match in every text file (or in `files`), but those in `skip`: one edit per file, so Undo in the
/// editor takes back a file's replacements in one step. Nothing changes when a file cannot be
/// read as text or a replacement cannot be made.
fn replace(s: &mut Session, p: &Value) -> Result<Value> {
    let q = query(p)?;
    q.compile()?;
    let replacement = string(p, "replacement")?;
    let paths = chosen_files(s, p, false)?;
    let skip = skipped(p)?;
    // Every edit is worked out before any is made.
    let mut edits = Vec::new();
    for path in paths {
        let here: Vec<(usize, usize)> = skip.iter().filter(|(f, ..)| f == path.as_str()).map(|(_, line, column)| (*line, *column)).collect();
        let tx = replacements(s, &path, &q, replacement, &here)?;
        if !tx.changes().is_empty() {
            edits.push((path, tx));
        }
    }
    let mut files = Vec::new();
    let mut total = 0;
    for (path, tx) in edits {
        s.apply_edit(&path, &tx, Origin::Local)?;
        total += tx.changes().len();
        files.push(json!({"path": path.as_str(), "replaced": tx.changes().len()}));
    }
    Ok(json!({"replaced": total, "files": files, "revision": s.revision}))
}
