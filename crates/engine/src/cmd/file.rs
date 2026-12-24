//! Files of the project: creating, reading, writing, renaming, deleting, choosing the main
//! document, and which files are open in the editor.

use serde_json::{Value, json};
use texcraft_project::{Contents, ProjectPath};

use super::{CommandSpec, always, no_params, path_param, string};
use crate::import::{self, Gathered};
use crate::{Change, Origin, Result, Session, Transaction};

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "file.new",
            label: "New File…",
            menu: &["File"],
            shortcut: None,
            params: new_schema,
            enabled: always,
            run: new,
            changes: true,
        },
        CommandSpec {
            id: "file.new_folder",
            label: "New Folder…",
            menu: &["File"],
            shortcut: None,
            params: path_schema,
            enabled: always,
            run: new_folder,
            changes: true,
        },
        CommandSpec {
            id: "file.open",
            label: "Open File",
            menu: &[],
            shortcut: None,
            params: path_schema,
            enabled: always,
            run: open,
            changes: true,
        },
        CommandSpec {
            id: "file.close",
            label: "Close File",
            menu: &["File"],
            shortcut: Some("Cmd+W"),
            params: path_schema,
            enabled: always,
            run: close,
            changes: true,
        },
        CommandSpec {
            id: "file.close_others",
            label: "Close Other Tabs",
            menu: &["File"],
            shortcut: None,
            params: optional_path_schema,
            enabled: others_open,
            run: close_others,
            changes: true,
        },
        CommandSpec {
            id: "file.close_to_right",
            label: "Close Tabs to the Right",
            menu: &[],
            shortcut: None,
            params: optional_path_schema,
            enabled: others_open,
            run: close_to_right,
            changes: true,
        },
        CommandSpec {
            id: "file.close_all",
            label: "Close All Tabs",
            menu: &["File"],
            shortcut: None,
            params: super::no_params,
            enabled: any_open,
            run: close_all,
            changes: true,
        },
        CommandSpec {
            id: "file.reopen_closed",
            label: "Reopen Closed Tab",
            menu: &["File"],
            shortcut: Some("Cmd+Shift+T"),
            params: super::no_params,
            enabled: any_closed,
            run: reopen_closed,
            changes: true,
        },
        CommandSpec {
            id: "file.reopen_all_closed",
            label: "Reopen All Closed Tabs",
            menu: &["File"],
            shortcut: None,
            params: super::no_params,
            enabled: any_closed,
            run: reopen_all_closed,
            changes: true,
        },
        CommandSpec {
            id: "file.move_tab_left",
            label: "Move Tab Left",
            menu: &["File"],
            shortcut: Some("Cmd+Shift+PageUp"),
            params: optional_path_schema,
            enabled: others_open,
            run: move_tab_left,
            changes: true,
        },
        CommandSpec {
            id: "file.move_tab_right",
            label: "Move Tab Right",
            menu: &["File"],
            shortcut: Some("Cmd+Shift+PageDown"),
            params: optional_path_schema,
            enabled: others_open,
            run: move_tab_right,
            changes: true,
        },
        CommandSpec {
            id: "file.move_tab",
            label: "Move Tab",
            menu: &[],
            shortcut: None,
            params: move_tab_schema,
            enabled: any_open,
            run: move_tab,
            changes: true,
        },
        CommandSpec {
            id: "file.read",
            label: "Read File",
            menu: &[],
            shortcut: None,
            params: path_schema,
            enabled: always,
            run: read,
            changes: false,
        },
        CommandSpec {
            id: "file.write",
            label: "Replace File Text",
            menu: &[],
            shortcut: None,
            params: write_schema,
            enabled: always,
            run: write,
            changes: true,
        },
        CommandSpec {
            id: "file.find",
            label: "Find in File",
            menu: &[],
            shortcut: None,
            params: find_schema,
            enabled: always,
            run: find,
            changes: false,
        },
        CommandSpec {
            id: "file.replace",
            label: "Replace in File",
            menu: &[],
            shortcut: None,
            params: replace_schema,
            enabled: always,
            run: replace,
            changes: true,
        },
        CommandSpec {
            id: "file.edit",
            label: "Edit File Text",
            menu: &[],
            shortcut: None,
            params: edit_schema,
            enabled: always,
            run: edit,
            changes: true,
        },
        CommandSpec {
            id: "file.rename",
            label: "Rename…",
            menu: &[],
            shortcut: None,
            params: rename_schema,
            enabled: always,
            run: rename,
            changes: true,
        },
        CommandSpec {
            id: "file.import",
            label: "Add Files…",
            menu: &["File"],
            shortcut: None,
            params: import_schema,
            enabled: always,
            run: import,
            changes: true,
        },
        CommandSpec {
            id: "file.unzip",
            label: "Import a Zip File…",
            menu: &["File"],
            shortcut: None,
            params: unzip_schema,
            enabled: always,
            run: unzip,
            changes: true,
        },
        CommandSpec {
            id: "file.delete",
            label: "Delete",
            menu: &[],
            shortcut: None,
            params: path_schema,
            enabled: always,
            run: delete,
            changes: true,
        },
        CommandSpec {
            id: "file.delete_folder",
            label: "Delete Folder",
            menu: &[],
            shortcut: None,
            params: path_schema,
            enabled: always,
            run: delete_folder,
            changes: true,
        },
        CommandSpec {
            id: "file.rename_folder",
            label: "Rename Folder…",
            menu: &[],
            shortcut: None,
            params: rename_schema,
            enabled: always,
            run: rename_folder,
            changes: true,
        },
        CommandSpec {
            id: "file.copy",
            label: "Copy Files",
            menu: &[],
            shortcut: None,
            params: copy_schema,
            enabled: always,
            run: copy,
            changes: true,
        },
        CommandSpec {
            id: "file.add_to_git",
            label: "Add to Git",
            menu: &[],
            shortcut: None,
            params: add_to_git_schema,
            enabled: super::history::can_add_to_git,
            run: super::history::add_to_git,
            changes: true,
        },
        CommandSpec {
            id: "file.set_main",
            label: "Set as Main Document",
            menu: &[],
            shortcut: None,
            params: path_schema,
            enabled: always,
            run: set_main,
            changes: true,
        },
        CommandSpec {
            id: "file.outline",
            label: "Outline",
            menu: &[],
            shortcut: None,
            params: path_schema,
            enabled: always,
            run: outline,
            changes: false,
        },
        CommandSpec {
            id: "file.document_outline",
            label: "Document Outline",
            menu: &[],
            shortcut: None,
            params: no_params,
            enabled: always,
            run: document_outline,
            changes: false,
        },
    ]
}

