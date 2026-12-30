//! The project's search folders (#111): folders builds also look in for packages, classes, themes
//! and other files, kept in its `latexmkrc` (`texcraft_compile::search`).

use serde_json::{Value, json};

use texcraft_compile::search::Kind;

use super::CommandSpec;
use crate::{Result, Session};

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "build.search_folders",
            label: "Search Folders",
            menu: &[],
            shortcut: None,
            params: super::no_params,
            enabled: has_main,
            run: |s, _| s.search_folders_info(),
            changes: false,
        },
        CommandSpec {
            id: "build.add_search_folder",
            label: "Add Search Folder",
            menu: &[],
            shortcut: None,
            params: folder_schema,
            enabled: has_main,
            run: add,
            changes: true,
        },
        CommandSpec {
            id: "build.remove_search_folder",
            label: "Remove Search Folder",
            menu: &[],
            shortcut: None,
            params: folder_schema,
            enabled: has_main,
            run: remove,
            changes: true,
        },
    ]
}

fn folder_schema() -> Value {
    json!({"type": "object", "properties": {
        "folder": {"type": "string", "description": "A folder of the project, as its path from the project's top folder (`style`; an empty string for the top folder itself, which is searched without its subfolders). Builds then also look in it and its subfolders for packages, classes, themes and other files; it is kept in the project's latexmkrc, next to the main document, as ensure_path('TEXINPUTS', './style//'), which latexmk and Overleaf read too."},
        "for": {"enum": ["files", "fonts"], "description": "What the folder is searched for: packages, classes and other files (the default), or fonts, kept as ensure_path('TEXFONTS', './style/fonts//')."}
    }, "required": ["folder"], "additionalProperties": false})
}

fn has_main(s: &Session) -> Result<()> {
    if s.project.main().is_some() { Ok(()) } else { Err("The project has no main document: its search folders are kept beside it.".to_owned()) }
}

fn folder(p: &Value) -> Result<&str> {
    p.get("folder").and_then(Value::as_str).ok_or_else(|| "the parameter `folder` (a string) is missing".to_owned())
}

fn kind(p: &Value) -> Result<Kind> {
    match p.get("for").and_then(Value::as_str) {
        None | Some("files") => Ok(Kind::Files),
        Some("fonts") => Ok(Kind::Fonts),
        Some(other) => Err(format!("for: say \"files\" or \"fonts\", not {other:?}.")),
    }
}

fn add(s: &mut Session, p: &Value) -> Result<Value> {
    let added = s.add_search_folder(folder(p)?, kind(p)?)?;
    let mut info = s.search_folders_info()?;
    info["added"] = json!(added);
    Ok(info)
}

fn remove(s: &mut Session, p: &Value) -> Result<Value> {
    s.remove_search_folder(folder(p)?, kind(p)?)?;
    s.search_folders_info()
}
