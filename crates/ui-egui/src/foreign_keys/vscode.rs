//! Visual Studio Code's `keybindings.json`, as its documentation describes it:
//!
//! - <https://code.visualstudio.com/docs/configure/keybindings>: a list of
//!   `{key, command, when, args}` holding only the user's changes, later rules first; `-command`
//!   removes a rule and an empty `command` switches a key off; the modifiers (`ctrl`, `shift`,
//!   `alt`, and `cmd`, `win` or `meta` by system), the names of the keys, scan codes in brackets
//!   and two presses in a row (`ctrl+k ctrl+w`).
//!
//! The file is JSON with comments and trailing commas (craft-jsonc).

use craft_jsonc::{Node, NodeKind};
use craft_keymap::Key;
use serde_json::Value;

use super::{Does, File, Format, Held, Keyboard, Lines, MAX_BYTES, MAX_ROWS, ReadError, Reader, Row, Unusable, cut};

/// craft-jsonc reads documents that are objects: the list is read as this one member of one.
const BEFORE: &str = "{\"list\":";

pub(super) fn read(text: &str, reader: &Reader) -> Result<File, ReadError> {
    let whole = format!("{BEFORE}{text}\n}}");
    let list_first = first_char(text) == Some('[');
    let doc = craft_jsonc::parse_bounded(&whole, false, MAX_BYTES + BEFORE.len() + 2)
        .map_err(|e| if list_first && !ini_section(text) { ReadError::Malformed(Format::VsCode, e) } else { ReadError::Unknown })?;
    let Some(Node { kind: NodeKind::Object { members, .. }, .. }) = &doc.root else { return Err(ReadError::Unknown) };
    let [member] = members.as_slice() else { return Err(ReadError::Unknown) };
    let NodeKind::Array(items) = &member.value.kind else { return Err(ReadError::Unknown) };
    // A list of something else is no list of shortcuts.
    if !items.is_empty() && !items.iter().any(|n| field(n, "key").is_some() || field(n, "command").is_some()) {
        return Err(ReadError::Unknown);
    }

    let keys_of = |n: &Node| field(n, "key").as_ref().and_then(Value::as_str).map(str::to_ascii_lowercase);
    let names = |word: &str| items.iter().filter_map(keys_of).any(|k| k.split([' ', '+']).any(|part| part == word));
    let told = if names("cmd") {
        Some(Keyboard::Mac)
    } else if names("win") || names("meta") {
        Some(Keyboard::Pc)
    } else {
        None
    };
    let (keyboard, keyboard_known) = reader.keyboard(told);

    let mut lines = Lines::new(&whole);
    let rows = items.iter().take(MAX_ROWS).map(|n| row(n, lines.of(n.start), keyboard, reader)).collect();
    Ok(File { format: Format::VsCode, name: None, parent: None, keyboard, keyboard_known, rows, truncated: items.len().saturating_sub(MAX_ROWS) })
}

/// The first character that is not in a comment or blank.
fn first_char(text: &str) -> Option<char> {
    let mut rest = text.trim_start();
    loop {
        if let Some(comment) = rest.strip_prefix("//") {
            rest = comment.split_once('\n')?.1.trim_start();
        } else if let Some(comment) = rest.strip_prefix("/*") {
            rest = comment.split_once("*/")?.1.trim_start();
        } else {
            return rest.chars().next();
        }
    }
}

/// Whether the text starts as an INI file does (`[General]`), which is no broken list.
fn ini_section(text: &str) -> bool {
    let line = text.trim_start().lines().next().unwrap_or_default().trim_end();
    line.strip_prefix('[')
        .and_then(|l| l.strip_suffix(']'))
        .is_some_and(|name| !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-' | '%')))
}

fn field(node: &Node, name: &str) -> Option<Value> {
    match &node.kind {
        NodeKind::Object { members, .. } => members.iter().rev().find(|m| m.key == name).map(|m| m.value.to_value()),
        _ => None,
    }
}

fn row(node: &Node, line: usize, keyboard: Keyboard, reader: &Reader) -> Row {
    let text = |name: &str| field(node, name).as_ref().and_then(Value::as_str).map(str::to_owned);
    let (key, command) = (text("key"), text("command"));
    let does = match (&key, command.as_deref()) {
        (Some(_), Some("")) => Does::Disable,
        (Some(k), Some(c)) if c.starts_with('-') => Does::Remove(press(k, keyboard, reader)),
        (Some(k), Some(_)) => Does::Set(press(k, keyboard, reader)),
        _ => Does::Unreadable,
    };
    let command = command.unwrap_or_default();
    Row {
        action: cut(command.strip_prefix('-').unwrap_or(&command)),
        keys: cut(&key.unwrap_or_default()),
        line,
        does,
        when: text("when").map(|w| w.trim().to_owned()).filter(|w| !w.is_empty()),
        args: field(node, "args").is_some_and(|a| !a.is_null()),
    }
}

fn press(text: &str, keyboard: Keyboard, reader: &Reader) -> Result<craft_keymap::Chord, Unusable> {
    let mut presses = text.split_whitespace();
    let (Some(press), None) = (presses.next(), presses.next()) else {
        return Err(if text.trim().is_empty() { Unusable::Key(String::new()) } else { Unusable::Sequence });
    };
    let mut held = Held::default();
    let mut parts: Vec<&str> = press.split('+').collect();
    let name = parts.pop().unwrap_or_default();
    for part in parts {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" => held.ctrl = true,
            "shift" => held.shift = true,
            "alt" => held.alt = true,
            "cmd" | "win" | "meta" => held.meta = true,
            _ => return Err(Unusable::Key(cut(part))),
        }
    }
    let key = key(name).ok_or_else(|| Unusable::Key(cut(name)))?;
    reader.chord(keyboard, held, key)
}

/// The key `name` types. The numeric keypad's keys are the main ones for craft-keymap.
fn key(name: &str) -> Option<Key> {
    if let Some(code) = name.strip_prefix('[').and_then(|n| n.strip_suffix(']')).filter(|c| !c.is_empty()) {
        if let Some(digit) = code.strip_prefix("Numpad").filter(|d| d.len() == 1) {
            return digit.parse::<u8>().ok().and_then(|_| Key::parse(digit));
        }
        return Key::ALL.iter().copied().find(|k| k.code_name() == code);
    }
    let name = name.to_ascii_lowercase();
    if let Some(pad) = name.strip_prefix("numpad") {
        return match pad.strip_prefix('_') {
            Some("add") => Some(Key::Plus),
            Some("subtract") => Some(Key::Minus),
            Some("decimal") => Some(Key::Period),
            Some("divide") => Some(Key::Slash),
            None if pad.len() == 1 && pad.chars().all(|c| c.is_ascii_digit()) => Key::parse(pad),
            _ => None,
        };
    }
    let documented = matches!(
        name.as_str(),
        "left"
            | "up"
            | "right"
            | "down"
            | "pageup"
            | "pagedown"
            | "end"
            | "home"
            | "tab"
            | "enter"
            | "escape"
            | "space"
            | "backspace"
            | "insert"
            | "delete"
    ) || name.chars().count() == 1
        || name.strip_prefix('f').is_some_and(|n| n.parse::<u8>().is_ok());
    if documented { Key::parse(&name) } else { None }
}
