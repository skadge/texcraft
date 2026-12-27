//! Import Shortcuts… (`shortcuts.import`, #86): the shortcuts a user set in another editor, read
//! from that editor's own file ([`crate::foreign_keys`]), given to the TeXCraft commands that do
//! the same ([`commands`]). Nothing changes before the user has seen what would: each shortcut to
//! set and what it replaces, the commands that lose one, and every shortcut left out with the
//! reason. `shortcuts.undo` puts the shortcuts back.
//!
//! craft-keymap's import does the matching and the conflicts: what is shown is its report on a
//! copy of the keymap, and importing takes that copy's shortcuts.

mod commands;

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read as _;

use craft_keymap::{Chord, CommandRef, ForeignEntry, ForeignKey, ForeignSet, ImportOptions, Keymap, Overrides, Platform, Trigger};
use egui::{RichText, Ui};
use serde_json::{Value, json};

use crate::App;
use crate::dialogs::{Dialog, Prompt, actions, primary, secondary, title};
use crate::foreign_keys::{self, Does, File, Format, Keyboard, MAX_BYTES, ReadError, Row, Unusable};
use crate::picks::Pick;
use crate::shortcut_schemes::{self, Scheme};
use crate::theme::Tokens;
use crate::widgets;

/// Most rows of one kind the dialog lists; it says how many more there are.
pub(crate) const SHOWN: usize = 200;

/// Why a shortcut of the file is left out.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Reason {
    NoCommand,
    Sequence,
    Condition(String),
    Arguments,
    /// A plain key, which types or moves in the text.
    Plain,
    Reserved,
    Key(String),
    Mouse,
    /// A later line of the file gives the shortcut to this command.
    Taken(String),
    /// The file takes the action's shortcut away without naming it.
    Cleared,
    /// The file takes away a shortcut the TeXCraft command does not have.
    NotHeld,
    /// The file switches the key off.
    Disabled,
    Unreadable,
    /// The user's list of changed shortcuts is full.
    Full,
}

impl Reason {
    /// The reason's name in the command's result.
    fn name(&self) -> &'static str {
        match self {
            Reason::NoCommand => "no_command",
            Reason::Sequence => "key_sequence",
            Reason::Condition(_) => "condition",
            Reason::Arguments => "arguments",
            Reason::Plain => "plain_key",
            Reason::Reserved => "reserved",
            Reason::Key(_) => "key_not_available",
            Reason::Mouse => "mouse",
            Reason::Taken(_) => "taken_in_file",
            Reason::Cleared => "cleared",
            Reason::NotHeld => "not_held",
            Reason::Disabled => "switched_off",
            Reason::Unreadable => "unreadable",
            Reason::Full => "full",
        }
    }

    /// Said once over the shortcuts left out for it.
    fn text(&self) -> &'static str {
        match self {
            Reason::NoCommand => tl!("TeXCraft has no equivalent command"),
            Reason::Sequence => tl!("Several keys pressed in a row"),
            Reason::Condition(_) => tl!("A condition TeXCraft does not have"),
            Reason::Arguments => tl!("Options TeXCraft's command does not take"),
            Reason::Plain => tl!("Keys that type or move in the text"),
            Reason::Reserved => tl!("Kept by the system"),
            Reason::Key(_) => tl!("Keys not available in TeXCraft shortcuts"),
            Reason::Mouse => tl!("Mouse buttons and gestures"),
            Reason::Taken(_) => tl!("Given to another command in the file"),
            Reason::Cleared => tl!("Removed there: TeXCraft's own are kept"),
            Reason::NotHeld => tl!("Removed there, and not used in TeXCraft"),
            Reason::Disabled => tl!("Switched off there: TeXCraft's own are kept"),
            Reason::Unreadable => tl!("Entries that cannot be read"),
            Reason::Full => tl!("There is no room for more changed shortcuts"),
        }
    }

    fn detail(&self) -> Option<&str> {
        match self {
            Reason::Condition(s) | Reason::Key(s) | Reason::Taken(s) => Some(s).filter(|s| !s.is_empty()).map(String::as_str),
            _ => None,
        }
    }
}

/// A shortcut of the file left out.
#[derive(Debug, Clone)]
struct Left {
    action: String,
    keys: String,
    line: usize,
    reason: Reason,
}

/// A command whose shortcuts change. Shortcuts are written as this platform shows them.
#[derive(Debug, Clone)]
pub(crate) struct Change {
    pub command: String,
    pub name: String,
    /// The editor's actions it comes from, and their lines.
    pub from_file: Vec<(String, usize)>,
    pub before: Vec<String>,
    pub after: Vec<String>,
    /// The file's shortcuts for it are those the editor came with.
    pub default_there: bool,
}

impl Change {
    /// The change in a sentence.
    pub(crate) fn text(&self) -> String {
        let (before, after) = (self.before.join(", "), self.after.join(", "));
        match (self.before.is_empty(), self.after.is_empty()) {
            (true, _) => tf!("{name}: {after}, where it had none", name = self.name, after = after),
            (false, true) => tf!("{name}: no shortcut, instead of {before}", name = self.name, before = before),
            (false, false) => tf!("{name}: {after}, instead of {before}", name = self.name, after = after, before = before),
        }
    }
}

