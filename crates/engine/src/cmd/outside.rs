//! Files changed outside TeXCraft (docs/design/outside-changes.md): looking at the project's
//! folder for them, and settling a file changed both here and there.

use serde_json::{Value, json};

use super::CommandSpec;
use crate::{Result, Session};

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "project.check_outside",
            label: "Look for Changes Made Outside TeXCraft",
            menu: &[],
            shortcut: None,
            params: super::no_params,
            enabled: has_folder,
            run: check,
            changes: true,
        },
        CommandSpec {
            id: "file.resolve_outside",
            label: "Choose What to Keep of a File Changed Outside TeXCraft",
            menu: &[],
            shortcut: None,
            params: resolve_schema,
            enabled: has_folder,
            run: resolve,
            changes: true,
        },
    ]
}

fn resolve_schema() -> Value {
    json!({"type": "object", "properties": {
        "path": {"type": "string", "description": "A file in conflict: changed in TeXCraft and outside it in ways that do not merge (`project.check_outside`'s `in_conflict`)."},
        "keep": {"type": "string", "enum": ["mine", "theirs", "both"], "description": "`mine`: the session's text, saved over the folder's; `theirs`: the folder's file (deleted when it was deleted there); `both`: each passage in conflict with both texts between git's markers, to edit. A version of the project holds the side not kept."}
    }, "required": ["path", "keep"], "additionalProperties": false})
}

/// The project is in a folder on this computer.
fn has_folder(s: &Session) -> Result<()> {
    if s.library.is_some() || cfg!(target_arch = "wasm32") {
        return Err("Projects in the browser are kept by TeXCraft alone: nothing changes them outside it.".to_owned());
    }
    if s.dir.is_some() { Ok(()) } else { Err("The project has no folder yet.".to_owned()) }
}

#[cfg(not(target_arch = "wasm32"))]
fn names(paths: &[texcraft_project::ProjectPath]) -> Value {
    json!(paths.iter().map(|p| p.as_str()).collect::<Vec<_>>())
}

#[cfg(not(target_arch = "wasm32"))]
fn check(s: &mut Session, _: &Value) -> Result<Value> {
    let r = s.check_outside()?;
    let in_conflict: Vec<&str> = s.disk.conflicts().map(|p| p.as_str()).collect();
    Ok(json!({
        "reloaded": names(&r.reloaded),
        "merged": names(&r.merged),
        "conflicts": names(&r.conflicts),
        "added": names(&r.added),
        "deleted": names(&r.deleted),
        "settling": names(&r.settling),
        "versions": r.versions,
        "problems": r.problems,
        "in_conflict": in_conflict,
    }))
}

#[cfg(not(target_arch = "wasm32"))]
fn resolve(s: &mut Session, p: &Value) -> Result<Value> {
    use crate::outside::Keep;
    let path = texcraft_project::ProjectPath::new(super::string(p, "path")?).map_err(|e| e.to_string())?;
    let keep = match super::string(p, "keep")? {
        "mine" => Keep::Mine,
        "theirs" => Keep::Theirs,
        "both" => Keep::Both,
        other => return Err(format!("`keep` is `mine`, `theirs` or `both`, not `{other}`")),
    };
    s.resolve_outside(&path, keep)
}

#[cfg(target_arch = "wasm32")]
fn check(_: &mut Session, _: &Value) -> Result<Value> {
    Err("Projects in the browser are not stored in folders.".to_owned())
}

#[cfg(target_arch = "wasm32")]
fn resolve(_: &mut Session, _: &Value) -> Result<Value> {
    Err("Projects in the browser are not stored in folders.".to_owned())
}
