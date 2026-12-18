//! The project's own settings (#206, [`crate::project_settings`]): reading and changing them, and
//! going back to the user's.

use serde_json::{Value, json};

use super::{CommandSpec, always, no_params};
use crate::project_settings::{FILE, KEYS};
use crate::{Result, Session};

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "project.settings",
            label: "Change Project Settings",
            menu: &[],
            shortcut: None,
            params: schema,
            enabled: always,
            run: settings,
            changes: true,
        },
        CommandSpec {
            id: "project.reset_settings",
            label: "Reset Project Settings",
            menu: &[],
            shortcut: None,
            params: no_params,
            enabled: has_some,
            run: reset,
            changes: true,
        },
    ]
}

fn schema() -> Value {
    let properties: serde_json::Map<String, Value> =
        KEYS.iter().map(|k| (k.name.to_owned(), json!({"description": format!("{} `null` goes back to the user's setting.", k.about)}))).collect();
    json!({"type": "object", "description": format!("The open project's own settings, kept with this copy of it only, in {FILE} of its folder (in the browser, with the project in the browser's storage; for a project not saved yet, in the session until it is): not a file of the project, so they are not in its versions, sync or zips and not shared with collaborators. Each given is set and kept at once (`null` takes it out, and the user's own setting applies again). Gives each setting: `project`, the project's value (`null`: none, the user's applies); `used`, the value in use; `user`, the user's own (for main: the document TeXCraft finds by itself); `kept`, where they are kept (`folder`, `library` or `session`); and the file's `problems`. The editor's settings (indent, indent_width, reflow_width) are the window's: `used` and `user` are left to it."),
        "properties": properties, "additionalProperties": false})
}

/// Sets the settings given, then says what they all are.
fn settings(s: &mut Session, p: &Value) -> Result<Value> {
    let given = p.as_object().cloned().unwrap_or_default();
    for (name, value) in &given {
        s.set_project_setting(name, Some(value).filter(|v| !v.is_null()))?;
    }
    Ok(s.project_settings_info())
}

fn has_some(s: &Session) -> Result<()> {
    if s.project_settings().values().is_empty() { Err("The project has no settings of its own.".to_owned()) } else { Ok(()) }
}

fn reset(s: &mut Session, _: &Value) -> Result<Value> {
    s.reset_project_settings()?;
    Ok(s.project_settings_info())
}