/// A command that loses a shortcut to one of the file's.
#[derive(Debug, Clone)]
pub(crate) struct Loss {
    pub name: String,
    pub command: String,
    pub shortcut: String,
    /// The command that has it now, if one does.
    pub to: String,
}

/// What importing a file does, before it is done.
#[derive(Debug, Clone)]
struct Review {
    changes: Vec<Change>,
    losses: Vec<Loss>,
    /// Of the shortcuts set, those a browser keeps for itself.
    browser: Vec<String>,
    /// Shortcuts of the file TeXCraft has already.
    same: usize,
    left: Vec<Left>,
    /// Lines past what is read.
    truncated: usize,
    /// Some shortcuts imported were only for the editor's text.
    widened: bool,
    /// The user's shortcuts after it.
    overrides: Overrides,
}

/// `command`'s name as the menus write it; a snippet's is in `keymap`.
pub(crate) fn name_of(keymap: &Keymap, command: &CommandRef) -> String {
    let label = texcraft_engine::cmd::find(&command.id)
        .map(|c| c.label)
        .or_else(|| crate::ui_cmd::UI_COMMANDS.iter().find(|c| c.id == command.id).map(|c| c.label))
        .filter(|_| command.params.is_null());
    match label {
        Some(label) => crate::i18n::tid(&command.id, label).to_owned(),
        None => keymap.bindable(command).map_or_else(|| command.key(), |c| c.label.clone()),
    }
}

/// Whether `when` only says the shortcut is for the text, or for a LaTeX file's: what every
/// TeXCraft shortcut is for. The keys are VS Code's, documented at
/// <https://code.visualstudio.com/api/references/when-clause-contexts>, and its language ids at
/// <https://code.visualstudio.com/docs/languages/identifiers>.
fn harmless(when: &str) -> bool {
    when.split("&&").all(|term| {
        let term: String = term.chars().filter(|c| !c.is_whitespace() && !matches!(c, '\'' | '"')).collect();
        matches!(term.as_str(), "editorFocus" | "editorTextFocus" | "textInputFocus" | "inputFocus" | "!editorReadonly")
            || ["editorLangId==", "resourceLangId=="].iter().any(|k| term.strip_prefix(k).is_some_and(|l| matches!(l, "latex" | "tex" | "bibtex")))
    })
}

/// Why `row` cannot be imported, whatever else the file has; its chord and command when it can.
fn usable(format: Format, row: &Row, reserved: &[Chord], platform: Platform) -> Result<(&'static str, Chord), Reason> {
    let chord = match &row.does {
        Does::Unreadable => return Err(Reason::Unreadable),
        Does::Disable => return Err(Reason::Disabled),
        Does::Set(chord) | Does::Remove(chord) => Some(chord),
        Does::Clear => None,
    };
    let command = commands::command(format, &row.action).ok_or(Reason::NoCommand)?;
    let chord = match chord {
        None => return Err(Reason::Cleared),
        Some(Err(Unusable::Sequence)) => return Err(Reason::Sequence),
        Some(Err(Unusable::Mouse)) => return Err(Reason::Mouse),
        Some(Err(Unusable::Key(key))) => return Err(Reason::Key(key.clone())),
        Some(Ok(chord)) => chord.effective(platform),
    };
    if row.args {
        return Err(Reason::Arguments);
    }
    if let Some(when) = row.when.as_ref().filter(|w| !harmless(w)) {
        return Err(Reason::Condition(when.chars().take(200).collect()));
    }
    if matches!(row.does, Does::Set(_)) {
        if reserved.iter().any(|r| r.effective(platform) == chord) {
            return Err(Reason::Reserved);
        }
        let function = matches!(chord.key.name().strip_prefix('F'), Some(n) if !n.is_empty());
        if !(chord.mods.cmd || chord.mods.ctrl || chord.mods.alt || function) {
            return Err(Reason::Plain);
        }
    }
    Ok((command, chord))
}

