//! The shortcuts in TeXstudio's settings, `texstudio.ini`, or in a profile saved from them
//! (`.txsprofile`). From public documentation and users' own files only; TeXstudio's source, which
//! is GPL, was not read.
//!
//! - <https://texstudio-org.github.io/configuration.html>: the file and its folder, an action's
//!   current and additional shortcuts, sequences of keys.
//! - <https://tex.stackexchange.com/questions/497302> and
//!   <https://tex.stackexchange.com/questions/439706>: users showing the lines of their own file,
//!   `keysetting\1\id=main/latex/environment/center~0` and `keysetting\1\key=Ctrl+Shift+C`. The
//!   number after `~` tells the current shortcut from the additional one.
//! - <https://doc.qt.io/qt-6/qsettings.html#Format-enum>: how such a file quotes and escapes.
//! - <https://doc.qt.io/qt-6/qkeysequence.html>: how shortcuts are written, and that on a Mac
//!   `Ctrl` is Command and `Meta` is Control.

use std::collections::BTreeMap;

use craft_keymap::Key;

use super::{Does, File, Format, Held, Keyboard, MAX_ROWS, ReadError, Reader, Row, Unusable, cut};

const PREFIX: &str = "keysetting\\";

/// Whether `text` has TeXstudio's shortcuts.
pub(super) fn is(text: &str) -> bool {
    text.lines().any(|l| l.starts_with(PREFIX))
}

#[derive(Default)]
struct Entry {
    id: Option<String>,
    key: Option<String>,
    line: usize,
}

pub(super) fn read(text: &str, reader: &Reader) -> Result<File, ReadError> {
    let mut entries: BTreeMap<u32, Entry> = BTreeMap::new();
    let mut truncated = 0;
    for (n, line) in text.lines().enumerate() {
        let Some((name, value)) = line.strip_prefix(PREFIX).and_then(|l| l.split_once('=')) else { continue };
        // `keysetting\size=12` counts them.
        let Some((number, field)) = name.split_once('\\') else { continue };
        let Ok(number) = number.parse::<u32>() else { continue };
        if entries.len() >= MAX_ROWS && !entries.contains_key(&number) {
            truncated += usize::from(field == "id");
            continue;
        }
        let entry = entries.entry(number).or_default();
        match field {
            "id" => (entry.id, entry.line) = (Some(unescape(value)), n + 1),
            "key" => entry.key = Some(unescape(value)),
            _ => {}
        }
    }
    let (keyboard, keyboard_known) = reader.keyboard(None);
    let rows = entries
        .into_values()
        .map(|e| {
            let id = e.id.unwrap_or_default();
            let action = id.rsplit_once('~').filter(|(_, n)| n.parse::<u8>().is_ok()).map_or(id.as_str(), |(action, _)| action);
            let does = match e.key.as_deref().map(str::trim) {
                _ if action.is_empty() => Does::Unreadable,
                None => Does::Unreadable,
                Some("") => Does::Clear,
                Some(key) => Does::Set(press(key, keyboard, reader)),
            };
            Row { action: cut(action), keys: cut(&e.key.unwrap_or_default()), line: e.line, does, when: None, args: false }
        })
        .collect();
    Ok(File { format: Format::TexStudio, name: None, parent: None, keyboard, keyboard_known, rows, truncated })
}

/// A value without its quotes and backslash escapes.
fn unescape(value: &str) -> String {
    let value = value.trim();
    let inner = value.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(value);
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('x') => {
                let mut code = 0_u32;
                let mut digits = 0;
                while let Some(d) = chars.peek().and_then(|c| c.to_digit(16)).filter(|_| digits < 6) {
                    code = code * 16 + d;
                    digits += 1;
                    chars.next();
                }
                out.push(char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER));
            }
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// Reads a shortcut as Qt writes them, for this keyboard.
pub(super) fn press(text: &str, keyboard: Keyboard, reader: &Reader) -> Result<craft_keymap::Chord, Unusable> {
    // `Ctrl++` and `Ctrl+,` end with their key; `Ctrl+K, L` is two presses.
    let (mods, name) = match text.strip_suffix('+') {
        Some(rest) => (rest.strip_suffix('+').unwrap_or(rest), "+"),
        None => text.rsplit_once('+').unwrap_or(("", text)),
    };
    if name.chars().count() > 1 && name.contains(',') || mods.contains(',') {
        return Err(Unusable::Sequence);
    }
    let (mut held, mut control) = (Held::default(), false);
    for word in mods.split('+').filter(|w| !w.is_empty()) {
        match word.to_ascii_lowercase().as_str() {
            "ctrl" => control = true,
            "shift" => held.shift = true,
            "alt" => held.alt = true,
            "meta" => held.meta = true,
            _ => return Err(Unusable::Key(cut(word))),
        }
    }
    if keyboard == Keyboard::Mac {
        // Qt names the two the other way round there.
        (held.ctrl, held.meta) = (held.meta, control);
    } else {
        held.ctrl = control;
    }
    let key = key(name).ok_or_else(|| Unusable::Key(cut(name)))?;
    reader.chord(keyboard, held, key)
}

fn key(name: &str) -> Option<Key> {
    if name.eq_ignore_ascii_case("PgDown") { Some(Key::PageDown) } else { Key::parse(name) }
}
