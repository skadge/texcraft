//! Reads the shortcut files other editors keep or export for their users: the user's own file, never
//! one from an editor's install. Where each format is known from is in its reader's module.
//!
//! This module knows craft-keymap's chords and nothing of TeXCraft, so it can move to craft-libs
//! beside craft-keymap's own import (`craft_keymap::plan`), which takes what it reads.

mod jetbrains;
mod kile;
mod texstudio;
mod vscode;

use craft_keymap::{Chord, Key, Mods, Platform};

/// The largest file read: a user's shortcuts are a few tens of kilobytes, and a whole TeXstudio
/// settings file a few hundred.
pub const MAX_BYTES: usize = 4 << 20;
/// Most rows read; the rest are counted in [`File::truncated`].
pub const MAX_ROWS: usize = 10_000;
/// Longest action id or key text kept, in characters.
const MAX_TEXT: usize = 200;

/// The kinds of file read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    VsCode,
    JetBrains,
    TexStudio,
    Kile,
}

/// The keyboard a file was written for, which says what its modifiers are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keyboard {
    Mac,
    Pc,
}

impl Keyboard {
    /// The keyboard of the computer the app runs on.
    pub fn of(platform: Platform) -> Self {
        if platform == Platform::Mac { Keyboard::Mac } else { Keyboard::Pc }
    }
}

/// Why a file is not read at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadError {
    TooLarge,
    NotText,
    /// No format this module reads.
    Unknown,
    /// The format is known, and the file breaks its rules; the parser's words.
    Malformed(Format, String),
}

/// Why one shortcut cannot be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unusable {
    /// Several key presses in a row.
    Sequence,
    /// A mouse button or a gesture.
    Mouse,
    /// A key or a modifier this keyboard, or craft-keymap, does not have.
    Key(String),
}

/// What a row does.
#[derive(Debug, Clone, PartialEq)]
pub enum Does {
    /// Gives the action a shortcut.
    Set(Result<Chord, Unusable>),
    /// Takes one shortcut from the action.
    Remove(Result<Chord, Unusable>),
    /// Leaves the action without the shortcut it had, which the file does not name.
    Clear,
    /// Switches a key off for every action.
    Disable,
    /// Something the format does not document.
    Unreadable,
}

/// One shortcut of the file.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// The action's id in the editor; empty when the row has none.
    pub action: String,
    /// The keys as the file writes them.
    pub keys: String,
    /// From 1.
    pub line: usize,
    pub does: Does,
    /// The condition the shortcut works under.
    pub when: Option<String>,
    /// The action is given arguments.
    pub args: bool,
}

/// What a file holds.
#[derive(Debug, Clone, PartialEq)]
pub struct File {
    pub format: Format,
    /// The set's own name.
    pub name: Option<String>,
    /// The set this one changes, whose shortcuts are not in the file.
    pub parent: Option<String>,
    /// The keyboard the modifiers were read for.
    pub keyboard: Keyboard,
    /// Whether the file itself says so, rather than the caller or a guess.
    pub keyboard_known: bool,
    pub rows: Vec<Row>,
    /// Rows past [`MAX_ROWS`].
    pub truncated: usize,
}

/// Reads `bytes`, whose format is told from its contents. `keyboard` is the user's answer to
/// where the file comes from; without it the file says, or else `platform` does.
pub fn read(bytes: &[u8], platform: Platform, keyboard: Option<Keyboard>) -> Result<File, ReadError> {
    if bytes.len() > MAX_BYTES {
        return Err(ReadError::TooLarge);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| ReadError::NotText)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let readers = Reader { platform, keyboard };
    if text.trim_start().starts_with('<') {
        return jetbrains::read(text, &readers);
    }
    if texstudio::is(text) {
        return texstudio::read(text, &readers);
    }
    if kile::is(text) {
        return Ok(kile::read(text, &readers));
    }
    vscode::read(text, &readers)
}

/// What the readers share: whose keyboard, and the rows' cap.
struct Reader {
    platform: Platform,
    keyboard: Option<Keyboard>,
}

impl Reader {
    /// The keyboard to read for, and whether the file says it: `told` is what the file says.
    fn keyboard(&self, told: Option<Keyboard>) -> (Keyboard, bool) {
        (self.keyboard.or(told).unwrap_or_else(|| Keyboard::of(self.platform)), told.is_some())
    }

    /// `key` held with `held` on `keyboard`, as a chord of this platform.
    ///
    /// Ctrl on a PC and Command on a Mac are the same modifier of craft-keymap (`cmd`), so a file
    /// from one works on the other. A Mac's Control has no other key to be elsewhere than Ctrl,
    /// and a chord that holds both cannot be told from one that holds Command alone.
    fn chord(&self, keyboard: Keyboard, held: Held, key: Key) -> Result<Chord, Unusable> {
        let mut mods = Mods { alt: held.alt, shift: held.shift, ..Mods::NONE };
        match keyboard {
            Keyboard::Mac => {
                mods.cmd = held.meta;
                mods.ctrl = held.ctrl;
                if held.meta && held.ctrl && self.platform != Platform::Mac {
                    return Err(Unusable::Key("Control+Command".to_owned()));
                }
            }
            Keyboard::Pc if held.meta => return Err(Unusable::Key("Windows/Super".to_owned())),
            Keyboard::Pc => mods.cmd = held.ctrl,
        }
        Ok(Chord::new(mods, key))
    }
}

/// The modifiers of a shortcut as pressed on its own keyboard; `meta` is Command, or the Windows
/// key.
#[derive(Debug, Clone, Copy, Default)]
struct Held {
    ctrl: bool,
    meta: bool,
    alt: bool,
    shift: bool,
}

/// `text`, cut at [`MAX_TEXT`] characters.
fn cut(text: &str) -> String {
    match text.char_indices().nth(MAX_TEXT) {
        Some((end, _)) => format!("{}…", text.get(..end).unwrap_or_default()),
        None => text.to_owned(),
    }
}

/// Counts lines over one pass of a text.
struct Lines<'a> {
    text: &'a str,
    at: usize,
    line: usize,
}

impl<'a> Lines<'a> {
    fn new(text: &'a str) -> Self {
        Self { text, at: 0, line: 1 }
    }

    /// The line of byte `to`, from 1; calls come in the order of the text.
    fn of(&mut self, to: usize) -> usize {
        if let Some(passed) = self.text.as_bytes().get(self.at..to) {
            self.line += passed.iter().filter(|b| **b == b'\n').count();
            self.at = to;
        }
        self.line
    }
}

#[cfg(test)]
mod tests;
