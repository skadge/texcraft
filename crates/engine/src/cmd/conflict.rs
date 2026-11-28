//! Files in conflict, settled passage by passage (docs/design/conflicts.md): with a forge's
//! branch or a git remote after a refused Sync, Update or Pull, or with the project's folder
//! changed outside TeXCraft.

use serde_json::{Value, json};
use texcraft_project::ProjectPath;

use super::{CommandSpec, string};
use crate::conflicts::{Settled, Whole};
use crate::{Result, Session};

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "conflict.list",
            label: "List the Files in Conflict",
            menu: &[],
            shortcut: None,
            params: list_schema,
            enabled: super::always,
            run: list,
            changes: false,
        },
        CommandSpec {
            id: "conflict.resolve",
            label: "Settle a Passage in Conflict",
            menu: &[],
            shortcut: None,
            params: resolve_schema,
            enabled: any,
            run: resolve,
            changes: true,
        },
        CommandSpec {
            id: "conflict.resolve_file",
            label: "Settle a File in Conflict",
            menu: &[],
            shortcut: None,
            params: resolve_file_schema,
            enabled: any,
            run: resolve_file,
            changes: true,
        },
        CommandSpec {
            id: "conflict.undo",
            label: "Undo the Last Choice in a Conflict",
            menu: &[],
            shortcut: None,
            params: path_schema,
            enabled: any,
            run: undo,
            changes: true,
        },
        CommandSpec {
            id: "conflict.redo",
            label: "Redo the Last Choice in a Conflict",
            menu: &[],
            shortcut: None,
            params: path_schema,
            enabled: any,
            run: redo,
            changes: true,
        },
    ]
}

const PATH: &str = "A file in conflict (conflict.list).";

fn list_schema() -> Value {
    json!({"type": "object", "properties": {
        "path": {"type": "string", "description": "Only this file; all files in conflict if left out."}
    }, "additionalProperties": false})
}

fn path_schema() -> Value {
    json!({"type": "object", "properties": {"path": {"type": "string", "description": PATH}}, "required": ["path"], "additionalProperties": false})
}

fn resolve_schema() -> Value {
    json!({"type": "object", "properties": {
        "path": {"type": "string", "description": PATH},
        "passage": {"type": "integer", "minimum": 1, "description": "The passage, from 1, as conflict.list numbers them."},
        "choice": {"enum": ["mine", "theirs", "both", "text"], "description": "`mine`: keep yours; `theirs`: take theirs; `both`: yours then theirs; `text`: the `text` given. Settling the last passage resolves the file: its text becomes the merge, as one undoable edit, and the next Sync (or save, for a file changed outside TeXCraft) takes it."},
        "text": {"type": "string", "description": "With `text`: what the passage becomes."}
    }, "required": ["path", "passage", "choice"], "additionalProperties": false})
}

fn resolve_file_schema() -> Value {
    json!({"type": "object", "properties": {
        "path": {"type": "string", "description": PATH},
        "choice": {"enum": ["mine", "theirs"], "description": "`mine`: the file as it is here, their change to it not taken; `theirs`: the file as theirs (a remote's, or the folder's). The side not kept stays in the history."}
    }, "required": ["path", "choice"], "additionalProperties": false})
}

fn any(s: &Session) -> Result<()> {
    if s.conflict_files().is_empty() && s.outside_conflicts().is_empty() {
        return Err("No file is in conflict.".to_owned());
    }
    Ok(())
}

fn path(p: &Value) -> Result<ProjectPath> {
    ProjectPath::new(string(p, "path")?).map_err(|e| e.to_string())
}

fn list(s: &mut Session, p: &Value) -> Result<Value> {
    s.refresh_conflicts();
    let only = match p.get("path") {
        Some(_) => Some(path(p)?),
        None => None,
    };
    Ok(s.conflicts_json(only.as_ref()))
}

fn resolve(s: &mut Session, p: &Value) -> Result<Value> {
    let path = path(p)?;
    let passage = p.get("passage").and_then(Value::as_u64).filter(|n| *n >= 1).ok_or("`passage` is a number from 1 (conflict.list).")?;
    let how = match string(p, "choice")? {
        "mine" => Settled::Mine,
        "theirs" => Settled::Theirs,
        "both" => Settled::Both,
        "text" => Settled::Text(p.get("text").and_then(Value::as_str).ok_or("With `choice: text`, give the passage's `text`.")?.to_owned()),
        other => return Err(format!("`choice` is `mine`, `theirs`, `both` or `text`, not `{other}`.")),
    };
    let index = usize::try_from(passage - 1).map_err(|_| "`passage` is too large.")?;
    s.settle_passage(&path, index, how)
}

fn resolve_file(s: &mut Session, p: &Value) -> Result<Value> {
    let path = path(p)?;
    let whole = match string(p, "choice")? {
        "mine" => Whole::Mine,
        "theirs" => Whole::Theirs,
        other => return Err(format!("`choice` is `mine` or `theirs`, not `{other}`.")),
    };
    s.resolve_whole(&path, whole)
}

fn undo(s: &mut Session, p: &Value) -> Result<Value> {
    let path = path(p)?;
    s.conflict_undo(&path, false)
}

fn redo(s: &mut Session, p: &Value) -> Result<Value> {
    let path = path(p)?;
    s.conflict_undo(&path, true)
}
