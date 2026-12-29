//! The collaborators' list (#272): the people worked with, by their user names on the forges
//! (`live::collaborators`).

use serde_json::{Value, json};

use super::CommandSpec;
use crate::{Result, Session};

pub(super) fn specs() -> Vec<CommandSpec> {
    fn spec(id: &'static str, label: &'static str, params: fn() -> Value, run: super::Run) -> CommandSpec {
        CommandSpec { id, label, menu: &[], shortcut: None, params, enabled: |_| Ok(()), run, changes: false }
    }
    vec![
        spec("collaborators.list", "List Collaborators", list_schema, |s, p| Ok(s.collaborators_info(text(p, "search")))),
        spec("collaborators.save", "Save Collaborator", save_schema, save),
        spec("collaborators.look_up", "Look Up Collaborator", handle_schema, super::profiles::look_up),
        spec("collaborators.remove", "Remove Collaborator", handle_schema, remove),
    ]
}

fn list_schema() -> Value {
    json!({"type": "object", "properties": {
        "search": {"type": "string", "description": "Only those whose name or a user name of theirs has these letters."}
    }, "additionalProperties": false})
}

fn handle() -> Value {
    json!({
        "forge": {"type": "string", "description": "The forge's host: `github.com`, `gitlab.com`, `git.example.org`."},
        "user": {"type": "string", "description": "Their user name there."}
    })
}

fn save_schema() -> Value {
    let mut properties = handle();
    properties["name"] = json!({"type": "string", "description": "Their name; default the one known. It is the person's, on all their user names."});
    properties["same_as"] = json!({"type": "object", "properties": handle(), "required": ["forge", "user"], "additionalProperties": false,
        "description": "Another user name of the same person, already in the list: the two are then one person's."});
    json!({"type": "object", "properties": properties, "required": ["forge", "user"], "additionalProperties": false})
}

fn handle_schema() -> Value {
    json!({"type": "object", "properties": handle(), "required": ["forge", "user"], "additionalProperties": false})
}

fn text<'a>(p: &'a Value, key: &str) -> Option<&'a str> {
    p.get(key).and_then(Value::as_str)
}

pub(super) fn named(p: &Value) -> Result<(&str, &str)> {
    let get = |key| text(p, key).ok_or_else(|| format!("the parameter `{key}` (a string) is missing"));
    Ok((get("forge")?, get("user")?))
}

fn save(s: &mut Session, p: &Value) -> Result<Value> {
    let (forge, user) = named(p)?;
    let same_as = p.get("same_as").map(named).transpose()?;
    s.save_collaborator(forge, user, text(p, "name"), same_as)?;
    Ok(s.collaborators_info(None))
}

fn remove(s: &mut Session, p: &Value) -> Result<Value> {
    let (forge, user) = named(p)?;
    let removed = s.forget_collaborator(forge, user)?;
    let mut info = s.collaborators_info(None);
    info["removed"] = json!(removed);
    Ok(info)
}