/// What importing `file` into `keymap` does, without the commands of `leave_out`.
fn review(file: &File, keymap: &Keymap, leave_out: &BTreeSet<String>) -> Review {
    let platform = keymap.platform();
    let reserved = craft_keymap::reserved::system(platform);
    let mut left = Vec::new();
    let mut leave = |row: &Row, reason: Reason| left.push(Left { action: row.action.clone(), keys: row.keys.clone(), line: row.line, reason });
    let mut set: Vec<(&Row, &'static str, Chord)> = Vec::new();
    let mut removed: BTreeMap<&'static str, Vec<(&Row, Chord)>> = BTreeMap::new();
    // An export of Kile's lists every command. One without a shortcut is a change only where Kile
    // came with one.
    let defaults: BTreeMap<&str, Vec<Chord>> = if file.format == Format::Kile { Scheme::Kile.keys(platform).collect() } else { BTreeMap::new() };
    for row in &file.rows {
        if file.format == Format::Kile && row.does == Does::Clear {
            let command = commands::command(file.format, &row.action).filter(|c| !leave_out.contains(*c));
            if let Some((command, keys)) = command.and_then(|c| Some((c, defaults.get(c)?))) {
                removed.entry(command).or_default().extend(keys.iter().map(|k| (row, *k)));
            }
            continue;
        }
        match usable(file.format, row, &reserved, platform) {
            Err(reason) => leave(row, reason),
            Ok((command, _)) if leave_out.contains(command) => {}
            Ok((command, chord)) if matches!(row.does, Does::Remove(_)) => removed.entry(command).or_default().push((row, chord)),
            Ok((command, chord)) => set.push((row, command, chord)),
        }
    }

    let mut entries = Vec::new();
    let mut from_file: BTreeMap<&str, Vec<(String, usize)>> = BTreeMap::new();
    let entry = |row: &Row, command: &str| ForeignEntry::new(None, [row.action.as_str()]).with_id(command).at_line(row.line);
    let key = |trigger: Trigger| ForeignKey { context: None, text: trigger.to_string(), trigger: Ok(trigger), notes: Vec::new() };
    // The file's shortcuts of a command take the place of TeXCraft's. Where it only takes some
    // away, the command keeps its others, but for those the file gives to another command.
    for (command, rows) in &removed {
        if set.iter().any(|(_, c, _)| c == command) {
            continue;
        }
        let held = keymap.bindings(&CommandRef::new(*command));
        let effective = |t: &Trigger| t.chord().map(|c| c.effective(platform));
        let (gone, not_held): (Vec<_>, Vec<_>) = rows.iter().partition(|(_, chord)| held.iter().any(|b| effective(&b.trigger) == Some(*chord)));
        for (row, _) in not_held {
            leave(row, Reason::NotHeld);
        }
        let Some((first, _)) = gone.first() else { continue };
        let stays = |t: &Trigger| {
            let chord = effective(t);
            !gone.iter().any(|(_, c)| Some(*c) == chord) && !set.iter().any(|(_, _, c)| Some(*c) == chord)
        };
        entries.push(held.iter().filter(|b| stays(&b.trigger)).fold(entry(first, command), |e, b| e.with_key(key(b.trigger))));
        from_file.insert(command, gone.iter().map(|(row, _)| (row.action.clone(), row.line)).collect());
    }
    for (row, command, chord) in &set {
        entries.push(entry(row, command).with_key(key(Trigger::single(*chord))));
        let from = from_file.entry(command).or_default();
        if !from.iter().any(|(action, line)| *action == row.action && *line == row.line) {
            from.push((row.action.clone(), row.line));
        }
    }

    let mut after = keymap.clone();
    let report = craft_keymap::plan(&ForeignSet::new(entries), keymap, &ImportOptions::default()).apply(&mut after);
    let shown = |text: &String| craft_keymap::Binding::parse(text).map_or_else(|_| text.clone(), |b| b.trigger.display(platform));
    // An action can have several shortcuts on its line.
    let is = |s: &craft_keymap::import::Skipped, row: &Row, chord: &Chord| {
        s.line == Some(row.line) && s.item == row.action && s.shortcut == Trigger::single(*chord).to_string()
    };
    for skipped in &report.skipped {
        let by = skipped.kept_by.as_ref().map(|c| name_of(keymap, c)).unwrap_or_default();
        if let Some((row, ..)) = set.iter().find(|(row, _, chord)| is(skipped, row, chord)) {
            leave(row, Reason::Taken(by));
        }
    }
    for failed in &report.failed {
        for (row, ..) in set.iter().filter(|(_, c, _)| *c == failed.command.id) {
            leave(row, Reason::Full);
        }
    }
    let changes: Vec<Change> = report
        .changed
        .iter()
        .map(|c| Change {
            command: c.command.id.clone(),
            name: name_of(keymap, &c.command),
            from_file: from_file.get(c.command.id.as_str()).cloned().unwrap_or_default(),
            before: c.from.iter().map(shown).collect(),
            after: c.to.iter().map(shown).collect(),
            default_there: defaults.get(c.command.id.as_str()).is_some_and(|keys| {
                let there: BTreeSet<&Chord> = set.iter().filter(|(_, command, _)| *command == c.command.id).map(|(.., chord)| chord).collect();
                there == keys.iter().collect()
            }),
        })
        .collect();
    let losses = report
        .conflicts_cleared
        .iter()
        .map(|c| {
            let shortcut = shown(&c.shortcut);
            let to = changes.iter().find(|n| n.after.contains(&shortcut)).map(|n| n.name.clone()).unwrap_or_default();
            Loss { name: name_of(keymap, &c.command), command: c.command.id.clone(), shortcut, to }
        })
        .collect();
    let set_now = report.changed.iter().flat_map(|c| after.bindings(&c.command)).filter_map(|b| b.trigger.chord());
    let browser = set_now.filter(|c| shortcut_schemes::browser_keeps(c, platform)).map(|c| c.display(platform)).collect();
    let unchanged = |command: &str| !changes.iter().any(|c| c.command == command);
    let dropped = |row: &Row, chord: &Chord| report.skipped.iter().any(|s| is(s, row, chord));
    let failed = |command: &str| report.failed.iter().any(|f| f.command.id == command);
    let same = set.iter().filter(|(row, command, chord)| unchanged(command) && !dropped(row, chord) && !failed(command)).count();
    let widened = set.iter().any(|(row, ..)| row.when.is_some());
    left.sort_by(|a, b| a.reason.name().cmp(b.reason.name()).then(a.line.cmp(&b.line)));
    Review { changes, losses, browser, same, left, truncated: file.truncated + report.truncated, widened, overrides: after.overrides().clone() }
}

/// The editor whose file it is, for a sentence.
fn editor(format: Format) -> &'static str {
    match format {
        Format::VsCode => "VS Code",
        Format::JetBrains => tl!("a JetBrains IDE"),
        Format::TexStudio => "TeXstudio",
        Format::Kile => "Kile",
    }
}

