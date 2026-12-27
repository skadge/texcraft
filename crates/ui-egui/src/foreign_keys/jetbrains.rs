//! A custom keymap of a JetBrains IDE: the XML file in the `keymaps` folder of its settings.
//!
//! - <https://www.jetbrains.com/help/idea/configuring-keyboard-and-mouse-shortcuts.html>: where
//!   the files are, and that one holds only its differences from its parent keymap.
//! - <https://plugins.jetbrains.com/docs/intellij/plugin-configuration-file.html>: the
//!   `keyboard-shortcut` element, `first-keystroke` and `second-keystroke`, `mouse-shortcut`.
//! - <https://docs.oracle.com/en/java/javase/21/docs/api/java.desktop/javax/swing/KeyStroke.html>:
//!   how a keystroke is written (`control alt DELETE`, the names of `KeyEvent`'s `VK_` constants).
//! - Files users published of their own settings, for the whole of a file (`keymap`, `action`, an
//!   action left empty): for one, `keymaps/norswap_win.xml` of
//!   <https://github.com/norswap/intellij-settings>.

use craft_keymap::Key;
use craft_xml::{Doctype, Event, Limits, Options};

use super::{Does, File, Format, Held, Keyboard, Lines, MAX_ROWS, ReadError, Reader, Row, Unusable, cut};

/// `keymap`, `action`, `keyboard-shortcut`: nothing in a keymap is deeper.
const MAX_DEPTH: usize = 16;

/// An action's shortcut, before the file's keyboard is known.
enum Stroke {
    Keys(Option<String>, bool),
    Mouse,
}

struct Action {
    id: String,
    line: usize,
    strokes: Vec<Stroke>,
}