/// A path that defaults to the tab shown.
fn optional_path_schema() -> Value {
    json!({"type": "object", "properties": {"path": {"type": "string", "description": "A tab's path in the project; the tab shown by default."}}, "additionalProperties": false})
}

fn move_tab_schema() -> Value {
    json!({"type": "object", "properties": {
        "path": {"type": "string", "description": "A tab's path in the project; the tab shown by default."},
        "to": {"type": "integer", "minimum": 0, "description": "Its place among the open tabs, from 0; past the end, the last."}
    }, "required": ["to"], "additionalProperties": false})
}

fn path_schema() -> Value {
    json!({"type": "object", "properties": {"path": {"type": "string", "description": "A path in the project, such as `chapters/intro.tex`."}}, "required": ["path"], "additionalProperties": false})
}

fn copy_schema() -> Value {
    json!({"type": "object", "description": "Copies files and folders of the project (a folder with everything in it) into a folder of the project: Copy and Paste in the file tree, and Duplicate (into the folder they are in). A name already there gets ` copy`, then ` copy 2`, … before its extension (`main copy.tex`). Text and binary files alike; the copies are new files, not opened. Gives each copy's path.",
        "properties": {
        "paths": {"type": "array", "items": {"type": "string"}, "minItems": 1, "description": "The files and folders to copy, as project paths."},
        "to": {"type": "string", "description": "The folder to copy them into; empty or left out: the project's top level."}
    }, "required": ["paths"], "additionalProperties": false})
}

fn add_to_git_schema() -> Value {
    json!({"type": "object", "properties": {"path": {"type": "string", "description": "A file of the project's folder that git does not track, or a folder: its files git does not track. Files the ignore rules (.gitignore) leave out are refused."}}, "required": ["path"], "additionalProperties": false})
}

fn new_schema() -> Value {
    json!({"type": "object", "properties": {
        "path": {"type": "string", "description": "A path in the project."},
        "text": {"type": "string", "description": "The initial text (empty by default)."}
    }, "required": ["path"], "additionalProperties": false})
}

fn origin_schema() -> Value {
    let names: Vec<&str> = Origin::ALL.iter().map(|o| o.name()).collect();
    json!({"type": "string", "enum": names, "description": "Who made the change: `local` (default: typed, or made by a command or an agent here), `undo`, `redo`, `remote` (a peer), `review` (an accepted suggestion), `external` (changed outside TeXCraft)."})
}

fn write_schema() -> Value {
    json!({"type": "object", "properties": {
        "path": {"type": "string"},
        "text": {"type": "string", "description": "The file's whole new text. The session records it as the smallest edit that makes it."},
        "origin": origin_schema()
    }, "required": ["path", "text"], "additionalProperties": false})
}

fn edit_schema() -> Value {
    json!({"type": "object", "properties": {
        "path": {"type": "string"},
        "edits": {
            "type": "array",
            "description": "Replacements made at once. Offsets are characters (Unicode scalar values, from 0) in the text as it is before this call, not in the text earlier edits of the list make; the edits may come in any order but must not overlap.",
            "items": {"type": "object", "properties": {
                "start": {"type": "integer", "minimum": 0, "description": "Where the replaced range starts (characters)."},
                "end": {"type": "integer", "minimum": 0, "description": "Where it ends, excluded; equal to `start` to insert."},
                "text": {"type": "string", "description": "The replacement; empty to delete."}
            }, "required": ["start", "end", "text"], "additionalProperties": false}
        },
        "origin": origin_schema()
    }, "required": ["path", "edits"], "additionalProperties": false})
}