fn format_name(format: Format) -> &'static str {
    match format {
        Format::VsCode => "vscode",
        Format::JetBrains => "jetbrains",
        Format::TexStudio => "texstudio",
        Format::Kile => "kile",
    }
}

fn keyboard_name(keyboard: Keyboard) -> &'static str {
    match keyboard {
        Keyboard::Mac => "mac",
        Keyboard::Pc => "pc",
    }
}

/// Why no shortcut could be read at all.
fn refusal(e: &ReadError) -> String {
    match e {
        ReadError::TooLarge => tf!("The file is larger than {size}: it is not an editor's shortcuts.", size = crate::i18n::file_size(MAX_BYTES as u64)),
        ReadError::NotText => tl!("The file is not text (UTF-8).").to_owned(),
        ReadError::Unknown => tl!(
            "TeXCraft does not know this kind of file. It reads VS Code's keybindings.json, the XML file of a keymap of a JetBrains IDE, TeXstudio's texstudio.ini or a profile saved from it, and the shortcuts exported from Kile."
        )
        .to_owned(),
        ReadError::Malformed(format, why) => tf!("The file looks like the shortcuts of {editor}, but it is broken: {why}", editor = editor(*format), why = why),
    }
}

/// The contents of the file at `path`, in the automation roots when the session has them, and no
/// more of it than a file of shortcuts can be.
fn load(app: &App, path: &str) -> Result<(String, Vec<u8>), String> {
    let mut path = std::path::PathBuf::from(path);
    if let Some(roots) = app.session.roots() {
        path = roots.check(&path, texcraft_engine::file_access::Access::Read)?;
    }
    let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let failed = |e: std::io::Error| tf!("Could not read {file}: {e}", file = name, e = e);
    // Opening a pipe would wait for its other end.
    if !std::fs::metadata(&path).map_err(failed)?.is_file() {
        return Err(tf!("{file} is not a file.", file = name));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(&path).and_then(|f| f.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes)).map_err(failed)?;
    Ok((name, bytes))
}

/// Takes the shortcuts of `review`, on top of `scheme`.
fn import(app: &mut App, review: &Review, scheme: Scheme) {
    crate::shortcut_undo::change(app, scheme, review.overrides.clone());
}

/// The scheme with the shortcuts the editor of `format` came with.
fn scheme_of(format: Format) -> Scheme {
    match format {
        Format::VsCode => Scheme::VsCode,
        Format::JetBrains => Scheme::JetBrains,
        Format::TexStudio => Scheme::TexStudio,
        Format::Kile => Scheme::Kile,
    }
}

/// That editor's scheme, when it is another than the one in use and there is one here.
fn offered(app: &App, format: Format) -> Option<Scheme> {
    Some(scheme_of(format)).filter(|s| *s != app.keys.scheme() && s.available(app.keys.keymap.platform()))
}

/// How many shortcuts an import set, and how many it left out.
fn outcome(review: &Review) -> String {
    let set = crate::i18n::trn(review.changes.len(), "{n} command has new shortcuts.", "{n} commands have new shortcuts.")
        .replace("{n}", &review.changes.len().to_string());
    if review.left.is_empty() && review.truncated == 0 {
        return set;
    }
    let left = review.left.len() + review.truncated;
    let out = crate::i18n::trn(left, "{n} shortcut of the file was left out.", "{n} shortcuts of the file were left out.")
        .replace("{n}", &left.to_string());
    format!("{set} {out}")
}

