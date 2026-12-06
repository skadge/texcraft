//! The user's snippets (docs/design/snippets.md): list, add, edit, remove, move, and insert one
//! in a file, for the window's menu, dialog and shortcuts and for agents alike. Positions are
//! characters from the start of the file, as everywhere in the commands.

use serde_json::{Value, json};

use super::{CommandSpec, always, path_param, string};
use crate::snippets::{self, Snippet};
use crate::{Change, Origin, Result, Session, Transaction};

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "snippet.list",
            label: "List Snippets",
            menu: &[],
            shortcut: None,
            params: super::no_params,
            enabled: always,
            run: list,
            changes: false,
        },
        CommandSpec {
            id: "snippet.add",
            label: "New Snippet",
            menu: &[],
            shortcut: None,
            params: add_schema,
            enabled: always,
            run: add,
            changes: true,
        },
        CommandSpec {
            id: "snippet.edit",
            label: "Edit Snippet",
            menu: &[],
            shortcut: None,
            params: edit_schema,
            enabled: always,
            run: edit,
            changes: true,
        },
        CommandSpec {
            id: "snippet.remove",
            label: "Delete Snippet",
            menu: &[],
            shortcut: None,
            params: id_schema,
            enabled: always,
            run: remove,
            changes: true,
        },
        CommandSpec {
            id: "snippet.move",
            label: "Move Snippet",
            menu: &[],
            shortcut: None,
            params: move_schema,
            enabled: always,
            run: move_to,
            changes: true,
        },
        CommandSpec {
            id: "snippet.insert",
            label: "Insert Snippet",
            menu: &[],
            shortcut: None,
            params: insert_schema,
            enabled: always,
            run: insert,
            changes: true,
        },
    ]
}

fn fields() -> serde_json::Map<String, Value> {
    let v = json!({
        "name": {"type": "string", "description": "What the menus and the completion list show."},
        "body": {"type": "string", "description": "The LaTeX, with its marks: `${selection}` (the selected text, or the caret when nothing is selected), `${caret}` (where the caret ends up), `${1}` or `${1:default}` (fields to fill in, in order; the same number fills every place it is), `${clipboard}`. `$${` is a literal `${`."},
        "abbreviation": {"type": "string", "description": "A word that offers the snippet in the completion list; empty for none."},
        "in_menu": {"type": "boolean", "description": "Listed in Insert › My Snippets. Default true."}
    });
    v.as_object().cloned().unwrap_or_default()
}

fn add_schema() -> Value {
    json!({"type": "object", "properties": fields(), "required": ["name", "body"], "additionalProperties": false})
}

fn edit_schema() -> Value {
    let mut props = fields();
    props.insert("id".to_owned(), json!({"type": "string"}));
    json!({"type": "object", "properties": props, "required": ["id"], "additionalProperties": false})
}

fn id_schema() -> Value {
    json!({"type": "object", "properties": {"id": {"type": "string"}}, "required": ["id"], "additionalProperties": false})
}

fn move_schema() -> Value {
    json!({"type": "object", "properties": {
        "id": {"type": "string"},
        "to": {"type": "integer", "minimum": 0, "description": "Its place in the list, from 0."}
    }, "required": ["id", "to"], "additionalProperties": false})
}

fn insert_schema() -> Value {
    json!({"type": "object", "properties": {
        "id": {"type": "string"},
        "path": {"type": "string"},
        "start": {"type": "integer", "minimum": 0, "description": "The selection's start (characters); the caret when it is empty."},
        "end": {"type": "integer", "minimum": 0, "description": "The selection's end; default `start`."},
        "clipboard": {"type": "string", "description": "What `${clipboard}` stands for; default empty."}
    }, "required": ["id", "path", "start"], "additionalProperties": false})
}

fn json_of(s: &Snippet) -> Value {
    json!({"id": s.id, "name": s.name, "body": s.body, "abbreviation": s.abbreviation, "in_menu": s.in_menu})
}

/// Every snippet, in order.
fn list(s: &mut Session, _: &Value) -> Result<Value> {
    Ok(json!({"snippets": s.snippets().iter().map(json_of).collect::<Vec<_>>()}))
}