pub(super) fn query_properties() -> serde_json::Map<String, Value> {
    let v = json!({
        "path": {"type": "string"},
        "pattern": {"type": "string", "description": "The text to find, or a regular expression with `regex`."},
        "regex": {"type": "boolean", "description": "`pattern` is a regular expression (Rust regex syntax). Default false."},
        "case": {"type": "boolean", "description": "Upper and lower case always differ. Default false: smart case, where a pattern with no capital letter matches any case and one with a capital matches its case (in a regular expression, the letters of escapes such as `\\S` do not count)."},
        "word": {"type": "boolean", "description": "Only whole words match. Default false."}
    });
    v.as_object().cloned().unwrap_or_default()
}

fn find_schema() -> Value {
    json!({"type": "object", "properties": query_properties(), "required": ["path", "pattern"], "additionalProperties": false})
}

fn replace_schema() -> Value {
    let mut props = query_properties();
    props.insert("replacement".to_owned(), json!({"type": "string", "description": "The replacement; with `regex`, `$1` is the first group."}));
    json!({"type": "object", "properties": props, "required": ["path", "pattern", "replacement"], "additionalProperties": false})
}

pub(super) fn query(p: &Value) -> Result<crate::find::Query> {
    let flag = |name: &str| p.get(name).and_then(Value::as_bool).unwrap_or(false);
    Ok(crate::find::Query { pattern: string(p, "pattern")?.to_owned(), regex: flag("regex"), case: flag("case"), word: flag("word") })
}

/// Lists the matches with their line and column (from 1, in characters).
fn find(s: &mut Session, p: &Value) -> Result<Value> {
    let path = path_param(p, "path")?;
    let q = query(p)?;
    let text = s.project.text(&path).map_err(|e| e.to_string())?;
    let ranges = q.matches(text)?;
    let places = crate::find::places(text, &ranges);
    let matches: Vec<Value> = ranges
        .iter()
        .zip(places)
        .map(|(r, at)| json!({"line": at.line, "column": at.column, "start": r.start, "end": r.end, "text": &text[r.clone()]}))
        .collect();
    Ok(json!({"count": matches.len(), "matches": matches}))
}

/// Replaces every match, as one edit with a change per match (so what is between them, and the
/// comments on it, stays where it is).
fn replace(s: &mut Session, p: &Value) -> Result<Value> {
    let path = path_param(p, "path")?;
    let q = query(p)?;
    let replacement = string(p, "replacement")?;
    let tx = replacements(s, &path, &q, replacement, &[])?;
    let count = tx.changes().len();
    s.apply_edit(&path, &tx, Origin::Local)?;
    Ok(json!({"replaced": count, "revision": s.revision}))
}

/// The edit that replaces every match of `q` in `path`'s text with `replacement`: a change per
/// match, so it is undone in one step.
/// The replacements of every match in `path`, but those at the places (line and column, from 1)
/// in `skip`.
pub(super) fn replacements(
    s: &Session,
    path: &ProjectPath,
    q: &crate::find::Query,
    replacement: &str,
    skip: &[(usize, usize)],
) -> Result<Transaction> {
    let text = s.project.text(path).map_err(|e| e.to_string())?;
    let ranges = q.matches(text)?;
    let places = if skip.is_empty() { Vec::new() } else { crate::find::places(text, &ranges) };
    let mut changes = Vec::new();
    let (mut chars, mut scanned) = (0, 0);
    for (i, r) in ranges.into_iter().enumerate() {
        chars += text[scanned..r.start].chars().count();
        let len = text[r.clone()].chars().count();
        let skipped = places.get(i).is_some_and(|at| skip.contains(&(at.line, at.column)));
        if !skipped {
            changes.push(Change { start: chars, end: chars + len, text: q.replacement_for(text, r.clone(), replacement)? });
        }
        chars += len;
        scanned = r.end;
    }
    Transaction::new(changes).map_err(|e| e.to_string())
}

fn import_schema() -> Value {
    let mut props = json!({
        "source": {"type": "string", "description": "A file on disk to copy into the project, or a folder: its files are copied with their folders, in a folder of its name (hidden files, build outputs and links out of it are left out)."},
        "data": {"type": "string", "description": "Or one file's contents, in base64 (the browser, a dropped file); `path` is then required."},
        "path": {"type": "string", "description": "The one file's path in the project (default: its file name)."},
        "files": {"type": "array", "description": "Or several files by path and contents (a folder the browser read), filtered as a folder is.", "items": {"type": "object", "properties": {
            "path": {"type": "string", "description": "Its path, such as `figures/plot.png`."},
            "data": {"type": "string", "description": "Its contents, in base64."}
        }, "required": ["path", "data"], "additionalProperties": false}}
    });
    if let Some(map) = props.as_object_mut() {
        map.extend(import::shared_properties());
    }
    json!({"type": "object", "properties": props, "additionalProperties": false})
}