/// `shortcuts.import`: without a file, asks for one; with `path` or `text`, imports it and answers
/// what it did. `mode` `preview` only answers, and `review` shows the window's user the review.
/// `keyboard` (`mac` or `pc`) says where the file comes from, and `leave_out` lists commands to
/// keep as they are; `with_scheme` uses that editor's shortcut scheme under the file's shortcuts.
pub(crate) fn command(app: &mut App, params: &Value) -> Result<Value, String> {
    let text = |name: &str| match params.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_str())),
        Some(_) => Err(tf!("`{name}` must be {value}.", name = name, value = tl!("text"))),
    };
    let must_be = |name: &str, value: &str| Err(tf!("`{name}` must be {value}.", name = name, value = value));
    let mode = text("mode")?.unwrap_or("import");
    if !matches!(mode, "import" | "preview" | "review") {
        return must_be("mode", "import, preview, review");
    }
    let keyboard = match text("keyboard")? {
        None => None,
        Some("mac") => Some(Keyboard::Mac),
        Some("pc") => Some(Keyboard::Pc),
        Some(_) => return must_be("keyboard", "mac, pc"),
    };
    let leave_out: BTreeSet<String> = match params.get("leave_out") {
        None | Some(Value::Null) => BTreeSet::new(),
        Some(v) => match v.as_array().and_then(|a| a.iter().map(|v| v.as_str().map(str::to_owned)).collect()) {
            Some(ids) => ids,
            None => return must_be("leave_out", tl!("a list of command ids")),
        },
    };
    let with_scheme = match params.get("with_scheme") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return must_be("with_scheme", "true, false"),
    };
    let (name, bytes) = match (text("path")?, text("text")?) {
        (None, None) => {
            choose(app);
            return Ok(json!({}));
        }
        (Some(_), Some(_)) => return Err(tl!("Give `path` or `text`, not both.").to_owned()),
        (Some(path), None) => load(app, path)?,
        (None, Some(text)) => (String::new(), text.as_bytes().to_vec()),
    };
    if mode == "review" {
        open(app, name, Ok(bytes));
        return Ok(json!({}));
    }
    let file = foreign_keys::read(&bytes, app.keys.keymap.platform(), keyboard).map_err(|e| refusal(&e))?;
    let scheme = scheme_of(file.format);
    if with_scheme && !scheme.available(app.keys.keymap.platform()) {
        return Err(shortcut_schemes::no_mac_keys().to_owned());
    }
    let under = if with_scheme { app.with_scheme(scheme) } else { app.keys.keymap.clone() };
    let chosen = with_scheme.then(|| shortcut_schemes::answer(&shortcut_schemes::review(scheme, &app.keys.keymap, &under)));
    let review = review(&file, &under, &leave_out);
    if mode == "import" {
        import(app, &review, if with_scheme { scheme } else { app.keys.scheme() });
        app.view.status = Some((outcome(&review), false));
    }
    let mut answer = answer(&file, &review, mode == "import");
    answer["scheme"] = json!(chosen);
    Ok(answer)
}

fn answer(file: &File, review: &Review, imported: bool) -> Value {
    let changes = |c: &Change| {
        let from: Vec<Value> = c.from_file.iter().map(|(action, line)| json!({"action": action, "line": line})).collect();
        json!({"command": c.command, "label": c.name, "before": c.before, "after": c.after, "from": from, "editor_default": c.default_there})
    };
    let left = |l: &Left| json!({"action": l.action, "keys": l.keys, "line": l.line, "reason": l.reason.name(), "explanation": l.reason.text(), "detail": l.reason.detail()});
    json!({
        "imported": imported,
        "format": format_name(file.format),
        "name": file.name,
        "parent": file.parent,
        "keyboard": keyboard_name(file.keyboard),
        "keyboard_known": file.keyboard_known,
        "set": review.changes.iter().map(changes).collect::<Vec<_>>(),
        "lost": review.losses.iter().map(|l| json!({"command": l.command, "label": l.name, "shortcut": l.shortcut, "to": l.to})).collect::<Vec<_>>(),
        "already_set": review.same,
        "left_out": review.left.iter().map(left).collect::<Vec<_>>(),
        "not_read": review.truncated,
        "editor_defaults_included": file.format == Format::Kile,
    })
}

/// Asks for the file.
fn choose(app: &mut App) {
    if app.native_pickers {
        app.request_pick(Pick::Shortcuts);
        return;
    }
    app.view.dialog = Some(Dialog::Prompt(Prompt {
        title: tl!("Import Shortcuts"),
        label: tl!("The file's path"),
        value: String::new(),
        action: tl!("Continue"),
        command: "shortcuts.import",
        params: Box::new(|path| json!({"path": path, "mode": "review"})),
        focus: true,
    }));
}

/// The file the user chose, by its path.
pub(crate) fn chosen(app: &mut App, path: &str) {
    match load(app, path) {
        Ok((name, bytes)) => open(app, name, Ok(bytes)),
        Err(e) => open(app, String::new(), Err(e)),
    }
}

impl App {
    /// The file of shortcuts the browser read for Import Shortcuts….
    pub fn import_shortcuts_file(&mut self, name: String, bytes: Vec<u8>) {
        open(self, name, Ok(bytes));
    }
}

/// What the dialog goes back to.
#[derive(Clone, Copy)]
pub(crate) enum Back {
    Nothing,
    Settings,
    /// The Keyboard Shortcuts dialog, over Settings or not.
    Shortcuts {
        settings: bool,
    },
}

enum Stage {
    /// Nothing could be read: why.
    Refused(String),
    Review {
        bytes: Vec<u8>,
        file: Box<File>,
        /// With every command: the rows shown.
        all: Box<Review>,
        /// Without those unticked: what Import does.
        now: Box<Review>,
        leave_out: BTreeSet<String>,
        /// The scheme of the file's editor, when it can be used too, and what it changes.
        offer: Option<Box<shortcut_schemes::Review>>,
        /// The file's shortcuts go on top of that scheme.
        with_scheme: bool,
    },
    Done(String),
}

