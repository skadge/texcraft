//! The shortcuts exported from Kile's shortcut settings (`.shortcuts`): a `[Shortcuts]` section with
//! a line for each command, `name=keys`, changed or not. The format was observed in an export the
//! maintainer made on 27 December 2026; Kile's source, which is GPL, was not read.
//!
//! `none` is no shortcut, `; ` separates alternatives and `, ` the presses of one shortcut. Keys are
//! written as TeXstudio's are, and brackets in a name as `\x5b` and `\x5d`.

use super::{Does, File, Format, MAX_ROWS, Reader, Row, cut, texstudio};

const SECTION: &str = "[Shortcuts]";

/// Whether `text` is such an export. Other programs may write the same section: only a LaTeX
/// editor's has commands that insert a `tag_`.
pub(super) fn is(text: &str) -> bool {
    text.lines().any(|l| l.trim() == SECTION) && text.lines().any(|l| l.starts_with("tag_"))
}

pub(super) fn read(text: &str, reader: &Reader) -> File {
    let (keyboard, keyboard_known) = reader.keyboard(None);
    let mut rows = Vec::new();
    let mut truncated = 0;
    let mut inside = false;
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line == SECTION;
            continue;
        }
        let Some((name, keys)) = line.split_once('=').filter(|_| inside) else { continue };
        let action = cut(&name.replace("\\x5b", "[").replace("\\x5d", "]"));
        let mut row = |keys: &str, does: Does| {
            if rows.len() >= MAX_ROWS {
                truncated += 1;
            } else {
                rows.push(Row { action: action.clone(), keys: cut(keys), line: n + 1, does, when: None, args: false });
            }
        };
        if keys == "none" || keys.is_empty() {
            row("", Does::Clear);
            continue;
        }
        for one in keys.split("; ") {
            row(one, Does::Set(texstudio::press(one, keyboard, reader)));
        }
    }
    File { format: Format::Kile, name: None, parent: None, keyboard, keyboard_known, rows, truncated }
}