fn unzip_schema() -> Value {
    let mut props = json!({
        "source": {"type": "string", "description": "A zip file on disk."},
        "data": {"type": "string", "description": "Or the zip file's contents, in base64."}
    });
    if let Some(map) = props.as_object_mut() {
        map.extend(import::shared_properties());
    }
    json!({"type": "object", "properties": props, "additionalProperties": false})
}

fn on_disk(_: &Session) -> Result<()> {
    if cfg!(target_arch = "wasm32") { Err("Adding files from disk is not available in the browser yet.".to_owned()) } else { Ok(()) }
}

/// Bytes given in base64 as parameter `name`.
pub(super) fn base64_param(p: &Value, name: &str) -> Result<Vec<u8>> {
    use base64::Engine as _;
    let data = p.get(name).and_then(Value::as_str).ok_or_else(|| format!("`{name}` must be a base64 string"))?;
    base64::engine::general_purpose::STANDARD.decode(data).map_err(|e| format!("`{name}` is not base64: {e}"))
}

/// The files of parameter `files`: paths and contents in base64.
pub(super) fn files_param(p: &Value) -> Result<Vec<(String, Vec<u8>)>> {
    let list = p.get("files").and_then(Value::as_array).ok_or("`files` must be a list of paths and contents")?;
    list.iter().map(|f| Ok((string(f, "path")?.to_owned(), base64_param(f, "data")?))).collect()
}

/// A file or folder on disk named by parameter `source`, checked in an agent session.
pub(super) fn source_param(s: &Session, p: &Value) -> Result<std::path::PathBuf> {
    on_disk(s)?;
    let source = std::path::PathBuf::from(string(p, "source")?);
    match &s.roots {
        Some(roots) => roots.check(&source, crate::file_access::Access::Read),
        None => Ok(source),
    }
}

/// The bytes of file `source`, refused past `max` bytes.
pub(super) fn read_source(source: &std::path::Path, max: u64) -> Result<Vec<u8>> {
    let len = std::fs::metadata(source).map_err(|e| format!("{}: {e}", source.display()))?.len();
    if len > max {
        let (size, limit) = (texcraft_project::size_words(len), texcraft_project::size_words(max));
        return Err(format!("{} is {size}, larger than the {limit} TeXCraft reads.", source.display()));
    }
    std::fs::read(source).map_err(|e| format!("{}: {e}", source.display()))
}

/// Copies files into the project: one file from disk or given in base64, a folder from disk, or
/// several files given in base64. A file of the same path is replaced unless `existing` says
/// otherwise; with `check`, nothing changes and the answer says what would.
fn import(s: &mut Session, p: &Value) -> Result<Value> {
    let limits = import::Limits::default();
    let gathered = if p.get("files").is_some() {
        Gathered::from_files(files_param(p)?, limits, false)
    } else if p.get("data").is_some() {
        let bytes = base64_param(p, "data")?;
        if bytes.len() > texcraft_project::MAX_FILE_BYTES {
            let (size, limit) =
                (texcraft_project::size_words(bytes.len() as u64), texcraft_project::size_words(texcraft_project::MAX_FILE_BYTES as u64));
            return Err(format!("The file is {size}, larger than the {limit} a project file may have."));
        }
        let path = ProjectPath::new(string(p, "path")?).map_err(|e| e.to_string())?;
        Gathered::one(path.into(), bytes)
    } else {
        let source = source_param(s, p)?;
        if source.is_dir() {
            if p.get("path").is_some() {
                return Err("`path` names one file: a folder keeps its name (use `into` for where it goes).".to_owned());
            }
            Gathered::from_folder(&source, limits, true, s.roots.as_ref())?
        } else {
            let name = match p.get("path").and_then(Value::as_str) {
                Some(path) => path.to_owned(),
                None => source.file_name().and_then(|n| n.to_str()).ok_or_else(|| format!("{} has no file name", source.display()))?.to_owned(),
            };
            let path = ProjectPath::new(&name).map_err(|e| e.to_string())?;
            let bytes = read_source(&source, texcraft_project::MAX_FILE_BYTES as u64)?;
            Gathered::one(path.into(), bytes)
        }
    };
    bring_in(s, p, gathered)
}

/// Unpacks a zip file into the project (`file.unzip`).
fn unzip(s: &mut Session, p: &Value) -> Result<Value> {
    let limits = import::Limits::default();
    let bytes = if p.get("data").is_some() { base64_param(p, "data")? } else { read_source(&source_param(s, p)?, limits.bytes)? };
    let gathered = Gathered::from_zip(&bytes, limits)?;
    bring_in(s, p, gathered)
}