/// The open dialog's state.
pub(crate) struct Form {
    name: String,
    stage: Stage,
    back: Back,
    /// The stage's main button takes the keyboard next pass.
    focus: bool,
}

/// What a pass of the dialog asks for.
enum Act {
    Close,
    Another,
    Keyboard(Keyboard),
    Toggle(String),
    Scheme(bool),
    Import,
    Undo,
}

/// Where a dialog of the shortcuts opened now goes back to.
pub(crate) fn back_to(app: &App) -> Back {
    let settings = matches!(app.view.dialog, Some(Dialog::Settings));
    match &app.view.dialog {
        Some(Dialog::ImportShortcuts(form)) => form.back,
        Some(Dialog::ShortcutScheme(form)) => form.back,
        _ if app.keys.dialog.is_some() => Back::Shortcuts { settings },
        _ if settings => Back::Settings,
        _ => Back::Nothing,
    }
}

/// Opens the review of `bytes`, the file `name`, or says why it was not read.
fn open(app: &mut App, name: String, bytes: Result<Vec<u8>, String>) {
    let back = back_to(app);
    // Its changes are kept already; its table would not know of the import.
    app.keys.dialog = None;
    let stage = match bytes {
        Ok(bytes) => read(app, bytes, None, false),
        Err(e) => Stage::Refused(e),
    };
    app.view.dialog = Some(Dialog::ImportShortcuts(Box::new(Form { name, stage, back, focus: false })));
}

/// The shortcuts the file's go on top of.
fn under(app: &App, offer: Option<&shortcut_schemes::Review>, with_scheme: bool) -> Keymap {
    match offer.filter(|_| with_scheme) {
        Some(o) => app.with_scheme(o.scheme),
        None => app.keys.keymap.clone(),
    }
}

fn read(app: &App, bytes: Vec<u8>, keyboard: Option<Keyboard>, with_scheme: bool) -> Stage {
    match foreign_keys::read(&bytes, app.keys.keymap.platform(), keyboard) {
        Ok(file) => {
            let offer = offered(app, file.format).map(|s| Box::new(shortcut_schemes::review(s, &app.keys.keymap, &app.with_scheme(s))));
            let all = Box::new(review(&file, &under(app, offer.as_deref(), with_scheme), &BTreeSet::new()));
            Stage::Review { bytes, file: Box::new(file), now: all.clone(), all, leave_out: BTreeSet::new(), offer, with_scheme }
        }
        Err(e) => Stage::Refused(refusal(&e)),
    }
}

/// The dialog, when it is the open one.
pub(crate) fn dialog(app: &mut App, ctx: &egui::Context) {
    let t = app.tokens;
    let mut act = None;
    let shown = crate::sheet::show(ctx, &t, "texcraft-import-shortcuts", 640.0, crate::sheet::Leave::Close, |ui| {
        if let Some(Dialog::ImportShortcuts(form)) = app.view.dialog.as_mut() {
            act = body(ui, &t, form);
        }
    });
    if shown.close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        act = Some(Act::Close);
    }
    let Some(act) = act else { return };
    let Some(Dialog::ImportShortcuts(mut form)) = app.view.dialog.take() else { return };
    match act {
        Act::Close => return go_back(app, form.back),
        Act::Another => {
            app.view.dialog = Some(Dialog::ImportShortcuts(form));
            return app.request_pick(Pick::Shortcuts);
        }
        Act::Undo => {
            if let Err(e) = crate::shortcut_undo::undo(app) {
                app.view.status = Some((e, true));
            }
            return go_back(app, form.back);
        }
        Act::Keyboard(keyboard) => {
            if let Stage::Review { bytes, with_scheme, .. } = &mut form.stage {
                form.stage = read(app, std::mem::take(bytes), Some(keyboard), *with_scheme);
            }
        }
        Act::Toggle(command) => {
            if let Stage::Review { file, now, leave_out, offer, with_scheme, .. } = &mut form.stage {
                if !leave_out.remove(&command) {
                    leave_out.insert(command);
                }
                **now = review(file, &under(app, offer.as_deref(), *with_scheme), leave_out);
            }
        }
        Act::Scheme(on) => {
            if let Stage::Review { file, all, now, leave_out, offer, with_scheme, .. } = &mut form.stage {
                *with_scheme = on;
                let under = under(app, offer.as_deref(), on);
                **all = review(file, &under, &BTreeSet::new());
                **now = review(file, &under, leave_out);
            }
        }
        Act::Import => {
            if let Stage::Review { now, offer, with_scheme, .. } = &form.stage {
                let scheme = offer.as_ref().filter(|_| *with_scheme).map_or(app.keys.scheme(), |o| o.scheme);
                import(app, now, scheme);
                let said = if offer.is_some() && *with_scheme {
                    format!("{} {}", tf!("Shortcut scheme: {name}.", name = scheme.label()), outcome(now))
                } else {
                    outcome(now)
                };
                app.view.status = Some((said.clone(), false));
                form.stage = Stage::Done(said);
                form.focus = true;
            }
        }
    }
    app.view.dialog = Some(Dialog::ImportShortcuts(form));
}