fn name_of(p: &Value) -> Result<String> {
    let name = string(p, "name")?.trim();
    if name.is_empty() {
        return Err("a snippet needs a name".to_owned());
    }
    Ok(name.to_owned())
}

/// Adds a snippet at the end of the list; its id.
fn add(s: &mut Session, p: &Value) -> Result<Value> {
    let name = name_of(p)?;
    let body = string(p, "body")?.to_owned();
    let id = snippets::new_id(&name, s.snippets().iter().map(|x| x.id.as_str()));
    let abbreviation = p.get("abbreviation").and_then(Value::as_str).unwrap_or_default().trim().to_owned();
    let in_menu = p.get("in_menu").and_then(Value::as_bool).unwrap_or(true);
    s.snippets_mut().push(Snippet { id: id.clone(), name, body, abbreviation, in_menu });
    Ok(json!({"id": id}))
}

fn index(s: &Session, p: &Value) -> Result<usize> {
    let id = string(p, "id")?;
    s.snippets().iter().position(|x| x.id == id).ok_or_else(|| format!("there is no snippet `{id}`"))
}

/// Changes what is given of a snippet.
fn edit(s: &mut Session, p: &Value) -> Result<Value> {
    let i = index(s, p)?;
    let name = if p.get("name").is_some() { Some(name_of(p)?) } else { None };
    let list = s.snippets_mut();
    let Some(x) = list.get_mut(i) else { return Err("the snippet went".to_owned()) };
    if let Some(name) = name {
        x.name = name;
    }
    if let Some(body) = p.get("body").and_then(Value::as_str) {
        x.body = body.to_owned();
    }
    if let Some(a) = p.get("abbreviation").and_then(Value::as_str) {
        x.abbreviation = a.trim().to_owned();
    }
    if let Some(m) = p.get("in_menu").and_then(Value::as_bool) {
        x.in_menu = m;
    }
    Ok(json_of(x))
}

fn remove(s: &mut Session, p: &Value) -> Result<Value> {
    let i = index(s, p)?;
    let gone = s.snippets_mut().remove(i);
    Ok(json_of(&gone))
}

fn move_to(s: &mut Session, p: &Value) -> Result<Value> {
    let i = index(s, p)?;
    let to = p.get("to").and_then(Value::as_u64).ok_or("`to` is a place in the list")?;
    let list = s.snippets_mut();
    let x = list.remove(i);
    let to = usize::try_from(to).unwrap_or(usize::MAX).min(list.len());
    list.insert(to, x);
    Ok(json!({"at": to}))
}

/// Inserts a snippet in place of `start..end` of `path`: one edit. Where the caret goes and the
/// fields' places, in characters of the file after the edit.
fn insert(s: &mut Session, p: &Value) -> Result<Value> {
    let i = index(s, p)?;
    let body = s.snippets().get(i).map(|x| x.body.clone()).unwrap_or_default();
    let path = path_param(p, "path")?;
    let text = s.project().text(&path).map_err(|e| e.to_string())?.to_owned();
    let offset = |k: &str| p.get(k).and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok());
    let start = offset("start").ok_or("`start` is a character position")?;
    let end = offset("end").unwrap_or(start);
    let total = text.chars().count();
    if start > end || end > total {
        return Err(format!("{start}..{end} is not inside the file ({total} characters)"));
    }
    let byte = |c: usize| text.char_indices().nth(c).map_or(text.len(), |(b, _)| b);
    let selection = &text[byte(start)..byte(end)];
    let line_start = text[..byte(start)].rfind('\n').map_or(0, |i| i + 1);
    let indent: String = text[line_start..].chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    let clipboard = p.get("clipboard").and_then(Value::as_str).unwrap_or_default();
    let x = snippets::expand(&body, selection, clipboard, &indent);
    let tx = Transaction::new(vec![Change { start, end, text: x.text.clone() }]).map_err(|e| e.to_string())?;
    s.apply_edit(&path, &tx, Origin::Local)?;
    let fields: Vec<Value> = x
        .fields
        .iter()
        .map(|(n, places)| json!({"number": n, "places": places.iter().map(|r| json!({"start": start + r.start, "end": start + r.end})).collect::<Vec<_>>()}))
        .collect();
    Ok(json!({"start": start, "end": start + x.text.chars().count(), "caret": start + x.caret, "fields": fields, "revision": s.revision}))
}