/// Adds what was gathered, or with `check` says what adding it would do.
fn bring_in(s: &mut Session, p: &Value, gathered: Gathered) -> Result<Value> {
    let into = import::into(p)?;
    let existing = import::Existing::from_params(p)?;
    if p.get("check").and_then(Value::as_bool).unwrap_or(false) {
        return Ok(import::check(s, into.as_ref(), &gathered));
    }
    let report = import::apply(s, into.as_ref(), gathered, existing);
    let mut result = serde_json::to_value(&report).map_err(|e| e.to_string())?;
    // One file: its path, as adding one file has always answered.
    if let ([only], Some(map)) = (report.files.as_slice(), result.as_object_mut()) {
        map.insert("path".to_owned(), json!(only));
    }
    Ok(result)
}

fn rename_schema() -> Value {
    json!({"type": "object", "properties": {"from": {"type": "string"}, "to": {"type": "string"}}, "required": ["from", "to"], "additionalProperties": false})
}

fn new(s: &mut Session, p: &Value) -> Result<Value> {
    let path = path_param(p, "path")?;
    let text = p.get("text").and_then(Value::as_str).unwrap_or_default().to_owned();
    if s.folders.contains(&path) {
        return Err(format!("a folder `{path}` already exists"));
    }
    s.project.add(path.clone(), Contents::Text(text)).map_err(|e| e.to_string())?;
    s.touch();
    show(s, &path);
    Ok(json!({"path": path.as_str()}))
}

/// Adds an empty folder to the file tree. A project holds files only, so the folder is kept by
/// the session until a file is created in it or moved to it (`file.new`, `file.rename`); one that
/// is still empty is not saved.
fn new_folder(s: &mut Session, p: &Value) -> Result<Value> {
    let path = path_param(p, "path")?;
    if s.project.get(&path).is_some() {
        return Err(format!("a file `{path}` already exists"));
    }
    let inside = format!("{}/", path.as_str());
    if s.folders.contains(&path) || s.project.paths().any(|f| f.as_str().starts_with(&inside)) {
        return Err(format!("a folder `{path}` already exists"));
    }
    if s.project.paths().any(|f| path.as_str().starts_with(&format!("{}/", f.as_str()))) {
        return Err(format!("`{path}` is inside a file"));
    }
    // Nothing to save until a file is in it, so the project does not become unsaved.
    s.folders.insert(path.clone());
    Ok(json!({"path": path.as_str()}))
}

/// Makes `path` the shown tab, adding a tab for it.
pub(super) fn show(s: &mut Session, path: &ProjectPath) {
    if !s.open.contains(path) {
        s.open.push(path.clone());
    }
    s.current = Some(path.clone());
}

fn open(s: &mut Session, p: &Value) -> Result<Value> {
    let path = path_param(p, "path")?;
    if s.project.get(&path).is_none() {
        return Err(format!("there is no file `{path}` in the project"));
    }
    show(s, &path);
    Ok(json!({}))
}

/// How many closed tabs Reopen Closed Tab remembers.
pub(crate) const CLOSED_KEPT: usize = 20;

fn close(s: &mut Session, p: &Value) -> Result<Value> {
    let path = path_param(p, "path")?;
    if s.open.contains(&path) {
        remember_closed(s, &path);
    }
    close_tab(s, &path);
    Ok(json!({}))
}

/// Puts `path` last in the closed tabs, once, dropping the oldest beyond [`CLOSED_KEPT`].
fn remember_closed(s: &mut Session, path: &ProjectPath) {
    s.closed.retain(|c| c != path);
    s.closed.push(path.clone());
    let over = s.closed.len().saturating_sub(CLOSED_KEPT);
    s.closed.drain(..over);
}

/// `path`, or the tab shown; an error when it is not open.
fn tab_param(s: &Session, p: &Value) -> Result<ProjectPath> {
    let path = match p.get("path") {
        Some(_) => path_param(p, "path")?,
        None => s.current.clone().ok_or("no tab is shown")?,
    };
    if s.open.contains(&path) { Ok(path) } else { Err(format!("`{path}` is not open in a tab")) }
}

/// Closes the tabs of `paths`, remembering them in that order (tab order), so Reopen All Closed
/// Tabs puts them back as they were.
fn close_tabs(s: &mut Session, paths: Vec<ProjectPath>) {
    for path in paths {
        remember_closed(s, &path);
        close_tab(s, &path);
    }
}

fn close_others(s: &mut Session, p: &Value) -> Result<Value> {
    let keep = tab_param(s, p)?;
    let others = s.open.iter().filter(|o| **o != keep).cloned().collect();
    close_tabs(s, others);
    s.current = Some(keep);
    Ok(json!({}))
}

fn close_to_right(s: &mut Session, p: &Value) -> Result<Value> {
    let from = tab_param(s, p)?;
    let at = s.open.iter().position(|o| *o == from).unwrap_or(0);
    let right: Vec<ProjectPath> = s.open.iter().skip(at + 1).cloned().collect();
    let shown_closed = s.current.as_ref().is_some_and(|c| right.contains(c));
    close_tabs(s, right);
    if shown_closed {
        s.current = Some(from);
    }
    Ok(json!({}))
}