pub(crate) fn go_back(app: &mut App, back: Back) {
    if matches!(back, Back::Settings | Back::Shortcuts { settings: true }) {
        app.view.dialog = Some(Dialog::Settings);
    }
    if matches!(back, Back::Shortcuts { .. }) {
        crate::dialogs::open_shortcuts(app, None);
    }
}

fn body(ui: &mut Ui, t: &Tokens, form: &mut Form) -> Option<Act> {
    let mut act = None;
    title(ui, t, tl!("Import Shortcuts"));
    let focus = std::mem::take(&mut form.focus);
    match &form.stage {
        Stage::Refused(why) => {
            if !form.name.is_empty() {
                ui.label(RichText::new(&form.name).font(t.strong()));
            }
            let r = ui.label(why);
            crate::status::announce(ui, &r, why);
            ui.add_space(4.0 * t.unit);
            actions(ui, |ui| {
                if primary(ui, t, tl!("Choose Another File…"), true, false).clicked() {
                    act = Some(Act::Another);
                }
                if secondary(ui, tl!("Cancel"), true).clicked() {
                    act = Some(Act::Close);
                }
            });
        }
        Stage::Done(said) => {
            let r = ui.label(said);
            crate::status::announce(ui, &r, said);
            ui.label(RichText::new(tl!("Undo Import puts all your shortcuts back as they were.")).color(t.text_muted));
            ui.add_space(4.0 * t.unit);
            actions(ui, |ui| {
                let done = primary(ui, t, tl!("Done"), true, false);
                if focus {
                    done.request_focus();
                }
                if done.clicked() {
                    act = Some(Act::Close);
                }
                if secondary(ui, tl!("Undo Import"), true).clicked() {
                    act = Some(Act::Undo);
                }
            });
        }
        Stage::Review { file, all, now, leave_out, offer, with_scheme, .. } => {
            act = review_body(ui, t, &form.name, file, (all, now, leave_out), offer.as_deref().map(|o| (o, *with_scheme)));
        }
    }
    act
}

fn review_body(
    ui: &mut Ui,
    t: &Tokens,
    name: &str,
    file: &File,
    (all, now, leave_out): (&Review, &Review, &BTreeSet<String>),
    offer: Option<(&shortcut_schemes::Review, bool)>,
) -> Option<Act> {
    let mut act = None;
    let muted = |ui: &mut Ui, text: String| ui.add(egui::Label::new(RichText::new(text).color(t.text_muted)).wrap());
    let from = match (&file.name, name) {
        (Some(set), _) => tf!("“{name}”, from {editor}.", name = set, editor = editor(file.format)),
        (None, "") => tf!("From {editor}.", editor = editor(file.format)),
        (None, name) => tf!("{file}, from {editor}.", file = name, editor = editor(file.format)),
    };
    ui.label(RichText::new(from).font(t.strong()));
    muted(
        ui,
        match file.format {
            Format::Kile => {
                tl!("The file has all of Kile's shortcuts, changed or not: those Kile came with say so below, where TeXCraft knows them.")
            }
            _ => tl!("The file has only the shortcuts you changed there: the ones the editor came with are not in it, and are not imported."),
        }
        .to_owned(),
    );
    if let Some(parent) = &file.parent {
        muted(ui, tf!("It is based on the keymap “{parent}”, whose shortcuts are not in the file either.", parent = parent));
    }
    ui.add_space(2.0 * t.unit);
    ui.horizontal_wrapped(|ui| {
        ui.label(tl!("Keyboard it was made for:"));
        let options = [(tl!("Windows or Linux"), None), ("Mac", None)];
        let current = usize::from(file.keyboard == Keyboard::Mac);
        if let Some(i) = widgets::segmented(ui, t, "import-keyboard", &options, current).filter(|i| *i != current) {
            act = Some(Act::Keyboard(if i == 1 { Keyboard::Mac } else { Keyboard::Pc }));
        }
    });
    let with_scheme = offer.is_some_and(|(_, on)| on);
    if let Some((scheme, mut on)) = offer {
        let label = tf!("Also use the shortcut scheme “{name}”", name = scheme.scheme.label());
        if ui.checkbox(&mut on, label).changed() {
            act = Some(Act::Scheme(on));
        }
    }
    ui.add_space(2.0 * t.unit);
    let left = now.left.len() + now.truncated;
    let summary = tf!("{set} to import, {left} left out, {same} already the same.", set = now.changes.len(), left = left, same = now.same);
    let r = ui.label(RichText::new(&summary).font(t.strong()));
    crate::status::announce(ui, &r, &summary);
    ui.add_space(t.unit);

    let mut lists = |ui: &mut Ui| {
        if let Some(a) = changes(ui, t, all, now, leave_out) {
            act = Some(a);
        }
        losses(ui, t, &now.losses);
        left_out(ui, t, now);
        if let Some((scheme, true)) = offer {
            egui::CollapsingHeader::new(tl!("What the shortcut scheme changes"))
                .id_salt("import-scheme")
                .show(ui, |ui| shortcut_schemes::scheme_changes(ui, t, scheme));
        }
    };
    // A narrow window's sheet scrolls as a whole.
    if crate::sheet::narrow(ui.ctx(), t) {
        lists(ui);
    } else {
        let room = (ui.ctx().content_rect().height() - 360.0).clamp(120.0, 380.0);
        egui::ScrollArea::vertical().id_salt("import-shortcuts").max_height(room).auto_shrink([false, true]).show(ui, lists);
    }
    ui.add_space(4.0 * t.unit);
    actions(ui, |ui| {
        if primary(ui, t, tl!("Import"), !now.changes.is_empty() || with_scheme, false).clicked() {
            act = Some(Act::Import);
        }
        if secondary(ui, tl!("Choose Another File…"), true).clicked() {
            act = Some(Act::Another);
        }
        if secondary(ui, tl!("Cancel"), true).clicked() {
            act = Some(Act::Close);
        }
    });
    act
}

