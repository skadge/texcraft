//! Keeping the document's packages with the project (#273, [`crate::keep_packages`]).

use serde_json::{Value, json};

use super::CommandSpec;
use crate::{Result, Session};

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: "build.keep_packages",
        label: "Keep Packages with the Project",
        menu: &["Build"],
        shortcut: None,
        params: schema,
        enabled: |s| s.can_keep_packages(),
        run,
        changes: true,
    }]
}

fn schema() -> Value {
    json!({"type": "object", "properties": {
        "update": {"type": "boolean", "description": "For the packages kept already: replace them with the current ones (true, the default), or leave them as they are and only add those the document uses since (false)."}
    }, "additionalProperties": false})
}

/// Copies the classes and packages the last build read into the project's `packages` folder,
/// which builds then look in before TeX Live. The LaTeX kernel and the fonts stay TeX Live's.
/// Returns the files `added` and `updated`, how many are `unchanged`, and those `left` as they
/// are because no current version of them was found.
fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let update = match p.get("update") {
        None => true,
        Some(v) => v.as_bool().ok_or("`update` must be a boolean")?,
    };
    s.keep_packages(update)
}