fn close_all(s: &mut Session, _: &Value) -> Result<Value> {
    let all = s.open.clone();
    close_tabs(s, all);
    Ok(json!({}))
}

/// Brings back the latest closed tab whose file is still in the project; returns its path.
fn reopen_closed(s: &mut Session, _: &Value) -> Result<Value> {
    while let Some(path) = s.closed.pop() {
        if s.project.get(&path).is_some() {
            show(s, &path);
            return Ok(json!({"path": path.as_str()}));
        }
    }
    Err("no closed tab to reopen".to_owned())
}

/// Brings back every closed tab whose file is still in the project, in the order they were
/// closed; the last one is shown.
fn reopen_all_closed(s: &mut Session, _: &Value) -> Result<Value> {
    let closed = std::mem::take(&mut s.closed);
    let back: Vec<ProjectPath> = closed.into_iter().filter(|c| s.project.get(c).is_some()).collect();
    if back.is_empty() {
        return Err("no closed tab to reopen".to_owned());
    }
    for path in &back {
        show(s, path);
    }
    Ok(json!({"paths": back.iter().map(ProjectPath::as_str).collect::<Vec<_>>()}))
}

/// Puts `path`'s tab at place `to` of the open tabs (from 0; past the end, the last): the tab, its
/// place and how many are open. The tab shown stays the same.
fn put_tab(s: &mut Session, path: &ProjectPath, to: usize) -> Value {
    s.open.retain(|o| o != path);
    let to = to.min(s.open.len());
    s.open.insert(to, path.clone());
    json!({"path": path.as_str(), "at": to, "count": s.open.len()})
}

fn move_tab(s: &mut Session, p: &Value) -> Result<Value> {
    let path = tab_param(s, p)?;
    let to = p.get("to").and_then(Value::as_u64).ok_or("`to` is a place among the open tabs, from 0")?;
    Ok(put_tab(s, &path, usize::try_from(to).unwrap_or(usize::MAX)))
}

fn move_tab_left(s: &mut Session, p: &Value) -> Result<Value> {
    let path = tab_param(s, p)?;
    let at = s.open.iter().position(|o| *o == path).unwrap_or(0);
    let to = at.checked_sub(1).ok_or("This tab is already the first.")?;
    Ok(put_tab(s, &path, to))
}

fn move_tab_right(s: &mut Session, p: &Value) -> Result<Value> {
    let path = tab_param(s, p)?;
    let to = s.open.iter().position(|o| *o == path).map_or(0, |at| at + 1);
    if to >= s.open.len() {
        return Err("This tab is already the last.".to_owned());
    }
    Ok(put_tab(s, &path, to))
}

fn others_open(s: &Session) -> Result<()> {
    if s.open.len() > 1 { Ok(()) } else { Err("No other tab is open.".to_owned()) }
}

fn any_open(s: &Session) -> Result<()> {
    if s.open.is_empty() { Err("No tab is open.".to_owned()) } else { Ok(()) }
}

fn any_closed(s: &Session) -> Result<()> {
    if s.closed.iter().any(|c| s.project.get(c).is_some()) { Ok(()) } else { Err("No closed tab to reopen.".to_owned()) }
}

/// Closes `path`'s tab, if open; the next one is shown when it was.
pub(super) fn close_tab(s: &mut Session, path: &ProjectPath) {
    let at = s.open.iter().position(|o| o == path);
    s.open.retain(|o| o != path);
    if s.current.as_ref() == Some(path) {
        let next = at.map(|i| i.min(s.open.len().saturating_sub(1)));
        s.current = next.and_then(|i| s.open.get(i).cloned());
    }
}

fn read(s: &mut Session, p: &Value) -> Result<Value> {
    let path = path_param(p, "path")?;
    let text = s.project.text(&path).map_err(|e| e.to_string())?;
    Ok(json!({"text": text}))
}

fn write(s: &mut Session, p: &Value) -> Result<Value> {
    let path = path_param(p, "path")?;
    let text = string(p, "text")?.to_owned();
    s.write_text(&path, text, origin(p)?)?;
    Ok(json!({"revision": s.revision}))
}

fn origin(p: &Value) -> Result<Origin> {
    match p.get("origin").and_then(Value::as_str) {
        None => Ok(Origin::Local),
        Some(name) => Origin::from_name(name).ok_or_else(|| format!("`{name}` is not an origin")),
    }
}