pub(crate) fn heading(ui: &mut Ui, t: &Tokens, text: &str) {
    ui.add_space(2.0 * t.unit);
    let r = ui.label(RichText::new(text).font(t.strong()).color(t.text));
    ui.ctx().accesskit_node_builder(r.id, |node| node.set_role(egui::accesskit::Role::Heading));
}

pub(crate) fn more(ui: &mut Ui, t: &Tokens, total: usize) {
    if total > SHOWN {
        ui.label(RichText::new(tf!("…and {n} more.", n = total - SHOWN)).color(t.text_muted));
    }
}

/// The shortcuts to set, each with a tick to leave it out.
fn changes(ui: &mut Ui, t: &Tokens, all: &Review, now: &Review, leave_out: &BTreeSet<String>) -> Option<Act> {
    let mut act = None;
    // Leaving one out can let another line of the file have its shortcut.
    let new = now.changes.iter().filter(|c| !all.changes.iter().any(|a| a.command == c.command));
    let rows: Vec<&Change> = all.changes.iter().map(|a| now.changes.iter().find(|c| c.command == a.command).unwrap_or(a)).chain(new).collect();
    if rows.is_empty() {
        return None;
    }
    heading(ui, t, tl!("Shortcuts to set"));
    for c in rows.iter().take(SHOWN) {
        let mut on = !leave_out.contains(&c.command);
        let mut from: Vec<String> = c.from_file.iter().map(|(action, line)| tf!("{action} (line {line})", action = action, line = line)).collect();
        if c.default_there {
            from.push(tl!("a shortcut the editor came with").to_owned());
        }
        // The row's two lines close together.
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if ui.checkbox(&mut on, c.text()).changed() {
                act = Some(Act::Toggle(c.command.clone()));
            }
            ui.spacing_mut().interact_size.y = 0.0;
            ui.horizontal_wrapped(|ui| {
                ui.add_space(ui.spacing().icon_width + ui.spacing().icon_spacing);
                ui.label(RichText::new(from.join(", ")).font(t.small()).color(t.text_muted));
            });
        });
    }
    more(ui, t, rows.len());
    let set = now.changes.iter().filter(|c| !leave_out.contains(&c.command)).flat_map(|c| &c.after);
    let kept: Vec<String> = set.filter(|k| now.browser.contains(k)).cloned().collect();
    shortcut_schemes::browser_note(ui, t, &kept);
    if now.widened {
        ui.label(RichText::new(tl!("Some of these work only in the text there; in TeXCraft they work in the whole window.")).color(t.text_muted));
    }
    act
}

pub(crate) fn losses(ui: &mut Ui, t: &Tokens, losses: &[Loss]) {
    if losses.is_empty() {
        return;
    }
    heading(ui, t, tl!("TeXCraft commands that lose a shortcut"));
    for l in losses.iter().take(SHOWN) {
        ui.label(if l.to.is_empty() {
            tf!("{name} loses {shortcut}", name = l.name, shortcut = l.shortcut)
        } else {
            tf!("{name} loses {shortcut}, which goes to {to}", name = l.name, shortcut = l.shortcut, to = l.to)
        });
    }
    more(ui, t, losses.len());
}

/// The shortcuts left out, under each reason.
fn left_out(ui: &mut Ui, t: &Tokens, now: &Review) {
    if now.left.is_empty() && now.truncated == 0 {
        return;
    }
    heading(ui, t, tl!("Left out"));
    for group in now.left.chunk_by(|a, b| a.reason.name() == b.reason.name()) {
        let Some(first) = group.first() else { continue };
        let name = tf!("{reason} ({n})", reason = first.reason.text(), n = group.len());
        egui::CollapsingHeader::new(name).id_salt(first.reason.name()).show(ui, |ui| {
            for l in group.iter().take(SHOWN) {
                let what = [l.action.as_str(), l.keys.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(": ");
                let line = tf!("{action} (line {line})", action = what, line = l.line);
                let text = l.reason.detail().map_or_else(|| line.clone(), |d| format!("{line} – {d}"));
                ui.add(egui::Label::new(RichText::new(text).font(t.small())).wrap());
            }
            more(ui, t, group.len());
        });
    }
    if now.truncated > 0 {
        ui.label(tf!("{n} more, past what TeXCraft reads of one file", n = now.truncated));
    }
}

#[cfg(test)]
mod tests;