pub(super) fn read(text: &str, reader: &Reader) -> Result<File, ReadError> {
    let limits = Limits { max_depth: MAX_DEPTH, max_attrs: 64, ..Limits::DEFAULT };
    let options = Options { limits, doctype: Doctype::Reject, strict: true, ..Options::default() };
    let mut events = options.events(text.as_bytes());
    let mut lines = Lines::new(text);
    let mut root: Option<Vec<(String, String)>> = None;
    let mut actions: Vec<Action> = Vec::new();
    let (mut depth, mut rows, mut truncated, mut kept) = (0_usize, 0_usize, 0_usize, false);
    loop {
        let event = match events.next() {
            Ok(Some(event)) => event,
            Ok(None) => break,
            // Another kind of XML, or none, is not a broken keymap.
            Err(e) if root.is_some() => return Err(ReadError::Malformed(Format::JetBrains, e.to_string())),
            Err(_) => return Err(ReadError::Unknown),
        };
        match event {
            Event::Start { name, attrs } => {
                depth += 1;
                let attr = |attrs: &[(String, String)], wanted: &str| {
                    attrs.iter().find(|(n, _)| n == wanted).map(|(_, v)| v.trim().to_owned()).filter(|v| !v.is_empty())
                };
                match (depth, name.as_str()) {
                    (1, "keymap") => root = Some(attrs),
                    (1, _) => return Err(ReadError::Unknown),
                    (2, "action") => {
                        kept = rows < MAX_ROWS;
                        if kept {
                            rows += 1;
                            let line = lines.of(events.span().start);
                            actions.push(Action { id: attr(&attrs, "id").unwrap_or_default(), line, strokes: Vec::new() });
                        } else {
                            truncated += 1;
                        }
                    }
                    (3, shortcut) if kept => {
                        let stroke = match shortcut {
                            "keyboard-shortcut" => Stroke::Keys(attr(&attrs, "first-keystroke"), attr(&attrs, "second-keystroke").is_some()),
                            "mouse-shortcut" | "keyboard-gesture-shortcut" => Stroke::Mouse,
                            _ => Stroke::Keys(None, false),
                        };
                        if rows < MAX_ROWS {
                            rows += 1;
                            if let Some(action) = actions.last_mut() {
                                action.strokes.push(stroke);
                            }
                        } else {
                            truncated += 1;
                        }
                    }
                    _ => {}
                }
            }
            Event::End { .. } => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    let Some(root) = root else { return Err(ReadError::Unknown) };
    let attr = |wanted: &str| root.iter().find(|(n, _)| n == wanted).map(|(_, v)| cut(v.trim())).filter(|v| !v.is_empty());
    let (name, parent) = (attr("name"), attr("parent"));
    let told = parent.as_deref().and_then(keyboard_named).or_else(|| name.as_deref().and_then(keyboard_named));
    let (mut keyboard, keyboard_known) = reader.keyboard(told);
    // A keymap based on another of the user's own does not say: more Command than Ctrl is a Mac's.
    if !keyboard_known && reader.keyboard.is_none() && with(&actions, "meta") > with(&actions, "ctrl") + with(&actions, "control") {
        keyboard = Keyboard::Mac;
    }
    let rows = actions.into_iter().flat_map(|a| action_rows(a, keyboard, reader)).collect();
    Ok(File { format: Format::JetBrains, name, parent, keyboard, keyboard_known, rows, truncated })
}

/// How many of the shortcuts hold `modifier`.
fn with(actions: &[Action], modifier: &str) -> usize {
    let holds = |s: &&Stroke| matches!(s, Stroke::Keys(Some(keys), _) if keys.split_whitespace().any(|w| w.eq_ignore_ascii_case(modifier)));
    actions.iter().flat_map(|a| &a.strokes).filter(holds).count()
}

/// The keyboard a keymap's name tells: the predefined ones for the Mac say so.
fn keyboard_named(name: &str) -> Option<Keyboard> {
    let name = name.to_lowercase();
    if ["mac os", "macos", "osx", "os x"].iter().any(|m| name.contains(m)) {
        Some(Keyboard::Mac)
    } else if name == "$default" || ["windows", "default for xwin", "default for gnome", "default for kde"].iter().any(|p| name.contains(p)) {
        Some(Keyboard::Pc)
    } else {
        None
    }
}

fn action_rows(action: Action, keyboard: Keyboard, reader: &Reader) -> Vec<Row> {
    let row = |keys: String, does: Does| Row { action: cut(&action.id), keys, line: action.line, does, when: None, args: false };
    if action.id.is_empty() {
        return vec![row(String::new(), Does::Unreadable)];
    }
    if action.strokes.is_empty() {
        return vec![row(String::new(), Does::Clear)];
    }
    let one = |stroke: &Stroke| match stroke {
        Stroke::Mouse => row(String::new(), Does::Set(Err(Unusable::Mouse))),
        Stroke::Keys(None, _) => row(String::new(), Does::Unreadable),
        Stroke::Keys(Some(keys), true) => row(cut(keys), Does::Set(Err(Unusable::Sequence))),
        Stroke::Keys(Some(keys), false) => row(cut(keys), Does::Set(press(keys, keyboard, reader))),
    };
    action.strokes.iter().map(one).collect()
}

fn press(text: &str, keyboard: Keyboard, reader: &Reader) -> Result<craft_keymap::Chord, Unusable> {
    let mut held = Held::default();
    let mut words: Vec<&str> = text.split_whitespace().collect();
    let name = words.pop().unwrap_or_default();
    for word in words {
        match word.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => held.ctrl = true,
            "shift" => held.shift = true,
            "alt" => held.alt = true,
            "meta" => held.meta = true,
            "pressed" => {}
            _ => return Err(Unusable::Key(cut(word))),
        }
    }
    let key = key(name).ok_or_else(|| Unusable::Key(cut(name)))?;
    reader.chord(keyboard, held, key)
}

/// The key of a `VK_` name. The numeric keypad's keys are the main ones for craft-keymap.
fn key(name: &str) -> Option<Key> {
    let name = name.to_ascii_uppercase();
    let digit = name.strip_prefix("NUMPAD").unwrap_or(&name);
    if digit.len() == 1 && digit.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Key::parse(digit);
    }
    if name.strip_prefix('F').is_some_and(|n| n.parse::<u8>().is_ok()) {
        return Key::parse(&name);
    }
    Some(match name.as_str() {
        "ENTER" => Key::Enter,
        "ESCAPE" => Key::Escape,
        "SPACE" => Key::Space,
        "TAB" => Key::Tab,
        "BACK_SPACE" => Key::Backspace,
        "INSERT" => Key::Insert,
        "DELETE" => Key::Delete,
        "HOME" => Key::Home,
        "END" => Key::End,
        "PAGE_UP" => Key::PageUp,
        "PAGE_DOWN" => Key::PageDown,
        "UP" | "KP_UP" => Key::Up,
        "DOWN" | "KP_DOWN" => Key::Down,
        "LEFT" | "KP_LEFT" => Key::Left,
        "RIGHT" | "KP_RIGHT" => Key::Right,
        "MINUS" | "SUBTRACT" => Key::Minus,
        "EQUALS" => Key::Equals,
        "PLUS" | "ADD" => Key::Plus,
        "OPEN_BRACKET" => Key::OpenBracket,
        "CLOSE_BRACKET" => Key::CloseBracket,
        "BACK_SLASH" => Key::Backslash,
        "SLASH" | "DIVIDE" => Key::Slash,
        "SEMICOLON" => Key::Semicolon,
        "COLON" => Key::Colon,
        "QUOTE" => Key::Quote,
        "BACK_QUOTE" => Key::Backtick,
        "COMMA" => Key::Comma,
        "PERIOD" | "DECIMAL" => Key::Period,
        "EXCLAMATION_MARK" => Key::Exclamationmark,
        _ => return None,
    })
}