/// Makes several replacements at once (character offsets in the text before them).
fn edit(s: &mut Session, p: &Value) -> Result<Value> {
    let path = path_param(p, "path")?;
    let list = p.get("edits").and_then(Value::as_array).ok_or("the parameter `edits` (a list) is missing")?;
    let offset = |e: &Value, name: &str| -> Result<usize> {
        let v = e.get(name).and_then(Value::as_u64).ok_or_else(|| format!("an edit has no `{name}` (a character offset)"))?;
        usize::try_from(v).map_err(|_| format!("`{name}` is too large"))
    };
    let changes = list
        .iter()
        .map(|e| {
            let text = e.get("text").and_then(Value::as_str).ok_or("an edit has no `text`")?;
            Ok(Change { start: offset(e, "start")?, end: offset(e, "end")?, text: text.to_owned() })
        })
        .collect::<Result<Vec<_>>>()?;
    let tx = Transaction::new(changes).map_err(|e| e.to_string())?;
    s.apply_edit(&path, &tx, origin(p)?)?;
    Ok(json!({"revision": s.revision}))
}

fn rename(s: &mut Session, p: &Value) -> Result<Value> {
    let from = path_param(p, "from")?;
    let to = path_param(p, "to")?;
    if from == to {
        return Ok(json!({}));
    }
    if s.folders.contains(&to) {
        return Err(format!("a folder `{to}` already exists"));
    }
    s.project.rename(&from, to.clone()).map_err(|e| e.to_string())?;
    for o in s.open.iter_mut().filter(|o| **o == from) {
        *o = to.clone();
    }
    if s.current.as_ref() == Some(&from) {
        s.current = Some(to.clone());
    }
    s.touch();
    for id in s.review.review.rename(from.as_str(), to.as_str()) {
        s.review_changed(id)?;
    }
    Ok(json!({}))
}

fn delete(s: &mut Session, p: &Value) -> Result<Value> {
    let path = path_param(p, "path")?;
    s.project.remove(&path).map_err(|e| e.to_string())?;
    close(s, p)?;
    s.touch();
    Ok(json!({}))
}

/// Deletes folder `path` with every file in it, at any depth (#82); its files' tabs close. The
/// files deleted, sorted.
fn delete_folder(s: &mut Session, p: &Value) -> Result<Value> {
    let path = path_param(p, "path")?;
    let inside = format!("{}/", path.as_str());
    let files: Vec<ProjectPath> = s.project.paths().filter(|f| f.as_str().starts_with(&inside)).cloned().collect();
    let empty = s.folders.iter().any(|f| f == &path || f.as_str().starts_with(&inside));
    if files.is_empty() && !empty {
        return Err(format!("there is no folder `{path}`"));
    }
    for f in &files {
        s.project.remove(f).map_err(|e| e.to_string())?;
        close_tab(s, f);
    }
    s.folders.retain(|f| f != &path && !f.as_str().starts_with(&inside));
    if !files.is_empty() {
        s.touch();
    }
    Ok(json!({"deleted": files.iter().map(ProjectPath::as_str).collect::<Vec<_>>()}))
}

/// Renames (or moves) folder `from` to `to` with every file in it, at any depth (#180): each file
/// as `file.rename` renames it, its tab and comments following. The files' new paths, sorted.
fn rename_folder(s: &mut Session, p: &Value) -> Result<Value> {
    let from = path_param(p, "from")?;
    let to = path_param(p, "to")?;
    if from == to {
        return Ok(json!({"renamed": []}));
    }
    let inside = format!("{}/", from.as_str());
    let files: Vec<ProjectPath> = s.project.paths().filter(|f| f.as_str().starts_with(&inside)).cloned().collect();
    let empty = s.folders.iter().any(|f| f == &from || f.as_str().starts_with(&inside));
    if files.is_empty() && !empty {
        return Err(format!("there is no folder `{from}`"));
    }
    if to.as_str().starts_with(&inside) {
        return Err(format!("`{from}` cannot go inside itself"));
    }
    let into = format!("{}/", to.as_str());
    if s.project.get(&to).is_some() {
        return Err(format!("a file `{to}` already exists"));
    }
    if s.folders.contains(&to) || s.project.paths().any(|f| f.as_str().starts_with(&into)) {
        return Err(format!("a folder `{to}` already exists"));
    }
    let moved = |path: &str| format!("{into}{}", &path[inside.len()..]);
    let mut renamed = Vec::new();
    for f in &files {
        let new = moved(f.as_str());
        rename(s, &json!({"from": f.as_str(), "to": new}))?;
        renamed.push(new);
    }
    let folders: Vec<ProjectPath> = s.folders.iter().filter(|f| **f == from || f.as_str().starts_with(&inside)).cloned().collect();
    for f in folders {
        s.folders.remove(&f);
        let new = if f == from { Ok(to.clone()) } else { ProjectPath::new(&moved(f.as_str())) };
        if let Ok(new) = new {
            s.folders.insert(new);
        }
    }
    renamed.sort();
    Ok(json!({"renamed": renamed}))
}

/// `name` (a file's or a folder's), as its copy is named: ` copy`, then ` copy 2`, … (`n` from 1)
/// before a file's extension. A name that starts with its only dot (`.latexmkrc`) has none.
pub fn copy_name(name: &str, folder: bool, n: usize) -> String {
    let (stem, ext) = match name.rfind('.') {
        Some(at) if !folder && at > 0 => name.split_at(at),
        _ => (name, ""),
    };
    if n <= 1 { format!("{stem} copy{ext}") } else { format!("{stem} copy {n}{ext}") }
}

/// Whether `path` names a file or a folder of the session's project.
fn taken(s: &Session, path: &str) -> bool {
    let inside = format!("{path}/");
    s.project.paths().any(|f| f.as_str() == path || f.as_str().starts_with(&inside)) || s.folders.iter().any(|f| f.as_str() == path)
}

/// `file.copy` (#211): each of `paths` into folder `to`, under its own name when that is free
/// there, else its copy's ([`copy_name`]).
fn copy(s: &mut Session, p: &Value) -> Result<Value> {
    let sources: Vec<ProjectPath> = p
        .get("paths")
        .and_then(Value::as_array)
        .ok_or("the parameter `paths` (a list of paths) is missing")?
        .iter()
        .map(|v| v.as_str().ok_or_else(|| "`paths` holds paths, as strings".to_owned()).and_then(|p| ProjectPath::new(p).map_err(|e| e.to_string())))
        .collect::<Result<_>>()?;
    let to = p.get("to").and_then(Value::as_str).unwrap_or_default().trim().trim_matches('/').to_owned();
    if !to.is_empty() {
        let folder = ProjectPath::new(&to).map_err(|e| e.to_string())?;
        if s.project.get(&folder).is_some() {
            return Err(format!("`{to}` is a file, not a folder: copy into the folder it is in"));
        }
    }
    let mut copied = Vec::new();
    for source in sources {
        let inside = format!("{}/", source.as_str());
        let is_file = s.project.get(&source).is_some();
        // What to copy, read before anything is added: a folder copied into itself copies once.
        let files: Vec<(String, Contents)> = s
            .project
            .paths()
            .filter(|f| if is_file { **f == source } else { f.as_str().starts_with(&inside) })
            .filter_map(|f| s.project.get(f).map(|c| (f.as_str().to_owned(), c.clone())))
            .collect();
        let empty: Vec<String> =
            s.folders.iter().filter(|f| **f == source || f.as_str().starts_with(&inside)).map(|f| f.as_str().to_owned()).collect();
        if files.is_empty() && empty.is_empty() {
            return Err(format!("there is no file or folder `{source}` in the project"));
        }
        let in_to = |name: &str| if to.is_empty() { name.to_owned() } else { format!("{to}/{name}") };
        let name = source.file_name();
        let mut dest = in_to(name);
        let mut n = 1;
        while taken(s, &dest) {
            dest = in_to(&copy_name(name, !is_file, n));
            n += 1;
        }
        let moved = |path: &str| if is_file { dest.clone() } else { format!("{dest}{}", &path[source.as_str().len()..]) };
        for (path, contents) in files {
            let new = ProjectPath::new(&moved(&path)).map_err(|e| e.to_string())?;
            s.project.add(new, contents).map_err(|e| e.to_string())?;
        }
        for folder in empty {
            if let Ok(new) = ProjectPath::new(&moved(&folder)) {
                s.folders.insert(new);
            }
        }
        copied.push(json!({"from": source.as_str(), "to": dest}));
    }
    s.touch();
    Ok(json!({"copied": copied}))
}

fn set_main(s: &mut Session, p: &Value) -> Result<Value> {
    let path = path_param(p, "path")?;
    if path.extension() != "tex" {
        return Err(format!("`{path}` is not a .tex file"));
    }
    // Kept in the project's settings when TeXCraft would not find it by itself, or they name
    // another (#206); a choice that cannot be kept there holds for the session, and says why.
    let keep = s.project_settings().main().is_some() || s.project.found_main().as_ref() != Some(&path);
    if keep {
        if let Err(why) = s.set_project_setting("main", Some(&json!(path.as_str()))) {
            s.project.set_main(&path).map_err(|e| e.to_string())?;
            s.touch();
            return Ok(json!({"kept": false, "why": why}));
        }
        return Ok(json!({"kept": true, "file": crate::project_settings::FILE}));
    }
    s.project.set_main(&path).map_err(|e| e.to_string())?;
    s.touch();
    Ok(json!({"kept": false}))
}

fn outline(s: &mut Session, p: &Value) -> Result<Value> {
    let path = path_param(p, "path")?;
    let text = s.project.text(&path).map_err(|e| e.to_string())?;
    Ok(json!({"headings": texcraft_latex::outline(text)}))
}

/// The whole document's outline, from the main file through its `\input`s and `\include`s: each
/// entry with its file and line (from 0), a heading's level, title and number, or an include that
/// is not followed and why (`missing`, `loop`, `too_deep`).
fn document_outline(s: &mut Session, _: &Value) -> Result<Value> {
    let Some(main) = s.project.main().cloned() else { return Err("The project has no main document.".to_owned()) };
    let entries = s.document_outline();
    Ok(json!({"main": main.as_str(), "entries": *entries}))
}
